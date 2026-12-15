//! Caption hit-test correction and low-latency `-` minimize button handling for frameless GPUI windows.
//!
//! Why: `gpui-pre-windows` reads a cached control area during `WM_NCHITTEST` (which smooth wheel scrolling or 1-step pointer jumps
//! back to `-` can leave stale as `HTCLIENT`) and swallows `WM_NCLBUTTONDOWN`/`WM_NCLBUTTONUP` into synchronous GPUI click/redraw
//! cycles before calling `ShowWindowAsync(SW_MINIMIZE)`, causing missed clicks and pre-animation stalls when a frame render runs.

use std::cell::Cell;
use std::sync::Mutex;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetCapture, ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, DefWindowProcW, GWL_STYLE, GWLP_WNDPROC, GetClientRect, GetWindowLongPtrW, HTCAPTION, HTCLIENT, HTCLOSE,
    HTMAXBUTTON, HTMINBUTTON, SW_MINIMIZE, SetWindowLongPtrW, ShowWindow, WINDOW_STYLE, WM_CANCELMODE, WM_CAPTURECHANGED,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCDESTROY, WM_NCHITTEST, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP, WNDPROC, WS_MAXIMIZEBOX,
    WS_MINIMIZEBOX,
};

/// Logical width of each right-aligned caption button (`ControlIcon` in `gpui-component` / `LookWindow::overlay_control`).
pub const BUTTON_WIDTH_LOGICAL: f32 = 34.0;

struct Entry {
    hwnd: isize,
    prev: isize,
    bar_h: f32,
}

static WINDOWS: Mutex<Vec<Entry>> = Mutex::new(Vec::new());

thread_local! {
    /// Window handle whose `-` minimize button currently holds mouse capture on this UI thread.
    static MIN_PRESSED: Cell<isize> = const { Cell::new(0) };
}

/// Computes which right-aligned caption button (if any) lies at client point `pt` (physical px).
///
/// `bar_h_logical <= 0.0` disables geometric override (for example while a modal overlay covers the titlebar).
pub fn button_at(
    pt: (i32, i32),
    client_w: i32,
    scale: f32,
    bar_h_logical: f32,
    has_min: bool,
    has_max: bool,
) -> Option<u32> {
    if bar_h_logical <= 0.0 || client_w <= 0 || pt.0 < 0 || pt.0 >= client_w || pt.1 < 0 {
        return None;
    }
    let scale = scale.max(0.5);
    let max_y = ((bar_h_logical - 1.0).max(0.0) * scale).round() as i32;
    if pt.1 >= max_y {
        return None;
    }
    let btn_w = BUTTON_WIDTH_LOGICAL * scale;
    let from_right = (client_w as f32) - (pt.0 as f32);
    if from_right <= btn_w {
        Some(HTCLOSE)
    } else if from_right <= 2.0 * btn_w {
        Some(if has_max { HTMAXBUTTON } else { HTCAPTION })
    } else if from_right <= 3.0 * btn_w {
        has_min.then_some(HTMINBUTTON)
    } else {
        None
    }
}

/// Reconciles GPUI's `WM_NCHITTEST` answer `prev_hit` with the titlebar caption button geometry `geo_btn`.
///
/// Resize borders (`HTTOP`, `HTTOPRIGHT`, etc.) and non-client sentinel codes are preserved untouched.
pub fn resolve_hit_test(prev_hit: isize, geo_btn: Option<u32>) -> isize {
    let code = prev_hit as u32;
    if !matches!(code, HTCLIENT | HTCAPTION | HTMINBUTTON | HTMAXBUTTON | HTCLOSE) {
        return prev_hit;
    }
    if let Some(btn) = geo_btn {
        return btn as isize;
    }
    if matches!(code, HTMINBUTTON | HTMAXBUTTON | HTCLOSE) {
        return HTCLIENT as isize;
    }
    prev_hit
}

fn entry_for(key: isize) -> Option<(isize, f32)> {
    WINDOWS.lock().unwrap_or_else(|p| p.into_inner()).iter().find(|e| e.hwnd == key).map(|e| (e.prev, e.bar_h))
}

#[inline]
fn signed_coords(lp: LPARAM) -> (i32, i32) {
    ((lp.0 as i32 as i16) as i32, ((lp.0 as i32 >> 16) as i16) as i32)
}

#[inline]
fn has_style(hwnd: HWND, flag: WINDOW_STYLE) -> bool {
    (unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) } as u32 & flag.0) != 0
}

fn hit_at_client(hwnd: HWND, pt: (i32, i32), bar_h: f32) -> Option<u32> {
    let style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) } as u32;
    if (style & WS_MINIMIZEBOX.0) == 0 {
        return None;
    }
    let mut client = RECT::default();
    if unsafe { GetClientRect(hwnd, &mut client) }.is_err() {
        return None;
    }
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    let scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
    button_at(pt, client.right, scale, bar_h, true, (style & WS_MAXIMIZEBOX.0) != 0)
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let key = hwnd.0 as isize;
    let Some((prev, bar_h)) = entry_for(key) else {
        return unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
    };
    // SAFETY: `prev` is the procedure `SetWindowLongPtrW(GWLP_WNDPROC)` returned for this very window.
    let call = |msg, wp, lp| unsafe { CallWindowProcW(std::mem::transmute::<isize, WNDPROC>(prev), hwnd, msg, wp, lp) };

    match msg {
        WM_NCHITTEST => {
            let prev_hit = call(msg, wp, lp);
            if bar_h > 0.0
                && matches!(prev_hit.0 as u32, HTCLIENT | HTCAPTION | HTMINBUTTON | HTMAXBUTTON | HTCLOSE)
                && has_style(hwnd, WS_MINIMIZEBOX)
            {
                let (sx, sy) = signed_coords(lp);
                let mut pt = POINT { x: sx, y: sy };
                if unsafe { ScreenToClient(hwnd, &mut pt) }.as_bool() {
                    let geo = hit_at_client(hwnd, (pt.x, pt.y), bar_h);
                    return LRESULT(resolve_hit_test(prev_hit.0, geo));
                }
            }
            prev_hit
        }
        WM_NCLBUTTONDOWN if wp.0 as u32 == HTMINBUTTON && has_style(hwnd, WS_MINIMIZEBOX) => {
            MIN_PRESSED.with(|c| c.set(key));
            unsafe { SetCapture(hwnd) };
            LRESULT(0)
        }
        WM_MOUSEMOVE if MIN_PRESSED.with(|c| c.get()) == key => LRESULT(0),
        WM_LBUTTONUP if MIN_PRESSED.with(|c| c.get()) == key => {
            MIN_PRESSED.with(|c| c.set(0));
            let _ = unsafe { ReleaseCapture() };
            let pt = signed_coords(lp);
            if hit_at_client(hwnd, pt, bar_h) == Some(HTMINBUTTON) {
                let _ = unsafe { ShowWindow(hwnd, SW_MINIMIZE) };
            }
            LRESULT(0)
        }
        WM_NCLBUTTONUP if MIN_PRESSED.with(|c| c.get()) == key => {
            MIN_PRESSED.with(|c| c.set(0));
            if unsafe { GetCapture() } == hwnd {
                let _ = unsafe { ReleaseCapture() };
            }
            if wp.0 as u32 == HTMINBUTTON && has_style(hwnd, WS_MINIMIZEBOX) {
                let _ = unsafe { ShowWindow(hwnd, SW_MINIMIZE) };
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED | WM_CANCELMODE if MIN_PRESSED.with(|c| c.get()) == key => {
            MIN_PRESSED.with(|c| c.set(0));
            call(msg, wp, lp)
        }
        WM_NCDESTROY => {
            if MIN_PRESSED.with(|c| c.get()) == key {
                MIN_PRESSED.with(|c| c.set(0));
            }
            WINDOWS.lock().unwrap_or_else(|p| p.into_inner()).retain(|e| e.hwnd != key);
            call(msg, wp, lp)
        }
        _ => call(msg, wp, lp),
    }
}

/// Installs the caption hit-test and `-` minimize handler in front of `hwnd`'s window procedure (once per window).
/// Must be called on the UI thread that owns `hwnd`.
pub fn install(hwnd: isize, bar_h_logical: f32) {
    if hwnd == 0 {
        return;
    }
    {
        let mut guard = WINDOWS.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(e) = guard.iter_mut().find(|e| e.hwnd == hwnd) {
            e.bar_h = bar_h_logical;
            return;
        }
    }
    let h = HWND(hwnd as *mut _);
    let old = unsafe { SetWindowLongPtrW(h, GWLP_WNDPROC, proc as *const () as usize as isize) };
    if old == 0 {
        log::warn!("caption: the procedure of {hwnd:#x} could not be wrapped");
        return;
    }
    WINDOWS.lock().unwrap_or_else(|p| p.into_inner()).push(Entry { hwnd, prev: old, bar_h: bar_h_logical });
}

/// Updates the logical titlebar height for `hwnd` (`0.0` temporarily disables geometric caption override).
pub fn set_bar_height(hwnd: isize, bar_h_logical: f32) {
    if hwnd == 0 {
        return;
    }
    let mut guard = WINDOWS.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(e) = guard.iter_mut().find(|e| e.hwnd == hwnd)
        && (e.bar_h - bar_h_logical).abs() > 0.01
    {
        e.bar_h = bar_h_logical;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::{HTNOWHERE, HTRIGHT, HTTOP, HTTOPRIGHT};

    #[test]
    fn button_at_maps_right_aligned_controls_across_dpis() {
        for scale in [1.0f32, 1.25, 1.5, 2.0] {
            let cw = (1000.0 * scale).round() as i32;
            let bar_h = 40.0;
            let mid_y = (16.0 * scale).round() as i32;
            let close_x = cw - (17.0 * scale).round() as i32;
            let max_x = cw - (51.0 * scale).round() as i32;
            let min_x = cw - (85.0 * scale).round() as i32;
            let left_x = cw - (110.0 * scale).round() as i32;

            assert_eq!(button_at((close_x, mid_y), cw, scale, bar_h, true, true), Some(HTCLOSE));
            assert_eq!(button_at((max_x, mid_y), cw, scale, bar_h, true, true), Some(HTMAXBUTTON));
            assert_eq!(button_at((min_x, mid_y), cw, scale, bar_h, true, true), Some(HTMINBUTTON));
            assert_eq!(button_at((left_x, mid_y), cw, scale, bar_h, true, true), None);

            let border_y = ((bar_h - 1.0) * scale).round() as i32;
            assert_eq!(button_at((min_x, border_y), cw, scale, bar_h, true, true), None);
            assert_eq!(button_at((min_x, border_y + 10), cw, scale, bar_h, true, true), None);
        }
    }

    #[test]
    fn button_at_respects_disabled_bar_and_missing_max_box() {
        assert_eq!(button_at((915, 16), 1000, 1.0, 0.0, true, true), None);
        assert_eq!(button_at((949, 16), 1000, 1.0, 40.0, true, false), Some(HTCAPTION));
        assert_eq!(button_at((915, 16), 1000, 1.0, 40.0, false, true), None);
    }

    #[test]
    fn resolve_hit_test_fixes_stale_client_and_clears_stale_caption_button() {
        assert_eq!(resolve_hit_test(HTCLIENT as isize, Some(HTMINBUTTON)), HTMINBUTTON as isize);
        assert_eq!(resolve_hit_test(HTCAPTION as isize, Some(HTMINBUTTON)), HTMINBUTTON as isize);
        assert_eq!(resolve_hit_test(HTMINBUTTON as isize, None), HTCLIENT as isize);
        assert_eq!(resolve_hit_test(HTCLIENT as isize, None), HTCLIENT as isize);
        // Resize edges and non-client sentinel values must never be overridden.
        assert_eq!(resolve_hit_test(HTTOP as isize, Some(HTMINBUTTON)), HTTOP as isize);
        assert_eq!(resolve_hit_test(HTTOPRIGHT as isize, Some(HTCLOSE)), HTTOPRIGHT as isize);
        assert_eq!(resolve_hit_test(HTRIGHT as isize, Some(HTCLOSE)), HTRIGHT as isize);
        assert_eq!(resolve_hit_test(HTNOWHERE as isize, Some(HTMINBUTTON)), HTNOWHERE as isize);
    }
}
