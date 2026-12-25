//! Native Win32 [`WindowBackend`] implementation with batched DeferWindowPos,
//! DWM active border highlight, and panic-safe unhide tracking.

use std::collections::HashSet;
use std::ffi::c_void;
use std::sync::{Arc, Mutex, Once};

use rf_core::tiling::{
    BackendPlacement, DiscoveredWindow, MonitorSnapshot, WindowBackend, WindowId,
};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Dwm::{DWMWA_BORDER_COLOR, DWMWA_COLOR_DEFAULT, DwmSetWindowAttribute};
use windows::Win32::UI::WindowsAndMessaging::{
    GA_ROOT, GetAncestor, GetCursorPos, GetForegroundWindow, IsHungAppWindow, IsWindow, SW_HIDE,
    SW_RESTORE, SW_SHOWNOACTIVATE, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOOWNERZORDER,
    SWP_NOZORDER, SetCursorPos, SetWindowPos, ShowWindowAsync, WindowFromPoint,
};

use super::window_discovery::{AwareGuard, discover_monitors, discover_windows, inspect_window_by_id};
use crate::switcher::activate::{Win32Ops, activate};

/// Tracks windows hidden by workspace switching so a drop or panic never leaves windows stranded.
static HIDDEN_BY_WM: Mutex<Option<HashSet<isize>>> = Mutex::new(None);
static PANIC_HOOK: Once = Once::new();

fn hidden_set() -> &'static Mutex<Option<HashSet<isize>>> {
    &HIDDEN_BY_WM
}

fn install_panic_restore() {
    PANIC_HOOK.call_once(|| {
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            restore_tracked_hidden_windows();
            prev(info);
        }));
    });
}

/// Immediately restores any HWNDs hidden by the tiling workspace manager.
pub fn restore_tracked_hidden_windows() {
    let hwnds: Vec<isize> = {
        let Ok(mut guard) = hidden_set().lock() else {
            return;
        };
        guard.as_mut().map(|s| s.drain().collect()).unwrap_or_default()
    };
    for hwnd in hwnds {
        let h = HWND(hwnd as *mut c_void);
        unsafe {
            if IsWindow(Some(h)).as_bool() {
                let _ = ShowWindowAsync(h, SW_SHOWNOACTIVATE);
            }
        }
    }
}

/// Converts `0x00RRGGBB` to Win32 `COLORREF` (`0x00BBGGRR`).
#[inline]
pub const fn rgb_to_colorref(rgb: u32) -> u32 {
    let r = (rgb >> 16) & 0xFF;
    let g = (rgb >> 8) & 0xFF;
    let b = rgb & 0xFF;
    (b << 16) | (g << 8) | r
}

/// Live Win32 backend implementing [`WindowBackend`].
pub struct WindowsBackend {
    last_bordered: Option<isize>,
    hidden_local: Arc<Mutex<HashSet<isize>>>,
}

impl Default for WindowsBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsBackend {
    pub fn new() -> Self {
        install_panic_restore();
        {
            let mut g = hidden_set().lock().unwrap_or_else(|e| e.into_inner());
            if g.is_none() {
                *g = Some(HashSet::new());
            }
        }
        Self {
            last_bordered: None,
            hidden_local: Arc::new(Mutex::new(HashSet::new())),
        }
    }

    fn note_hidden(&self, hwnd: isize, hidden: bool) {
        if let Ok(mut local) = self.hidden_local.lock() {
            if hidden {
                local.insert(hwnd);
            } else {
                local.remove(&hwnd);
            }
        }
        if let Ok(mut global) = hidden_set().lock() {
            let set = global.get_or_insert_with(HashSet::new);
            if hidden {
                set.insert(hwnd);
            } else {
                set.remove(&hwnd);
            }
        }
    }
}

impl Drop for WindowsBackend {
    fn drop(&mut self) {
        if let Some(prev) = self.last_bordered.take() {
            reset_border_color(prev);
        }
        let to_restore: Vec<isize> = self
            .hidden_local
            .lock()
            .map(|mut s| s.drain().collect())
            .unwrap_or_default();
        for hwnd in to_restore {
            self.show_window(WindowId(hwnd), true);
        }
    }
}

fn reset_border_color(hwnd: isize) {
    let h = HWND(hwnd as *mut c_void);
    let default = DWMWA_COLOR_DEFAULT;
    unsafe {
        if IsWindow(Some(h)).as_bool() {
            let _ = DwmSetWindowAttribute(
                h,
                DWMWA_BORDER_COLOR,
                &default as *const u32 as *const c_void,
                size_of::<u32>() as u32,
            );
        }
    }
}

impl WindowBackend for WindowsBackend {
    fn monitors(&self) -> Vec<MonitorSnapshot> {
        discover_monitors()
    }

    fn discover_windows(&self) -> Vec<DiscoveredWindow> {
        discover_windows()
    }

    fn inspect_window(&self, window: WindowId) -> Option<DiscoveredWindow> {
        inspect_window_by_id(window.0)
    }

    fn foreground_window(&self) -> Option<WindowId> {
        let fg = unsafe { GetForegroundWindow() };
        (!fg.0.is_null()).then_some(WindowId(fg.0 as isize))
    }

    fn window_under_cursor(&self) -> Option<(WindowId, (i32, i32))> {
        let _aware = AwareGuard::enter();
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt) }.is_err() {
            return None;
        }
        let under = unsafe { WindowFromPoint(pt) };
        if under.0.is_null() {
            return None;
        }
        let root = unsafe { GetAncestor(under, GA_ROOT) };
        let h = if root.0.is_null() { under } else { root };
        Some((WindowId(h.0 as isize), (pt.x, pt.y)))
    }

    fn apply_placements(&mut self, ops: &[BackendPlacement]) -> Vec<(WindowId, bool)> {
        if ops.is_empty() {
            return Vec::new();
        }
        let _aware = AwareGuard::enter();
        let flags = SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;

        // First restore any maximized windows asynchronously before positioning.
        for op in ops {
            if op.restore_if_maximized {
                let h = HWND(op.window.0 as *mut c_void);
                unsafe {
                    let _ = ShowWindowAsync(h, SW_RESTORE);
                }
            }
        }

        // Apply per-window asynchronously so hung/elevated/mixed-DPI windows cannot fail siblings.
        ops.iter()
            .map(|op| {
                let h = HWND(op.window.0 as *mut c_void);
                let r = op.outer_rect;
                let ok = unsafe {
                    IsWindow(Some(h)).as_bool()
                        && !IsHungAppWindow(h).as_bool()
                        && SetWindowPos(
                            h,
                            None,
                            r.left,
                            r.top,
                            r.width().max(1),
                            r.height().max(1),
                            flags,
                        )
                        .is_ok()
                };
                (op.window, ok)
            })
            .collect()
    }

    fn show_window(&mut self, window: WindowId, visible: bool) {
        let h = HWND(window.0 as *mut c_void);
        unsafe {
            if IsWindow(Some(h)).as_bool() {
                let _ = ShowWindowAsync(h, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
            }
        }
        self.note_hidden(window.0, !visible);
    }

    fn focus_window(&mut self, window: WindowId) -> bool {
        let mut ops = Win32Ops;
        !matches!(activate(&mut ops, window.0), crate::switcher::activate::Outcome::Gone)
    }

    fn warp_cursor(&mut self, x: i32, y: i32) {
        let _aware = AwareGuard::enter();
        unsafe {
            let _ = SetCursorPos(x, y);
        }
    }

    fn set_active_border(&mut self, active: Option<WindowId>, color_rgb: u32) {
        if let Some(prev) = self.last_bordered.take() {
            if Some(WindowId(prev)) != active {
                reset_border_color(prev);
            }
        }
        if let Some(id) = active {
            let h = HWND(id.0 as *mut c_void);
            if unsafe { IsWindow(Some(h)).as_bool() } {
                crate::window::set_border_color(id.0, rgb_to_colorref(color_rgb));
                self.last_bordered = Some(id.0);
            }
        }
    }

    fn restore_all_hidden(&mut self, windows: &[WindowId]) {
        for &w in windows {
            self.show_window(w, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::rgb_to_colorref;

    #[test]
    fn rgb_converts_to_win32_colorref_bgr() {
        assert_eq!(rgb_to_colorref(0x4C8BF5), 0x00F5_8B4C);
        assert_eq!(rgb_to_colorref(0xFF0000), 0x0000_00FF);
    }
}
