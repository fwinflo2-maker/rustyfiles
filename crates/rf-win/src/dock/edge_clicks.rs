//! Observes left clicks for Dock auto-hide. The hook lives on its own message loop so that clicks
//! reach their normal targets even if the Dock is busy.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use windows::Win32::Foundation::{LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, GetSystemMetrics, HC_ACTION, MSG, MSLLHOOKSTRUCT, PM_NOREMOVE,
    PeekMessageW, PostThreadMessageW, SM_CXDRAG, SM_CYDRAG, SetWindowsHookExW, UnhookWindowsHookEx,
    WH_MOUSE_LL, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_QUIT,
};

type Handler = Box<dyn Fn(POINT, POINT) + Send>;

struct Watch {
    send: Handler,
    down: Option<POINT>,
    drag_x: u32,
    drag_y: u32,
}

impl Watch {
    fn pointer(&mut self, message: u32, point: POINT) {
        match message {
            WM_LBUTTONDOWN => self.down = Some(point),
            WM_MOUSEMOVE | WM_LBUTTONUP => {
                if self.down.is_some_and(|p| p.x.abs_diff(point.x) > self.drag_x || p.y.abs_diff(point.y) > self.drag_y) {
                    self.down = None;
                }
                if message == WM_LBUTTONUP && let Some(down) = self.down.take() {
                    (self.send)(down, point);
                }
            }
            _ => {}
        }
    }
}

thread_local! {
    static WATCH: RefCell<Option<Watch>> = const { RefCell::new(None) };
}

unsafe extern "system" fn mouse_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: Windows supplies an MSLLHOOKSTRUCT for an HC_ACTION mouse event.
        let point = unsafe { (*(lp.0 as *const MSLLHOOKSTRUCT)).pt };
        WATCH.with_borrow_mut(|watch| {
            if let Some(watch) = watch {
                watch.pointer(wp.0 as u32, point);
            }
        });
    }
    unsafe { CallNextHookEx(None, code, wp, lp) }
}

const STARTING: u32 = 0;
const STOPPED: u32 = u32::MAX;

/// The click watch. Starting and stopping it never wait on the hook's thread.
pub struct EdgeClicks(Arc<AtomicU32>);

impl EdgeClicks {
    /// The handler runs on the hook thread and must only queue the click.
    pub fn start(send: impl Fn(POINT, POINT) + Send + 'static) -> std::io::Result<Self> {
        let lifecycle = Arc::new(AtomicU32::new(STARTING));
        let thread = lifecycle.clone();
        std::thread::Builder::new().name("dock-edge-clicks".into()).spawn(move || unsafe {
            let mut msg = MSG::default();
            // Create the queue before publishing the thread ID, so an immediate drop can quit it.
            let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
            if thread.compare_exchange(STARTING, GetCurrentThreadId(), Ordering::AcqRel, Ordering::Acquire).is_err() {
                return;
            }
            let hook = match SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), None, 0) {
                Ok(hook) => hook,
                Err(err) => {
                    thread.store(STOPPED, Ordering::Release);
                    log::warn!("dock edge clicks: could not watch the mouse: {err}");
                    return;
                }
            };
            WATCH.with_borrow_mut(|watch| {
                *watch = Some(Watch {
                    send: Box::new(send),
                    down: None,
                    drag_x: GetSystemMetrics(SM_CXDRAG).max(1) as u32,
                    drag_y: GetSystemMetrics(SM_CYDRAG).max(1) as u32,
                });
            });
            while GetMessageW(&mut msg, None, 0, 0).0 > 0 {}
            let _ = UnhookWindowsHookEx(hook);
            thread.store(STOPPED, Ordering::Release);
        })?;
        Ok(Self(lifecycle))
    }
}

impl Drop for EdgeClicks {
    fn drop(&mut self) {
        let tid = self.0.swap(STOPPED, Ordering::AcqRel);
        if tid != STARTING && tid != STOPPED {
            let _ = unsafe { PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0)) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::{WM_RBUTTONDOWN, WM_RBUTTONUP};

    #[test]
    fn only_a_completed_left_click_is_reported() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut watch = Watch { send: Box::new(move |from, to| tx.send((from, to)).unwrap()), down: None, drag_x: 4, drag_y: 4 };
        let down = POINT { x: -50, y: 1079 };
        let up = POINT { x: -49, y: 1079 };
        watch.pointer(WM_MOUSEMOVE, down);
        watch.pointer(WM_RBUTTONDOWN, down);
        watch.pointer(WM_RBUTTONUP, up);
        watch.pointer(WM_LBUTTONUP, up);
        watch.pointer(WM_LBUTTONDOWN, down);
        watch.pointer(WM_MOUSEMOVE, POINT { x: -50, y: 1060 });
        watch.pointer(WM_LBUTTONUP, up);
        assert!(rx.try_recv().is_err());

        watch.pointer(WM_LBUTTONDOWN, down);
        watch.pointer(WM_LBUTTONUP, up);
        let (from, to) = rx.try_recv().unwrap();
        assert_eq!((from.x, from.y, to.x, to.y), (down.x, down.y, up.x, up.y));
        assert!(rx.try_recv().is_err());
    }
}
