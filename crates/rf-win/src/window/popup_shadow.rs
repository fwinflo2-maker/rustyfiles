//! A popup on Windows 10 is clipped to its rounded window region (#4333). A shadow inside that
//! region would be cut off, and growing the region would steal clicks from the parent menu.
use std::cell::RefCell;
use std::collections::HashMap;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, IsWindowVisible, SetWindowPos, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOSIZE,
    SWP_SHOWWINDOW, WM_DPICHANGED, WM_NCDESTROY, WM_WINDOWPOSCHANGED, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::w;

#[derive(Clone, Copy)]
struct Shadow {
    window: HWND,
    dark: bool,
    radius: u32,
}

// The common controls DLL loaded without a v6 manifest lacks the named GetWindowSubclass
// export on Windows 10. The popup and its subclass always run on the same thread.
thread_local! {
    static SHADOWS: RefCell<HashMap<isize, Shadow>> = RefCell::new(HashMap::new());
}

/// Call on the popup's own thread after fitting its frame. Failure leaves the normal outline.
pub fn attach_popup_shadow(hwnd: isize, radius: u32, dark: bool) -> windows::core::Result<()> {
    let popup = HWND(hwnd as *mut _);
    unsafe {
        if SHADOWS.with_borrow(|all| all.contains_key(&hwnd)) { return Ok(()); }
        let flags = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
        let window = CreateWindowExW(flags, w!("Static"), w!(""), WS_POPUP, 0, 0, 0, 0, None, None, None, None)?;
        let shadow = Shadow { window, dark, radius };
        if let Err(error) = SetWindowSubclass(popup, Some(track), 1, 0).ok() {
            let _ = DestroyWindow(window);
            return Err(error);
        }
        SHADOWS.with_borrow_mut(|all| all.insert(hwnd, shadow));
        crate::glass::exclude_from_capture(window.0 as isize, true);
        shadow.sync(popup, true);
    }
    Ok(())
}

unsafe extern "system" fn track(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, id: usize, _: usize) -> LRESULT {
    let hwnd = h.0 as isize;
    unsafe {
        // Release the borrow before any call that may dispatch nested messages.
        if msg == WM_NCDESTROY {
            let _ = RemoveWindowSubclass(h, Some(track), id);
            if let Some(shadow) = SHADOWS.with_borrow_mut(|all| all.remove(&hwnd)) {
                crate::glass::exclude_from_capture(shadow.window.0 as isize, false);
                let _ = DestroyWindow(shadow.window);
            }
        } else if matches!(msg, WM_WINDOWPOSCHANGED | WM_DPICHANGED)
            && let Some(shadow) = SHADOWS.with_borrow(|all| all.get(&hwnd).copied()) {
            shadow.sync(h, msg == WM_DPICHANGED);
        }
        DefSubclassProc(h, msg, wp, lp)
    }
}

impl Shadow {
    fn sync(self, popup: HWND, repaint: bool) {
        let handle = self.window.0 as isize;
        let Some([left, top, right, bottom]) = super::rect_of(popup.0 as isize) else { return };
        if !unsafe { IsWindowVisible(popup) }.as_bool() || right <= left || bottom <= top {
            super::hide(handle);
            return;
        }
        let scale = (unsafe { GetDpiForWindow(popup) } as f32 / 96.).clamp(1., 8.);
        let pad = (26. * scale).ceil() as i32;
        let (x, y) = (left - pad, top - pad);
        let (width, height) = (right - left + 2 * pad, bottom - top + 2 * pad);
        let same_size = super::rect_of(handle).is_some_and(|[l, t, r, b]| (r - l, b - t) == (width, height));
        if repaint || !same_size {
            // Only a menu-sized bitmap. A transient invalid size during a display change can be very large.
            if width.saturating_mul(height) > 8_000_000 {
                super::hide(handle);
                return;
            }
            let pixels = shadow_pixels(width, height, pad, scale, self.radius, self.dark);
            if !super::layered::paint(self.window, (x, y), (width as u32, height as u32), &pixels, 255) {
                super::hide(handle);
                return;
            }
        }
        unsafe {
            let _ = SetWindowPos(self.window, Some(popup), x, y, 0, 0, SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOSIZE | SWP_SHOWWINDOW);
        }
    }
}

// Smooth falloff across a blurred edge. Distances and offsets are in logical pixels.
fn falloff(distance: f32, blur: f32) -> f32 {
    let t = (0.5 - distance / (2. * blur)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn shadow_pixels(width: i32, height: i32, pad: i32, scale: f32, radius: u32, dark: bool) -> Vec<u32> {
    let mut pixels = vec![0; (width * height) as usize];
    let (near, far) = if dark { (0.15, 0.30) } else { (0.07, 0.14) };
    let r = (radius as f32).min((width.min(height) - 2 * pad) as f32 / (2. * scale));
    let edge = pad + (r * scale).ceil() as i32;
    for y in 0..height {
        let row = &mut pixels[(y * width) as usize..((y + 1) * width) as usize];
        let top = (pad - y) as f32 - 0.5;
        let bottom = (y + pad - height) as f32 + 0.5;
        // The middle is transparent even under glass. Mirror the two sides and skip the interior.
        let count = if y < edge || y >= height - edge { (width + 1) / 2 } else { edge };
        for x in 0..count {
            let dx = ((pad - x) as f32 - 0.5) / scale + r;
            let distance = |offset: f32| {
                let dy = (top / scale + offset).max(bottom / scale - offset) + r;
                let corner = dx.max(0.) * dx.max(0.) + dy.max(0.) * dy.max(0.);
                corner.sqrt() + dx.max(dy).min(0.) - r
            };
            // GDI rounds the region to integer pixels while GPUI antialiases its corners.
            // Overlap by two device pixels so the desktop cannot shine through the seam.
            if distance(0.) * scale < -2. { continue; }
            let alpha = near * falloff(distance(2.), 4.) + far * falloff(distance(7.), 18.);
            let pixel = ((alpha * 255.).round() as u32) << 24;
            row[x as usize] = pixel;
            row[(width - 1 - x) as usize] = pixel;
        }
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window::{fit_popup_frame, hide, rect_of};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, GWL_EXSTYLE, IsWindow, ShowWindow, SW_SHOWNOACTIVATE, SWP_NOZORDER, WS_CAPTION,
    };

    #[test]
    fn the_shadow_fades_on_all_sides_and_keeps_the_glass_clear() {
        for scale in [1., 1.25, 1.75, 2.] {
            let pad = (26_f32 * scale).ceil() as i32;
            let (w, h) = (320 + 2 * pad, 200 + 2 * pad);
            let light = shadow_pixels(w, h, pad, scale, 8, false);
            let dark = shadow_pixels(w, h, pad, scale, 8, true);
            let alpha = |x, y| light[(y * w + x) as usize] >> 24;
            assert_eq!(alpha(w / 2, h / 2), 0);
            assert_eq!(alpha(pad + 2, h / 2), 0);
            assert!(alpha(pad, h / 2) > 0);
            assert!(alpha(pad, pad) > 0);
            assert!(alpha(w / 2, pad - 1) > 0);
            assert!(alpha(w / 2, h - pad) > alpha(w / 2, pad - 1));
            assert!(alpha(pad - 1, h / 2) > alpha(pad / 2, h / 2));
            assert_eq!(alpha(pad - 1, h / 2), alpha(w - pad, h / 2));
            assert_eq!(alpha(0, h / 2) + alpha(w / 2, h - 1), 0);
            assert!(dark.iter().max() > light.iter().max());
        }
    }

    #[test]
    fn shadow_follows_its_popup_without_taking_focus_or_mouse_input() {
        unsafe {
            let popup = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("Static"), w!(""), WS_CAPTION,
                -30000, -30000, 300, 180, None, None, None, None).unwrap();
            let hwnd = popup.0 as isize;
            fit_popup_frame(hwnd, 8).unwrap();
            attach_popup_shadow(hwnd, 8, false).unwrap();
            let shadow = SHADOWS.with_borrow(|all| all[&hwnd].window);
            attach_popup_shadow(hwnd, 8, false).unwrap();
            assert_eq!(shadow, SHADOWS.with_borrow(|all| all[&hwnd].window));
            let flags = WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
            assert_eq!(GetWindowLongPtrW(shadow, GWL_EXSTYLE) as u32 & flags.0, flags.0);
            assert!(!IsWindowVisible(shadow).as_bool());
            let _ = ShowWindow(popup, SW_SHOWNOACTIVATE);
            for (x, w, h) in [(-30000, 300, 200), (-28000, 300, 200), (-28000, 441, 375)] {
                SetWindowPos(popup, None, x, -30000, w, h, SWP_NOACTIVATE | SWP_NOZORDER).unwrap();
                assert!(IsWindowVisible(shadow).as_bool());
                let [l, t, r, b] = rect_of(shadow.0 as isize).unwrap();
                let pad = x - l;
                assert!(pad > 0);
                assert_eq!([l + pad, t + pad, r - pad, b - pad], rect_of(hwnd).unwrap());
                assert_eq!(crate::window::is_above(hwnd, shadow.0 as isize), Some(true));
            }
            hide(hwnd);
            assert!(!IsWindowVisible(shadow).as_bool());
            DestroyWindow(popup).unwrap();
            assert!(!IsWindow(Some(shadow)).as_bool());
            assert!(SHADOWS.with_borrow(|all| !all.contains_key(&hwnd)));
        }
    }
}
