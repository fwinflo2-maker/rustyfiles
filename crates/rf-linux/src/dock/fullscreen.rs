//! Full-screen detection on Linux is stubbed for stage 1: no application is treated as full screen yet.

use super::layout::Rect;

pub fn parse_ignored(list: &str) -> Vec<String> {
    list.split([',', ';']).map(|s| s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty()).collect()
}

pub fn set_ignored_apps(_list: &str) {}

pub const CAPTURE_EXES: [&str; 9] = ["SnippingTool.exe", "ScreenClippingHost.exe", "ScreenSketch.exe", "PSExpressCore.exe", "ShareX.exe", "Greenshot.exe", "Lightshot.exe", "flameshot.exe", "PixPin.exe"];

pub fn is_capture_exe(path: &str) -> bool {
    let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
    CAPTURE_EXES.iter().any(|e| e.eq_ignore_ascii_case(name))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Foreground {
    pub rect: Rect,
    pub ignored: bool,
    pub shell: bool,
    pub own: bool,
    pub caption: bool,
    pub maximized_frame: bool,
    pub borderless_popup: bool,
    pub uwp_frame: bool,
    pub capture: bool,
}

pub const UWP_FRAME_CLASS: &str = "ApplicationFrameWindow";
pub const SHELL_CLASSES: [&str; 12] = [
    "Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd", "Windows.UI.Core.CoreWindow", "MultitaskingViewFrame",
    "TaskSwitcherWnd", "NotifyIconOverflowWindow", "TopLevelWindowForOverflowXamlIsland", "ForegroundStaging", "XamlExplorerHostIslandWindow",
    "Start",
];
pub const WS_CAPTION_BITS: u32 = 0x00C0_0000;

pub fn is_capture_window(_hwnd: isize) -> bool {
    false
}
pub fn is_capture_overlay(_hwnd: isize) -> bool {
    false
}
pub fn is_shell_class(class: &str) -> bool {
    SHELL_CLASSES.iter().any(|c| c.eq_ignore_ascii_case(class))
}
pub fn is_fullscreen(fg: Option<&Foreground>, monitor: Rect) -> bool {
    let Some(f) = fg else { return false };
    !f.ignored && !f.shell && !f.own && !f.capture && f.rect.left <= monitor.left && f.rect.top <= monitor.top && f.rect.right >= monitor.right && f.rect.bottom >= monitor.bottom
}
pub fn has_caption(style: u32) -> bool {
    style & WS_CAPTION_BITS == WS_CAPTION_BITS
}
pub fn has_maximized_frame(style: u32) -> bool {
    const WS_MAXIMIZE: u32 = 0x0100_0000;
    const WS_THICKFRAME: u32 = 0x0004_0000;
    style & WS_MAXIMIZE != 0 && style & WS_THICKFRAME != 0
}
pub fn is_borderless_popup(style: u32) -> bool {
    const WS_POPUP: u32 = 0x8000_0000;
    const WS_THICKFRAME: u32 = 0x0004_0000;
    style & WS_POPUP != 0 && style & WS_THICKFRAME == 0
}
pub fn is_auxiliary_window(_class: &str, _style: u32, _ex_style: u32, _has_owner: bool) -> bool {
    false
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BehindWindow {
    SameAppFullscreen,
    SameAppOther,
    OtherBlocker,
}

pub fn same_app_fullscreen_behind(behind: &[BehindWindow]) -> bool {
    for &w in behind {
        match w {
            BehindWindow::SameAppFullscreen => return true,
            BehindWindow::SameAppOther => continue,
            BehindWindow::OtherBlocker => return false,
        }
    }
    false
}

pub fn foreground() -> Option<Foreground> {
    None
}
pub fn on_monitor(_monitor: Rect) -> bool {
    false
}
pub fn exclusive_d3d() -> bool {
    false
}
pub fn exclusive_full_screen() -> bool {
    false
}
pub fn mode_differs(current: (u32, u32), saved: (u32, u32)) -> bool {
    current != saved
}
pub fn on_primary() -> bool {
    false
}
pub fn foreground_is_fullscreen() -> bool {
    false
}
