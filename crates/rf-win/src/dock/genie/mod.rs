//! The genie minimize/restore animation, native to the dock.
//!
//! MacDock's effect, ported from the C# helper of the `experiment/dock-genie` branch: `Genie.cs` (the motion, the screen copy,
//! the stand-in and the CPU renderer), `GenieGpu.cs` (the compositor renderer) and `Vsync.cs` (the display clock). The module is
//! a part of the dock rather than a process of its own: the dock calls it directly and no window-message protocol stands between
//! them.
//!
//! The ported modules say where they came from in their own comments. Everything the dock adds around them (the anchor table, the
//! lifecycle, the click paths) is in the dock's own modules.

pub mod cache;
pub mod calm;
pub mod cpu;
pub mod flight;
pub mod gpu;
pub mod interop;
pub mod motion;
pub mod snapshot;
pub mod standin;
pub mod vsync;
pub mod watch;
