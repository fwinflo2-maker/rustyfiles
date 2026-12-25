//! The Linux dock's display/watch layer: the display list the app reports from the desktop, the primary monitor, and the
//! `DockSystem` API the dock host talks to. Stage 1 has no system watcher; when the app has not reported displays yet, the primary
//! monitor is read from X11 (RandR, or the root window) and a Wayland session without a reported display has none.

use std::sync::Mutex;

use super::layout::{DockEdge, Rect, placement_area_on_edge};
use crate::shellhost::ShellMode;

/// The island's pure placement helpers are also reachable through `system` for callers that look at the screen layer here.
pub use super::island::{Struts, bottom_strut_height, layer_shell_anchor, layer_shell_margins};

/// The primary monitor as the dock sees it, device px.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MonitorInfo {
    pub handle: isize,
    pub rect: Rect,
    pub work: Rect,
    pub dpi: u32,
}

impl MonitorInfo {
    pub fn scale(&self) -> f32 {
        self.dpi as f32 / 96.0
    }
}

static DISPLAYS: Mutex<Vec<super::monitors::Display>> = Mutex::new(Vec::new());

/// Replaces the cached display list with what GPUI reported at dock start.
pub fn set_displays(mut list: Vec<super::monitors::Display>) {
    super::monitors::order(&mut list);
    *DISPLAYS.lock().unwrap_or_else(|p| p.into_inner()) = list;
}

pub(crate) fn cached_displays() -> Vec<super::monitors::Display> {
    DISPLAYS.lock().unwrap_or_else(|p| p.into_inner()).clone()
}

fn wayland_session() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
}

/// Reads the primary monitor from X11 when the app has reported none: RandR's primary active monitor, else the root window's
/// geometry. On a Wayland session an empty cache is left empty: an X11 connection there would only be XWayland's view.
fn x11_primary_monitor() -> Option<MonitorInfo> {
    if wayland_session() || std::env::var_os("DISPLAY").is_none_or(|v| v.is_empty()) {
        return None;
    }
    use x11rb::connection::Connection;
    use x11rb::protocol::randr::ConnectionExt as _;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _};
    let (conn, screen_num) = x11rb::connect(None).ok()?;
    let root = conn.setup().roots.get(screen_num)?.root;
    let work_hint = || -> Option<Rect> {
        let atom = x11rb::protocol::xproto::intern_atom(&conn, true, b"_NET_WORKAREA").ok()?.reply().ok()?.atom;
        let reply = x11rb::protocol::xproto::get_property(&conn, false, root, atom, AtomEnum::CARDINAL, 0, 4).ok()?.reply().ok()?;
        let mut values = reply.value32()?;
        let (x, y, w, h) = (values.next()? as i32, values.next()? as i32, values.next()? as i32, values.next()? as i32);
        (w > 0 && h > 0).then(|| Rect::from_xywh(x, y, w, h))
    };
    let hint = work_hint();
    let work_for = |rect: Rect| -> Rect {
        let Some(work) = hint else { return rect };
        let (left, top) = (work.left.max(rect.left), work.top.max(rect.top));
        let (right, bottom) = (work.right.min(rect.right), work.bottom.min(rect.bottom));
        if right > left && bottom > top { Rect::new(left, top, right, bottom) } else { rect }
    };
    if let Ok(cookie) = conn.randr_get_monitors(root, true)
        && let Ok(reply) = cookie.reply()
        && let Some(monitor) = reply.monitors.iter().find(|m| m.primary).or_else(|| reply.monitors.first())
    {
        let rect = Rect::from_xywh(monitor.x as i32, monitor.y as i32, monitor.width as i32, monitor.height as i32);
        if rect.width() > 0 && rect.height() > 0 {
            return Some(MonitorInfo { handle: monitor.name as isize, rect, work: work_for(rect), dpi: 96 });
        }
    }
    let geom = conn.get_geometry(root).ok()?.reply().ok()?;
    let rect = Rect::new(0, 0, geom.width as i32, geom.height as i32);
    (rect.width() > 0 && rect.height() > 0).then(|| MonitorInfo { handle: root as isize, rect, work: work_for(rect), dpi: 96 })
}

/// The primary monitor now, from the display list the app reported, or from X11 when nothing was reported yet.
pub fn primary_monitor() -> Option<MonitorInfo> {
    let displays = DISPLAYS.lock().unwrap_or_else(|p| p.into_inner()).clone();
    if let Some(d) = displays.iter().find(|d| d.primary) {
        return Some(d.info);
    }
    if displays.is_empty() { x11_primary_monitor() } else { None }
}

/// What changed on the system, for the dock to react to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemEvent {
    LayoutChanged,
    ThemeChanged,
    Fullscreen(bool),
    FullscreenHint,
    TimeChanged,
    ShellChanged(ShellMode),
    DisplayWake,
}

/// What the dock asked to keep free at the monitor's edge (device px); the X11 struts follow on the next island placement,
/// while Wayland keeps its surface floating in stage 1.
#[derive(Clone, Copy, Debug)]
struct Reservation {
    want: Option<i32>,
    edge: DockEdge,
}

impl Default for Reservation {
    fn default() -> Self {
        Reservation { want: None, edge: DockEdge::Bottom }
    }
}

static RESERVATION: Mutex<Reservation> = Mutex::new(Reservation { want: None, edge: DockEdge::Bottom });

/// The band the islands should ask the window system to keep free: its thickness in device px and its edge.
pub(crate) fn reserved() -> (Option<i32>, DockEdge) {
    let r = *RESERVATION.lock().unwrap_or_else(|p| p.into_inner());
    (r.want, r.edge)
}

/// The stage 1 system layer: no toolbar band and no Windows hidden window. It keeps the dock's reservation request for the
/// window layer and reports the primary monitor's work area.
pub struct DockSystem;

impl DockSystem {
    pub fn start(_on_event: impl Fn(SystemEvent) + Send + 'static) -> anyhow::Result<DockSystem> {
        Ok(DockSystem)
    }

    /// Keeps `thickness_px` free above the bottom edge (X11 struts; Wayland exclusive zones come with the compositor work).
    pub fn reserve(&self, thickness_px: i32) {
        self.reserve_on(Some(thickness_px), DockEdge::Bottom);
    }

    /// Keeps the selected edge free, or records that no band is wanted.
    pub fn reserve_on(&self, thickness_px: Option<i32>, edge: DockEdge) {
        let mut shared = RESERVATION.lock().unwrap_or_else(|p| p.into_inner());
        shared.want = thickness_px.map(|t| t.max(1));
        shared.edge = edge;
    }

    /// Gives the band back.
    pub fn release(&self) {
        RESERVATION.lock().unwrap_or_else(|p| p.into_inner()).want = None;
    }

    /// The band the system granted: none until the window system confirms one.
    pub fn band(&self) -> Option<Rect> {
        None
    }

    /// The primary monitor's work area as the islands are placed in.
    pub fn placement_area(&self) -> Option<(MonitorInfo, Rect)> {
        let m = primary_monitor()?;
        let edge = RESERVATION.lock().unwrap_or_else(|p| p.into_inner()).edge;
        Some((m, placement_area_on_edge(m.work, None, m.rect, edge)))
    }

    pub fn fullscreen(&self) -> bool {
        false
    }
}

pub fn set_own_band(_band: Option<Rect>) {}
pub fn watch_all_monitors(_on: bool) {}
pub fn check_fullscreen_now() {}
pub fn take_edge(_band: Rect) {}
pub fn give_back_edge() {}
pub fn appbar_held() -> bool {
    false
}
pub fn set_other_bands(_bands: Vec<(String, i32)>) {}

/// Kept for parity with the Windows `system` module; no-op on Linux.
pub(super) fn aware_thread() {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dock::layout::Rect;

    fn reported() -> Vec<(String, Rect, Rect, bool)> {
        vec![
            ("HDMI-2".into(), Rect::new(1920, 0, 3840, 1080), Rect::new(1920, 0, 3840, 1040), false),
            ("eDP-1".into(), Rect::new(0, 0, 1920, 1080), Rect::new(0, 0, 1920, 1040), true),
        ]
    }

    #[test]
    fn the_primary_monitor_and_placement_area_come_from_the_reported_displays() {
        super::super::monitors::set_displays(reported());
        let m = primary_monitor().expect("the reported primary monitor");
        assert_eq!(m.rect, Rect::new(0, 0, 1920, 1080));
        assert_eq!(m.work, Rect::new(0, 0, 1920, 1040));
        assert_eq!(m.scale(), 1.0);
        let system = DockSystem::start(|_| {}).unwrap();
        let (area_monitor, area) = system.placement_area().expect("the primary monitor's area");
        assert_eq!(area_monitor, m);
        assert_eq!(area, m.work, "the whole work area is used as it is");
        assert_eq!(system.band(), None);
        assert!(!system.fullscreen());
    }

    #[test]
    fn the_stage_one_system_surface_is_safe_and_never_reports_a_band() {
        let system = DockSystem::start(|_| {}).unwrap();
        system.reserve(80);
        system.reserve_on(Some(80), DockEdge::Bottom);
        system.reserve_on(None, DockEdge::Bottom);
        system.release();
        assert_eq!(system.band(), None);
        watch_all_monitors(true);
        watch_all_monitors(false);
        check_fullscreen_now();
        set_own_band(None);
        take_edge(Rect::new(0, 1000, 1920, 1080));
        give_back_edge();
        set_other_bands(vec![("HDMI-2".into(), 80)]);
        set_other_bands(Vec::new());
        assert!(!appbar_held());
    }
}
