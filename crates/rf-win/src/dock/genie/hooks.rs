//! The low-level mouse and keyboard hooks, on a thread of their own.
//!
//! Windows delivers `WH_MOUSE_LL` and `WH_KEYBOARD_LL` callbacks to the thread that installed them, through its message
//! queue, and the system waits for each callback before passing the input on. On the engine thread that meant every mouse
//! move and key press on the desktop queued behind a frame (`select!` polling at 4 ms, `cpu.render`, `DwmFlush`, up to a
//! 500 ms `SendMessageTimeoutW`), and the callbacks themselves did the heavy work while holding input: the mouse-up copy
//! blitted the screen and the minimize-button lookup sent `WM_NCHITTEST` to another process. Here the hook thread only runs
//! `GetMessage`/`DispatchMessage` and each callback only reads what it needs and `try_send`s it: the engine thread (which
//! owns the effect state) does the lookup, the stand-in, the calming and the timer, and the copy worker takes the grab from
//! its own channel.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, bounded, unbounded};
use windows::Win32::Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VIRTUAL_KEY, VK_DOWN, VK_LWIN, VK_RWIN};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetForegroundWindow, GetMessageW, HHOOK, KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT, PostThreadMessageW, SetWindowsHookExW,
    TranslateMessage, UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL, WINDOWS_HOOK_ID, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_QUIT, WM_SYSKEYDOWN,
};

use super::COVER_HWND;

/// What a hook callback saw. The engine thread handles it: the callback itself stays a few instructions.
#[derive(Clone, Copy, Debug)]
pub(super) enum HookEvent {
    /// The left button went down at this screen point (the engine checks whether it is a minimize button).
    ButtonDown { x: i32, y: i32 },
    /// The left button came up while the stand-in covered this window (starts the timer that takes an unused stand-in down).
    ButtonUp { hwnd: isize },
    /// Win+Down was pressed; the foreground window is the one Win+Down is about.
    WinDown { hwnd: isize },
}

thread_local! {
    /// The channels of the hook thread currently running. The callbacks run on that thread, so this is how they reach the
    /// senders without a lock shared with the engine.
    static EVENTS: RefCell<Option<Sender<HookEvent>>> = const { RefCell::new(None) };
    static GRABS: RefCell<Option<Sender<isize>>> = const { RefCell::new(None) };
}

/// The hook thread and the receiving ends of its channels. Dropping it stops the thread.
pub(super) struct Hooks {
    events: Receiver<HookEvent>,
    grabs: Option<Receiver<isize>>,
    /// Keeps the channels connected even when the hook thread failed to start, so the engine's `select!` never sees a
    /// disconnected receiver (which would be ready at once on every turn).
    _keep_events: Sender<HookEvent>,
    _keep_grabs: Sender<isize>,
    tid: Arc<AtomicU32>,
    thread: Option<JoinHandle<()>>,
}

impl Hooks {
    /// Starts the hook thread. It never fails the caller: when the thread cannot start the effect still runs, only without
    /// title-bar minimize and Win+Down coverage.
    pub fn start() -> Hooks {
        let (events_tx, events) = unbounded();
        let (grabs_tx, grabs) = bounded(8);
        let keep_events = events_tx.clone();
        let keep_grabs = grabs_tx.clone();
        let tid = Arc::new(AtomicU32::new(0));
        let thread_tid = tid.clone();
        let thread = match thread::Builder::new().name("rf-genie-hooks".into()).spawn(move || run(events_tx, grabs_tx, thread_tid)) {
            Ok(thread) => Some(thread),
            Err(e) => {
                log::warn!("genie: the hook thread did not start: {e}");
                None
            }
        };
        Hooks { events, grabs: Some(grabs), _keep_events: keep_events, _keep_grabs: keep_grabs, tid, thread }
    }

    pub fn events(&self) -> &Receiver<HookEvent> {
        &self.events
    }

    /// The channel the minimize-button mouse-up grab is sent on (the copy worker reads it).
    pub fn take_grabs(&mut self) -> Option<Receiver<isize>> {
        self.grabs.take()
    }

    /// Posts `WM_QUIT` to the hook thread and waits (bounded) for it to unhook and end.
    pub fn stop(&mut self) {
        let tid = self.tid.swap(0, Ordering::SeqCst);
        if tid != 0 {
            let _ = unsafe { PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0)) };
        }
        if let Some(thread) = self.thread.take() {
            let deadline = Instant::now() + Duration::from_secs(1);
            while !thread.is_finished() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(2));
            }
            if thread.is_finished() {
                let _ = thread.join();
            } else {
                log::warn!("genie: the hook thread did not finish in time");
            }
        }
    }
}

impl Drop for Hooks {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run(events: Sender<HookEvent>, grabs: Sender<isize>, tid: Arc<AtomicU32>) {
    tid.store(unsafe { GetCurrentThreadId() }, Ordering::SeqCst);
    EVENTS.with(|cell| *cell.borrow_mut() = Some(events));
    GRABS.with(|cell| *cell.borrow_mut() = Some(grabs));
    let mouse = install(WH_MOUSE_LL, minimize_mouse_hook, "minimize-button mouse");
    let key = install(WH_KEYBOARD_LL, minimize_key_hook, "Win+Down keyboard");
    let mut message = MSG::default();
    // GetMessage blocks here between inputs; while a hook message is being retrieved and dispatched no frame, screen copy or
    // cross-process message is ever ahead of it.
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.as_bool() {
        let _ = unsafe { TranslateMessage(&message) };
        let _ = unsafe { DispatchMessageW(&message) };
    }
    if let Some(hook) = mouse {
        let _ = unsafe { UnhookWindowsHookEx(hook) };
    }
    if let Some(hook) = key {
        let _ = unsafe { UnhookWindowsHookEx(hook) };
    }
    EVENTS.with(|cell| {
        cell.borrow_mut().take();
    });
    GRABS.with(|cell| {
        cell.borrow_mut().take();
    });
    tid.store(0, Ordering::SeqCst);
}

fn install(id: WINDOWS_HOOK_ID, proc: unsafe extern "system" fn(i32, WPARAM, LPARAM) -> LRESULT, what: &str) -> Option<HHOOK> {
    let module = unsafe { GetModuleHandleW(None) }.ok()?;
    match unsafe { SetWindowsHookExW(id, Some(proc), Some(HINSTANCE(module.0)), 0) } {
        Ok(hook) => Some(hook),
        Err(e) => {
            log::warn!("genie: the {what} hook did not install: {e}");
            None
        }
    }
}

fn emit(event: HookEvent) {
    EVENTS.with(|cell| {
        if let Some(tx) = cell.borrow().as_ref() {
            let _ = tx.try_send(event);
        }
    });
}

fn send_grab(hwnd: isize) {
    GRABS.with(|cell| {
        if let Some(tx) = cell.borrow().as_ref() {
            let _ = tx.try_send(hwnd);
        }
    });
}

fn win_held() -> bool {
    let down = |key: VIRTUAL_KEY| unsafe { GetAsyncKeyState(key.0 as i32) & 0x8000u16 as i16 != 0 };
    down(VK_LWIN) || down(VK_RWIN)
}

/// Win+Down: passed to the engine, which shows the armed stand-in and turns the foreground window's own transition off
/// before Windows handles the key. A maximized window and the checks on it are made there, where they cannot hold input.
unsafe extern "system" fn minimize_key_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let message = wparam.0 as u32;
        if message == WM_KEYDOWN || message == WM_SYSKEYDOWN {
            let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
            if info.vkCode == VK_DOWN.0 as u32 && win_held() {
                let hwnd = unsafe { GetForegroundWindow() }.0 as isize;
                if hwnd != 0 {
                    emit(HookEvent::WinDown { hwnd });
                }
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Left button: the press goes to the engine, which works out whether it landed on a window's minimize button and puts the
/// stand-in up; the release is handed to the copy worker (the grab) and to the engine (the stand-in's timer) in one step.
unsafe extern "system" fn minimize_mouse_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let message = wparam.0 as u32;
        if message == WM_LBUTTONDOWN {
            let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
            emit(HookEvent::ButtonDown { x: info.pt.x, y: info.pt.y });
        } else if message == WM_LBUTTONUP {
            let hwnd = COVER_HWND.load(Ordering::SeqCst);
            if hwnd != 0 {
                // The application has not seen the button come up yet (the callback runs before the input is passed on), so
                // the copy worker still finds the window visible and its stand-in on screen.
                send_grab(hwnd);
                emit(HookEvent::ButtonUp { hwnd });
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}