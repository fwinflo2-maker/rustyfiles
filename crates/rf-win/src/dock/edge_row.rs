//! The pixel line the work area leaves at the Dock's edge, covered while nothing else covers it.
//!
//! WHY: while the Dock has hidden Windows' taskbar and reserves no band (auto-hide, or `dock_reserve` off), the work area is still the
//! monitor less one pixel line at the Dock's edge (`rf_shellguard::tbwork::monitor_less_band_on`: at least one pixel, so that a
//! maximized window never covers the whole monitor and is not taken for a full-screen program; the one-pixel rule of
//! `rf_core::desktop::cover::geometry`). Windows' own auto-hidden taskbar keeps a thin topmost strip on that line; the Dock has none,
//! so a maximized window ended one pixel short and the line showed whatever lay behind it: the desktop (patched black,
//! `desktop/cornerpatch.rs`), or the bottom row of another window, a game left running behind an editor for one (2026-12-17).
//!
//! WHAT IT IS: one black topmost pop-up on that line, per monitor with a dock. It is transparent to the mouse (`WS_EX_TRANSPARENT` on
//! a layered window: a click, the wheel and a drag go to what is under it), is never activated, has no taskbar button and is not in
//! Alt+Tab or Aero Peek. It stands BEHIND the dock's islands in the z order, as the gaps and the backdrop strip do (`gaps.rs`,
//! `band_backdrop.rs`), so an island sliding over the edge is not cut by it. It is never the window in front, so the full-screen
//! tests (`fullscreen.rs`, and Windows' own) do not see it.
//!
//! WHEN: only while the taskbar is hidden by the Dock, the work area is the monitor less exactly that one line ([`left_out`]), and no
//! full-screen program is in front on that monitor, nor the dock up for a moment over one ([`wanted`]): a topmost line over a game
//! would be a black line over its last row.
//!
//! WHERE IT RUNS: [`sync`] and [`clear`] on the UI thread, from its message loop, which serves these windows too.

use std::sync::{Mutex, MutexGuard, Once};

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_EXCLUDED_FROM_PEEK, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{BLACK_BRUSH, GetStockObject, HBRUSH};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, HWND_TOPMOST, IsWindowVisible, LWA_ALPHA, RegisterClassExW, SW_SHOWNOACTIVATE,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SetLayeredWindowAttributes, SetWindowPos, ShowWindow,
    WM_NCDESTROY, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{PCWSTR, w};

use super::island;
use super::layout::Rect;

const CLASS: PCWSTR = w!("rustyfiles.DockEdgeRow");

/// How wide the line is that the work area leaves (`monitor_less_band_on` keeps at least this much).
const LINE: i32 = 1;

/// The line is ours to cover only while the Dock has hidden Windows' taskbar (else the taskbar covers its own edge), no full-screen
/// program is in front on that monitor, and the dock is not up for a moment over one (the program is still there).
pub fn wanted(taskbar_hidden: bool, fullscreen: bool, peeking: bool) -> bool {
    taskbar_hidden && !fullscreen && !peeking
}

/// The line of `monitor` outside `work` when the work area is the monitor less exactly one pixel line along one edge; `None` for
/// anything else (a reserved band, the whole monitor, a taskbar of Explorer's). Pure.
pub fn left_out(monitor: Rect, work: Rect) -> Option<Rect> {
    let m = monitor;
    if m.width() <= LINE || m.height() <= LINE {
        return None;
    }
    let lines = [
        (Rect::new(m.left, m.top, m.right, m.bottom - LINE), Rect::new(m.left, m.bottom - LINE, m.right, m.bottom)),
        (Rect::new(m.left, m.top, m.right - LINE, m.bottom), Rect::new(m.right - LINE, m.top, m.right, m.bottom)),
        (Rect::new(m.left, m.top + LINE, m.right, m.bottom), Rect::new(m.left, m.top, m.right, m.top + LINE)),
        (Rect::new(m.left + LINE, m.top, m.right, m.bottom), Rect::new(m.left, m.top, m.left + LINE, m.bottom)),
    ];
    lines.into_iter().find(|(area, _)| *area == work).map(|(_, line)| line)
}

/// One line wanted: the dock's id, the line (device px, screen coordinates), and the lowest island of that dock, which the line
/// stands behind (0: none, the line is put at the top of the topmost windows).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub mon: u32,
    pub rect: Rect,
    pub behind: isize,
}

#[derive(Clone, Copy)]
struct Win {
    hwnd: isize,
    row: Row,
}

/// A window leaves the list when it goes (`WM_NCDESTROY`), whoever destroyed it.
static WINDOWS: Mutex<Vec<Win>> = Mutex::new(Vec::new());

// (never held across a call into Windows: creating and destroying come back into the procedure)
fn list() -> MutexGuard<'static, Vec<Win>> {
    WINDOWS.lock().unwrap_or_else(|p| p.into_inner())
}

fn hwnd_of(h: isize) -> HWND {
    HWND(h as *mut _)
}

/// The line windows become exactly `want`, one per dock. A window whose line only moved is moved, not made again, and one that stays
/// is not touched, unless an island made after it has come to stand behind it.
pub fn sync(want: &[Row]) {
    let have: Vec<Win> = list().clone();
    for w in have.iter().filter(|w| !want.iter().any(|r| r.mon == w.row.mon)) {
        // SAFETY: a window of ours, on the thread that made it (the procedure takes it off the list)
        let _ = unsafe { DestroyWindow(hwnd_of(w.hwnd)) };
    }
    for &row in want {
        match have.iter().find(|w| w.row.mon == row.mon) {
            Some(w) => {
                let moved = w.row.rect != row.rect;
                let in_front = row.behind != 0 && island::is_above(w.hwnd, row.behind);
                if moved || in_front {
                    place(w.hwnd, row, moved, in_front);
                }
                if let Some(kept) = list().iter_mut().find(|k| k.hwnd == w.hwnd) {
                    kept.row = row;
                }
            }
            None => {
                if let Some(hwnd) = create(row) {
                    list().push(Win { hwnd, row });
                    log::info!("dock edge row: a window for dock {} at {:?}", row.mon, row.rect);
                }
            }
        }
    }
}

/// All line windows go.
pub fn clear() {
    sync(&[]);
}

fn place(hwnd: isize, row: Row, moved: bool, lower: bool) {
    let mut flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER;
    if !moved {
        flags |= SWP_NOMOVE | SWP_NOSIZE;
    }
    if !lower {
        flags |= SWP_NOZORDER;
    }
    let after = if row.behind != 0 && crate::window::exists(row.behind) { hwnd_of(row.behind) } else { HWND_TOPMOST };
    let r = row.rect;
    // SAFETY: a window of ours, on the thread that made it
    let _ = unsafe { SetWindowPos(hwnd_of(hwnd), Some(after), r.left, r.top, r.width(), r.height(), flags) };
}

fn create(row: Row) -> Option<isize> {
    static CLASS_ONCE: Once = Once::new();
    let r = row.rect;
    // SAFETY: standard window-class registration and window creation, on the UI thread, which runs a message loop
    unsafe {
        let hinst = GetModuleHandleW(None).ok()?;
        CLASS_ONCE.call_once(|| {
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(row_proc),
                hInstance: hinst.into(),
                lpszClassName: CLASS,
                hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
                ..Default::default()
            };
            RegisterClassExW(&wc);
        });
        let ex = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let h = match CreateWindowExW(ex, CLASS, w!(""), WS_POPUP, r.left, r.top, r.width(), r.height(), None, None, Some(hinst.into()), None) {
            Ok(h) => h,
            Err(e) => {
                log::warn!("dock edge row: a window could not be made: {e}");
                return None;
            }
        };
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
        let on: u32 = 1;
        let _ = DwmSetWindowAttribute(h, DWMWA_EXCLUDED_FROM_PEEK, &on as *const u32 as *const _, size_of::<u32>() as u32);
        // (shown by a call of its own, as the corners are; then behind the islands, which a new topmost window stands in front of)
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        if !IsWindowVisible(h).as_bool() {
            log::warn!("dock edge row: a window was not shown");
        }
        place(h.0 as isize, row, false, true);
        Some(h.0 as isize)
    }
}

unsafe extern "system" fn row_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_NCDESTROY {
        let key = hwnd.0 as isize;
        list().retain(|w| w.hwnd != key);
    }
    // SAFETY: the default procedure, with the message as it arrived
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MON: Rect = Rect::new(0, 0, 3440, 1440);

    #[test]
    fn the_line_only_while_the_taskbar_is_hidden_and_nothing_full_screen() {
        assert!(wanted(true, false, false));
        assert!(!wanted(true, true, false), "a black line over the game's last row");
        assert!(!wanted(true, false, true), "the dock is up for Start, the game is still behind it");
        assert!(!wanted(false, false, false), "Windows' taskbar covers its own edge");
    }

    #[test]
    fn the_line_is_the_one_pixel_the_work_area_leaves() {
        assert_eq!(left_out(MON, Rect::new(0, 0, 3440, 1439)), Some(Rect::new(0, 1439, 3440, 1440)), "a dock at the bottom");
        assert_eq!(left_out(MON, Rect::new(0, 0, 3439, 1440)), Some(Rect::new(3439, 0, 3440, 1440)), "a dock at the right");
        let second = Rect::new(3440, -200, 5360, 880);
        assert_eq!(left_out(second, Rect::new(3440, -200, 5360, 879)), Some(Rect::new(3440, 879, 5360, 880)), "a monitor off the origin");
    }

    #[test]
    fn no_line_for_a_band_the_whole_monitor_or_an_empty_one() {
        assert_eq!(left_out(MON, Rect::new(0, 0, 3440, 1380)), None, "a reserved band: the dock's own room");
        assert_eq!(left_out(MON, MON), None);
        assert_eq!(left_out(MON, Rect::new(0, 0, 3439, 1439)), None, "two edges at once is not this rule's");
        assert_eq!(left_out(Rect::new(0, 0, 3440, 1), Rect::new(0, 0, 3440, 0)), None);
    }
}
