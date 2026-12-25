//! Toasts on Linux are not tracked in stage 1 (no notification server), so the worker that follows toast windows is a no-op.

/// Starts the worker that follows toast windows. No-op on Linux.
pub fn start() {}
