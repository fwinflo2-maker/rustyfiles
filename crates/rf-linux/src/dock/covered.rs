//! Whether a window lies over the dock on Linux: no window tracking in stage 1, so nothing covers the dock.
//!
//! The rectangle test is the Windows module's pure one and stays tested; [`window_over`] keeps the same signature.

use super::layout::Rect;

/// Whether two rectangles share any area.
pub fn meets(a: Rect, b: Rect) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

/// Whether a window of another program lies over one of `areas`. None on Linux until window tracking arrives.
pub fn window_over(_areas: &[Rect]) -> bool {
    false
}
