//! A window dropped near an edge meets it (the setting "Pencereleri kenarlara yapıştır", off by default; issue 5202): when a free drag
//! of a window ends with one of its edges a few pixels from the edge of its work area, or from the facing edge of another task window
//! beside it, the window moves those last pixels, as the Windhawk mod "Slick Window Arrangement" does while the window is dragged.
//!
//! OUT OF PROCESS, AFTER THE DROP. The mod subclasses every window to change its place during the drag, which needs code inside each
//! program. Here the dock hears `EVENT_SYSTEM_MOVESIZESTART` and `EVENT_SYSTEM_MOVESIZEEND` out of context, on a thread of its own with
//! a message loop (as `zoomwatch` does), and moves the window once with `SetWindowPos` after the drop. Left alone: a drag that changed
//! the window's size (a resize, and Windows' own Snap or a drag to the top edge, which resize it), a maximised or minimised window,
//! and a drop with Alt held (to place a window freely). The rule is [`snap_offset`], pure and tested; the other windows are
//! `covered::task_frames`.

use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::UI::Accessibility::HWINEVENTHOOK;

use super::covered::{meets, task_frames};
use super::layout::Rect;

/// How far apart (px at 100 % scale) two edges may be for a dropped window to move onto the other one: the mod's default.
pub const REACH: i32 = 25;

/// How far to move a window whose visible frame is `frame` so that its edges meet the nearest edge within `reach`, on each axis on its
/// own: a work area's edge on the same side (left to left), or another window's facing edge (left to its right), the latter only where
/// the two windows overlap along the other axis. `(0, 0)` when no edge is near.
pub fn snap_offset(frame: Rect, others: &[Rect], work_areas: &[Rect], reach: i32) -> (i32, i32) {
    let overlap = |a0: i32, a1: i32, b0: i32, b1: i32| a0 < b1 && b0 < a1;
    let (mut dx, mut dy) = (Vec::new(), Vec::new());
    for w in work_areas.iter().filter(|w| meets(frame, **w)) {
        dx.extend([w.left - frame.left, w.right - frame.right]);
        dy.extend([w.top - frame.top, w.bottom - frame.bottom]);
    }
    for o in others {
        if overlap(frame.top, frame.bottom, o.top, o.bottom) {
            dx.extend([o.right - frame.left, o.left - frame.right]);
        }
        if overlap(frame.left, frame.right, o.left, o.right) {
            dy.extend([o.bottom - frame.top, o.top - frame.bottom]);
        }
    }
    let nearest = |moves: Vec<i32>| moves.into_iter().filter(|d| d.abs() <= reach).min_by_key(|d| d.abs()).unwrap_or(0);
    let (dx, dy) = (nearest(dx), nearest(dy));
    // a window dropped mostly off the screen beside another one is not pushed the rest of the way out
    let moved = Rect { left: frame.left + dx, top: frame.top + dy, right: frame.right + dx, bottom: frame.bottom + dy };
    if work_areas.iter().any(|w| meets(moved, *w)) { (dx, dy) } else { (0, 0) }
}

/// The watch: while it lives, a dropped window may be moved onto a near edge. Dropping it ends the thread and its hooks.
pub struct WindowSnap {
    shared: Arc<Shared>,
}

/// What the hook thread and the owner agree on: the thread's id once its queue exists, and a stop that may come before that.
#[derive(Default)]
struct Shared {
    thread: AtomicU32,
    stop: AtomicBool,
}

impl Shared {
    fn quit(&self) {
        use windows::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_QUIT};
        let id = self.thread.load(Ordering::SeqCst);
        if id != 0 {
            unsafe {
                let _ = PostThreadMessageW(id, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }
}

thread_local! {
    /// The window whose move or resize began, and its rectangle then.
    static STARTED: Cell<Option<(isize, Rect)>> = const { Cell::new(None) };
}

impl WindowSnap {
    /// Starts the thread and returns at once (it does not wait for the hooks to be set).
    pub fn start() -> anyhow::Result<WindowSnap> {
        use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent};
        use windows::Win32::UI::WindowsAndMessaging::{
            DispatchMessageW, EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZESTART, GetMessageW, MSG, PM_NOREMOVE, PeekMessageW,
            TranslateMessage, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
        };
        let shared = Arc::new(Shared::default());
        let hook_shared = shared.clone();
        std::thread::Builder::new().name("rf-windowsnap".into()).spawn(move || {
            // Window rects, the DWM frame and the work areas in one unit (physical pixels), whatever the process declares: in an
            // unaware thread GetWindowRect is scaled and the DWM frame is not, and the snap landed a few pixels off.
            let _aware = super::system::aware_thread();
            let hook = unsafe { SetWinEventHook(EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND, None, Some(on_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS) };
            if hook.is_invalid() {
                log::warn!("dock: the window snap hook could not be set; dropped windows stay where they are");
                return;
            }
            // the queue exists before the owner can post the stop
            let mut probe = MSG::default();
            unsafe {
                let _ = PeekMessageW(&mut probe, None, 0, 0, PM_NOREMOVE);
            }
            hook_shared.thread.store(unsafe { windows::Win32::System::Threading::GetCurrentThreadId() }, Ordering::SeqCst);
            // (a stop that came before the id was known)
            if hook_shared.stop.load(Ordering::SeqCst) {
                hook_shared.quit();
            }
            let mut msg = MSG::default();
            unsafe {
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                let _ = UnhookWinEvent(hook);
            }
        })?;
        Ok(WindowSnap { shared })
    }
}

impl Drop for WindowSnap {
    fn drop(&mut self) {
        // (if the hook thread is not up yet it sees the flag as soon as it is)
        self.shared.stop.store(true, Ordering::SeqCst);
        self.shared.quit();
    }
}

fn window_rect(h: HWND) -> Option<Rect> {
    let mut r = RECT::default();
    unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowRect(h, &mut r) }.ok()?;
    Some(Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom })
}

unsafe extern "system" fn on_event(_: HWINEVENTHOOK, event: u32, h: HWND, id_object: i32, _: i32, _: u32, _: u32) {
    use windows::Win32::UI::WindowsAndMessaging::{EVENT_SYSTEM_MOVESIZESTART, OBJID_WINDOW};
    if id_object != OBJID_WINDOW.0 || h.is_invalid() {
        return;
    }
    let Some(now) = window_rect(h) else { return };
    if event == EVENT_SYSTEM_MOVESIZESTART {
        STARTED.set(Some((h.0 as isize, now)));
        return;
    }
    let Some((window, before)) = STARTED.take() else { return };
    let size = |r: Rect| (r.right - r.left, r.bottom - r.top);
    if window != h.0 as isize || size(before) != size(now) || before == now {
        return;
    }
    snap(h, now);
}

/// Moves the dropped window `h` (its window rectangle `rect`) onto a near edge, unless Alt is held or it is maximised or minimised.
fn snap(h: HWND, rect: Rect) {
    use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_MENU};
    use windows::Win32::UI::WindowsAndMessaging::{IsIconic, IsZoomed, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos};
    // SAFETY: plain reads of a window that may have gone away meanwhile (then they answer nothing and nothing is moved).
    unsafe {
        if GetAsyncKeyState(VK_MENU.0 as i32) < 0 || IsZoomed(h).as_bool() || IsIconic(h).as_bool() {
            return;
        }
        let mut r = RECT::default();
        if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut RECT as *mut _, size_of::<RECT>() as u32).is_err() {
            return;
        }
        let frame = Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom };
        let displays = super::monitors::displays();
        // the scale of the monitor the frame is on, not the window's own DPI: an unaware program says 96 on a 150 % screen
        let dpi = displays.iter().find(|d| meets(frame, d.info.work)).map_or(96, |d| d.info.dpi.max(96));
        let reach = REACH * dpi as i32 / 96;
        let work: Vec<Rect> = displays.into_iter().map(|d| d.info.work).collect();
        // shortcut: a window hidden behind others still attracts (the mod leaves out covered edges); cut them out if that gets in the way.
        let (dx, dy) = snap_offset(frame, &task_frames(h.0 as isize), &work, reach);
        if (dx, dy) != (0, 0) {
            // (the frame and the window rectangle move together: the invisible resize border keeps its width)
            // (async: a program that hangs must not hold this thread, and the move queues behind the program's own handling of the drop)
            let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS;
            let _ = SetWindowPos(h, None, rect.left + dx, rect.top + dy, 0, 0, flags);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: Rect = Rect { left: 0, top: 0, right: 2560, bottom: 1380 };

    #[test]
    fn a_window_dropped_near_the_work_areas_edge_meets_it() {
        let frame = Rect { left: 14, top: 300, right: 1014, bottom: 1000 };
        assert_eq!(snap_offset(frame, &[], &[WORK], 25), (-14, 0), "left edge to the left edge");
        let low = Rect { left: 600, top: 700, right: 1600, bottom: 1366 };
        assert_eq!(snap_offset(low, &[], &[WORK], 25), (0, 14), "the bottom down to the dock's reserved band");
        let far = Rect { left: 40, top: 300, right: 1040, bottom: 1000 };
        assert_eq!(snap_offset(far, &[], &[WORK], 25), (0, 0), "further than the reach: left where it was dropped");
        let other_monitor = Rect { left: 2580, top: 0, right: 3000, bottom: 900 };
        assert_eq!(snap_offset(far, &[], &[other_monitor], 25), (0, 0), "a work area the window isn't on");
    }

    #[test]
    fn a_window_dropped_beside_another_meets_its_facing_edge() {
        let left = Rect { left: 0, top: 0, right: 1280, bottom: 1380 };
        let dropped = Rect { left: 1290, top: 200, right: 2200, bottom: 900 };
        assert_eq!(snap_offset(dropped, &[left], &[WORK], 25), (-10, 0), "its left edge to the other's right edge");
        let below = Rect { left: 300, top: 908, right: 1200, bottom: 1300 };
        let above = Rect { left: 100, top: 100, right: 1000, bottom: 900 };
        assert_eq!(snap_offset(below, &[above], &[WORK], 25), (0, -8), "its top to the other's bottom");
        // beside, but not side by side: no overlap along the other axis
        let apart = Rect { left: 1290, top: 1400, right: 2200, bottom: 1800 };
        assert_eq!(snap_offset(apart, &[left], &[WORK], 25), (0, 0));
    }

    #[test]
    fn the_nearest_edge_wins_on_each_axis() {
        let other = Rect { left: 1000, top: 0, right: 1500, bottom: 1380 };
        // its right edge is 6 px from the other's left edge, its left edge 12 px from the work area's
        let frame = Rect { left: 12, top: 20, right: 994, bottom: 1370 };
        assert_eq!(snap_offset(frame, &[other], &[WORK], 25), (6, 10));
    }

    #[test]
    fn a_window_left_mostly_off_the_screen_is_not_pushed_out() {
        // 20 px still on the screen, beside a maximised window: its right edge faces ours, but meeting it would leave nothing showing
        let maximised = WORK;
        let frame = Rect { left: 2540, top: 300, right: 3540, bottom: 1000 };
        assert_eq!(snap_offset(frame, &[maximised], &[WORK], 25), (0, 0));
    }
}
