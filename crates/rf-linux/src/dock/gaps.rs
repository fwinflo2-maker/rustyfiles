//! The room between the islands and the dock's edge on Linux: the gap menu stays off in stage 1, so no gap windows exist.

use super::layout::{DockEdge, Rect};

/// One gap between islands (or under them) that takes a right click.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gap {
    pub mon: u32,
    pub slot: usize,
    pub rect: Rect,
    pub behind: isize,
}

/// The rooms between the islands. None on Linux (the gap menu is off).
pub fn between(_glass: &[Rect], _edge: DockEdge) -> Vec<Rect> {
    Vec::new()
}

/// The strip between the dock and the screen edge. None on Linux.
pub fn under(_glass: &[Rect], _area: Rect, _edge: DockEdge) -> Option<Rect> {
    None
}

/// Registers the right-click handler. No-op on Linux.
pub fn on_right_click(_handler: impl Fn(u32, i32, i32) + Send + 'static) {}

/// Forgets the right-click handler. No-op on Linux.
pub fn clear_right_click() {}

/// Makes the gap windows match `want`. No-op on Linux.
pub fn sync(_want: &[Gap]) {}

/// Looks at the mouse buttons while a file is dragged. No-op on Linux.
pub fn follow_buttons() {}

/// Removes all gap windows. No-op on Linux.
pub fn clear() {}
