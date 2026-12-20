//! Where each window's dock icon is, as the genie effect reads it.
//!
//! The icon rectangles are not kept here: they are `shellhook`'s `MIN_TARGETS`, the one table `HSHELL_GETMINRECT` is answered
//! from (the middle island publishes it with [`crate::shellhost::shellhook::set_min_targets`]). The genie reads the same answer
//! through [`crate::shellhost::shellhook::min_target_of`], so the native minimize flight and the genie effect never disagree
//! about where a window goes. An empty rectangle there (the dock is away: auto-hide tucked, or a full-screen program in front)
//! means no icon is on screen, and [`target`] treats it as "not ours".
//!
//! What the genie needs beyond the rectangle is the middle island window to stack under and the dock edge for the flight's
//! direction; the middle island tells those with [`set_island`] and [`set_edge`].

use std::sync::Mutex;

use super::layout::{DockEdge, Rect};

/// One window's place in the dock, as the genie effect needs it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    /// The icon's slot at rest (screen px).
    pub slot: Rect,
    /// The slot's centre (screen px).
    pub center: (i32, i32),
    /// The middle island window of that dock (0: unknown).
    pub island: isize,
    /// The dock edge, which gives the flight its direction.
    pub edge: DockEdge,
}

/// The middle island window of each dock, by its island id (the monitor code the caller uses).
static ISLANDS: Mutex<Vec<(u32, isize)>> = Mutex::new(Vec::new());
/// The dock's edge: one position for all monitors.
static EDGE: Mutex<DockEdge> = Mutex::new(DockEdge::Bottom);

/// The middle island window of the dock on `mon` (0: that dock is gone).
pub fn set_island(mon: u32, hwnd: isize) {
    let mut all = ISLANDS.lock().unwrap_or_else(|p| p.into_inner());
    all.retain(|(m, _)| *m != mon);
    if hwnd != 0 {
        all.push((mon, hwnd));
    }
}

/// The dock's edge (bottom or right), which gives the flight its direction.
pub fn set_edge(edge: DockEdge) {
    *EDGE.lock().unwrap_or_else(|p| p.into_inner()) = edge;
}

/// The icon a window minimizes to, with the island that shows it, on the monitor the window is on. `None`: no island shows
/// this window, or the dock is away and its icon is not on screen (the empty rectangle).
fn place(hwnd: isize) -> Option<(u32, Rect)> {
    let (island_key, r) = crate::shellhost::shellhook::min_target_of(hwnd)?;
    let slot = Rect::new(r[0], r[1], r[2], r[3]);
    (slot.width() > 0 && slot.height() > 0).then_some((island_key, slot))
}

/// The icon a window minimizes to on the monitor the window is on. `None`: no island shows this window, or its icon is away.
pub fn rect(hwnd: isize) -> Option<Rect> {
    place(hwnd).map(|(_, slot)| slot)
}

/// Everything the genie effect needs for a window: its icon, the island, and the dock edge. `None`: no island shows it, or
/// its icon is away.
pub fn target(hwnd: isize) -> Option<Target> {
    let (island_key, slot) = place(hwnd)?;
    let island = ISLANDS.lock().unwrap_or_else(|p| p.into_inner()).iter().find(|(m, _)| *m == island_key).map_or(0, |(_, h)| *h);
    Some(Target {
        slot,
        center: ((slot.left + slot.right) / 2, (slot.top + slot.bottom) / 2),
        island,
        edge: *EDGE.lock().unwrap_or_else(|p| p.into_inner()),
    })
}

/// The centre of the icon `hwnd` minimizes to, for a caller that wants only the point.
pub fn target_point(hwnd: isize) -> Option<(i32, i32)> {
    target(hwnd).map(|t| t.center)
}

/// The dock is ending: forget every island. The icon rectangles go with the shell hook's own table.
pub fn clear() {
    ISLANDS.lock().unwrap_or_else(|p| p.into_inner()).clear();
}