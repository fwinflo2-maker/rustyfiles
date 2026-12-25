//! Corner click targets on Linux: no window tracking or taskbar hiding in stage 1, so no corner windows exist.

use super::layout::Rect;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corner {
    /// Bottom left.
    Start,
    /// Bottom right.
    Desktop,
}

/// Whether the corners are ours. Off on Linux in stage 1.
pub fn wanted(_taskbar_hidden: bool, _fullscreen: bool) -> bool {
    false
}

/// Registers the handler of a corner click. No-op on Linux.
pub fn on_click(_handler: impl Fn(u32, Corner) + Send + 'static) {}

/// Whether the point is on the corner of that monitor. None on Linux.
pub fn hit(_mon: u32, _corner: Corner, _x: i32, _y: i32) -> bool {
    false
}

/// Makes the corner windows match `want`. No-op on Linux.
pub fn sync(_want: &[(u32, Rect, f32)]) {}

/// Removes all corner windows. No-op on Linux.
pub fn clear() {}

/// Puts the corner windows above the backdrop bar. No-op on Linux.
pub fn stay_above(_band: isize) {}
