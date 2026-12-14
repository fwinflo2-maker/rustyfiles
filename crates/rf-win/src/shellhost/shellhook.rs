//! The window that hears the media and volume keys nobody answered (`HSHELL_APPCOMMAND`), for a host that runs with no Explorer.
//!
//! IT EXISTS ONLY WHILE NO ONE OWNS THE SHELL WINDOW. The caller (`rf-app` `shell/live.rs`) starts a [`ShellHook`] when the shell window
//! goes away (or is not there at the host's start) and drops it when Explorer is back. Beside a running Explorer nothing is registered,
//! no thread exists and the keys are Explorer's alone. [`super::appcmd::decide`] is the second lock: every key looks at the shell
//! window again before it does anything.
//!
//! A hidden top-level pop-up on a thread of its own is registered with `RegisterShellHookWindow` (the documentation: "Registers a
//! specified Shell window to receive certain messages"; the message id is `RegisterWindowMessage("SHELLHOOK")` and `wParam` is the hook
//! code). The window procedure does nothing but look at `wParam == HSHELL_APPCOMMAND` and hand the command to a worker thread: the
//! work (WinRT, Core Audio) blocks and must not hold a window procedure. Dropping the hook deregisters the window and ends both threads.
//!
//! THE TASK MANAGER WINDOW. The same thread holds a second hidden window and registers it with `SetTaskmanWindow` (user32, not in the
//! documentation; Explorer registers its taskbar this way). WHY: Windows hides a minimized window only when the metrics say
//! `ARW_HIDE` (`minimized.rs`) AND such a window is registered; with the metrics alone every minimized window stayed a small title bar
//! at the bottom left. MEASURED on a PC with no Explorer and
//! `SM_ARRANGE` = 8: a window of our own minimized to (320, 1412); after `SetTaskmanWindow` on a hidden window, to (-32000, -32000);
//! when that window was destroyed the registration was gone by itself. It is a window of its own, not the hook window, so that a
//! shell message is not delivered twice to the window that acts on the keys. Nothing is registered when somebody else has one.
//!
//! NOT RUN in the increment that wrote it: the registration changes what Windows delivers to this process only, but it only does
//! anything useful without Explorer, which the test copy never has.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};

use super::appcmd::{self, Executor, SystemOutputs};

/// `HSHELL_APPCOMMAND` (winuser.h).
pub const HSHELL_APPCOMMAND: usize = 12;

/// Private message posted to the shell-hook window to re-register the task manager window if Windows lost it while no shell ran.
const WM_ENSURE_TASKMAN: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 1;

/// Handle of the active shell-hook window (`0` while none is running), read by [`ensure_taskman_if_missing`].
static HOOK_HWND: AtomicIsize = AtomicIsize::new(0);
/// Coalesces `WM_ENSURE_TASKMAN` posts so the hook window never queues duplicates.
static TASKMAN_RECLAIM_QUEUED: AtomicBool = AtomicBool::new(false);

struct State {
    tx: Sender<u16>,
    message: u32,
    hinst: windows::Win32::Foundation::HINSTANCE,
    taskman: Option<windows::Win32::Foundation::HWND>,
    /// Keeps a refused `SetTaskmanWindow` from logging on every 2 s tick.
    taskman_warned: bool,
}

/// `HSHELL_GETMINRECT` (winuser.h): "a window is being minimized or maximized. The system needs the coordinates of the minimized
/// rectangle for the window." `lParam` points to a `SHELLHOOKINFO` (the window and a rectangle to fill in).
pub const HSHELL_GETMINRECT: usize = 5;

/// Where each window goes when it is minimized: the place of its app's icon, per island (`island` is whatever its owner tells
/// them apart by; each monitor's dock has one). Screen coordinates, device px: (window, [left, top, right, bottom]).
///
/// WHY: with no Explorer the minimize animation flies to wherever the shell says the window's button is. Once this host hid the
/// minimized windows (the task manager window below), nobody answered that question any more and Windows minimized with no
/// animation at all.
static MIN_TARGETS: std::sync::Mutex<Vec<(u32, Vec<(isize, [i32; 4])>)>> = std::sync::Mutex::new(Vec::new());

/// The island `island` says where its windows' icons are now (an empty list: it has none, or it is gone).
pub fn set_min_targets(island: u32, targets: Vec<(isize, [i32; 4])>) {
    let mut all = MIN_TARGETS.lock().unwrap_or_else(|p| p.into_inner());
    all.retain(|(i, _)| *i != island);
    if !targets.is_empty() {
        all.push((island, targets));
    }
}

/// The icon a window minimizes to: of the islands that show it, the one for which `on_windows_monitor` holds (the island on the
/// monitor the window is on), else the first. `None`: no island shows this window.
pub fn min_target(all: &[(u32, Vec<(isize, [i32; 4])>)], hwnd: isize, on_windows_monitor: &dyn Fn(&[i32; 4]) -> bool) -> Option<[i32; 4]> {
    let mut found = all.iter().filter_map(|(_, list)| list.iter().find(|(h, _)| *h == hwnd).map(|(_, r)| *r));
    let first = found.next()?;
    if on_windows_monitor(&first) {
        return Some(first);
    }
    Some(found.find(|r| on_windows_monitor(r)).unwrap_or(first))
}

/// Answers `HSHELL_GETMINRECT`: fills the rectangle in and says so. `false`: not a window of ours to place (Windows does as it
/// would alone).
unsafe fn answer_min_rect(lp: isize) -> bool {
    use windows::Win32::Foundation::{POINT, RECT};
    use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromPoint, MonitorFromWindow};
    use windows::Win32::UI::WindowsAndMessaging::SHELLHOOKINFO;
    if lp == 0 {
        return false;
    }
    unsafe {
        let info = &mut *(lp as *mut SHELLHOOKINFO);
        let mon = MonitorFromWindow(info.hwnd, MONITOR_DEFAULTTONEAREST);
        let same = |r: &[i32; 4]| MonitorFromPoint(POINT { x: (r[0] + r[2]) / 2, y: (r[1] + r[3]) / 2 }, MONITOR_DEFAULTTONEAREST) == mon;
        let all = MIN_TARGETS.lock().unwrap_or_else(|p| p.into_inner());
        match min_target(&all, info.hwnd.0 as isize, &same) {
            Some(r) => {
                info.rc = RECT { left: r[0], top: r[1], right: r[2], bottom: r[3] };
                log::info!("shell hook: window {:#x} minimizes to {r:?}", info.hwnd.0 as isize);
                true
            }
            None => false,
        }
    }
}

/// The hook window and its threads. Dropping it stops them.
pub struct ShellHook {
    hwnd: isize,
    thread: Option<std::thread::JoinHandle<()>>,
}

fn shell_hook_message() -> u32 {
    static ID: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *ID.get_or_init(|| unsafe { windows::Win32::UI::WindowsAndMessaging::RegisterWindowMessageW(windows::core::w!("SHELLHOOK")) })
}

impl ShellHook {
    /// Starts the window, registers it and starts the worker. Fails (and leaves nothing behind) when the window or the registration
    /// could not be made.
    pub fn start() -> anyhow::Result<ShellHook> {
        let (cmd_tx, cmd_rx) = channel::<u16>();
        let (ready_tx, ready_rx) = channel::<Result<isize, String>>();
        let thread = std::thread::Builder::new().name("rf-shellhook".into()).spawn(move || run(cmd_tx, ready_tx))?;
        let hwnd = match ready_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(h)) => h,
            Ok(Err(e)) => anyhow::bail!(e),
            Err(e) => anyhow::bail!("the shell hook window did not start: {e}"),
        };
        // From here on the value exists, so that a failure below drops it (and `Drop` closes the registered window and ends its thread)
        // instead of leaving a window behind that is registered as a shell hook for the rest of the process.
        let hook = ShellHook { hwnd, thread: Some(thread) };
        // The worker: one key after another. The shell is looked at again for each key, here and not in the window procedure (opening a
        // process to read its name blocks a little).
        std::thread::Builder::new().name("rf-shellhook-keys".into()).spawn(move || {
            let mut ex = Executor::new();
            let mut out = SystemOutputs;
            while let Ok(code) = cmd_rx.recv() {
                let shell = appcmd::shell_now();
                let d = appcmd::act(code, shell, &mut ex, Instant::now(), &mut out);
                log::debug!("shell hook: command {code}, shell {shell:?}: {d:?}");
            }
        })?;
        Ok(hook)
    }
}

impl Drop for ShellHook {
    fn drop(&mut self) {
        use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
        unsafe {
            let _ = PostMessageW(Some(HWND(self.hwnd as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        if let Some(t) = self.thread.take()
            && t.thread().id() != std::thread::current().id()
        {
            let _ = t.join();
        }
    }
}

fn run(tx: Sender<u16>, ready: Sender<Result<isize, String>>) {
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DispatchMessageW, GetMessageW, MSG, RegisterClassExW, RegisterShellHookWindow, TranslateMessage, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
    };
    use windows::core::w;
    unsafe {
        let hinst = match GetModuleHandleW(None) {
            Ok(h) => h,
            Err(e) => {
                let _ = ready.send(Err(format!("module handle: {e}")));
                return;
            }
        };
        let class = w!("RustyfilesShellHook");
        let wc = WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, lpfnWndProc: Some(wndproc), hInstance: hinst.into(), lpszClassName: class, ..Default::default() };
        RegisterClassExW(&wc);
        let state = Box::into_raw(Box::new(State { tx, message: shell_hook_message(), hinst: hinst.into(), taskman: None, taskman_warned: false }));
        let hwnd = match CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class, w!(""), WS_POPUP, 0, 0, 0, 0, None, None, Some(hinst.into()), Some(state as *const _)) {
            Ok(h) => h,
            Err(e) => {
                drop(Box::from_raw(state));
                let _ = ready.send(Err(format!("the shell hook window: {e}")));
                return;
            }
        };
        if !RegisterShellHookWindow(hwnd).as_bool() {
            let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd);
            let _ = ready.send(Err("RegisterShellHookWindow failed".into()));
            return;
        }
        let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(hwnd, windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA) as *mut State;
        if !ptr.is_null() {
            ensure_taskman(&mut *ptr, false);
        }
        HOOK_HWND.store(hwnd.0 as isize, Ordering::Release);
        if ready.send(Ok(hwnd.0 as isize)).is_err() {
            // `start` gave up waiting (its 5 s ran out) and nobody owns this window: take it back (`WM_DESTROY` clears `HOOK_HWND`,
            // destroys `taskman` and frees `State`)
            let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd);
            return;
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

type SetTaskman = unsafe extern "system" fn(windows::Win32::Foundation::HWND) -> windows::core::BOOL;
type GetTaskman = unsafe extern "system" fn() -> windows::Win32::Foundation::HWND;

/// `SetTaskmanWindow` and `GetTaskmanWindow` of user32, found by name once: they are exported but not in the import library (the
/// linker does not know them). `None` on a Windows that has none.
fn taskman_calls() -> Option<(SetTaskman, GetTaskman)> {
    static CALLS: OnceLock<Option<(SetTaskman, GetTaskman)>> = OnceLock::new();
    *CALLS.get_or_init(|| {
        use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
        use windows::core::{s, w};
        // SAFETY: user32 is loaded in every process with a window; the two functions have had these signatures since Windows 2000.
        unsafe {
            let user32 = GetModuleHandleW(w!("user32.dll")).ok()?;
            let set = GetProcAddress(user32, s!("SetTaskmanWindow"))?;
            let get = GetProcAddress(user32, s!("GetTaskmanWindow"))?;
            Some((std::mem::transmute::<unsafe extern "system" fn() -> isize, SetTaskman>(set), std::mem::transmute::<unsafe extern "system" fn() -> isize, GetTaskman>(get)))
        }
    })
}

/// What the shell hook should do when checking the session's task manager window (`GetTaskmanWindow`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskmanAction {
    /// Leave it alone: either a shell owns the shell window, or a task manager window is already registered.
    Keep,
    /// Re-register our existing hidden window (e.g. a transient Explorer took and released the slot while we kept running).
    ReRegisterExisting,
    /// Create a hidden window and register it (none exists yet, or our previous window is gone).
    CreateAndRegister,
}

/// Decides whether the shell hook should register or reclaim `SetTaskmanWindow`, and whether to reuse its existing hidden window.
pub fn taskman_action(shell_missing: bool, taskman_missing: bool, existing_window_valid: bool) -> TaskmanAction {
    if !shell_missing || !taskman_missing {
        return TaskmanAction::Keep;
    }
    if existing_window_valid { TaskmanAction::ReRegisterExisting } else { TaskmanAction::CreateAndRegister }
}

/// Whether the periodic shell watch should wake the shell hook to reclaim `SetTaskmanWindow`.
pub fn should_reclaim_taskman(hook_active: bool, shell_missing: bool, taskman_missing: bool) -> bool {
    hook_active && shell_missing && taskman_missing
}

/// Called from the dock's existing 2 s shell watch (no extra timer or thread): if our shell hook is active with no shell window and
/// Windows lost its task manager window (`GetTaskmanWindow() == 0`, e.g. after a transient Explorer or shell-guard fallback), posts
/// a non-blocking request to the hook's own thread to register it again so minimized windows do not fall back to bottom-left title
/// bars.
///
/// COST: beside Explorer (no hook) one atomic load; in shell mode while registered, two cheap user32 handle reads and no allocation.
pub fn ensure_taskman_if_missing() {
    let hook = HOOK_HWND.load(Ordering::Acquire);
    if hook == 0 {
        return;
    }
    let Some((_, get_taskman)) = taskman_calls() else { return };
    let shell_missing = unsafe { windows::Win32::UI::WindowsAndMessaging::GetShellWindow().0.is_null() };
    let taskman_missing = unsafe { get_taskman().0.is_null() };
    if should_reclaim_taskman(true, shell_missing, taskman_missing) && !TASKMAN_RECLAIM_QUEUED.swap(true, Ordering::AcqRel) {
        use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
        if unsafe { PostMessageW(Some(HWND(hook as *mut _)), WM_ENSURE_TASKMAN, WPARAM(0), LPARAM(0)) }.is_err() {
            TASKMAN_RECLAIM_QUEUED.store(false, Ordering::Release);
        }
    }
}

/// Ensures this thread's hidden window is registered as the session's task manager window when nobody owns the shell window and
/// `GetTaskmanWindow()` is null (see the module). When reclaiming a lost registration (`reclaim == true`), also hides any minimized
/// windows that already fell back to bottom-left title bars on a one-shot background thread.
unsafe fn ensure_taskman(state: &mut State, reclaim: bool) {
    use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, GetShellWindow, IsWindow, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP};
    use windows::core::w;
    let Some((set_taskman, get_taskman)) = taskman_calls() else { return };
    unsafe {
        let shell_missing = GetShellWindow().0.is_null();
        let taskman_missing = get_taskman().0.is_null();
        let existing_valid = state.taskman.is_some_and(|h| IsWindow(Some(h)).as_bool());
        if !existing_valid {
            state.taskman = None;
        }
        let (hwnd, created) = match taskman_action(shell_missing, taskman_missing, existing_valid) {
            TaskmanAction::Keep => return,
            TaskmanAction::ReRegisterExisting => (state.taskman.unwrap(), false),
            TaskmanAction::CreateAndRegister => {
                let Ok(h) = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("STATIC"), w!(""), WS_POPUP, 0, 0, 0, 0, None, None, Some(state.hinst), None) else {
                    return;
                };
                (h, true)
            }
        };
        if set_taskman(hwnd).as_bool() {
            state.taskman = Some(hwnd);
            state.taskman_warned = false;
            if reclaim {
                log::info!("shell host: the task manager window was lost - ours is registered again, so that minimized windows stay hidden");
                if !super::minimized::left_alone(std::env::var(super::minimized::ENV_KEEP).ok().as_deref()) {
                    let _ = std::thread::Builder::new().name("rf-taskman-park".into()).spawn(|| {
                        let moved = super::minimized::park_shown_bars();
                        if moved > 0 {
                            log::info!("shell host: {moved} minimized window(s) still shown as title bars were hidden");
                        }
                    });
                }
            } else {
                log::info!("shell host: no task manager window - ours is registered, so that minimized windows are hidden");
            }
        } else {
            if !state.taskman_warned {
                state.taskman_warned = true;
                log::warn!("shell host: the task manager window could not be registered; minimized windows stay as title bars");
            }
            if created {
                let _ = DestroyWindow(hwnd);
            }
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: windows::Win32::Foundation::HWND, msg: u32, wp: windows::Win32::Foundation::WPARAM, lp: windows::Win32::Foundation::LPARAM) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::Foundation::LRESULT;
    use windows::Win32::UI::WindowsAndMessaging::{
        CREATESTRUCTW, DefWindowProcW, DeregisterShellHookWindow, DestroyWindow, GWLP_USERDATA, GetWindowLongPtrW, PostQuitMessage, SetWindowLongPtrW, WM_CLOSE, WM_DESTROY, WM_NCCREATE,
    };
    unsafe {
        if msg == WM_NCCREATE {
            let cs = &*(lp.0 as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut State;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        match msg {
            WM_ENSURE_TASKMAN => {
                TASKMAN_RECLAIM_QUEUED.store(false, Ordering::Release);
                ensure_taskman(&mut *ptr, true);
                LRESULT(0)
            }
            WM_CLOSE => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => {
                let _ = HOOK_HWND.compare_exchange(hwnd.0 as isize, 0, Ordering::AcqRel, Ordering::Relaxed);
                TASKMAN_RECLAIM_QUEUED.store(false, Ordering::Release);
                let _ = DeregisterShellHookWindow(hwnd);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                let mut state = Box::from_raw(ptr);
                // (its registration goes with it: Windows forgets a task manager window that is destroyed)
                if let Some(t) = state.taskman.take() {
                    let _ = DestroyWindow(t);
                }
                drop(state);
                PostQuitMessage(0);
                LRESULT(0)
            }
            m if m == (*ptr).message => {
                if wp.0 == HSHELL_APPCOMMAND {
                    let _ = (*ptr).tx.send(appcmd::command_of_lparam(lp.0));
                }
                if wp.0 == HSHELL_GETMINRECT && answer_min_rect(lp.0) {
                    return LRESULT(1);
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

#[cfg(test)]
mod taskman_tests {
    use super::{TaskmanAction, should_reclaim_taskman, taskman_action};

    #[test]
    fn taskman_action_reclaims_only_when_no_shell_and_no_taskman() {
        assert_eq!(taskman_action(false, true, true), TaskmanAction::Keep);
        assert_eq!(taskman_action(false, true, false), TaskmanAction::Keep);
        assert_eq!(taskman_action(false, false, true), TaskmanAction::Keep);
        assert_eq!(taskman_action(true, false, true), TaskmanAction::Keep);
        assert_eq!(taskman_action(true, false, false), TaskmanAction::Keep);
        assert_eq!(taskman_action(true, true, true), TaskmanAction::ReRegisterExisting);
        assert_eq!(taskman_action(true, true, false), TaskmanAction::CreateAndRegister);
    }

    #[test]
    fn should_reclaim_taskman_requires_active_hook_no_shell_and_missing_taskman() {
        assert!(should_reclaim_taskman(true, true, true));
        assert!(!should_reclaim_taskman(false, true, true));
        assert!(!should_reclaim_taskman(true, false, true));
        assert!(!should_reclaim_taskman(true, true, false));
        assert!(!should_reclaim_taskman(false, false, false));
    }
}

#[cfg(test)]
mod min_target_tests {
    use super::min_target;

    #[test]
    fn a_window_minimizes_to_its_icon_on_its_own_monitor() {
        let home = [900, 1366, 960, 1448];
        let second = [2900, 1868, 2960, 1950];
        let all = vec![(0u32, vec![(11isize, home), (12, [960, 1366, 1020, 1448])]), (1u32, vec![(11isize, second)])];
        let on_second = |r: &[i32; 4]| r[0] >= 2560;
        let on_home = |r: &[i32; 4]| r[0] < 2560;
        assert_eq!(min_target(&all, 11, &on_home), Some(home));
        assert_eq!(min_target(&all, 11, &on_second), Some(second));
        // shown by one island only: that one, wherever the window is
        assert_eq!(min_target(&all, 12, &on_second), Some([960, 1366, 1020, 1448]));
        // a window no island shows is not ours to place
        assert_eq!(min_target(&all, 99, &on_home), None);
        assert_eq!(min_target(&[], 11, &on_home), None);
    }
}
