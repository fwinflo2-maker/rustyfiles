//! The Dock's size setting.
//!
//! The same value as on Windows: the Dock UI on Linux uses the size arithmetic and the saved thousandths factor.

#[path = "size_pref_win.rs"]
mod imp;
pub use imp::*;
