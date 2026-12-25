//! Explorer can open its own window on a desktop double-click before we see EVENT_OBJECT_SHOW (#4371).
//! Let the first click select the icon. Only take the second if the shell has already confirmed the
//! same ordinary folder. Anything slow, ambiguous or unavailable stays with the usual Explorer catch.
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, bounded};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::Com::{
    CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
    CoInitializeEx, CoTaskMemFree, CoUninitialize, IServiceProvider,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{AccessibleObjectFromWindow, IAccessible};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetDoubleClickTime, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::Shell::{
    IFolderView2, IShellBrowser, IShellWindows, SID_STopLevelBrowser, SIGDN_FILESYSPATH, SWC_DESKTOP, SWFO_NEEDDISPATCH, ShellWindows,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, FindWindowExW, GA_ROOT, GetAncestor, GetMessageW, GetParent, GetShellWindow, GetSystemMetrics,
    GetWindowThreadProcessId, HC_ACTION, IsWindow, KillTimer, LLMHF_INJECTED, LLMHF_LOWER_IL_INJECTED, MSG, MSLLHOOKSTRUCT,
    OBJID_CLIENT, SM_CXDOUBLECLK, SM_CYDOUBLECLK, SetTimer, SetWindowsHookExW, WH_MOUSE_LL, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MBUTTONDOWN, WM_RBUTTONDOWN, WM_TIMER, WindowFromPoint,
};
use windows::core::{Interface, Owned};

use crate::look::target::class_of;

pub(super) struct Stop(Arc<AtomicBool>);
impl Drop for Stop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

struct Click {
    pt: POINT,
    time: u32,
    hwnd: HWND,
    released: bool,
    result: Receiver<PathBuf>,
}

struct State {
    first: Option<Click>,
    swallow_up: bool,
    probe: Sender<(POINT, Sender<PathBuf>)>,
    tx: Sender<PathBuf>,
    stop: Arc<AtomicBool>,
}
thread_local! { static STATE: RefCell<Option<State>> = const { RefCell::new(None) }; }

pub(super) fn start() -> Stop {
    let stop = Arc::new(AtomicBool::new(false));
    let guard = Stop(stop.clone());
    let (tx, open) = bounded::<PathBuf>(8);
    // This receiver only gets resolved directories. First use the resident's
    // ordinary session-specific folder request path. No launcher on success.
    if std::thread::Builder::new()
        .name("desktop-open".into())
        .spawn(move || {
            while let Ok(folder) = open.recv() {
                if folder.to_str().is_some_and(crate::handover::send_followup) {
                    continue;
                }
                // If the resident is leaving, use the same launch path as a caught window.
                if let Ok(handler) = super::HANDLER.lock()
                    && let Some(found) = handler.as_ref()
                {
                    found(super::Caught { folder, selected: None });
                }
            }
        })
        .is_err()
    {
        return guard;
    }
    let (probe, rx) = bounded::<(POINT, Sender<PathBuf>)>(2);
    let _ = std::thread::Builder::new()
        .name("desktop-item".into())
        .spawn(move || {
            // SAFETY: private COM apartment. No interfaces cross threads.
            unsafe {
                if CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_err() {
                    return;
                }
                let mut desktop = connect_desktop();
                while let Ok((pt, reply)) = rx.recv() {
                    if !crate::default_fm::is_enabled(crate::default_fm::CLASSES) {
                        continue;
                    }
                    // The desktop may still be updating its selection after the first press.
                    for wait in [5, 10, 20, 36] {
                        std::thread::sleep(Duration::from_millis(wait));
                        if desktop.as_ref().is_none_or(|d| !IsWindow(Some(d.hwnd)).as_bool()) {
                            desktop = connect_desktop();
                        }
                        if let Some(path) = desktop.as_ref().and_then(|d| selected(pt, d)) {
                            let _ = reply.try_send(path);
                            break;
                        }
                    }
                }
                drop(desktop);
                CoUninitialize();
            }
        });
    let _ = std::thread::Builder::new()
        .name("desktop-click".into())
        .spawn(move || {
            STATE.with(|s| {
                *s.borrow_mut() = Some(State {
                    first: None,
                    swallow_up: false,
                    probe,
                    tx,
                    stop: stop.clone(),
                })
            });
            // SAFETY: callback and module remain live until the hook is removed on this thread.
            unsafe {
                let Ok(hook) = SetWindowsHookExW(
                    WH_MOUSE_LL,
                    Some(mouse),
                    GetModuleHandleW(None).ok().map(Into::into),
                    0,
                ) else {
                    return;
                };
                let _hook = Owned::new(hook);
                let timer = SetTimer(None, 0, 500, None);
                if timer == 0 {
                    return;
                }
                let mut m = MSG::default();
                while !stop.load(Ordering::Acquire) && GetMessageW(&raw mut m, None, 0, 0).0 > 0 {
                    if m.message == WM_TIMER {
                        STATE.with(|s| {
                            if let Some(v) = s.borrow_mut().as_mut() {
                                if v.first.as_ref().is_some_and(|a| {
                                    m.time.wrapping_sub(a.time) as i32 > GetDoubleClickTime() as i32
                                }) {
                                    v.first = None;
                                }
                            }
                        });
                    }
                }
                let _ = KillTimer(None, timer);
            }
        });
    guard
}

// Warm up the cross-process desktop provider before the user's first click.
// Never cache the selected item. Drop the interfaces on Explorer restart.
struct Desktop {
    view: IFolderView2,
    hwnd: HWND,
    icons: IAccessible,
}

fn connect_desktop() -> Option<Desktop> {
    // SAFETY: only called from the COM worker. Each returned interface is owned by it.
    unsafe {
        let shell: IShellWindows =
            CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER).ok()?;
        let mut h = 0;
        let desktop = shell
            .FindWindowSW(
                &VARIANT::from(0i32),
                &VARIANT::default(),
                SWC_DESKTOP,
                &raw mut h,
                SWFO_NEEDDISPATCH,
            )
            .ok()?;
        let provider: IServiceProvider = desktop.cast().ok()?;
        let browser: IShellBrowser = provider.QueryService(&SID_STopLevelBrowser).ok()?;
        let shell_view = browser.QueryActiveShellView().ok()?;
        let view: IFolderView2 = shell_view.cast().ok()?;

        let shell = GetShellWindow();
        if shell.is_invalid() {
            return None;
        }
        let anchor = crate::desktop::wallhost::explorer_desktop_anchor(shell.0 as isize);
        let parent = FindWindowExW(Some(HWND(anchor as *mut _)), None, windows::core::w!("SHELLDLL_DefView"), None).ok()?;
        let hwnd = FindWindowExW(Some(parent), None, windows::core::w!("SysListView32"), None).ok()?;
        if hwnd.is_invalid() || window_pid(hwnd) != window_pid(shell) {
            return None;
        }
        let mut ptr = std::ptr::null_mut();
        AccessibleObjectFromWindow(hwnd, OBJID_CLIENT.0 as u32, &IAccessible::IID, &mut ptr).ok()?;
        if ptr.is_null() {
            return None;
        }
        let icons = IAccessible::from_raw(ptr);
        let _ = icons.accChildCount();
        let _ = view.GetSelection(false);
        Some(Desktop { view, hwnd, icons })
    }
}

fn selected(pt: POINT, desktop: &Desktop) -> Option<PathBuf> {
    // The selected item alone could be stale, or the click could be on empty space.
    unsafe {
        if WindowFromPoint(pt) != desktop.hwnd {
            return None;
        }
        let child = desktop.icons.accHitTest(pt.x, pt.y).ok()?;
        let label = desktop.icons.get_accName(&child).ok()?.to_string();
        let items = desktop.view.GetSelection(false).ok()?;
        if items.GetCount().ok()? != 1 {
            return None;
        }
        let item = items.GetItemAt(0).ok()?;
        let name = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(name.0.cast()));
        let path = path?;
        if path.file_name()?.to_str()? != label || !path.is_absolute() || !path.is_dir() {
            return None;
        }
        Some(path)
    }
}

fn near(a: POINT, b: POINT) -> bool {
    // SAFETY: read-only system metrics.
    unsafe {
        a.x.abs_diff(b.x) <= (GetSystemMetrics(SM_CXDOUBLECLK) as u32 / 2)
            && a.y.abs_diff(b.y) <= (GetSystemMetrics(SM_CYDOUBLECLK) as u32 / 2)
    }
}

impl State {
    fn take(&mut self, msg: u32, e: &MSLLHOOKSTRUCT) -> bool {
        if self.stop.load(Ordering::Acquire) || !super::ON.load(Ordering::Acquire) {
            return false;
        }
        if msg == WM_LBUTTONUP {
            if std::mem::take(&mut self.swallow_up) {
                return true;
            }
            if let Some(c) = &mut self.first {
                c.released = near(c.pt, e.pt);
            }
            return false;
        }
        let old = self.first.take();
        self.swallow_up = false;
        if msg != WM_LBUTTONDOWN {
            return false;
        }
        // SAFETY: read-only queries. Never perform COM, disk or network I/O inside the callback.
        unsafe {
            let hwnd = WindowFromPoint(e.pt);
            if hwnd.is_invalid()
                || class_of(hwnd) != "SysListView32"
                || window_pid(hwnd) != window_pid(GetShellWindow())
                || !GetParent(hwnd).is_ok_and(|h| class_of(h) == "SHELLDLL_DefView")
                || !matches!(
                    class_of(GetAncestor(hwnd, GA_ROOT)).as_str(),
                    "WorkerW" | "Progman"
                )
                || [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN]
                    .into_iter()
                    .any(|k| GetAsyncKeyState(i32::from(k.0)) < 0)
            {
                return false;
            }
            self.on_desktop(old, hwnd, e.pt, e.time, GetDoubleClickTime())
        }
    }

    fn on_desktop(&mut self, old: Option<Click>, hwnd: HWND, pt: POINT, time: u32, limit: u32) -> bool {
        if let Some(c) = old
            && c.released
            && c.hwnd == hwnd
            && near(c.pt, pt)
            && time.wrapping_sub(c.time) <= limit
        {
            // A low-level hook must never wait for the shell worker. A miss is safe.
            let Ok(path) = c.result.try_recv() else { return false };
            self.swallow_up = self.tx.try_send(path).is_ok();
            return self.swallow_up;
        }
        let (reply, result) = bounded(1);
        if self.probe.try_send((pt, reply)).is_ok() {
            self.first = Some(Click {
                pt,
                time,
                hwnd,
                released: false,
                result,
            });
        }
        false
    }
}

unsafe extern "system" fn mouse(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: WH_MOUSE_LL supplies MSLLHOOKSTRUCT only for HC_ACTION.
    unsafe {
        if code == HC_ACTION as i32
            && matches!(
                w.0 as u32,
                WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_MBUTTONDOWN
            )
        {
            let e = &*(l.0 as *const MSLLHOOKSTRUCT);
            // Leave injected input and accessibility tools alone.
            if (e.flags & (LLMHF_INJECTED | LLMHF_LOWER_IL_INJECTED)) == 0
                && STATE.with(|s| {
                    s.try_borrow_mut()
                        .is_ok_and(|mut x| x.as_mut().is_some_and(|v| v.take(w.0 as u32, e)))
                })
            {
                return LRESULT(1);
            }
        }
        CallNextHookEx(None, code, w, l)
    }
}

fn window_pid(hwnd: HWND) -> u32 {
    let mut pid = 0u32;
    // SAFETY: valid out pointer.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut pid)) };
    pid
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> (State, Click, Sender<PathBuf>, Receiver<PathBuf>) {
        let (tx, requests) = bounded(1);
        let (sender, result) = bounded(1);
        let state = State {
            first: None,
            swallow_up: false,
            probe: bounded(1).0,
            tx,
            stop: Arc::new(AtomicBool::new(false)),
        };
        let click = Click {
            pt: POINT { x: 17, y: 80 },
            time: 900,
            hwnd: HWND::default(),
            released: true,
            result,
        };
        (state, click, sender, requests)
    }

    #[test]
    fn ready_double_click_queues_exactly_once() {
        let (mut s, c, sender, requests) = sample();
        let (pt, h) = (c.pt, c.hwnd);
        sender.send(PathBuf::from("demo")).unwrap();
        assert!(s.on_desktop(Some(c), h, pt, 1050, 500));
        assert!(s.swallow_up);
        assert_eq!(requests.try_recv().unwrap(), PathBuf::from("demo"));
        assert!(requests.try_recv().is_err());
    }

    #[test]
    fn unresolved_or_busy_never_eats_click() {
        let (mut s, c, sender, _) = sample();
        let (pt, h) = (c.pt, c.hwnd);
        // Still resolving.
        assert!(!s.on_desktop(Some(c), h, pt, 1050, 500));
        drop(sender);
        let (mut s, c, sender, _requests) = sample();
        drop(sender);
        assert!(!s.on_desktop(Some(c), h, pt, 1050, 500));
        let (mut s, c, sender, requests) = sample();
        s.tx.send(PathBuf::from("already busy")).unwrap();
        sender.send(PathBuf::from("demo")).unwrap();
        assert!(!s.on_desktop(Some(c), h, pt, 1050, 500));
        assert_eq!(requests.len(), 1);
    }

    #[test]
    fn drag_different_item_or_expired_are_not_double_clicks() {
        for case in 0..4 {
            let (mut s, mut c, sender, requests) = sample();
            let (mut pt, mut h) = (c.pt, c.hwnd);
            if case == 0 {
                c.released = false;
            }
            if case == 1 {
                pt.x += 1000;
            }
            if case == 3 {
                h = HWND(1usize as *mut _);
            }
            sender.send(PathBuf::from("demo")).unwrap();
            assert!(!s.on_desktop(Some(c), h, pt, if case == 2 { 1401 } else { 1050 }, 500));
            assert!(requests.try_recv().is_err());
        }
    }

    #[test]
    fn clock_wrap_still_accepts_fast_double_click() {
        let (mut s, mut c, sender, requests) = sample();
        let (pt, h) = (c.pt, c.hwnd);
        c.time = u32::MAX - 50;
        sender.send(PathBuf::from("demo")).unwrap();
        assert!(s.on_desktop(Some(c), h, pt, 20, 500));
        assert_eq!(requests.len(), 1);
    }
}
