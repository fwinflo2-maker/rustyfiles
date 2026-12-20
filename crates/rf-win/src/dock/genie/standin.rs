//! The stand-in: a hidden, click-through window over the primary screen that shows a live DWM thumbnail of the window about to
//! fly, exactly where that window is.
//!
//! Ported from MacDock `Genie.cs` (`GenieOverlay`'s window creation, `Arm`, `Place`, `Moved`, `Disarm`, `Gone`, `Armed`,
//! `DropStand`, `Cloak`) on the experiment branch. The stand-in has two jobs:
//!
//! * a window that is already minimized cannot be copied from the screen, so the thumbnail is put there first and DWM composes
//!   it; the copy is then taken from the composed screen;
//! * the window is visible from the first frame, so the effect never starts with a blank picture.
//!
//! The overlay is one window the size of the primary screen, cloaked (`DWMWA_CLOAK`) while there is nothing to show. Its region is
//! cut to the rounded rectangle of the source window, so no black rectangle around the thumbnail can be seen.

use std::ffi::c_void;
use std::mem::size_of;
use std::sync::Mutex;
use std::sync::atomic::{AtomicI32, AtomicIsize, Ordering};

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT};
use windows::Win32::Graphics::Dwm::{
    DWMWA_CLOAK, DWMWA_TRANSITIONS_FORCEDISABLED, DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_VISIBLE, DwmExtendFrameIntoClientArea,
    DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmSetWindowAttribute, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties,
};
use windows::Win32::Graphics::Gdi::{BLACK_BRUSH, CreateRoundRectRgn, DeleteObject, GetStockObject, HBRUSH, HGDIOBJ, SetWindowRgn};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GWL_EXSTYLE, GetWindowLongW, GetWindowRect, IsIconic, IsWindow, IsZoomed, LWA_ALPHA, MA_NOACTIVATE, RegisterClassExW,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetLayeredWindowAttributes, SetWindowPos, WINDOW_EX_STYLE, WM_MOUSEACTIVATE, WM_NCHITTEST, WNDCLASSEXW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::w;

use crate::dock::layout::Rect;

/// The window class of the stand-in.
const CLASS: windows::core::PCWSTR = w!("RustyfilesGenieStandIn");

/// The stand-in window and the window its thumbnail is currently armed for, readable from the shell hook's thread.
/// The shell hook answers `HSHELL_GETMINRECT` *before* Windows hides the minimizing window; showing the already-placed
/// thumbnail there closes the one-frame gap the effect's own thread hop would otherwise leave (MacDock's one-thread
/// design uncloaked it in the same event callback, which this process reaches later).
static STANDIN: AtomicIsize = AtomicIsize::new(0);
static ARMED: AtomicIsize = AtomicIsize::new(0);
/// The thumbnail and the whole rectangle it was last placed at. `pre_show` runs on the thread that hears the minimize
/// (watch or the shell hook), while the engine thread registers the thumbnail; this is what lets that thread repeat
/// MacDock's `Place` before it uncloaks.
static PLACED: Mutex<Option<(isize, Rect)>> = Mutex::new(None);
/// The overlay's top-left: thumbnail destinations are relative to its client area.
static SCREEN_LEFT: AtomicI32 = AtomicI32::new(0);
static SCREEN_TOP: AtomicI32 = AtomicI32::new(0);

/// Shows the stand-in at once if it is already armed to `source` (the shell hook called this for a minimize it is about
/// to start, or the watch heard `MINIMIZESTART`). The engine's `Begin` repeats the place/show, so this only makes the
/// thumbnail visible earlier; nothing is moved, and a later cancel hides it as usual. Safe from any thread: it only sets
/// attributes and a region on an existing window.
pub fn pre_show(source: isize) -> bool {
    if source == 0 || ARMED.load(Ordering::SeqCst) != source {
        return false;
    }
    let raw = STANDIN.load(Ordering::SeqCst);
    if raw == 0 {
        return false;
    }
    let hwnd = HWND(raw as *mut _);
    if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
        return false;
    }
    let Some((thumb, at)) = *PLACED.lock().unwrap_or_else(|p| p.into_inner()) else { return false };
    if thumb == 0 {
        return false;
    }
    // MacDock's `Begin` places the thumbnail and then uncloaks in the same callback, so the first uncloaked composition
    // already has the picture. Repeating the place here is what keeps the layered, DWM-glass overlay from being a
    // transparent frame until the engine thread's `Begin` catches up.
    let mut at = at;
    if let Ok(size) = unsafe { DwmQueryThumbnailSourceSize(thumb) } {
        let dx = at.width() - size.cx;
        let dy = at.height() - size.cy;
        if size.cx > 0 && size.cy > 0 && dx >= 0 && dx <= 48 && dy >= 0 && dy <= 48 {
            at = Rect::from_xywh(at.left + dx / 2, at.top, size.cx, size.cy);
        }
    }
    let left = SCREEN_LEFT.load(Ordering::SeqCst);
    let top = SCREEN_TOP.load(Ordering::SeqCst);
    // The whole `Begin` place, on the thread that owns the overlay: the region must match the thumbnail's destination, or
    // the strips left outside the old region show what lies behind it.
    let source_hwnd = HWND(source as *mut _);
    let round = if unsafe { IsZoomed(source_hwnd) }.as_bool() { 0 } else { round_radius(unsafe { GetDpiForWindow(source_hwnd) }) };
    let region = unsafe { CreateRoundRectRgn(at.left - left, at.top - top, at.right - left + 1, at.bottom - top + 1, round, round) };
    if !region.is_invalid() && unsafe { SetWindowRgn(hwnd, Some(region), false) } == 0 {
        let _ = unsafe { DeleteObject(HGDIOBJ(region.0)) };
    }
    let props = DWM_THUMBNAIL_PROPERTIES {
        dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
        rcDestination: RECT { left: at.left - left, top: at.top - top, right: at.right - left, bottom: at.bottom - top },
        opacity: 255,
        fVisible: true.into(),
        ..Default::default()
    };
    let _ = unsafe { DwmUpdateThumbnailProperties(thumb, &props) };
    if ARMED.load(Ordering::SeqCst) != source {
        return false; // taken down while the thumbnail was being updated
    }
    set_attribute(hwnd, DWMWA_CLOAK, 0);
    true
}

/// The window whose thumbnail the stand-in is armed for (0: none).
pub(super) fn armed_source() -> isize {
    ARMED.load(Ordering::SeqCst)
}

/// The thumbnail and the whole rectangle it was last placed at (the engine thread uses it for the minimize-button hook).
pub(super) fn placed() -> Option<(isize, Rect)> {
    let placed = *PLACED.lock().unwrap_or_else(|p| p.into_inner());
    placed.filter(|(thumb, _)| *thumb != 0)
}

/// The source size DWM reports for the placed thumbnail.
pub(super) fn placed_source_size() -> Option<(i32, i32)> {
    let placed = *PLACED.lock().unwrap_or_else(|p| p.into_inner());
    let (thumb, _) = placed?;
    if thumb == 0 {
        return None;
    }
    unsafe { DwmQueryThumbnailSourceSize(thumb) }.ok().map(|s| (s.cx, s.cy))
}

/// The stand-in overlay and, when armed, the thumbnail of one window on it.
pub struct StandIn {
    hwnd: HWND,
    /// The DWM thumbnail id (0: none).
    thumb: isize,
    /// The window the thumbnail is of (0: none).
    armed: isize,
    /// Where that window was seen when it was armed.
    armed_rect: Rect,
    /// The primary screen, which is where the overlay lies.
    screen: Rect,
    /// The primary screen's work area: a maximized iconic window gets square corners.
    work: Rect,
}

impl StandIn {
    /// Creates the hidden overlay. `None`: there is no primary monitor or the window could not be made.
    pub fn new() -> Option<StandIn> {
        let monitor = crate::dock::system::primary_monitor()?;
        unsafe {
            let hinst = GetModuleHandleW(None).ok()?;
            let black = HBRUSH(GetStockObject(BLACK_BRUSH).0);
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(wndproc),
                hInstance: hinst.into(),
                hbrBackground: black,
                lpszClassName: CLASS,
                ..Default::default()
            };
            let _ = RegisterClassExW(&wc);
            let style = WINDOW_EX_STYLE(WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0 | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0 | WS_EX_TOPMOST.0);
            let hwnd = match CreateWindowExW(
                style,
                CLASS,
                w!(""),
                WS_POPUP,
                monitor.rect.left,
                monitor.rect.top,
                monitor.rect.width().max(1),
                monitor.rect.height().max(1),
                None,
                None,
                Some(hinst.into()),
                None,
            ) {
                Ok(h) => h,
                Err(e) => {
                    log::warn!("genie: the stand-in window could not be made: {e}");
                    return None;
                }
            };
            let margins = MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
            let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
            set_attribute(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, 1);
            set_attribute(hwnd, DWMWA_CLOAK, 1);
            let _ = SetWindowPos(hwnd, Some(windows::Win32::UI::WindowsAndMessaging::HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            STANDIN.store(hwnd.0 as isize, Ordering::SeqCst);
            ARMED.store(0, Ordering::SeqCst);
            SCREEN_LEFT.store(monitor.rect.left, Ordering::SeqCst);
            SCREEN_TOP.store(monitor.rect.top, Ordering::SeqCst);
            *PLACED.lock().unwrap_or_else(|p| p.into_inner()) = None;
            Some(StandIn { hwnd, thumb: 0, armed: 0, armed_rect: Rect::default(), screen: monitor.rect, work: monitor.work })
        }
    }

    pub fn hwnd(&self) -> isize {
        self.hwnd.0 as isize
    }

    /// Where the overlay lies: the primary screen.
    pub fn screen(&self) -> Rect {
        self.screen
    }

    /// Registers a live thumbnail of `source` and puts it at `seen`, the window's whole visible rectangle.
    pub fn arm(&mut self, source: isize, seen: Rect) -> bool {
        self.drop_stand();
        let hsource = HWND(source as *mut _);
        match unsafe { DwmRegisterThumbnail(self.hwnd, hsource) } {
            Ok(thumb) if thumb != 0 => {
                self.thumb = thumb;
                self.armed = source;
                self.armed_rect = seen;
                self.place(seen, source, None);
                // Only after the thumbnail and its region are in place may the shell hook show it early.
                ARMED.store(source, Ordering::SeqCst);
                true
            }
            Ok(_) => false,
            Err(e) => {
                log::debug!("genie: the stand-in thumbnail could not be registered: {e}");
                false
            }
        }
    }

    /// The window moved or was resized while it was armed: put the stand-in at its new whole rectangle.
    pub fn moved(&mut self, source: isize, seen: Rect, under: Option<isize>) {
        if self.armed != source || self.thumb == 0 {
            return;
        }
        self.armed_rect = seen;
        self.place(seen, source, under);
    }

    /// Whether the thumbnail is still of `source` and still the size that was recorded (the window was not resized).
    pub fn armed(&self, source: isize) -> Option<Rect> {
        if self.armed != source || self.thumb == 0 {
            return None;
        }
        let size = unsafe { DwmQueryThumbnailSourceSize(self.thumb) }.ok()?;
        (size.cx == self.armed_rect.width() && size.cy == self.armed_rect.height()).then_some(self.armed_rect)
    }

    /// Whether the thumbnail is of `source`, whether or not its size still matches (a revealed stand-in must be taken down
    /// even when the window was resized since it was armed).
    pub fn is_armed(&self, source: isize) -> bool {
        self.armed == source && self.thumb != 0
    }

    /// The source window's size as DWM reports it, whether or not the source is minimized.
    pub fn source_size(&self) -> Option<(i32, i32)> {
        if self.thumb == 0 {
            return None;
        }
        unsafe { DwmQueryThumbnailSourceSize(self.thumb) }.ok().map(|s| (s.cx, s.cy))
    }

    /// Puts the thumbnail where the window is, cuts the overlay to the window's rounded rectangle and stacks it.
    ///
    /// `under`: the dock's middle island window to stack below, or `None` for the top of the screen. MacDock stacks above the
    /// dock while the window overlaps it, so the dock's icons do not end up in the screen copy; the caller decides that.
    pub fn place(&mut self, at: Rect, source: isize, under: Option<isize>) {
        if self.thumb == 0 {
            return;
        }
        let dest = RECT {
            left: at.left - self.screen.left,
            top: at.top - self.screen.top,
            right: at.right - self.screen.left,
            bottom: at.bottom - self.screen.top,
        };
        // What `pre_show` repeats from the thread that hears the minimize: the thumbnail handle and the rectangle it was
        // placed at, so that uncloaking and placing are one step there too.
        *PLACED.lock().unwrap_or_else(|p| p.into_inner()) = Some((self.thumb, at));
        let props = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
            rcDestination: dest,
            opacity: 255,
            fVisible: true.into(),
            ..Default::default()
        };
        let _ = unsafe { DwmUpdateThumbnailProperties(self.thumb, &props) };
        let source_hwnd = HWND(source as *mut _);
        let maximized = unsafe { IsZoomed(source_hwnd).as_bool() || (IsIconic(source_hwnd).as_bool() && at == self.work) };
        let round = if maximized { 0 } else { round_radius(unsafe { GetDpiForWindow(source_hwnd) }) };
        let region = unsafe {
            CreateRoundRectRgn(
                at.left - self.screen.left,
                at.top - self.screen.top,
                at.right - self.screen.left + 1,
                at.bottom - self.screen.top + 1,
                round,
                round,
            )
        };
        if !region.is_invalid() && unsafe { SetWindowRgn(self.hwnd, Some(region), false) } == 0 {
            let _ = unsafe { DeleteObject(HGDIOBJ(region.0)) };
        }
        // MacDock `Place`: above the dock while the window overlaps it, so the dock's icons do not end up in the copy; under
        // the dock otherwise. A dead island handle (the dock re-made its windows) falls back to the top of the screen.
        let after = match under {
            Some(h) if unsafe { IsWindow(Some(HWND(h as *mut _))).as_bool() } => {
                let mut dock = RECT::default();
                if unsafe { GetWindowRect(HWND(h as *mut _), &mut dock) }.is_ok()
                    && Rect::new(dock.left, dock.top, dock.right, dock.bottom).intersects(at)
                {
                    windows::Win32::UI::WindowsAndMessaging::HWND_TOPMOST
                } else {
                    HWND(h as *mut _)
                }
            }
            _ => windows::Win32::UI::WindowsAndMessaging::HWND_TOPMOST,
        };
        let _ = unsafe { SetWindowPos(self.hwnd, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW) };
    }

    /// Keeps the stand-in right under the frame layer (`after`), so the live thumbnail does not show through the shrinking
    /// picture's edges during the hand-over (MacDock `SetWindowPos(Handle, gpu.Handle, ...)` / `(layer.Handle, ...)`).
    pub fn stack_under(&self, after: isize) {
        if after == 0 {
            return;
        }
        let _ = unsafe { SetWindowPos(self.hwnd, Some(HWND(after as *mut _)), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
    }

    /// Unregisters the thumbnail and forgets the armed window, without touching the overlay's place.
    pub fn drop_stand(&mut self) {
        // Forget the placement first, so a `pre_show` racing on another thread stops before it updates a thumbnail that is
        // about to be unregistered. Only what still belongs to this stand-in is cleared: a stand-in whose engine is being
        // torn down after a newer engine already started must not take the new one's armed window or placement with it.
        if self.armed != 0 {
            let _ = ARMED.compare_exchange(self.armed, 0, Ordering::SeqCst, Ordering::SeqCst);
        }
        {
            let mut placed = PLACED.lock().unwrap_or_else(|p| p.into_inner());
            if self.thumb != 0 && placed.is_some_and(|(thumb, _)| thumb == self.thumb) {
                *placed = None;
            }
        }
        // Cloak before the thumbnail goes (MacDock `DropStand`): an uncloaked overlay with no thumbnail is a black
        // rectangle where the last window was, for the frame between the two calls.
        self.hide();
        if self.thumb != 0 {
            let _ = unsafe { DwmUnregisterThumbnail(self.thumb) };
            self.thumb = 0;
        }
        self.armed = 0;
        self.armed_rect = Rect::default();
    }

    /// The window is gone, or it is no longer the armed one.
    pub fn gone(&mut self, source: isize) {
        if self.armed == source {
            self.drop_stand();
        }
    }

    /// Shows the stand-in (uncloaks the overlay).
    pub fn show(&self) {
        set_attribute(self.hwnd, DWMWA_CLOAK, 0);
    }

    /// Hides the stand-in (cloaks the overlay; the thumbnail stays registered).
    pub fn hide(&self) {
        set_attribute(self.hwnd, DWMWA_CLOAK, 1);
    }

    /// Whether the overlay is topmost. MacDock logs when it is stacked under a window that is not topmost: the animation
    /// would then have ordinary windows above it.
    pub fn topmost(&self) -> bool {
        unsafe { GetWindowLongW(self.hwnd, GWL_EXSTYLE) & WS_EX_TOPMOST.0 as i32 != 0 }
    }
}

impl Drop for StandIn {
    fn drop(&mut self) {
        self.drop_stand();
        // Only clear the shared handle when it is still this stand-in: an old engine's thread finishing after
        // `stop()`/`start()` must not hide the new engine's overlay from `pre_show`.
        let _ = STANDIN.compare_exchange(self.hwnd.0 as isize, 0, Ordering::SeqCst, Ordering::SeqCst);
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}

/// The overlay's corner radius: 16 px at 96 dpi, scaled by the window's DPI (MacDock `Place`).
fn round_radius(dpi: u32) -> i32 {
    16 * (dpi.max(96) as i32) / 96
}

fn set_attribute(hwnd: HWND, attribute: windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE, value: i32) {
    let _ = unsafe { DwmSetWindowAttribute(hwnd, attribute, &value as *const i32 as *const c_void, size_of::<i32>() as u32) };
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: windows::Win32::Foundation::WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        // The stand-in must never take the focus from the window it stands for, and the pointer must go through it.
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_NCHITTEST => LRESULT(windows::Win32::UI::WindowsAndMessaging::HTTRANSPARENT as isize),
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

#[cfg(test)]
mod tests {
    use super::round_radius;

    #[test]
    fn the_radius_is_sixteen_pixels_at_96_dpi_and_scales_with_the_window() {
        assert_eq!(round_radius(96), 16);
        assert_eq!(round_radius(120), 20);
        assert_eq!(round_radius(144), 24);
        assert_eq!(round_radius(0), 16, "an unknown DPI is 96");
    }
}
