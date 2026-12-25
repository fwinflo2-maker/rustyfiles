//! Win32 window & monitor discovery with Per-Monitor DPI awareness and DWM frame compensation.

use std::ffi::c_void;

use rf_core::tiling::{
    BorderInsets, DiscoveredWindow, MonitorSnapshot, Rect, WindowDescriptor, WindowId,
};
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{
    DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GA_PARENT, GW_OWNER, GWL_EXSTYLE, GWL_STYLE, GetAncestor, GetClassNameW,
    GetDesktopWindow, GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowTextW,
    GetWindowThreadProcessId, IsHungAppWindow, IsIconic, IsWindow, IsWindowVisible, IsZoomed,
    WS_CAPTION, WS_CHILD, WS_EX_APPWINDOW, WS_EX_DLGMODALFRAME, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_THICKFRAME,
};
use windows::core::BOOL;

/// RAII guard making the calling thread Per-Monitor DPI Aware v2.
pub struct AwareGuard(DPI_AWARENESS_CONTEXT);

impl AwareGuard {
    pub fn enter() -> Self {
        let prev = unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        Self(prev)
    }
}

impl Drop for AwareGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = SetThreadDpiAwarenessContext(self.0);
        }
    }
}

/// Computes invisible DWM border insets (`GetWindowRect` minus `DWMWA_EXTENDED_FRAME_BOUNDS`),
/// clamping anomalous values so non-standard frames cannot produce huge offsets.
pub fn compute_border_insets(win: Rect, ext: Rect) -> BorderInsets {
    let clamp = |v: i32| v.clamp(0, 32);
    BorderInsets {
        left: clamp(ext.left - win.left),
        top: clamp(ext.top - win.top),
        right: clamp(win.right - ext.right),
        bottom: clamp(win.bottom - ext.bottom),
    }
}

/// Converts a Win32 RECT into `rf_core::tiling::Rect`.
#[inline]
pub fn rect_from_win32(r: RECT) -> Rect {
    Rect::new(r.left, r.top, r.right, r.bottom)
}

/// Enumerates active monitors using `rf_win::dock::monitors::displays()`.
pub fn discover_monitors() -> Vec<MonitorSnapshot> {
    crate::dock::monitors::displays()
        .into_iter()
        .map(|d| MonitorSnapshot {
            name: d.name,
            rect: Rect::new(
                d.info.rect.left,
                d.info.rect.top,
                d.info.rect.right,
                d.info.rect.bottom,
            ),
            work_area: Rect::new(
                d.info.work.left,
                d.info.work.top,
                d.info.work.right,
                d.info.work.bottom,
            ),
            dpi: d.info.dpi,
            primary: d.primary,
        })
        .collect()
}

fn class_of(h: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(h, &mut buf) };
    if n <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buf[..n as usize])
    }
}

fn title_of(h: HWND) -> String {
    // Avoid blocking on hung windows (`GetWindowTextW` across processes copies caption text for
    // responsive windows, and checking `IsHungAppWindow` avoids touching frozen ones).
    if unsafe { IsHungAppWindow(h).as_bool() } {
        return String::new();
    }
    let mut buf = [0u16; 256];
    let n = unsafe { GetWindowTextW(h, &mut buf) };
    if n <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buf[..n as usize])
    }
}

fn is_cloaked(h: HWND) -> bool {
    let mut cloaked = 0u32;
    unsafe {
        DwmGetWindowAttribute(
            h,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut c_void,
            size_of::<u32>() as u32,
        )
    }
    .is_ok()
        && cloaked != 0
}

fn top_level(h: HWND) -> bool {
    let parent = unsafe { GetAncestor(h, GA_PARENT) };
    parent.is_invalid() || parent == unsafe { GetDesktopWindow() }
}

fn monitor_rect_of(h: HWND) -> Option<Rect> {
    let mon = unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) };
    if mon.is_invalid() {
        return None;
    }
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetMonitorInfoW(mon, &mut mi).as_bool() } {
        Some(rect_from_win32(mi.rcMonitor))
    } else {
        None
    }
}

/// Inspects a single HWND, returning `None` if it is invalid, invisible, cloaked, or a helper speck.
pub fn inspect_hwnd(h: HWND) -> Option<DiscoveredWindow> {
    let _aware = AwareGuard::enter();
    inspect_hwnd_inner(h)
}

pub fn inspect_window_by_id(hwnd: isize) -> Option<DiscoveredWindow> {
    if hwnd == 0 {
        return None;
    }
    inspect_hwnd(HWND(hwnd as *mut c_void))
}

/// Reads a top-level window's current outer rectangle off the WinEvent hook thread.
pub fn read_window_rect_by_id(hwnd: isize) -> Option<Rect> {
    if hwnd == 0 {
        return None;
    }
    let h = HWND(hwnd as *mut c_void);
    let _aware = AwareGuard::enter();
    unsafe {
        if !IsWindow(Some(h)).as_bool() {
            return None;
        }
        let mut r = RECT::default();
        GetWindowRect(h, &mut r).ok().map(|()| rect_from_win32(r))
    }
}

fn inspect_hwnd_inner(h: HWND) -> Option<DiscoveredWindow> {
    unsafe {
        if !IsWindow(Some(h)).as_bool() || !IsWindowVisible(h).as_bool() || !top_level(h) {
            return None;
        }
        let style = GetWindowLongPtrW(h, GWL_STYLE) as u32;
        if style & WS_CHILD.0 != 0 {
            return None;
        }
        let ex_style = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        if is_cloaked(h) {
            return None;
        }
        let has_owner = GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid());
        if ex_style & WS_EX_NOACTIVATE.0 != 0 && ex_style & WS_EX_APPWINDOW.0 == 0 {
            return None;
        }

        let hwnd_id = h.0 as isize;
        let is_own_shell_overlay = crate::switcher::is_shell_window(hwnd_id);
        let class = class_of(h);
        if crate::dock::fullscreen::is_shell_class(&class) {
            return None;
        }

        let minimized = IsIconic(h).as_bool();
        let maximized = IsZoomed(h).as_bool();

        let mut win_rc = RECT::default();
        if GetWindowRect(h, &mut win_rc).is_err() {
            return None;
        }
        let win_rect = rect_from_win32(win_rc);
        let mut ext_rc = RECT::default();
        let ext_rect = if DwmGetWindowAttribute(
            h,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut ext_rc as *mut RECT as *mut c_void,
            size_of::<RECT>() as u32,
        )
        .is_ok()
        {
            rect_from_win32(ext_rc)
        } else {
            win_rect
        };

        let visible_rect = if ext_rect.is_valid() { ext_rect } else { win_rect };
        if !minimized && (visible_rect.width() <= 8 || visible_rect.height() <= 8) {
            return None;
        }

        let title = title_of(h);
        if crate::tasklist::is_helper(&title, visible_rect.width(), visible_rect.height(), minimized, false) {
            return None;
        }

        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        let exe = crate::tasklist::exe_of(pid)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();

        // Skip our own dock/panel/overlay windows while still allowing normal RustyFiles windows if desired.
        let own_pid = std::process::id();
        let own_overlay = is_own_shell_overlay || (pid == own_pid && (ex_style & WS_EX_TOOLWINDOW.0 != 0));
        if crate::dock::fullscreen::is_capture_overlay(hwnd_id) {
            return None;
        }

        let border_insets = if maximized || minimized {
            BorderInsets::default()
        } else {
            compute_border_insets(win_rect, visible_rect)
        };

        let is_dialog = class == "#32770" || (ex_style & WS_EX_DLGMODALFRAME.0 != 0);
        let is_popup = (style & WS_POPUP.0 != 0) && (ex_style & WS_EX_APPWINDOW.0 == 0);
        let is_tool_window = (ex_style & WS_EX_TOOLWINDOW.0 != 0) && (ex_style & WS_EX_APPWINDOW.0 == 0);
        let is_topmost = ex_style & WS_EX_TOPMOST.0 != 0;
        let is_resizable = style & WS_THICKFRAME.0 != 0;
        let has_caption = style & WS_CAPTION.0 == WS_CAPTION.0;

        let fullscreen = if !minimized {
            monitor_rect_of(h).is_some_and(|mon| {
                let mon_rect = Rect::new(mon.left, mon.top, mon.right, mon.bottom);
                let uwp_fullscreen = class == "ApplicationFrameWindow" && visible_rect == mon_rect;
                visible_rect.covers(mon_rect)
                    && !maximized
                    && (!has_caption || (is_popup && !is_resizable) || uwp_fullscreen)
            })
        } else {
            false
        };

        let is_elevated = pid != own_pid && crate::cliphist::paste::target_is_higher_integrity(hwnd_id);

        Some(DiscoveredWindow {
            id: WindowId(hwnd_id),
            pid,
            rect: visible_rect,
            border_insets,
            minimized,
            maximized,
            fullscreen,
            descriptor: WindowDescriptor {
                exe,
                class,
                title,
                is_dialog,
                is_popup,
                is_tool_window,
                is_topmost,
                is_resizable,
                has_owner,
                is_elevated,
                is_own_shell_overlay: own_overlay,
            },
        })
    }
}

/// Discovers all visible top-level candidate windows in Z-order.
pub fn discover_windows() -> Vec<DiscoveredWindow> {
    unsafe extern "system" fn each(h: HWND, lparam: LPARAM) -> BOOL {
        let out = unsafe { &mut *(lparam.0 as *mut Vec<DiscoveredWindow>) };
        if let Some(w) = inspect_hwnd_inner(h) {
            out.push(w);
        }
        BOOL(1)
    }
    let _aware = AwareGuard::enter();
    let mut out = Vec::with_capacity(32);
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut out as *mut Vec<DiscoveredWindow> as isize));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn border_insets_strip_invisible_dwm_shadow_frame() {
        let win = Rect::new(93, 0, 1007, 1007);
        let ext = Rect::new(100, 0, 1000, 1000);
        let insets = compute_border_insets(win, ext);
        assert_eq!(
            insets,
            BorderInsets {
                left: 7,
                top: 0,
                right: 7,
                bottom: 7,
            }
        );
        assert_eq!(insets.expand(ext), win);
        assert_eq!(insets.shrink(win), ext);
    }
}
