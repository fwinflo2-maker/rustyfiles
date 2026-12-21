//! The windows slide aside: Show Desktop as on a Mac (setting "Adalar arasındaki boşluğa tıklayınca masaüstünü göster", off by
//! default). Every window of ONE monitor, the one whose dock was clicked, moves away from the monitor's middle until only an edge of
//! it is left at the monitor's border; a dark frame with round corners lies around the desktop, which is free, and the same way back.
//!
//! WHY NOT MOVE THE WINDOWS THEMSELVES. A window pushed over the left border of the right monitor shows on the left monitor: Windows
//! has one desktop over all monitors and clips nothing at a monitor's border. A maximized window does not take being moved, a window
//! of an elevated program refuses it, and windows left far off the screen when this process dies are hard to get back.
//!
//! WHAT IS DONE INSTEAD: the monitor gets a see-through window over all of it (an overlay of the [`Stage`]), and each of its windows
//! gets a live picture on it (a DWM thumbnail), exactly where the window stands. Then the real windows are minimized, with the
//! bookkeeping Minimize All has (`rf_core::desktop::cover::showdesktop`), and the PICTURES slide. DWM keeps the last picture of a
//! minimized window and clips a picture at its overlay's border, which is the monitor's. Coming back, the pictures slide home, the
//! windows are restored under them and the overlay goes. Measured on Windows 11 (build 26300) before this was written: an overlay
//! with `WS_EX_NOREDIRECTIONBITMAP` and nothing drawn in it is see-through and still shows the pictures; a picture's source is the
//! window's DWM frame (`DWMWA_EXTENDED_FRAME_BOUNDS`), not its window rectangle; a window region decides where the overlay takes the
//! pointer and does NOT clip the pictures; the picture of a window minimized a moment ago stays, and can be moved.
//!
//! WHERE A WINDOW GOES ([`aside`]): along the line from the monitor's middle through its own, until only [`SLIVER`] of it is left
//! inside the monitor. Towards the dock's edge too: a window low down goes down, and the edge it leaves lies behind the dock (seen
//! through its glass and in the gaps between the islands, where a click on it is the gap's click, which brings the windows back as
//! well). Only a window in the middle (a maximized one) goes straight away from the dock. Keeping every window off the dock's edge
//! was the first rule; it sent the low windows sideways and crowded the other borders. A window that reaches onto a second monitor
//! belongs to the one its middle is on ([`home`]); what the other monitor shows of it fades out on the way.
//!
//! THE FRAME ([`frame_parts`], [`frame_alpha`]): a dark see-through band all around the monitor, round at its inner corners, with
//! no line along it, fading in with the slide. It is wider than the edges that are left ([`FRAME`], [`SLIVER`]): the windows lie
//! under it and end short of its inner side, they do not draw its border. It cannot be drawn on the overlay (nothing is), so it is
//! four narrow layered windows above it: the two bands along the top and the bottom with the corners, and the two between them. A
//! full-monitor picture would be 14 MB for a 1440p monitor. The pointer goes through the frame (`WS_EX_TRANSPARENT`): a click on
//! it is the desktop's or an edge's under it, so an icon under the frame is clicked as ever.
//!
//! THE STILL ([`Still`]). A window's live picture goes blank for a frame or two at the moment the window is restored (measured: a
//! browser's picture was black for 6 ms, a GPU-drawn window's grey for 5 ms, each window at its own moment), and the window under it
//! is not painted yet either: every window blinked when the desktop was left. So before the windows are restored a still picture
//! of the screen is put over the places the pictures stand at, the windows are restored, ordered and given time to paint under it,
//! the pictures go, and the still fades out over the windows themselves.
//!
//! NOT A FULL-SCREEN PROGRAM ([`make_window`], `NonRudeHWND`). Explorer takes a topmost window exactly as large as a monitor for
//! a full-screen program, and when one comes or goes it SHOWS its taskbar windows again, which the dock keeps hidden: measured
//! (Windows 11, build 26300) with such a window alone, both taskbars were shown for 50 ms when it came and for 0.6 to 1 s when it
//! went, until the dock's hider looked again; the overlay and a still of the whole monitor are such windows, so Windows' own taskbar
//! showed for a moment after every way back, and with the pointer at the bottom edge it slid up and stayed. Marked with the
//! property `NonRudeHWND` the same window changed nothing, in three tries out of three.
//!
//! THE THIN DOCK ([`holds`]). The dock is thin while a maximized window stands on its monitor (`dock::thin`), and every maximized
//! window is minimized here. Left to the windows, the dock went full as they were minimized and thin again only once they were
//! restored, after the pictures had come home and under the still: seen in frames of the dock taken 6 ms apart, its icons jumped
//! from full to thin in under 30 ms with the windows already standing there (a minimize of one window by hand changes nothing as
//! long as another maximized window is there). So from the moment before the windows are minimized until they are back in their
//! places this monitor is HELD, and the dock follows the SLIDE instead: [`Hold::Away`] while the windows go and are aside (the
//! desktop is shown: the full dock), [`Hold::Coming`] from the moment the pictures start home (the dock as it was before), so
//! both changes run with the slide. Whoever follows it is told of each change ([`on_hold_changed`]).
//!
//! THE ICONS AT THE BORDERS ([`desktop_icons`], [`near_borders`]). Windows puts the desktop's icons right at a monitor's border
//! (measured: the first cell starts at x = 0), where the edges that are left would lie on them, which a Mac's desktop does not have.
//! So the icons' rectangles are read when the windows go (accessibility again; measured 0.1 ms an icon, on this thread), and a
//! window whose edge would lie on one has that edge moved along the monitor's border just past them, or goes another straight
//! way where nothing is in the way, and leaves altogether only when no clear place is found ([`aside_clear_of`]). Leaving altogether
//! at once was the first rule: with an icon in the first cell, every maximized window and most others went off the monitor, and
//! of a desktop with a column of icons at the left only one window was left to see. The frame stays whole over them: it is thin and pale,
//! the icon is seen through it, and the pointer goes through it to the icon (a frame that gave way around each icon was tried, and
//! a frame broken at every icon was liked less; an icon cannot be drawn IN FRONT of the frame, which would take a window put into
//! Explorer's desktop between its wallpaper and its icons). They
//! are read again a moment after a mouse button was let go (an icon may have been dragged) and when their number changed, which is
//! asked once a second ([`Shown::follow_icons`], [`Stage::avoid`]).
//!
//! COMING BACK ([`why_back`]): the same click again, a click on an edge that was left to see, a click on an EMPTY
//! spot of the desktop ([`desktop_empty_at`]; a click on an icon is the icon's), or the user going on to a program on this monitor
//! (a window opened from the desktop, one picked in the dock or with Alt+Tab): then the others come back BEHIND that one.
//!
//! THE CLICK ON THE DESKTOP is not ours to hear: the desktop is Explorer's window. The mouse's main button is LOOKED AT while the
//! desktop is shown ([`Shown::poll`]), as the gaps look at the buttons for a drag, and a press that is released where it went down
//! counts when it went down on Explorer's icon list where no icon is, which accessibility tells (`accHitTest`, tried: 0.1 ms an
//! ask). A mouse hook was not wanted. rustyfiles' own desktop (its cover windows) is not asked: a click there does not bring the
//! windows back.
//!
//! THE SYSTEM'S OWN MINIMIZE ANIMATION would show under the pictures (each real window shrinking towards the taskbar), so it is
//! switched off for the moments the windows are minimized and restored ([`Quiet`]): for this session only, never written to the
//! user's profile, and put back when the guard is dropped. A process that is killed in that half second leaves it off until the user
//! signs out, or switches it in Windows' settings.
//!
//! WHAT IT COSTS: the windows ARE minimized while the desktop is shown (a program sees that, a video may pause), and the pictures
//! at the edges are still, not live. A window of an elevated program gives no picture and does not minimize for us: it stays.
//!
//! WHERE IT RUNS: on a thread of its own, which makes the windows here, serves their messages and paces the slide by DWM's frames.
//! Nothing here waits on the UI thread.

use std::cell::Cell;
use std::ffi::c_void;
use std::sync::{Mutex, Once};
use std::time::{Duration, Instant};

use rf_core::desktop::cover::Hwnd;
use rf_core::desktop::cover::showdesktop::{Action, Kind, State, Win, is_candidate};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWM_THUMBNAIL_PROPERTIES, DWMWA_CLOAKED, DWMWA_EXCLUDED_FROM_PEEK, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute, DwmRegisterThumbnail, DwmSetWindowAttribute, DwmUnregisterThumbnail,
    DwmUpdateThumbnailProperties,
};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, BitBlt, CombineRgn, CreateCompatibleDC, CreateDIBSection, CreateRectRgn, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC,
    GetWindowRgn, HGDIOBJ, HRGN, OffsetRgn, RGN_DIFF, RGN_ERROR, RGN_OR, ReleaseDC, SRCCOPY, SelectObject, SetRectRgn, SetWindowRgn,
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::System::Variant::{VARIANT, VT_I4, VariantClear};
use windows::Win32::UI::Accessibility::{AccessibleObjectFromWindow, IAccessible};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::WindowsAndMessaging::{
    ANIMATIONINFO, CHILDID_SELF, CreateWindowExW, DefWindowProcW, DestroyWindow, WM_NCDESTROY, DispatchMessageW, EnumWindows, FindWindowExW, GWL_EXSTYLE, GetClassNameW, GW_HWNDPREV, GW_OWNER, GetForegroundWindow, GetSystemMetrics, GetWindow,
    GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, HWND_TOP, HWND_TOPMOST, IDC_ARROW, IsIconic, IsWindow, IsWindowVisible, LoadCursorW, MSG, OBJID_CLIENT, PM_REMOVE, PeekMessageW, RegisterClassExW,
    SM_SWAPBUTTON, SPI_GETANIMATION, SPI_SETANIMATION, SW_SHOWNOACTIVATE, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SetWindowPos,
    RemovePropW, SetPropW, ShowWindow, SystemParametersInfoW, ULW_ALPHA, UpdateLayeredWindow, WM_DISPLAYCHANGE, WM_LBUTTONUP, WM_MOUSEACTIVATE, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP, WindowFromPoint,
};
use windows::core::{BOOL, Interface, PCWSTR, w};

use super::layout::{DockEdge, Rect, px};
use super::panel::cursor;
use super::system::MonitorInfo;
use crate::desktop::showdesktop::{SystemOps, WindowOps};

/// How much of a window stays inside its monitor when it has slid aside, logical px: enough to see that windows are there, and
/// less than the frame is wide, so that the windows end under the frame and not at its inner side.
pub const SLIVER: f32 = 12.0;

/// How wide the frame around the desktop is, logical px.
pub const FRAME: f32 = 20.0;

/// How long the slide takes, one way.
pub const SLIDE_MS: u64 = 300;

/// The radius of the frame's inner corners, logical px: that of a window's corners on Windows 11 (8 px, `DWMWCP_ROUND`), so that the
/// frame does not stand out against the windows around it (28 px looked much rounder than they do).
const FRAME_RADIUS: f32 = 8.0;

/// How strongly the frame's black lies over what is behind it.
const FRAME_FILL: f32 = 0.2;

/// How long the windows are given to paint under the still after they were put in their order, and how long the still then takes
/// to fade out.
const PAINT_MS: u64 = 150;
const FADE_MS: u64 = 120;

/// An edge left to see that comes nearer than this to an icon (logical px) counts as lying on it.
const ICON_MARGIN: f32 = 4.0;

/// The shortest edge left to see that an edge moved past the icons may have, in slivers ([`aside_clear_of`]): something that can
/// still be seen and clicked.
const EDGE_AT_LEAST: i32 = 8;

/// How long after a mouse button was let go the icons are read again, and how often their number is asked.
const ICONS_AFTER_CLICK: Duration = Duration::from_millis(250);
const ICONS_EVERY: Duration = Duration::from_secs(1);

/// A press that is released further than this from where it went down (device px, either way) is a drag, not a click.
const CLICK_SLACK: i32 = 4;

/// A window whose middle is this near the monitor's middle on one axis (a part of the monitor's size) does not move on that axis:
/// a maximized window, which stands a few pixels off the middle because of the dock's band, goes straight, not at a slant.
const STRAIGHT: f32 = 0.04;

/// How long the slide waits for the windows to be minimized under their pictures. One that takes longer (a program that does not
/// answer) is seen standing there when its picture leaves.
const MINIMIZE_WAIT_MS: u64 = 250;

/// How long the pictures wait at home for the windows to be back under them.
const RESTORE_WAIT_MS: u64 = 600;

/// `MA_NOACTIVATE`: the click is delivered and the window in front keeps the keyboard.
const MA_NOACTIVATE: isize = 3;

const CLASS: PCWSTR = w!("rustyfiles.DockReveal");

fn intersect(a: Rect, b: Rect) -> Option<Rect> {
    let r = Rect::new(a.left.max(b.left), a.top.max(b.top), a.right.min(b.right), a.bottom.min(b.bottom));
    (r.width() > 0 && r.height() > 0).then_some(r)
}

/// The monitor a window belongs to: the one its middle is on, else the one that shows most of it. `None` for a window on no monitor.
pub fn home(frame: Rect, monitors: &[Rect]) -> Option<usize> {
    let (cx, cy) = ((frame.left + frame.right) / 2, (frame.top + frame.bottom) / 2);
    monitors.iter().position(|m| m.contains(cx, cy)).or_else(|| {
        let area = |m: &Rect| intersect(frame, *m).map_or(0i64, |r| i64::from(r.width()) * i64::from(r.height()));
        monitors.iter().enumerate().filter(|(_, m)| area(m) > 0).max_by_key(|(_, m)| area(m)).map(|(i, _)| i)
    })
}

/// How far a window slides (dx, dy, device px) to be aside on `monitor`: along the line from the monitor's middle through the
/// window's, until `sliver` px of it are left inside on the axis it leaves by; one in the middle goes straight away from the dock's
/// `edge`. A window that is already that far out does not move. Pure.
pub fn aside(frame: Rect, monitor: Rect, sliver: i32, edge: DockEdge) -> (i32, i32) {
    let (mw, mh) = (monitor.width().max(1) as f32, monitor.height().max(1) as f32);
    let mut vx = ((frame.left + frame.right) - (monitor.left + monitor.right)) as f32 / 2.0;
    let mut vy = ((frame.top + frame.bottom) - (monitor.top + monitor.bottom)) as f32 / 2.0;
    if vx.abs() < STRAIGHT * mw {
        vx = 0.0;
    }
    if vy.abs() < STRAIGHT * mh {
        vy = 0.0;
    }
    if vx == 0.0 && vy == 0.0 {
        // (in the middle: straight away from the dock)
        match edge {
            DockEdge::Bottom => vy = -1.0,
            DockEdge::Right => vx = -1.0,
        }
    }
    slide(frame, monitor, sliver, vx, vy)
}

/// How far a window slides along (vx, vy) until only `sliver` px of it are left inside `monitor` on the axis it leaves by. Pure.
fn slide(frame: Rect, monitor: Rect, sliver: i32, vx: f32, vy: f32) -> (i32, i32) {
    // how far along each axis until only the sliver is left inside, and which axis gets there first
    let need = |v: f32, low: i32, high: i32, m_low: i32, m_high: i32| -> f32 {
        if v < 0.0 {
            (high - (m_low + sliver)).max(0) as f32 / -v
        } else if v > 0.0 {
            ((m_high - sliver) - low).max(0) as f32 / v
        } else {
            f32::INFINITY
        }
    };
    let t = need(vx, frame.left, frame.right, monitor.left, monitor.right).min(need(vy, frame.top, frame.bottom, monitor.top, monitor.bottom));
    if !t.is_finite() {
        return (0, 0);
    }
    ((vx * t).round() as i32, (vy * t).round() as i32)
}

/// [`aside`], for a desktop with `icons` (screen rectangles): an edge left to see may not come nearer than `margin` px to one of
/// them. An edge that would is moved ALONG the monitor's border, just past the icons, by the least that clears them, and keeps at
/// least [`EDGE_AT_LEAST`] slivers of length. Tried in order: the window's own way with a move of at most a quarter of the
/// border, the straight ways (to the nearer side on each axis) with the same, then the same ways with any move. Only a window that finds no clear place leaves the monitor
/// altogether, by its own way. Pure.
pub fn aside_clear_of(frame: Rect, monitor: Rect, sliver: i32, edge: DockEdge, icons: &[Rect], margin: i32) -> (i32, i32) {
    let grown: Vec<Rect> = icons.iter().map(|i| Rect::new(i.left - margin, i.top - margin, i.right + margin, i.bottom + margin)).collect();
    let clear = |r: Rect| !grown.iter().any(|g| intersect(r, *g).is_some());
    let own = aside(frame, monitor, sliver, edge);
    if left_showing(frame, own, monitor).is_none_or(clear) {
        return own;
    }
    // the ways to try: the window's own, then the straight ones to the nearer side on each axis (both sides for a window in the middle)
    let (cx, cy) = ((frame.left + frame.right) - (monitor.left + monitor.right), (frame.top + frame.bottom) - (monitor.top + monitor.bottom));
    let sides = |c: i32| if c < 0 { vec![-1.0] } else if c > 0 { vec![1.0] } else { vec![-1.0, 1.0] };
    let mut ways = vec![own];
    ways.extend(sides(cy).into_iter().map(|v| slide(frame, monitor, sliver, 0.0, v)));
    ways.extend(sides(cx).into_iter().map(|v| slide(frame, monitor, sliver, v, 0.0)));
    let least = sliver * EDGE_AT_LEAST;
    // the least move along the border that leaves this way's edge clear, if there is one within `limit`
    let clear_move = |way: (i32, i32), limit: i32| -> Option<(i32, i32)> {
        let m = moved(frame, way, 1.0);
        // which border the edge is left at decides the axis it may move along
        let along_x = m.bottom <= monitor.top + sliver || m.top >= monitor.bottom - sliver;
        let along_y = m.right <= monitor.left + sliver || m.left >= monitor.right - sliver;
        if along_x == along_y {
            return None;
        }
        let mut moves = vec![0];
        for g in &grown {
            if along_x {
                moves.extend([g.right - m.left, g.left - m.right]);
            } else {
                moves.extend([g.bottom - m.top, g.top - m.bottom]);
            }
        }
        moves.into_iter().filter(|n| n.abs() <= limit).filter_map(|n| {
            let offset = if along_x { (way.0 + n, way.1) } else { (way.0, way.1 + n) };
            let r = left_showing(frame, offset, monitor)?;
            let long = if along_x { r.width() } else { r.height() };
            (clear(r) && long >= least).then_some((n.abs(), offset))
        }).min_by_key(|(n, _)| *n).map(|(_, offset)| offset)
    };
    let quarter = |way: (i32, i32)| {
        let m = moved(frame, way, 1.0);
        if m.bottom <= monitor.top + sliver || m.top >= monitor.bottom - sliver { monitor.width() / 4 } else { monitor.height() / 4 }
    };
    ways.iter().find_map(|&w| clear_move(w, quarter(w)))
        .or_else(|| ways.iter().find_map(|&w| clear_move(w, i32::MAX / 2)))
        .unwrap_or_else(|| aside(frame, monitor, 0, edge))
}

/// Where a window's picture is when the slide has got to `progress` (0 at home, 1 aside; the caller eases).
pub fn moved(frame: Rect, offset: (i32, i32), progress: f32) -> Rect {
    let (dx, dy) = ((offset.0 as f32 * progress).round() as i32, (offset.1 as f32 * progress).round() as i32);
    Rect::new(frame.left + dx, frame.top + dy, frame.right + dx, frame.bottom + dy)
}

/// What is left to see of a window on `monitor` when it is aside: the part a click on brings the windows back by.
pub fn left_showing(frame: Rect, offset: (i32, i32), monitor: Rect) -> Option<Rect> {
    intersect(moved(frame, offset, 1.0), monitor)
}

/// How strongly (0 to 255) a picture shows on the overlay of a monitor: all the way on the window's own, fading out with the slide
/// on another one the window reaches onto (sliding along there it would show MORE of the window, on a monitor it is leaving).
pub fn opacity(at_home: bool, progress: f32) -> u8 {
    if at_home { 255 } else { (255.0 * (1.0 - progress.clamp(0.0, 1.0))).round() as u8 }
}

/// How far outside the desktop's free part the middle of pixel (x, y) lies, px, negative inside it. The free part is the monitor
/// (of `size`, the pixel counted from its top left corner) without a band of `band` px all around, its corners round by `radius`.
/// Pure.
pub fn frame_distance(x: i32, y: i32, size: (i32, i32), band: i32, radius: i32) -> f32 {
    let r = radius.max(0) as f32;
    let (cx, cy) = (size.0 as f32 / 2.0, size.1 as f32 / 2.0);
    let (hx, hy) = ((cx - band as f32 - r).max(0.0), (cy - band as f32 - r).max(0.0));
    let (qx, qy) = ((x as f32 + 0.5 - cx).abs() - hx, (y as f32 + 0.5 - cy).abs() - hy);
    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r
}

/// How strongly (0 to 1) the frame's black covers a pixel that far outside the free part ([`frame_distance`]): nothing inside, the
/// fill outside, and no line between them, blending over one pixel so that the round corners are smooth.
pub fn frame_alpha(distance: f32) -> f32 {
    FRAME_FILL * (distance + 0.5).clamp(0.0, 1.0)
}

/// Those of `icons` that an edge left to see on `monitor` could meet: on the monitor, and not wholly further than
/// `reach` px inside from its borders. Pure.
pub fn near_borders(icons: &[Rect], monitor: Rect, reach: i32) -> Vec<Rect> {
    let inner = Rect::new(monitor.left + reach, monitor.top + reach, monitor.right - reach, monitor.bottom - reach);
    let within = |i: &Rect| i.left >= inner.left && i.top >= inner.top && i.right <= inner.right && i.bottom <= inner.bottom;
    icons.iter().copied().filter(|i| intersect(*i, monitor).is_some() && !within(i)).collect()
}

/// The four rectangles (screen coordinates) that hold every pixel of the frame on `monitor`: the top and the bottom band with the
/// round corners in them, and the left and the right band between those. Pure.
pub fn frame_parts(monitor: Rect, band: i32, radius: i32) -> [Rect; 4] {
    let deep = (band + radius).min(monitor.height() / 2);
    let (top, bottom) = (monitor.top + deep, monitor.bottom - deep);
    [
        Rect::new(monitor.left, monitor.top, monitor.right, top),
        Rect::new(monitor.left, bottom, monitor.right, monitor.bottom),
        Rect::new(monitor.left, top, monitor.left + band, bottom),
        Rect::new(monitor.right - band, top, monitor.right, bottom),
    ]
}

/// Why the windows come back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Back {
    /// It was asked for (the click again, a click on the frame or on an empty spot of the desktop, the displays changed), or nothing
    /// is aside any more.
    Asked,
    /// The user went on to this program's window: the others come back behind it.
    Program(Hwnd),
}

/// Whether the windows come back by themselves now. `clicked`: the frame, an edge left to see or an empty spot of the desktop was
/// clicked; `front`: the program window in front on this monitor, if one is; `was_front`: the one that was in front when the
/// windows had gone aside (a dialog that cannot be minimized stays, and being in front then is not "going on to it");
/// `any_aside`: one of our windows is still minimized. Pure.
pub fn why_back(clicked: bool, front: Option<Hwnd>, was_front: Option<Hwnd>, any_aside: bool) -> Option<Back> {
    match front {
        Some(h) if front != was_front => Some(Back::Program(h)),
        _ if clicked || !any_aside => Some(Back::Asked),
        _ => None,
    }
}

/// A press of the mouse's main button that is being followed: where it went down, and whether that was an empty spot of the
/// desktop on our monitor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Press {
    pub at: (i32, i32),
    pub on_empty_desktop: bool,
}

/// Whether a press that was released at `up_at` was a click on the empty desktop: it went down there, and came up where it went
/// down (dragging a selection rectangle over the desktop is not a click). Pure.
pub fn desktop_click(press: Press, up_at: (i32, i32)) -> bool {
    press.on_empty_desktop && (up_at.0 - press.at.0).abs() <= CLICK_SLACK && (up_at.1 - press.at.1).abs() <= CLICK_SLACK
}

/// What DWM draws of a window, screen coordinates: the frame without the invisible resize border and the shadow, which is also what
/// a live picture of it shows. Falls back to the window's rectangle.
pub fn frame_of(hwnd: isize) -> Option<Rect> {
    let h = HWND(hwnd as *mut _);
    let mut r = RECT::default();
    // SAFETY: plain reads of a window that may be gone (then both fail)
    unsafe {
        let ok = DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut RECT as *mut _, size_of::<RECT>() as u32).is_ok();
        if !ok || r.right <= r.left || r.bottom <= r.top {
            GetWindowRect(h, &mut r).ok()?;
        }
    }
    (r.right > r.left && r.bottom > r.top).then(|| Rect::new(r.left, r.top, r.right, r.bottom))
}

/// Whether the window is minimized now (a window that is gone is not).
pub fn minimized(hwnd: isize) -> bool {
    let h = HWND(hwnd as *mut _);
    unsafe { IsWindow(Some(h)).as_bool() && IsIconic(h).as_bool() }
}

/// Serves this thread's window messages that have come in.
pub fn pump() {
    let mut msg = MSG::default();
    // SAFETY: the standard message loop of the calling thread
    unsafe {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&msg);
        }
    }
}

/// Waits until `done` says so, for `ms` at most, serving this thread's messages meanwhile. Whether it did.
pub fn wait_until(ms: u64, done: impl Fn() -> bool) -> bool {
    let until = Instant::now() + Duration::from_millis(ms);
    loop {
        if done() {
            return true;
        }
        if Instant::now() >= until {
            return false;
        }
        pump();
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Windows' "animate windows when minimizing and maximizing", off while this lives if it was on (see the module's text).
pub struct Quiet(Option<ANIMATIONINFO>);

impl Quiet {
    pub fn begin() -> Quiet {
        let mut now = ANIMATIONINFO { cbSize: size_of::<ANIMATIONINFO>() as u32, iMinAnimate: 0 };
        // SAFETY: a struct of the size it says, read and written by the system; no profile update (the last argument)
        unsafe {
            if SystemParametersInfoW(SPI_GETANIMATION, now.cbSize, Some(&mut now as *mut ANIMATIONINFO as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).is_err() || now.iMinAnimate == 0 {
                return Quiet(None);
            }
            let mut off = ANIMATIONINFO { cbSize: now.cbSize, iMinAnimate: 0 };
            if SystemParametersInfoW(SPI_SETANIMATION, off.cbSize, Some(&mut off as *mut ANIMATIONINFO as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).is_err() {
                return Quiet(None);
            }
        }
        Quiet(Some(now))
    }
}

impl Drop for Quiet {
    fn drop(&mut self) {
        if let Some(mut was) = self.0.take() {
            // SAFETY: as in `begin`
            unsafe {
                let _ = SystemParametersInfoW(SPI_SETANIMATION, was.cbSize, Some(&mut was as *mut ANIMATIONINFO as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
            }
        }
    }
}

fn class_of(h: HWND) -> String {
    let mut class = [0u16; 128];
    let n = unsafe { GetClassNameW(h, &mut class) };
    String::from_utf16_lossy(&class[..n.max(0) as usize])
}

/// The window in front, if it is a program's window that is on the screen: not the desktop or another piece of the shell, not a
/// window of this process, not a tool window. The sign that the user went on to work with something while the desktop was shown.
pub fn front_program() -> Option<isize> {
    // SAFETY: plain reads of a window that may go at any moment
    unsafe {
        let h = GetForegroundWindow();
        if h.0.is_null() || !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let key = h.0 as isize;
        if pid == GetCurrentProcessId() || super::fullscreen::is_shell_class(&class_of(h)) || crate::desktop::cover::is_cover(key) || crate::desktop::cover::is_marked_cover(key) {
            return None;
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut _, size_of::<u32>() as u32);
        if cloaked != 0 || GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0 {
            return None;
        }
        Some(key)
    }
}

/// Whether the mouse's main button is down now (the right one where the user has swapped them).
fn main_button_down() -> bool {
    // SAFETY: plain reads
    unsafe {
        let key = if GetSystemMetrics(SM_SWAPBUTTON) != 0 { VK_RBUTTON } else { VK_LBUTTON };
        GetAsyncKeyState(key.0 as i32) as u16 & 0x8000 != 0
    }
}

/// COM on the thread that asks accessibility, for as long as the thread lives.
struct ComHere(bool);

impl Drop for ComHere {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: pairs the successful CoInitializeEx of this thread
            unsafe { CoUninitialize() };
        }
    }
}

thread_local! {
    // SAFETY: an apartment for this thread, which serves its messages
    static COM: ComHere = ComHere(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok());
}

/// Explorer's desktop: the list its icons are in. None when Explorer does not show a desktop (rustyfiles' own is not asked).
fn desktop_list() -> Option<HWND> {
    unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> BOOL {
        // SAFETY: `lp` is the address of the caller's slot
        let out = unsafe { &mut *(lp.0 as *mut Option<HWND>) };
        let class = class_of(h);
        if class == "Progman" || class == "WorkerW" {
            // SAFETY: plain window searches
            let list = unsafe { FindWindowExW(Some(h), None, w!("SHELLDLL_DefView"), None).and_then(|view| FindWindowExW(Some(view), None, w!("SysListView32"), None)) };
            if let Ok(list) = list {
                *out = Some(list);
                return BOOL(0);
            }
        }
        BOOL(1)
    }
    let mut found: Option<HWND> = None;
    // SAFETY: `found` outlives the call
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut found as *mut Option<HWND> as isize));
    }
    found
}

/// The icon list as accessibility shows it.
fn accessible(list: HWND) -> Option<IAccessible> {
    COM.with(|_| ());
    let mut raw: *mut c_void = std::ptr::null_mut();
    // SAFETY: the interface asked for is the one `raw` is then taken as; it is released when it goes out of scope
    unsafe {
        if AccessibleObjectFromWindow(list, OBJID_CLIENT.0 as u32, &IAccessible::IID, &mut raw).is_err() || raw.is_null() {
            return None;
        }
        Some(IAccessible::from_raw(raw))
    }
}

/// Explorer's icon list when its icons are on show (the user can switch them off: the list is hidden then).
fn shown_icons() -> Option<IAccessible> {
    // SAFETY: a plain read
    desktop_list().filter(|&list| unsafe { IsWindowVisible(list) }.as_bool()).and_then(accessible)
}

/// How many icons Explorer's desktop has. None when it shows none, or does not answer.
pub fn desktop_icon_count() -> Option<i32> {
    // SAFETY: a COM call on an interface that is released when it goes out of scope
    unsafe { shown_icons()?.accChildCount().ok() }
}

/// The number of icons on Explorer's desktop and where each is, screen coordinates. An ask per icon (0.1 ms each, measured), so
/// not for a loop.
pub fn desktop_icons() -> (Option<i32>, Vec<Rect>) {
    let Some(list) = shown_icons() else { return (None, Vec::new()) };
    // SAFETY: COM calls on an interface that is released when it goes out of scope
    unsafe {
        let Ok(count) = list.accChildCount() else { return (None, Vec::new()) };
        let mut rects = Vec::with_capacity(count.max(0) as usize);
        for id in 1..=count {
            let (mut x, mut y, mut w, mut h) = (0, 0, 0, 0);
            if list.accLocation(&mut x, &mut y, &mut w, &mut h, &VARIANT::from(id)).is_ok() && w > 0 && h > 0 {
                rects.push(Rect::new(x, y, x + w, y + h));
            }
        }
        (Some(count), rects)
    }
}

/// Whether the screen point is an EMPTY spot of Explorer's desktop: the desktop is what is there (no window above it), and no icon
/// is. Asks the icon list through accessibility, which answers with the icon under the point or with the list itself.
pub fn desktop_empty_at(at: (i32, i32)) -> bool {
    let Some(list) = desktop_list() else { return false };
    // SAFETY: plain window reads, and COM calls on an interface that is released when it goes out of scope
    unsafe {
        if WindowFromPoint(POINT { x: at.0, y: at.1 }) != list {
            return false;
        }
        let Some(list) = accessible(list) else { return false };
        match list.accHitTest(at.0, at.1) {
            Ok(mut hit) => {
                let empty = hit.Anonymous.Anonymous.vt == VT_I4 && hit.Anonymous.Anonymous.Anonymous.lVal == CHILDID_SELF as i32;
                let _ = VariantClear(&mut hit);
                empty
            }
            Err(_) => false,
        }
    }
}

/// The gap window (`gaps.rs`) of this process that is furthest back: the windows here stand right behind it, so that the dock,
/// whose islands the gaps stand behind, stays in front of the pictures. None when there is no gap window.
fn lowest_gap() -> Option<HWND> {
    unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> BOOL {
        // SAFETY: `lp` is the address of the caller's slot
        let out = unsafe { &mut *(lp.0 as *mut Option<HWND>) };
        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(h, Some(&mut pid));
            if pid == GetCurrentProcessId() && IsWindowVisible(h).as_bool() && class_of(h) == "rustyfiles.DockGap" {
                *out = Some(h);
            }
        }
        BOOL(1)
    }
    let mut found: Option<HWND> = None;
    // SAFETY: `found` outlives the call; the windows come from the top of the z-order to the bottom, so the last one kept is the lowest
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut found as *mut Option<HWND> as isize));
    }
    found
}

/// What the visible top-level windows of this process cover (the islands with what stands out of them, a panel), each as a region
/// counted from `origin`, for the caller to free. The windows of this file are left out, and so are the gaps (`gaps.rs`): they
/// cannot be seen, and a still cut out under them showed the live pictures through the room between the islands and under the
/// dock, which go blank at the restore (seen as a blue flash of a maximized Steam window's footer).
fn own_windows(origin: (i32, i32)) -> Vec<HRGN> {
    unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> BOOL {
        // SAFETY: `lp` is the address of the caller's list and origin
        let (out, origin) = unsafe { &mut *(lp.0 as *mut (Vec<HRGN>, (i32, i32))) };
        let mut pid = 0u32;
        let mut r = RECT::default();
        // SAFETY: plain reads of a window, and a region made here and handed to the caller
        unsafe {
            GetWindowThreadProcessId(h, Some(&mut pid));
            if pid != GetCurrentProcessId() || !IsWindowVisible(h).as_bool() || matches!(class_of(h).as_str(), "rustyfiles.DockReveal" | "rustyfiles.DockGap") || GetWindowRect(h, &mut r).is_err() {
                return BOOL(1);
            }
            let region = CreateRectRgn(0, 0, 0, 0);
            // (a window without a region of its own covers its rectangle)
            if GetWindowRgn(h, region) == RGN_ERROR {
                let _ = SetRectRgn(region, 0, 0, r.right - r.left, r.bottom - r.top);
            }
            OffsetRgn(region, r.left - origin.0, r.top - origin.1);
            out.push(region);
        }
        BOOL(1)
    }
    let mut found: (Vec<HRGN>, (i32, i32)) = (Vec::new(), origin);
    // SAFETY: `found` outlives the call
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut found as *mut (Vec<HRGN>, (i32, i32)) as isize));
    }
    found.0
}

/// The windows of this file that were clicked, or under which the displays changed, until their stage asks ([`Stage::take_click`]).
static CLICKED: Mutex<Vec<isize>> = Mutex::new(Vec::new());

unsafe extern "system" fn overlay_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE),
        // (the mark `make_window` put on; a window's properties are its maker's to remove)
        WM_NCDESTROY => {
            // SAFETY: a window of this thread, being destroyed
            let _ = unsafe { RemovePropW(hwnd, NON_RUDE) };
        }
        // (an overlay is as large as its monitor was: with other displays the windows come back, where Windows then puts them)
        WM_LBUTTONUP | WM_DISPLAYCHANGE => CLICKED.lock().unwrap_or_else(|p| p.into_inner()).push(hwnd.0 as isize),
        _ => {}
    }
    // SAFETY: the default procedure, with the message as it arrived
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

/// One window that slides.
struct Piece {
    hwnd: isize,
    frame: Rect,
    /// Which monitor it belongs to (its place in the list the stage was opened with).
    home: usize,
    /// How far it slides. Changes when an icon comes under the edge that is left of it, or goes from there ([`Stage::avoid`]).
    offset: Cell<(i32, i32)>,
    /// Its pictures have been taken away (the window was brought back by hand while the others were aside).
    hidden: Cell<bool>,
}

/// One monitor's see-through window and the pictures on it: (the thumbnail, which piece).
struct Overlay {
    hwnd: isize,
    /// Which monitor (its place in the list the stage was opened with).
    index: usize,
    monitor: Rect,
    thumbs: Vec<(isize, usize)>,
}

/// The overlay, the pictures and the frame of one monitor's "show the desktop", from the moment before the windows are minimized
/// until they are back. Made, used and dropped on ONE thread, which must serve its messages ([`pump`]; the slide and the waits here
/// do).
pub struct Stage {
    overlays: Vec<Overlay>,
    /// The frame's four windows, and the part of the monitor each covers.
    frames: Vec<(isize, Rect)>,
    pieces: Vec<Piece>,
    /// What the places were worked out with, for when the icons move ([`Stage::avoid`]).
    monitors: Vec<MonitorInfo>,
    edge: DockEdge,
}

/// How far a window slides on its `monitor`, with the desktop's `icons` there ([`aside_clear_of`]).
fn place_aside(frame: Rect, monitor: &MonitorInfo, edge: DockEdge, icons: &[Rect]) -> (i32, i32) {
    aside_clear_of(frame, monitor.rect, px(SLIVER, monitor.scale()), edge, icons, px(ICON_MARGIN, monitor.scale()))
}

/// What the frame of one monitor is painted with, device px.
#[derive(Clone, Copy)]
struct FrameLook {
    monitor: Rect,
    band: i32,
    radius: i32,
}

impl FrameLook {
    fn of(m: &MonitorInfo) -> FrameLook {
        let s = m.scale();
        FrameLook { monitor: m.rect, band: px(FRAME, s), radius: px(FRAME_RADIUS, s) }
    }
}

/// How near a border of `monitor` an icon has to be for an edge left to see to meet it.
fn icon_reach(monitor: &MonitorInfo) -> i32 {
    px(SLIVER, monitor.scale()) + px(ICON_MARGIN, monitor.scale())
}

impl Stage {
    /// Pictures of `windows` (the top of the z-order first) exactly where the windows stand, for the monitor `target` of `monitors`,
    /// and its frame, not to be seen yet. A window that gives no picture (an elevated program's) or stands on no monitor has none.
    /// `icons`: the desktop's icons at the borders, which the edges keep off (THE ICONS AT THE BORDERS).
    pub fn open(windows: &[isize], monitors: &[MonitorInfo], target: usize, edge: DockEdge, icons: &[Rect]) -> Stage {
        let rects: Vec<Rect> = monitors.iter().map(|m| m.rect).collect();
        // (bottom first: DWM draws a picture registered later over one registered before)
        let pieces: Vec<Piece> = windows
            .iter()
            .rev()
            .filter_map(|&hwnd| {
                let frame = frame_of(hwnd)?;
                let i = home(frame, &rects)?;
                Some(Piece { hwnd, frame, home: i, offset: Cell::new(place_aside(frame, &monitors[i], edge, icons)), hidden: Cell::new(false) })
            })
            .collect();
        let behind = lowest_gap();
        let mut stage = Stage { overlays: Vec::new(), frames: Vec::new(), pieces, monitors: monitors.to_vec(), edge };
        for (index, &monitor) in rects.iter().enumerate() {
            // (a window that reaches onto a second monitor has a picture there too, which fades out)
            let on_it: Vec<usize> = stage.pieces.iter().enumerate().filter(|(_, p)| p.home == index || intersect(p.frame, monitor).is_some()).map(|(i, _)| i).collect();
            if on_it.is_empty() && index != target {
                continue;
            }
            let Some(hwnd) = make_window(monitor, WS_EX_NOREDIRECTIONBITMAP, behind) else { continue };
            let mut overlay = Overlay { hwnd, index, monitor, thumbs: Vec::new() };
            for i in on_it {
                // SAFETY: the destination is a window of this thread; a source that refuses (an elevated program's) has no picture
                match unsafe { DwmRegisterThumbnail(HWND(hwnd as *mut _), HWND(stage.pieces[i].hwnd as *mut _)) } {
                    Ok(thumb) => overlay.thumbs.push((thumb, i)),
                    Err(e) => log::debug!("dock reveal: no picture of {:#x}: {e}", stage.pieces[i].hwnd),
                }
            }
            stage.overlays.push(overlay);
        }
        // the frame, made after the overlays and so in front of them
        if let Some(m) = monitors.get(target) {
            let look = FrameLook::of(m);
            for part in frame_parts(m.rect, look.band, look.radius).into_iter().filter(|p| p.width() > 0 && p.height() > 0) {
                // (the pointer goes through it: see THE FRAME)
                if let Some(hwnd) = make_window(part, WS_EX_LAYERED | WS_EX_TRANSPARENT, behind) {
                    paint_frame(hwnd, part, look);
                    stage.frames.push((hwnd, part));
                }
            }
        }
        stage.place(0.0);
        // (the pictures are on the screen before the caller takes the windows away from under them)
        super::band_backdrop::wait_vsync();
        super::band_backdrop::wait_vsync();
        stage
    }

    /// The desktop's icons at the borders are `icons` now, while the windows are aside: an edge left to see that lies on one
    /// leaves, or one comes back where the icon is gone, in `ms`. Blocks until it is done.
    pub fn avoid(&self, icons: &[Rect], ms: u64) {
        let moves: Vec<((i32, i32), (i32, i32))> = self.pieces.iter().map(|p| (p.offset.get(), place_aside(p.frame, &self.monitors[p.home], self.edge, icons))).collect();
        if moves.iter().all(|(from, to)| from == to) {
            return;
        }
        let start = Instant::now();
        loop {
            let t = if ms == 0 { 1.0 } else { (start.elapsed().as_secs_f32() * 1000.0 / ms as f32).min(1.0) };
            let e = super::band_backdrop::ease_in_out_cubic(t);
            for (p, &(from, to)) in self.pieces.iter().zip(&moves) {
                let part = |a: i32, b: i32| if t >= 1.0 { b } else { a + ((b - a) as f32 * e).round() as i32 };
                p.offset.set((part(from.0, to.0), part(from.1, to.1)));
            }
            self.place(1.0);
            pump();
            super::band_backdrop::wait_vsync();
            if t >= 1.0 {
                break;
            }
        }
        // (the pointer is taken where the edges are now)
        self.settle();
    }

    /// Every picture where the slide has got to, and the frame as strong as the slide is far.
    fn place(&self, progress: f32) {
        for o in &self.overlays {
            for &(thumb, i) in &o.thumbs {
                let p = &self.pieces[i];
                let r = moved(p.frame, p.offset.get(), progress);
                let strength = opacity(p.home == o.index, progress);
                // RECTDESTINATION 0x1 | OPACITY 0x4 | VISIBLE 0x8, in the overlay's own coordinates (it has no frame)
                let props = DWM_THUMBNAIL_PROPERTIES {
                    dwFlags: 0x1 | 0x4 | 0x8,
                    rcDestination: RECT { left: r.left - o.monitor.left, top: r.top - o.monitor.top, right: r.right - o.monitor.left, bottom: r.bottom - o.monitor.top },
                    opacity: strength,
                    fVisible: (!p.hidden.get() && strength > 0).into(),
                    ..Default::default()
                };
                // SAFETY: a thumbnail this stage registered
                let _ = unsafe { DwmUpdateThumbnailProperties(thumb, &props) };
            }
        }
        let blend = whole_window_blend((255.0 * progress.clamp(0.0, 1.0)).round() as u8);
        for &(frame, _) in &self.frames {
            // SAFETY: a layered window of this thread, painted when it was made; only how strongly it shows changes
            let _ = unsafe { UpdateLayeredWindow(HWND(frame as *mut _), None, None, None, None, None, COLORREF(0), Some(&blend), ULW_ALPHA) };
        }
    }

    /// Slides the pictures from `from` to `to` (0 at home, 1 aside) in `ms`, a step per frame DWM shows. Blocks until it is done.
    pub fn slide(&self, from: f32, to: f32, ms: u64) {
        let start = Instant::now();
        loop {
            let t = if ms == 0 { 1.0 } else { (start.elapsed().as_secs_f32() * 1000.0 / ms as f32).min(1.0) };
            self.place(from + (to - from) * super::band_backdrop::ease_in_out_cubic(t));
            pump();
            super::band_backdrop::wait_vsync();
            if t >= 1.0 {
                break;
            }
        }
    }

    /// The windows are aside: the overlays take the pointer only on what is left to see of them, and let it through to the desktop
    /// everywhere else. (The frame lets it through everywhere.)
    pub fn settle(&self) {
        for o in &self.overlays {
            // SAFETY: regions made and combined here; the window owns the one it is given
            unsafe {
                let all = CreateRectRgn(0, 0, 0, 0);
                for &(_, i) in &o.thumbs {
                    let p = &self.pieces[i];
                    if p.home != o.index {
                        continue;
                    }
                    if let Some(r) = left_showing(p.frame, p.offset.get(), o.monitor) {
                        let part = CreateRectRgn(r.left - o.monitor.left, r.top - o.monitor.top, r.right - o.monitor.left, r.bottom - o.monitor.top);
                        CombineRgn(Some(all), Some(all), Some(part), RGN_OR);
                        let _ = DeleteObject(part.into());
                    }
                }
                SetWindowRgn(HWND(o.hwnd as *mut _), Some(all), false);
            }
        }
    }

    /// Before the slide home: the overlays are whole again, and a window that is on the screen already (the user brought it back
    /// by hand) has its pictures taken away, so that it is not shown twice.
    pub fn unsettle(&self) {
        for p in &self.pieces {
            if !minimized(p.hwnd) {
                p.hidden.set(true);
            }
        }
        for o in &self.overlays {
            // SAFETY: a window of this thread
            unsafe {
                SetWindowRgn(HWND(o.hwnd as *mut _), None, false);
            }
        }
    }

    /// Everything goes right behind `front` (a program's window the user went on to), so that the pictures come home behind it.
    pub fn go_behind(&self, front: isize) {
        // (each is put right behind `front`: the frame last, so that it stays in front of the overlays)
        for hwnd in self.overlays.iter().map(|o| o.hwnd).chain(self.frames.iter().map(|f| f.0)) {
            // SAFETY: a window of this thread (put after a window that is not always on top, it stops being so itself)
            let _ = unsafe { SetWindowPos(HWND(hwnd as *mut _), Some(HWND(front as *mut _)), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER) };
        }
    }

    /// A still picture of the screen as it is now, over the places the pictures stand at, right behind `behind` (the program the
    /// user went on to) or where the overlays are. For the moment the windows are restored (THE STILL, in the module's text): called
    /// when the pictures are home. None when no picture is on show or the screen could not be read.
    pub fn freeze(&self, behind: Option<isize>) -> Option<Still> {
        let on_show: Vec<Rect> = self.pieces.iter().filter(|p| !p.hidden.get()).map(|p| p.frame).collect();
        let area = on_show.iter().copied().reduce(|a, b| Rect::new(a.left.min(b.left), a.top.min(b.top), a.right.max(b.right), a.bottom.max(b.bottom)))?;
        // (the last step of the slide is on the screen)
        super::band_backdrop::wait_vsync();
        super::band_backdrop::wait_vsync();
        let behind = behind.map(|h| HWND(h as *mut _)).or_else(lowest_gap);
        Still::take(area, &on_show, behind)
    }

    /// Whether `hwnd` is one of this stage's windows.
    fn owns(&self, hwnd: isize) -> bool {
        self.frames.iter().any(|f| f.0 == hwnd) || self.overlays.iter().any(|o| o.hwnd == hwnd)
    }

    /// The frame or an edge that was left to see has been clicked since the last ask (or the displays changed).
    pub fn take_click(&self) -> bool {
        let mut clicked = CLICKED.lock().unwrap_or_else(|p| p.into_inner());
        let before = clicked.len();
        clicked.retain(|&h| !self.owns(h));
        clicked.len() != before
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        for o in &self.overlays {
            for &(thumb, _) in &o.thumbs {
                // SAFETY: registered by this stage
                let _ = unsafe { DwmUnregisterThumbnail(thumb) };
            }
        }
        for hwnd in self.overlays.iter().map(|o| o.hwnd).chain(self.frames.iter().map(|f| f.0)) {
            // SAFETY: a window of this thread
            let _ = unsafe { DestroyWindow(HWND(hwnd as *mut _)) };
        }
        pump();
        self.take_click();
    }
}

/// The property that tells Explorer's taskbar a window is not a full-screen program.
const NON_RUDE: PCWSTR = w!("NonRudeHWND");

/// A window of this file over `rect`, shown without being activated and put right behind `behind`: with `WS_EX_NOREDIRECTIONBITMAP`
/// a see-through one that only holds the pictures DWM puts there, with `WS_EX_LAYERED` one that is painted ([`paint_frame`]).
fn make_window(rect: Rect, kind: windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE, behind: Option<HWND>) -> Option<isize> {
    static CLASS_ONCE: Once = Once::new();
    // SAFETY: standard window-class registration and window creation, on a thread that serves its messages
    unsafe {
        let hinst = GetModuleHandleW(None).ok()?;
        CLASS_ONCE.call_once(|| {
            let wc = WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, lpfnWndProc: Some(overlay_proc), hInstance: hinst.into(), lpszClassName: CLASS, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
            RegisterClassExW(&wc);
        });
        let ex = kind | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let h = match CreateWindowExW(ex, CLASS, w!(""), WS_POPUP, rect.left, rect.top, rect.width(), rect.height(), None, None, Some(hinst.into()), None) {
            Ok(h) => h,
            Err(e) => {
                log::warn!("dock reveal: a window could not be made: {e}");
                return None;
            }
        };
        let on: u32 = 1;
        let _ = DwmSetWindowAttribute(h, DWMWA_EXCLUDED_FROM_PEEK, &on as *const u32 as *const _, size_of::<u32>() as u32);
        // before it is shown: an overlay is as large as its monitor, and Explorer would take it for a full-screen program and show
        // its hidden taskbar (module header, "NOT A FULL-SCREEN PROGRAM")
        let _ = SetPropW(h, NON_RUDE, Some(windows::Win32::Foundation::HANDLE(1 as *mut _)));
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        let _ = SetWindowPos(h, Some(behind.unwrap_or(HWND_TOPMOST)), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
        Some(h.0 as isize)
    }
}

/// A still picture of a part of the screen, shown in front of what it was taken of and let through by the pointer ([`Stage::freeze`]).
pub struct Still(isize);

impl Still {
    /// Reads the screen over `area` and shows it there, only where `shape` (screen rectangles) is and no window of this process
    /// stands: the dock is glass, and a picture of the dock behind the dock would be seen through it.
    fn take(area: Rect, shape: &[Rect], behind: Option<HWND>) -> Option<Still> {
        let (w, h) = (area.width(), area.height());
        if w <= 0 || h <= 0 {
            return None;
        }
        // SAFETY: DCs, a DIB section and regions made, used and freed here; `bits` holds exactly w * h 32-bit pixels
        unsafe {
            let screen = GetDC(None);
            let dc = CreateCompatibleDC(Some(screen));
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
                ..Default::default()
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let mut made = None;
            if let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
                let old = SelectObject(dc, HGDIOBJ(bitmap.0));
                if !bits.is_null() && BitBlt(dc, 0, 0, w, h, Some(screen), area.left, area.top, SRCCOPY).is_ok() {
                    // (what was read has no alpha: all of it is to be seen)
                    for pixel in std::slice::from_raw_parts_mut(bits.cast::<u32>(), (w * h) as usize) {
                        *pixel |= 0xFF00_0000;
                    }
                    if let Some(hwnd) = make_window(area, WS_EX_LAYERED | WS_EX_TRANSPARENT, behind) {
                        let region = CreateRectRgn(0, 0, 0, 0);
                        for r in shape {
                            let part = CreateRectRgn(r.left - area.left, r.top - area.top, r.right - area.left, r.bottom - area.top);
                            CombineRgn(Some(region), Some(region), Some(part), RGN_OR);
                            let _ = DeleteObject(part.into());
                        }
                        for own in own_windows((area.left, area.top)) {
                            CombineRgn(Some(region), Some(region), Some(own), RGN_DIFF);
                            let _ = DeleteObject(own.into());
                        }
                        SetWindowRgn(HWND(hwnd as *mut _), Some(region), false);
                        let (at, size, from) = (POINT { x: area.left, y: area.top }, SIZE { cx: w, cy: h }, POINT::default());
                        let _ = UpdateLayeredWindow(HWND(hwnd as *mut _), None, Some(&at), Some(&size), Some(dc), Some(&from), COLORREF(0), Some(&whole_window_blend(255)), ULW_ALPHA);
                        made = Some(Still(hwnd));
                    }
                }
                let _ = SelectObject(dc, old);
                let _ = DeleteObject(HGDIOBJ(bitmap.0));
            }
            let _ = DeleteDC(dc);
            ReleaseDC(None, screen);
            made
        }
    }

    /// Fades out over `ms` (0: at once) and goes. Blocks until it is gone.
    pub fn fade_out(self, ms: u64) {
        let start = Instant::now();
        while ms > 0 {
            let t = (start.elapsed().as_secs_f32() * 1000.0 / ms as f32).min(1.0);
            let blend = whole_window_blend((255.0 * (1.0 - t)).round() as u8);
            // SAFETY: a layered window of this thread; only how strongly it shows changes
            let _ = unsafe { UpdateLayeredWindow(HWND(self.0 as *mut _), None, None, None, None, None, COLORREF(0), Some(&blend), ULW_ALPHA) };
            pump();
            super::band_backdrop::wait_vsync();
            if t >= 1.0 {
                break;
            }
        }
    }
}

impl Drop for Still {
    fn drop(&mut self) {
        // SAFETY: a window of this thread
        let _ = unsafe { DestroyWindow(HWND(self.0 as *mut _)) };
        pump();
    }
}

/// A layered window's picture shown at `strength` (0 to 255) of its own per-pixel alpha.
fn whole_window_blend(strength: u8) -> BLENDFUNCTION {
    BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: strength, AlphaFormat: AC_SRC_ALPHA as u8 }
}

/// The frame's pixels for `part` of the monitor (screen coordinates), row by row: black, which premultiplied is its alpha alone,
fn frame_pixels(part: Rect, look: FrameLook) -> Vec<u32> {
    let FrameLook { monitor, band, radius } = look;
    let size = (monitor.width(), monitor.height());
    let alpha = |x: i32, y: i32| frame_alpha(frame_distance(x - monitor.left, y - monitor.top, size, band, radius));
    let mut out = Vec::with_capacity((part.width().max(0) * part.height().max(0)) as usize);
    for y in part.top..part.bottom {
        for x in part.left..part.right {
            out.push(((alpha(x, y) * 255.0).round() as u32) << 24);
        }
    }
    out
}

/// Paints one of the frame's windows, not to be seen yet (the slide brings it in, [`Stage::place`]).
fn paint_frame(hwnd: isize, part: Rect, look: FrameLook) {
    let pixels = frame_pixels(part, look);
    if pixels.is_empty() {
        return;
    }
    // SAFETY: a memory DC and a DIB section made, used and freed here; `bits` holds exactly `pixels.len()` 32-bit pixels
    unsafe {
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return;
        }
        let info = BITMAPINFO {
            // (a negative height: the rows run from the top)
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: part.width(), biHeight: -part.height(), biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        if let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
            if !bits.is_null() {
                std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast::<u32>(), pixels.len());
                let old = SelectObject(dc, HGDIOBJ(bitmap.0));
                let (at, size, from) = (POINT { x: part.left, y: part.top }, SIZE { cx: part.width(), cy: part.height() }, POINT::default());
                let _ = UpdateLayeredWindow(HWND(hwnd as *mut _), None, Some(&at), Some(&size), Some(dc), Some(&from), COLORREF(0), Some(&whole_window_blend(0)), ULW_ALPHA);
                let _ = SelectObject(dc, old);
            }
            let _ = DeleteObject(HGDIOBJ(bitmap.0));
        }
        let _ = DeleteDC(dc);
    }
}

/// How long the windows are put in their order is waited for, each: a window that is not there by then (its program does not
/// answer) is passed over, and the next one goes under the one before it.
const ORDER_WAIT_MS: u64 = 100;

/// Whether `w` stands right under `above` in the z-order, or (`None`) first of the windows that are not always on top. Windows that
/// are not seen (hidden or cloaked) are passed over on the way up, and so are those `w` owns, which the system keeps right above it: between two
/// program windows there are often hidden ones (a browser has several), and the window right above was hardly ever the one asked for.
fn stands_under(w: HWND, above: Option<HWND>) -> bool {
    // SAFETY: plain reads of windows that may be gone
    unsafe {
        let mut prev = GetWindow(w, GW_HWNDPREV).unwrap_or_default();
        while !prev.0.is_null() && Some(prev) != above && (!IsWindowVisible(prev).as_bool() || cloaked(prev) || owned_by(prev, w)) {
            prev = GetWindow(prev, GW_HWNDPREV).unwrap_or_default();
        }
        match above {
            Some(a) => prev == a,
            None => prev.0.is_null() || GetWindowLongPtrW(prev, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0,
        }
    }
}

/// Whether the shell keeps the window out of sight (another virtual desktop, a suspended app): it is visible all the same.
fn cloaked(h: HWND) -> bool {
    let mut cloaked = 0u32;
    // SAFETY: a plain read into a value of the size given
    let _ = unsafe { DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut _, size_of::<u32>() as u32) };
    cloaked != 0
}

/// Whether `owner` owns `h`, directly or through windows in between.
fn owned_by(h: HWND, owner: HWND) -> bool {
    let mut at = h;
    for _ in 0..8 {
        // SAFETY: a plain read
        match unsafe { GetWindow(at, GW_OWNER) } {
            Ok(o) if !o.0.is_null() => {
                if o == owner {
                    return true;
                }
                at = o;
            }
            _ => return false,
        }
    }
    false
}

/// Puts `top_to_bottom` in that order, the first right under `above` (`None`: on top of the windows that are not always on top,
/// which Windows does only for a process that is in front),
/// ONE WINDOW AT A TIME: each is asked without waiting on its program (`SWP_ASYNCWINDOWPOS`, a window that does not answer holds
/// nothing up) and the next is asked once it stands there, for [`ORDER_WAIT_MS`] at most. Why: asked all at once, each window's
/// own thread moved it when it got to it, and a window put under one that had not moved yet went under that one's OLD place, so
/// the windows came back in a mixed order. Returns the windows that are in their place.
fn order_settled(above: Option<Hwnd>, top_to_bottom: &[Hwnd]) -> Vec<Hwnd> {
    let mut under = above.map(|h| HWND(h as *mut _));
    let mut placed = Vec::with_capacity(top_to_bottom.len());
    for &h in top_to_bottom.iter().filter(|&&h| Some(h) != above && crate::window::exists(h)) {
        let w = HWND(h as *mut _);
        // SAFETY: a plain window call on a handle that was just checked
        let _ = unsafe { SetWindowPos(w, Some(under.unwrap_or(HWND_TOP)), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS) };
        // (looked at every millisecond: a program that answers has moved its window within one or two, and each look waits for the next)
        let until = Instant::now() + Duration::from_millis(ORDER_WAIT_MS);
        while !stands_under(w, under) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(1));
        }
        if stands_under(w, under) {
            under = Some(w);
            placed.push(h);
        } else {
            log::info!("dock reveal: {h:#x} did not take its place in time");
        }
    }
    placed
}

/// The windows of `list` in the order they stand in now, the top first: what [`order_settled`] left, for the log.
fn standing_order(list: &[Hwnd]) -> Vec<Hwnd> {
    crate::desktop::cover::visible_order().into_iter().filter(|h| list.contains(h)).collect()
}

/// One monitor's desktop is shown: its windows are aside. From [`Shown::show`] until [`Shown::back`], all on the thread that called
/// `show`.
pub struct Shown {
    stage: Stage,
    /// This monitor held for the thin dock until the windows are back ([`holds`]); let go when `back` is done.
    held: Held,
    state: State,
    /// Every monitor as it was when the windows went, and which of them this is about.
    monitors: Vec<Rect>,
    target: usize,
    /// The program window that was in front on this monitor when the windows had gone aside, if one stayed (see [`why_back`]).
    was_front: Option<Hwnd>,
    /// The main button at the last look, and the press that is being followed (THE CLICK ON THE DESKTOP, in the module's text).
    was_down: bool,
    press: Option<Press>,
    /// The desktop's icons (THE ICONS AT THE BORDERS, in the module's text): this monitor, those at its borders and how many the
    /// desktop has, when they are looked at next, and how many of the next looks read them all (a button was let go).
    info: MonitorInfo,
    icons: Vec<Rect>,
    icon_count: Option<i32>,
    icons_at: Instant,
    icons_reads: u8,
    /// How long the slide takes, as it was asked for.
    ms: u64,
}

/// How many icons the desktop has, and those of them an edge left to see on `monitor` could meet.
fn icons_at_borders(monitor: &MonitorInfo) -> (Option<i32>, Vec<Rect>) {
    let (count, all) = desktop_icons();
    (count, near_borders(&all, monitor.rect, icon_reach(monitor)))
}

/// Where a held monitor's windows are, for the thin dock ([`holds`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    /// Going aside or aside: the desktop is shown, the dock is full.
    Away,
    /// The pictures are on their way home: the dock is as it was before.
    Coming,
}

/// The monitors (their rectangles) whose windows are aside now, and where they are ([`holds`]).
static HELD: Mutex<Vec<(Rect, Hold)>> = Mutex::new(Vec::new());
/// Told whenever a hold starts, changes or ends ([`on_hold_changed`]).
static ON_HOLD: Mutex<Option<fn()>> = Mutex::new(None);

/// `changed` is called (on the feature's own thread) whenever a monitor's [`Hold`] starts, changes or ends.
pub fn on_hold_changed(changed: fn()) {
    *ON_HOLD.lock().unwrap_or_else(|p| p.into_inner()) = Some(changed);
}

fn hold_changed() {
    let changed = *ON_HOLD.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(changed) = changed {
        changed();
    }
}

/// One monitor held while it lives.
struct Held(Rect);

impl Held {
    fn new(monitor: Rect) -> Held {
        HELD.lock().unwrap_or_else(|p| p.into_inner()).push((monitor, Hold::Away));
        hold_changed();
        Held(monitor)
    }

    /// The pictures start home.
    fn coming(&self) {
        if let Some(one) = HELD.lock().unwrap_or_else(|p| p.into_inner()).iter_mut().find(|(r, _)| *r == self.0) {
            one.1 = Hold::Coming;
        }
        hold_changed();
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        {
            let mut held = HELD.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(i) = held.iter().position(|(r, _)| *r == self.0) {
                held.remove(i);
            }
        }
        hold_changed();
    }
}

/// Where the windows of this monitor (`HMONITOR`) are, if "show the desktop" holds it: from the moment before they are minimized
/// until they are back in their places (module's text, "THE THIN DOCK"). `None`: not held, the windows are what they seem. Any thread.
pub fn holds(monitor: isize) -> Option<Hold> {
    if HELD.lock().unwrap_or_else(|p| p.into_inner()).is_empty() {
        return None;
    }
    let mut mi = windows::Win32::Graphics::Gdi::MONITORINFO { cbSize: size_of::<windows::Win32::Graphics::Gdi::MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: a plain read into a struct of the size it says
    if !unsafe { windows::Win32::Graphics::Gdi::GetMonitorInfoW(windows::Win32::Graphics::Gdi::HMONITOR(monitor as *mut _), &mut mi) }.as_bool() {
        return None;
    }
    let r = mi.rcMonitor;
    let at = Rect::new(r.left, r.top, r.right, r.bottom);
    HELD.lock().unwrap_or_else(|p| p.into_inner()).iter().find(|(m, _)| *m == at).map(|&(_, hold)| hold)
}

impl Shown {
    /// The windows of the monitor that has the screen point `at` go aside: pictures of them, the windows minimized under the
    /// pictures, and the pictures slide for `ms` (0: at once). `None` when that monitor has no window to move.
    pub fn show(edge: DockEdge, ms: u64, at: (i32, i32)) -> Option<Shown> {
        let ops = SystemOps;
        let infos: Vec<MonitorInfo> = super::monitors::displays().into_iter().map(|d| d.info).collect();
        let monitors: Vec<Rect> = infos.iter().map(|m| m.rect).collect();
        let target = monitors.iter().position(|m| m.contains(at.0, at.1))?;
        let here: Vec<Win> = ops.z_order().into_iter().filter(|w| is_candidate(w, Kind::ShowDesktop) && frame_of(w.hwnd).and_then(|f| home(f, &monitors)) == Some(target)).collect();
        let mut state = State::default();
        // (Minimize All's bookkeeping, not Show Desktop's: that one raises our own desktop on EVERY monitor)
        let Action::Minimize { windows, .. } = state.minimize(Kind::MinimizeAll, &here) else { return None };
        let info = infos[target];
        // (first: the dock starts growing while the pictures are made; told while the windows are being minimized it went full in
        // one frame, its own thread busy with every window's news)
        let held = Held::new(info.rect);
        let (icon_count, icons) = icons_at_borders(&info);
        let stage = Stage::open(&windows, &infos, target, edge, &icons);
        {
            let _quiet = Quiet::begin();
            for &h in &windows {
                ops.minimize(h);
            }
            wait_until(MINIMIZE_WAIT_MS, || windows.iter().all(|&h| !crate::window::exists(h) || minimized(h)));
            stage.slide(0.0, 1.0, ms);
        }
        stage.settle();
        log::info!("dock reveal: {} windows aside on monitor {target}", windows.len());
        let mut shown = Shown { stage, held, state, monitors, target, was_front: None, was_down: main_button_down(), press: None, info, icons, icon_count, icons_at: Instant::now() + ICONS_EVERY, icons_reads: 0, ms };
        shown.was_front = shown.front_here();
        Some(shown)
    }

    /// The monitor whose desktop is shown.
    pub fn monitor(&self) -> Rect {
        self.monitors[self.target]
    }

    /// The program window in front, if it is on this monitor.
    fn front_here(&self) -> Option<Hwnd> {
        front_program().filter(|&h| frame_of(h).and_then(|f| home(f, &self.monitors)) == Some(self.target))
    }

    /// Looks at the main button: whether a click on an empty spot of this monitor's desktop has just ended.
    fn desktop_clicked(&mut self) -> bool {
        let down = main_button_down();
        let mut clicked = false;
        if down && !self.was_down {
            let monitor = self.monitor();
            self.press = cursor().map(|at| Press { at, on_empty_desktop: monitor.contains(at.0, at.1) && desktop_empty_at(at) });
        } else if !down && let Some(press) = self.press.take() {
            clicked = cursor().is_some_and(|at| desktop_click(press, at));
            // (an icon may have been dragged, from any monitor: Explorer puts it down after this, so twice)
            self.icons_reads = 2;
            self.icons_at = Instant::now() + ICONS_AFTER_CLICK;
        }
        self.was_down = down;
        clicked
    }

    /// When it is time, looks whether the desktop's icons at this monitor's borders are where they were, and has the edges keep off
    /// them where they are not. All of them are read after a mouse button was let go and when their number changed;
    /// else only the number is asked.
    fn follow_icons(&mut self) {
        let now = Instant::now();
        if now < self.icons_at {
            return;
        }
        self.icons_at = now + ICONS_EVERY;
        let read = self.icons_reads > 0;
        self.icons_reads = self.icons_reads.saturating_sub(1);
        if !read && desktop_icon_count() == self.icon_count {
            return;
        }
        let (count, icons) = icons_at_borders(&self.info);
        self.icon_count = count;
        if icons != self.icons {
            self.stage.avoid(&icons, self.ms / 2);
            self.icons = icons;
        }
    }

    /// Serves the windows' messages and says whether this monitor's windows are to come back now ([`why_back`]). Called many times
    /// a second while the desktop is shown: a click that is shorter than the time between two looks is not seen.
    pub fn poll(&mut self) -> Option<Back> {
        pump();
        let front = self.front_here();
        let any_aside = self.state.remembered().iter().any(|&h| minimized(h));
        let clicked = self.stage.take_click() | self.desktop_clicked();
        let why = why_back(clicked, front, self.was_front, any_aside);
        if why.is_none() {
            self.follow_icons();
        }
        if front.is_none() {
            // (the user is on the desktop: a click on the window that stayed is going on to it)
            self.was_front = None;
        }
        why
    }

    /// The windows come back: the pictures slide home for `ms`, the windows are restored under them in the order they had, and the
    /// pictures go.
    pub fn back(self, why: Back, ms: u64) {
        let Shown { stage, held, mut state, target, .. } = self;
        let ops = SystemOps;
        let now = ops.now(state.remembered());
        let Action::Restore { windows, .. } = state.undo(&now) else { return };
        let front = match why {
            Back::Program(front) => Some(front),
            Back::Asked => None,
        };
        if let Some(front) = front {
            stage.go_behind(front);
        }
        // (the dock goes back to what it was with the slide home, not after it: module's text, "THE THIN DOCK")
        held.coming();
        stage.unsettle();
        stage.slide(1.0, 0.0, ms);
        // (the windows' live pictures blink when the windows are restored: a still of the screen stands over them meanwhile)
        let still = stage.freeze(front);
        {
            let _quiet = Quiet::begin();
            for &h in &windows {
                ops.restore(h);
            }
            wait_until(RESTORE_WAIT_MS, || windows.iter().all(|&h| !minimized(h)));
        }
        // (restored from the bottom up: the order they had is that list read backwards)
        let top_to_bottom: Vec<Hwnd> = windows.iter().rev().copied().collect();
        let placed = match front {
            Some(front) => order_settled(Some(front), &top_to_bottom),
            None => match top_to_bottom.iter().copied().find(|&h| crate::window::exists(h)) {
                // The one on top is made the window in front first, as it was, and the others go under it. Not "put it on top":
                // Windows ignores that from a process that is not in front, and after a click on the desktop Explorer is (measured:
                // the window stayed where it was, and the others were put under it there). Being made the window in front is
                // what switching to a window does, and the switcher's way gets there when the plain call is refused.
                Some(top) => {
                    crate::switcher::activate::activate(&mut crate::switcher::activate::Win32Ops, top);
                    let mut placed = vec![top];
                    placed.extend(order_settled(Some(top), &top_to_bottom));
                    placed
                }
                None => Vec::new(),
            },
        };
        // (what the order came out as: it was not always the one asked for, see `order_settled`)
        let standing = standing_order(&placed);
        if standing != placed {
            log::warn!("dock reveal: the windows came back in another order: asked {placed:x?}, standing {standing:x?}");
        }
        // (the order is set without waiting for the windows, and each has to paint itself)
        wait_until(PAINT_MS, || false);
        drop(stage);
        if let Some(still) = still {
            still.fade_out(if ms == 0 { 0 } else { FADE_MS });
        }
        log::info!("dock reveal: {} windows back on monitor {target}", windows.len());
        // (the windows stand where they stood: the thin dock may look at them again, and finds what it had)
        drop(held);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MON: Rect = Rect::new(0, 0, 2560, 1440);
    const LEFT_MON: Rect = Rect::new(-2560, 0, 0, 1440);
    const S: i32 = 12;
    const LOOK: FrameLook = FrameLook { monitor: MON, band: 28, radius: 14 };
    /// The first cell of the desktop's first column, as Explorer answered for it on a 1440p monitor at 100 %.
    const FIRST_ICON: Rect = Rect::new(0, 5, 74, 59);

    #[test]
    fn a_window_goes_to_the_side_it_stands_on_and_leaves_a_sliver() {
        // snapped to the left half, and to the right half: each goes straight to its side
        let left = Rect::new(0, 0, 1280, 1384);
        assert_eq!(aside(left, MON, S, DockEdge::Bottom), (-(1280 - S), 0));
        assert_eq!(left_showing(left, aside(left, MON, S, DockEdge::Bottom), MON), Some(Rect::new(0, 0, S, 1384)));
        let right = Rect::new(1280, 0, 2560, 1384);
        assert_eq!(aside(right, MON, S, DockEdge::Bottom), (1280 - S, 0));
        assert_eq!(left_showing(right, aside(right, MON, S, DockEdge::Bottom), MON), Some(Rect::new(2560 - S, 0, 2560, 1384)));
    }

    #[test]
    fn a_window_in_the_middle_goes_straight_away_from_the_dock() {
        // maximized above the dock's band: its middle is 28 px above the monitor's, which is "in the middle"
        let maximized = Rect::new(0, 0, 2560, 1384);
        assert_eq!(aside(maximized, MON, S, DockEdge::Bottom), (0, -(1384 - S)));
        // a dialog right in the middle
        let dialog = Rect::new(1080, 520, 1480, 920);
        assert_eq!(aside(dialog, MON, S, DockEdge::Bottom), (0, -(920 - S)));
        // with the dock on the right edge it goes left
        assert_eq!(aside(dialog, MON, S, DockEdge::Right), (-(1480 - S), 0));
    }

    #[test]
    fn a_window_low_down_goes_down_behind_the_dock() {
        // low in the middle: straight down, its edge left at the bottom border, behind the dock
        let low_middle = Rect::new(1000, 900, 1560, 1300);
        assert_eq!(aside(low_middle, MON, S, DockEdge::Bottom), (0, 1440 - S - 900));
        assert_eq!(left_showing(low_middle, aside(low_middle, MON, S, DockEdge::Bottom), MON), Some(Rect::new(1000, 1440 - S, 1560, 1440)));
        // low on the left: at a slant, down and to the left
        let (dx, dy) = aside(Rect::new(100, 900, 700, 1300), MON, S, DockEdge::Bottom);
        assert!(dx < 0 && dy > 0, "{dx} {dy}");
        // the dock on the right: a window on the right goes right as well
        let (dx, _) = aside(Rect::new(1900, 100, 2500, 500), MON, S, DockEdge::Right);
        assert!(dx > 0, "{dx}");
        // in the middle: still straight away from the dock
        let maximized = Rect::new(0, 0, 2560, 1384);
        assert_eq!(aside(maximized, MON, S, DockEdge::Bottom), (0, -(1384 - S)));
    }

    #[test]
    fn a_window_in_a_corner_goes_at_a_slant_and_leaves_by_the_border_it_reaches_first() {
        let top_left = Rect::new(60, 40, 660, 440);
        let (dx, dy) = aside(top_left, MON, S, DockEdge::Bottom);
        assert!(dx < 0 && dy < 0, "{dx} {dy}");
        let end = moved(top_left, (dx, dy), 1.0);
        // along its line it is at the left border first: a sliver is left there, and it is still well inside from the top
        assert_eq!(end.right, S);
        assert!(end.bottom > S, "still inside on the other axis: {end:?}");
        assert!(left_showing(top_left, (dx, dy), MON).is_some());
    }

    #[test]
    fn a_window_that_is_out_already_stays() {
        let out = Rect::new(-500, 100, 10, 500);
        assert_eq!(aside(out, MON, S, DockEdge::Bottom), (0, 0));
    }

    #[test]
    fn the_picture_moves_from_home_to_aside() {
        let w = Rect::new(100, 100, 500, 400);
        assert_eq!(moved(w, (-472, 0), 0.0), w);
        assert_eq!(moved(w, (-472, 0), 1.0), Rect::new(-372, 100, 28, 400));
        assert_eq!(moved(w, (-472, 0), 0.5), Rect::new(-136, 100, 264, 400));
    }

    #[test]
    fn a_window_belongs_to_the_monitor_its_middle_is_on() {
        let two = [MON, LEFT_MON];
        assert_eq!(home(Rect::new(100, 100, 500, 400), &two), Some(0));
        assert_eq!(home(Rect::new(-900, 100, -100, 400), &two), Some(1));
        // across the border: the middle decides
        assert_eq!(home(Rect::new(-100, 100, 700, 400), &two), Some(0));
        assert_eq!(home(Rect::new(-700, 100, 100, 400), &two), Some(1));
        // the middle on no monitor (above both), a part on one
        assert_eq!(home(Rect::new(100, -900, 500, 100), &two), Some(0));
        assert_eq!(home(Rect::new(5000, 5000, 5400, 5300), &two), None);
    }

    #[test]
    fn on_the_left_monitor_a_window_by_the_shared_border_stays_on_its_monitor() {
        // right half of the LEFT monitor: it goes right, to the border the two monitors share, and what is left is on the left monitor
        let w = Rect::new(-1280, 0, 0, 1384);
        let off = aside(w, LEFT_MON, S, DockEdge::Bottom);
        assert_eq!(off, (1280 - S, 0));
        assert_eq!(left_showing(w, off, LEFT_MON), Some(Rect::new(-S, 0, 0, 1384)));
        assert!(intersect(w, MON).is_none());
    }

    #[test]
    fn what_another_monitor_shows_of_a_window_fades_out() {
        assert_eq!(opacity(true, 0.0), 255);
        assert_eq!(opacity(true, 1.0), 255);
        assert_eq!(opacity(false, 0.0), 255);
        assert_eq!(opacity(false, 1.0), 0);
        assert!(opacity(false, 0.5) > 100 && opacity(false, 0.5) < 150);
    }

    #[test]
    fn the_windows_come_back_when_asked_or_when_the_user_goes_on_to_a_program() {
        // nothing happened
        assert_eq!(why_back(false, None, None, true), None);
        // a click on the frame, an edge or the empty desktop
        assert_eq!(why_back(true, None, None, true), Some(Back::Asked));
        // a program came to the front: the others come back behind it, a click or not
        assert_eq!(why_back(false, Some(7), None, true), Some(Back::Program(7)));
        assert_eq!(why_back(true, Some(7), None, true), Some(Back::Program(7)));
        // a dialog that stayed in front since the windows went is not "going on"
        assert_eq!(why_back(false, Some(7), Some(7), true), None);
        assert_eq!(why_back(false, Some(8), Some(7), true), Some(Back::Program(8)));
        // every window was brought back by hand: nothing is aside
        assert_eq!(why_back(false, None, None, false), Some(Back::Asked));
    }

    #[test]
    fn a_click_on_the_empty_desktop_is_a_press_and_a_release_in_one_place() {
        let on_desktop = Press { at: (500, 400), on_empty_desktop: true };
        assert!(desktop_click(on_desktop, (500, 400)));
        assert!(desktop_click(on_desktop, (503, 397)), "a hand that trembles");
        // a selection rectangle dragged over the desktop
        assert!(!desktop_click(on_desktop, (560, 400)));
        assert!(!desktop_click(on_desktop, (500, 410)));
        // a press on an icon, a window or another monitor, wherever it is released
        assert!(!desktop_click(Press { at: (500, 400), on_empty_desktop: false }, (500, 400)));
    }

    #[test]
    fn the_frame_is_a_band_around_the_monitor_with_round_inner_corners() {
        let size = (2560, 1440);
        let (band, radius) = (28, 14);
        let alpha = |x: i32, y: i32| frame_alpha(frame_distance(x, y, size, band, radius));
        // the band itself, on every side
        for (x, y) in [(5, 700), (2554, 700), (1280, 5), (1280, 1434), (3, 3), (2556, 1436)] {
            assert!((alpha(x, y) - FRAME_FILL).abs() < 0.001, "({x}, {y}): {}", alpha(x, y));
        }
        // the desktop inside it is untouched, right up to the band
        for (x, y) in [(1280, 720), (28, 700), (2531, 700), (1280, 28), (1280, 1411), (60, 60)] {
            assert_eq!(alpha(x, y), 0.0, "({x}, {y})");
        }
        // no line along its inner side: the last pixel of the band is as the rest of it
        for (x, y) in [(27, 700), (2532, 700), (1280, 27), (1280, 1412)] {
            assert!((alpha(x, y) - FRAME_FILL).abs() < 0.001, "({x}, {y}): {}", alpha(x, y));
        }
        // the inner corner is round: the pixel in the square corner of the free part belongs to the frame
        assert!((alpha(28, 28) - FRAME_FILL).abs() < 0.001, "{}", alpha(28, 28));
        assert!((alpha(2531, 1411) - FRAME_FILL).abs() < 0.001);
        // ... and across the arc the frame ends over one pixel, never stronger than the fill
        let across: Vec<f32> = (28..42).map(|i| alpha(i, i)).collect();
        assert!(across.iter().all(|a| (0.0..=FRAME_FILL + 0.001).contains(a)), "{across:?}");
        assert!(across.windows(2).all(|p| p[1] <= p[0]), "{across:?}");
        assert!(across.iter().filter(|a| **a > 0.001 && **a < FRAME_FILL - 0.001).count() <= 2, "{across:?}");
    }

    #[test]
    fn the_four_parts_hold_every_pixel_of_the_frame_and_do_not_overlap() {
        for monitor in [MON, LEFT_MON, Rect::new(0, 0, 1920, 1080)] {
            let (band, radius) = (28, 14);
            let parts = frame_parts(monitor, band, radius);
            let size = (monitor.width(), monitor.height());
            for y in (monitor.top..monitor.bottom).step_by(3) {
                for x in (monitor.left..monitor.right).step_by(7).chain(monitor.left..monitor.left + 60).chain(monitor.right - 60..monitor.right) {
                    let inside = parts.iter().filter(|p| p.contains(x, y)).count();
                    assert!(inside <= 1, "({x}, {y}) is in {inside} parts");
                    if inside == 0 {
                        assert_eq!(frame_alpha(frame_distance(x - monitor.left, y - monitor.top, size, band, radius)), 0.0, "({x}, {y}) is drawn by no part");
                    }
                }
            }
        }
    }

    #[test]
    fn the_frames_pixels_are_black_at_the_frames_alpha() {
        let part = frame_parts(MON, 28, 14)[0];
        let pixels = frame_pixels(part, LOOK);
        assert_eq!(pixels.len(), (part.width() * part.height()) as usize);
        let fill = (FRAME_FILL * 255.0).round() as u32;
        assert_eq!(pixels[0], fill << 24);
        // under the band, away from the corners: nothing
        assert_eq!(pixels[(40 * part.width() + 1280) as usize], 0);
    }

    #[test]
    fn an_edge_that_would_lie_on_an_icon_moves_along_the_border_past_it() {
        let maximized = Rect::new(0, 0, 2560, 1384);
        let above = (0, -(1384 - S));
        // no icon, or icons that are not under the edge along the top: as without them
        assert_eq!(aside_clear_of(maximized, MON, S, DockEdge::Bottom, &[], 4), above);
        let second_in_the_column = Rect::new(0, 105, 74, 159);
        assert_eq!(aside_clear_of(maximized, MON, S, DockEdge::Bottom, &[second_in_the_column, Rect::new(1500, 515, 1574, 569)], 4), above);
        // the first icon of the first column is: the edge along the top starts 4 px right of it
        let past = aside_clear_of(maximized, MON, S, DockEdge::Bottom, &[second_in_the_column, FIRST_ICON], 4);
        assert_eq!(past, (78, -(1384 - S)));
        assert_eq!(left_showing(maximized, past, MON), Some(Rect::new(78, 0, 2560, S)));
        // an icon that only comes near the edge counts too, one a little further does not
        assert_eq!(aside_clear_of(maximized, MON, S, DockEdge::Bottom, &[Rect::new(300, S + 3, 374, S + 57)], 4), (378, -(1384 - S)));
        assert_eq!(aside_clear_of(maximized, MON, S, DockEdge::Bottom, &[Rect::new(300, S + 4, 374, S + 58)], 4), above);
        // a window snapped to the left would leave its edge down the first column: the edge moves down, to start 4 px under the icon
        let left = Rect::new(0, 0, 1280, 1384);
        assert_eq!(aside_clear_of(left, MON, S, DockEdge::Bottom, &[second_in_the_column], 4), (-(1280 - S), 163));
        // ... and the one snapped to the right is not touched by it
        let right = Rect::new(1280, 0, 2560, 1384);
        assert_eq!(aside_clear_of(right, MON, S, DockEdge::Bottom, &[second_in_the_column, FIRST_ICON], 4), (1280 - S, 0));
    }

    #[test]
    fn a_window_by_a_column_of_icons_keeps_an_edge_beside_them() {
        // a window up on the left, with a column of six icons down the left border: its own way leaves its edge at the left border
        // over the icons, so it goes up and its edge along the top starts right of the column
        let column: Vec<Rect> = (0..6).map(|k| Rect::new(0, 5 + 100 * k, 74, 59 + 100 * k)).collect();
        let window = Rect::new(44, 52, 1173, 687);
        let offset = aside_clear_of(window, MON, S, DockEdge::Bottom, &column, 4);
        let left = left_showing(window, offset, MON).expect("an edge is left");
        assert_eq!(left.top, 0);
        assert_eq!(left.left, 78);
        assert!(left.width() >= S * EDGE_AT_LEAST);
    }

    #[test]
    fn a_window_with_no_clear_place_leaves_altogether() {
        // icons all along every border it could leave an edge at
        let mut icons: Vec<Rect> = (0..26).map(|k| Rect::new(100 * k, 0, 100 * k + 74, 54)).collect();
        icons.extend((0..14).flat_map(|k| [Rect::new(0, 100 * k, 74, 100 * k + 54), Rect::new(2486, 100 * k, 2560, 100 * k + 54)]));
        let maximized = Rect::new(0, 0, 2560, 1384);
        let gone = aside_clear_of(maximized, MON, S, DockEdge::Bottom, &icons, 4);
        assert_eq!(left_showing(maximized, gone, MON), None);
    }

    #[test]
    fn a_window_low_down_by_a_column_of_icons_keeps_an_edge_clear_of_them() {
        // a window low on the left, a column of icons down the left border in the way of its own edge: an edge is still left, on
        // none of them
        let column: Vec<Rect> = (0..12).map(|k| Rect::new(0, 5 + 100 * k, 74, 59 + 100 * k)).collect();
        let low = Rect::new(0, 600, 900, 1384);
        let offset = aside_clear_of(low, MON, S, DockEdge::Bottom, &column, 4);
        let left = left_showing(low, offset, MON).expect("an edge is left");
        assert!(!column.iter().any(|i| intersect(left, Rect::new(i.left - 4, i.top - 4, i.right + 4, i.bottom + 4)).is_some()), "{left:?}");
    }

    #[test]
    fn only_the_icons_at_the_borders_matter() {
        let reach = 58;
        let (corner, inside, right_edge, low) = (FIRST_ICON, Rect::new(300, 175, 374, 229), Rect::new(2486, 700, 2560, 754), Rect::new(1200, 1350, 1274, 1404));
        let other_monitor = Rect::new(-74, 5, 0, 59);
        assert_eq!(near_borders(&[corner, inside, right_edge, low, other_monitor], MON, reach), vec![corner, right_edge, low]);
        // one that just reaches into the band of `reach` px counts, one that ends at it does not
        assert_eq!(near_borders(&[Rect::new(57, 400, 131, 454)], MON, reach).len(), 1);
        assert_eq!(near_borders(&[Rect::new(58, 400, 132, 454)], MON, reach).len(), 0);
        // the left monitor's own
        assert_eq!(near_borders(&[corner, other_monitor], LEFT_MON, reach), vec![other_monitor]);
    }

    /// Shows two small windows of this test for about two seconds, slides their pictures aside and back, and reads the screen: on
    /// the first monitor where the screen keeps still (a game or a video changes the points that are read by itself, and is not to
    /// be covered either). Touches no window of another program. By hand:
    /// `cargo test -p rf-win --lib dock::reveal -- --ignored --nocapture`
    #[test]
    #[ignore = "shows windows on the screen and reads its pixels"]
    fn the_pictures_slide_aside_and_come_back_on_a_real_screen() {
        use windows::Win32::Graphics::Gdi::{CreateSolidBrush, GetDC, GetPixel, ReleaseDC};
        use windows::Win32::UI::WindowsAndMessaging::{SW_SHOWMINNOACTIVE, WS_OVERLAPPEDWINDOW};

        fn pixel(x: i32, y: i32) -> (u8, u8, u8) {
            unsafe {
                let dc = GetDC(None);
                let c = GetPixel(dc, x, y).0;
                ReleaseDC(None, dc);
                ((c & 0xFF) as u8, ((c >> 8) & 0xFF) as u8, ((c >> 16) & 0xFF) as u8)
            }
        }
        // (magenta, or magenta under the frame's dark glass)
        fn magenta(p: (u8, u8, u8)) -> bool {
            p.0 > 150 && p.2 > 150 && p.1 < 60
        }
        unsafe extern "system" fn plain(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        // a point of the frame where no window of this test is left, at the right border, where the screen keeps still
        let still_at = |at: (i32, i32)| {
            let first = pixel(at.0, at.1);
            (0..4).all(|_| {
                wait_until(80, || false);
                pixel(at.0, at.1) == first
            })
        };
        let frame_point = |mi: &MonitorInfo| [3, 6, 2, 4, 5, 8].into_iter().map(|part| (mi.rect.right - px(FRAME, mi.scale()) / 2, mi.rect.top + mi.rect.height() / part)).find(|&at| still_at(at));
        let (monitor, frame_at) = super::super::monitors::displays().into_iter().map(|d| d.info).find_map(|mi| frame_point(&mi).map(|at| (mi, at))).expect("a monitor whose screen keeps still");
        let m = monitor.rect;
        println!("on the monitor {m:?}");
        unsafe {
            let hinst = GetModuleHandleW(None).expect("the module");
            let class = WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, lpfnWndProc: Some(plain), hInstance: hinst.into(), lpszClassName: w!("rustyfiles.RevealTest"), hbrBackground: CreateSolidBrush(COLORREF(0x00FF_00FF)), ..Default::default() };
            RegisterClassExW(&class);
            // one on the left of the monitor's middle, one in the middle
            let make = |x: i32, y: i32| {
                let h = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOPMOST, class.lpszClassName, w!("reveal test"), WS_OVERLAPPEDWINDOW, m.left + x, m.top + y, 400, 300, None, None, Some(hinst.into()), None).expect("a window");
                let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
                h
            };
            let mid_y = m.top + m.height() / 2;
            let (left, middle) = (make(200, (m.height() - 300) / 2), make((m.width() - 400) / 2, 500));
            wait_until(400, || false);
            let (sliver, band) = (px(SLIVER, monitor.scale()), px(FRAME, monitor.scale()));
            let bare = pixel(frame_at.0, frame_at.1);
            let windows = [middle.0 as isize, left.0 as isize];
            let stage = Stage::open(&windows, &[monitor], 0, DockEdge::Bottom, &[]);
            assert_eq!(stage.overlays.len(), 1);
            assert_eq!(stage.overlays[0].thumbs.len(), 2);
            assert_eq!(stage.frames.len(), 4);
            {
                let _quiet = Quiet::begin();
                let _ = ShowWindow(left, SW_SHOWMINNOACTIVE);
                let _ = ShowWindow(middle, SW_SHOWMINNOACTIVE);
                wait_until(300, || false);
                // the windows are minimized, their pictures stand where they stood, and the frame is not to be seen yet
                assert!(minimized(left.0 as isize) && minimized(middle.0 as isize));
                assert!(magenta(pixel(m.left + 400, mid_y)), "the left window's picture at home");
                assert!(magenta(pixel(m.left + m.width() / 2, m.top + 650)), "the middle window's picture at home");
                assert_eq!(pixel(frame_at.0, frame_at.1), bare, "no frame before the slide");
                stage.slide(0.0, 1.0, 300);
            }
            stage.settle();
            wait_until(100, || false);
            // the left one went left, the middle one up: an edge of each is left, and their places are free
            assert!(!magenta(pixel(m.left + 400, mid_y)), "the left window's place is free");
            assert!(!magenta(pixel(m.left + m.width() / 2, m.top + 650)), "the middle window's place is free");
            assert!(magenta(pixel(m.left + sliver / 2, mid_y)), "the left window's edge at the left border");
            assert!(magenta(pixel(m.left + m.width() / 2, m.top + sliver / 2)), "the middle window's edge at the top border");
            // the frame lies over what is there, darker (unless that was black already)
            let framed = pixel(frame_at.0, frame_at.1);
            println!("the frame's point: {bare:?} without it, {framed:?} with it");
            assert!(framed.0 <= bare.0 && framed.1 <= bare.1 && framed.2 <= bare.2);
            assert!(framed != bare || (bare.0 < 5 && bare.1 < 5 && bare.2 < 5), "the frame is drawn");
            // the windows end under the frame, short of its inner side
            assert!(!magenta(pixel(m.left + (sliver + band) / 2, mid_y)), "the frame is wider than the edge that is left");
            // the stage takes the pointer on the edges (through the frame over them), and not on the frame alone or inside it
            let over = |x: i32, y: i32| stage.owns(WindowFromPoint(POINT { x, y }).0 as isize);
            assert!(over(m.left + sliver / 2, mid_y));
            assert!(over(m.left + m.width() / 2, m.top + sliver / 2));
            assert!(!over(frame_at.0, frame_at.1), "the pointer goes through the frame");
            assert!(!over(m.left + (sliver + band) / 2, mid_y));
            assert!(!over(m.left + 400, mid_y));
            assert!(!over(m.left + m.width() / 2, m.top + 650));
            assert!(!over(m.left + band + 8, m.top + band + 8), "inside the frame's round corner");
            // an icon comes to lie where the left window's edge is: the edge leaves it, the frame stays as it is
            let on_icon = (m.left + sliver / 2, mid_y);
            stage.avoid(&[Rect::new(m.left, mid_y - 27, m.left + 74, mid_y + 27)], 150);
            wait_until(100, || false);
            assert!(!magenta(pixel(on_icon.0, on_icon.1)), "the edge has left the icon");
            assert!(!over(on_icon.0, on_icon.1), "the icon is the pointer's");
            assert_eq!(pixel(frame_at.0, frame_at.1), framed, "the frame stays");
            assert!(magenta(pixel(m.left + m.width() / 2, m.top + sliver / 2)), "the other window's edge stays");
            // ... and the icon goes: the edge is back
            stage.avoid(&[], 150);
            wait_until(100, || false);
            assert!(magenta(pixel(on_icon.0, on_icon.1)), "the edge is back");
            assert!(over(on_icon.0, on_icon.1));
            // and back
            stage.unsettle();
            stage.slide(1.0, 0.0, 300);
            assert!(magenta(pixel(m.left + 400, mid_y)), "the left window's picture is home again");
            assert_eq!(pixel(frame_at.0, frame_at.1), bare, "the frame is gone");
            // the still stands for the pictures: they go, the windows are not back yet, and their places look the same
            let still = stage.freeze(None).expect("a still");
            drop(stage);
            wait_until(100, || false);
            assert!(minimized(left.0 as isize) && minimized(middle.0 as isize));
            assert!(magenta(pixel(m.left + 400, mid_y)), "the still shows the left window");
            assert!(magenta(pixel(m.left + m.width() / 2, m.top + 650)), "the still shows the middle window");
            assert_ne!(WindowFromPoint(POINT { x: m.left + 400, y: mid_y }).0 as isize, still.0, "the still lets the pointer through");
            {
                let _quiet = Quiet::begin();
                let _ = ShowWindow(left, SW_SHOWNOACTIVATE);
                let _ = ShowWindow(middle, SW_SHOWNOACTIVATE);
                wait_until(300, || false);
            }
            still.fade_out(100);
            wait_until(100, || false);
            assert!(magenta(pixel(m.left + 400, mid_y)), "the left window itself");
            assert!(!magenta(pixel(m.left + sliver / 2, mid_y)), "no picture is left at the border");
            let _ = DestroyWindow(left);
            let _ = DestroyWindow(middle);
            pump();
        }
    }

    /// Reads the desktop, changes nothing: Explorer's icon list is found and answers for a point. By hand, as above.
    #[test]
    #[ignore = "asks Explorer's desktop"]
    fn the_desktop_tells_an_icon_from_an_empty_spot() {
        let list = desktop_list().expect("Explorer's desktop");
        // a point that is certainly not the desktop: far off every screen
        assert!(!desktop_empty_at((-30_000, -30_000)));
        println!("the desktop's list: {list:?}; the pointer is on an empty spot of it: {}", cursor().is_some_and(desktop_empty_at));
        // its icons, each with a place on some screen, and as many as it says (one it gives no place is passed over)
        let started = Instant::now();
        let (count, icons) = desktop_icons();
        println!("{count:?} icons, {} with a place, read in {:?}: {icons:?}", icons.len(), started.elapsed());
        assert_eq!(count, desktop_icon_count());
        assert!(icons.len() <= count.unwrap_or(0).max(0) as usize);
        assert!(icons.iter().all(|i| i.width() > 0 && i.height() > 0));
        let primary = super::super::system::primary_monitor().expect("a monitor");
        println!("at the primary monitor's borders: {:?}", icons_at_borders(&primary).1);
    }
}
