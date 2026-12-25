//! Event-driven Win32 tracking via `SetWinEventHook` and a hidden broadcast message window.

use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::Instant;

use rf_core::tiling::{WindowId, WmEvent};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, EVENT_OBJECT_CLOAKED,
    EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE, EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_SHOW,
    EVENT_OBJECT_UNCLOAKED, EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND,
    EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZESTART, GetCursorPos,
    GetMessageW, KillTimer, MSG, PM_NOREMOVE, PeekMessageW, PostMessageW, PostThreadMessageW,
    RegisterClassW, SPI_SETWORKAREA, SetTimer, TranslateMessage, WINDOW_EX_STYLE,
    WINEVENT_OUTOFCONTEXT, WM_APP, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_QUIT, WM_SETTINGCHANGE,
    WM_TIMER, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::w;

use super::window_discovery::AwareGuard;

const TIMER_CURSOR: usize = 1;
const CURSOR_POLL_MS: u32 = 80;
const WM_SET_CURSOR_WATCH: u32 = WM_APP + 41;

/// Raw WinEvent kind captured inside the hook without blocking Win32 queries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RawWinEventKind {
    Destroyed,
    Hidden,
    Shown,
    Focused,
    Minimized,
    Restored,
    MoveSizeStart,
    MoveSizeEnd,
    LocationChanged,
}

/// Lightweight event emitted from the WinEvent / broadcast hook thread.
#[derive(Clone, Debug)]
pub enum TrackerSignal {
    Raw {
        kind: RawWinEventKind,
        window: WindowId,
        now_ms: u64,
    },
    Event(WmEvent),
}

struct HookCtx {
    tx: Sender<TrackerSignal>,
    started: Instant,
}

thread_local! {
    static HOOK_CTX: RefCell<Option<HookCtx>> = const { RefCell::new(None) };
    static WATCH_HWND: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
    static LAST_CURSOR: std::cell::Cell<Option<(i32, i32)>> = const { std::cell::Cell::new(None) };
}

fn elapsed_ms(started: Instant) -> u64 {
    started.elapsed().as_millis() as u64
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _id_event_thread: u32,
    _time: u32,
) {
    // Only top-level whole window objects; ignore our own hidden broadcast window.
    if id_object != 0
        || id_child != 0
        || hwnd.is_invalid()
        || hwnd.0 as isize == WATCH_HWND.with(|c| c.get())
    {
        return;
    }
    let window = WindowId(hwnd.0 as isize);
    let kind = match event {
        EVENT_OBJECT_DESTROY => RawWinEventKind::Destroyed,
        EVENT_OBJECT_HIDE | EVENT_OBJECT_CLOAKED => RawWinEventKind::Hidden,
        EVENT_OBJECT_SHOW | EVENT_OBJECT_UNCLOAKED => RawWinEventKind::Shown,
        EVENT_SYSTEM_FOREGROUND => RawWinEventKind::Focused,
        EVENT_SYSTEM_MINIMIZESTART => RawWinEventKind::Minimized,
        EVENT_SYSTEM_MINIMIZEEND => RawWinEventKind::Restored,
        EVENT_SYSTEM_MOVESIZESTART => RawWinEventKind::MoveSizeStart,
        EVENT_SYSTEM_MOVESIZEEND => RawWinEventKind::MoveSizeEnd,
        EVENT_OBJECT_LOCATIONCHANGE => RawWinEventKind::LocationChanged,
        _ => return,
    };
    HOOK_CTX.with(|cell| {
        if let Some(ctx) = cell.borrow().as_ref() {
            let _ = ctx.tx.send(TrackerSignal::Raw {
                kind,
                window,
                now_ms: elapsed_ms(ctx.started),
            });
        }
    });
}

unsafe extern "system" fn broadcast_wndproc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    match msg {
        WM_DISPLAYCHANGE | WM_DPICHANGED => {
            send_topology_changed();
            LRESULT(0)
        }
        WM_SETTINGCHANGE if wp.0 as u32 == SPI_SETWORKAREA.0 => {
            send_topology_changed();
            LRESULT(0)
        }
        WM_SET_CURSOR_WATCH => {
            if wp.0 != 0 {
                unsafe {
                    let _ = SetTimer(Some(hwnd), TIMER_CURSOR, CURSOR_POLL_MS, None);
                }
            } else {
                unsafe {
                    let _ = KillTimer(Some(hwnd), TIMER_CURSOR);
                }
                LAST_CURSOR.with(|c| c.set(None));
            }
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_CURSOR => {
            let _aware = AwareGuard::enter();
            let mut pt = POINT::default();
            if unsafe { GetCursorPos(&mut pt) }.is_ok() {
                let pos = (pt.x, pt.y);
                let changed = LAST_CURSOR.with(|c| {
                    let prev = c.get();
                    if prev != Some(pos) {
                        c.set(Some(pos));
                        true
                    } else {
                        false
                    }
                });
                if changed {
                    HOOK_CTX.with(|cell| {
                        if let Some(ctx) = cell.borrow().as_ref() {
                            let _ = ctx.tx.send(TrackerSignal::Event(WmEvent::PointerMoved {
                                x: pos.0,
                                y: pos.1,
                                now_ms: elapsed_ms(ctx.started),
                            }));
                        }
                    });
                }
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

fn send_topology_changed() {
    HOOK_CTX.with(|cell| {
        if let Some(ctx) = cell.borrow().as_ref() {
            let _ = ctx
                .tx
                .send(TrackerSignal::Event(WmEvent::MonitorTopologyChanged(elapsed_ms(
                    ctx.started,
                ))));
        }
    });
}

#[derive(Default)]
struct SharedState {
    thread_id: AtomicU32,
    hwnd: AtomicIsize,
    stop: AtomicBool,
}

/// Owns the WinEvent hook + hidden broadcast message loop thread.
pub struct EventWatcher {
    shared: Arc<SharedState>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl EventWatcher {
    pub fn start(
        tx: Sender<TrackerSignal>,
        started: Instant,
        focus_follows_cursor: bool,
    ) -> anyhow::Result<Self> {
        let shared = Arc::new(SharedState::default());
        let worker_shared = shared.clone();

        let thread = std::thread::Builder::new()
            .name("rf-tiling-events".into())
            .spawn(move || unsafe {
                let _aware = AwareGuard::enter();
                HOOK_CTX.with(|c| *c.borrow_mut() = Some(HookCtx { tx, started }));

                let inst = GetModuleHandleW(None).unwrap_or_default();
                let class = w!("rustyfiles.TilingWatcher");
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(broadcast_wndproc),
                    hInstance: inst.into(),
                    lpszClassName: class,
                    ..Default::default()
                };
                RegisterClassW(&wc);
                let hwnd = CreateWindowExW(
                    WINDOW_EX_STYLE(WS_EX_TOOLWINDOW.0),
                    class,
                    w!(""),
                    WS_POPUP,
                    0,
                    0,
                    0,
                    0,
                    None,
                    None,
                    Some(inst.into()),
                    None,
                )
                .unwrap_or_default();
                if !hwnd.0.is_null() {
                    WATCH_HWND.with(|c| c.set(hwnd.0 as isize));
                    worker_shared.hwnd.store(hwnd.0 as isize, Ordering::SeqCst);
                    if focus_follows_cursor {
                        let _ = SetTimer(Some(hwnd), TIMER_CURSOR, CURSOR_POLL_MS, None);
                    }
                }

                let ranges = [
                    (EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE),
                    (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
                    (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
                    (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
                    (EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND),
                    (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE),
                ];
                // Do not skip own process so RustyFiles file-manager windows can tile when dock_enabled=false;
                // own shell overlays and WATCH_HWND are filtered explicitly by descriptor/HWND.
                let flags = WINEVENT_OUTOFCONTEXT;
                let hooks: Vec<_> = ranges
                    .iter()
                    .map(|&(lo, hi)| SetWinEventHook(lo, hi, None, Some(win_event_proc), 0, 0, flags))
                    .collect();
                if hooks.iter().any(|h| h.is_invalid()) {
                    log::warn!("tiling: one or more WinEvent hooks failed to install");
                }

                let mut probe = MSG::default();
                let _ = PeekMessageW(&mut probe, None, 0, 0, PM_NOREMOVE);
                let tid = GetCurrentThreadId();
                worker_shared.thread_id.store(tid, Ordering::SeqCst);
                if worker_shared.stop.load(Ordering::SeqCst) {
                    let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
                }

                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }

                for h in hooks {
                    if !h.is_invalid() {
                        let _ = UnhookWinEvent(h);
                    }
                }
                if !hwnd.0.is_null() {
                    let _ = KillTimer(Some(hwnd), TIMER_CURSOR);
                    let _ = DestroyWindow(hwnd);
                }
                WATCH_HWND.with(|c| c.set(0));
                HOOK_CTX.with(|c| *c.borrow_mut() = None);
            })?;

        Ok(Self {
            shared,
            thread: Some(thread),
        })
    }

    pub fn set_cursor_watch(&self, enabled: bool) {
        let h = self.shared.hwnd.load(Ordering::SeqCst);
        if h != 0 {
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(h as *mut c_void)),
                    WM_SET_CURSOR_WATCH,
                    WPARAM(usize::from(enabled)),
                    LPARAM(0),
                );
            }
        }
    }
}

impl Drop for EventWatcher {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        let tid = self.shared.thread_id.load(Ordering::SeqCst);
        if tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
        if let Some(t) = self.thread.take() {
            if t.thread().id() != std::thread::current().id() {
                let _ = t.join();
            }
        }
    }
}
