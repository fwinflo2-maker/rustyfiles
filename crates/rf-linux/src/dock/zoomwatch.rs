//! Window placement tracking on Linux: no window manager integration in stage 1, so the watch never fires.

use super::layout::{DockEdge, Rect};

/// A running watch of windows that maximise, restore or move. Never fires on Linux in stage 1.
pub struct ZoomWatch;

impl ZoomWatch {
    /// Starts the watch. Ok on Linux, but it never calls `on_change`.
    pub fn start(_on_change: impl Fn() + Send + 'static) -> anyhow::Result<ZoomWatch> {
        Ok(ZoomWatch)
    }
}

/// Whether a maximised window is on monitor `monitor`. False on Linux.
pub fn maximized_on(_monitor: isize) -> bool {
    false
}

/// Whether a window stands on the dock's band. False on Linux.
pub fn stands_on_band(_monitor: isize, _glass: Option<Rect>) -> bool {
    false
}

/// Whether a window stands on the dock's edge. False on Linux.
pub fn stands_on_edge(_monitor: isize, _glass: Option<Rect>, _position: DockEdge) -> bool {
    false
}

/// What the thin dock asks on a placement change: `(on_band, zoomed, open)`. Nothing on Linux.
pub fn band_on_edge(_monitor: isize, _glass: Option<Rect>, _position: DockEdge) -> (bool, bool) {
    (false, false)
}

/// [`band_on_edge`] and whether the dock should stay open. Nothing on Linux.
pub fn band_on_edge_open(_monitor: isize, _glass: Option<Rect>, _position: DockEdge, _want_open: bool) -> (bool, bool, bool) {
    (false, false, false)
}

/// The pointer position and whether a button is down. None on Linux until a pointer source exists.
pub fn pointer() -> Option<(i32, i32, bool)> {
    None
}
