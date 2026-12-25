//! Attention requests on Linux are not tracked in stage 1: no window asks for attention and nothing changes.
//!
//! The Windows module listens to other programs' flash requests; the same API stays here so the dock's shared UI compiles.

/// Starts watching windows that ask for attention. No-op on Linux.
pub fn start(_changed: impl Fn() + Send + Sync + 'static) {}

/// Whether window `hwnd` wants attention. None on Linux.
pub fn wants(_hwnd: isize) -> bool {
    false
}

/// Whether any window wants attention. None on Linux.
pub fn any_wanting() -> bool {
    false
}

/// The user's "ignore attention requests" setting. Remembered for API parity, unused on Linux.
pub fn set_ignored(_on: bool) {}
