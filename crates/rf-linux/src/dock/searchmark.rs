//! Whether HyperSearch is open: auto-hide asks this on Windows to bring up the dock with the search.
//!
//! Free desktop search (Task 6+) is not here in stage 1: nothing marks a window and `open_at` is always `None`.

/// Marks HyperSearch's window for the dock. No-op on Linux.
pub fn mark(_hwnd: isize) {}

/// The middle of the open HyperSearch window. None on Linux.
pub fn open_at() -> Option<(i32, i32)> {
    None
}
