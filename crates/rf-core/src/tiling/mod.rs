//! Pure, OS-independent auto-tiling window manager core inspired by COSMIC's tiling UX.
//!
//! All window discovery, WinEvent hooks, DWM attributes, and `SetWindowPos` calls live in
//! `rf_win::tiling` behind [`WindowBackend`], allowing deterministic simulation tests here.

pub mod bsp;
pub mod configuration;
pub mod focus_manager;
pub mod layout_engine;
pub mod monitor_manager;
pub mod tiling_engine;
pub mod window_rules;
pub mod workspace_manager;

#[cfg(test)]
mod tests;

pub use configuration::{TilingConfig, TilingKeybindings};
pub use focus_manager::{FocusManager, find_neighbor, find_neighbor_in_placements};
pub use layout_engine::{
    Direction, Gaps, LayoutKind, LayoutParams, MinSize, MonitorId, Placement, Rect, SplitAxis,
    WindowId, WorkspaceId, compute_linear_layout,
};
pub use monitor_manager::{Monitor, MonitorManager, MonitorSnapshot, TopologyDelta};
pub use tiling_engine::{
    BackendPlacement, BorderInsets, DiscoveredWindow, SimulatedBackend, SuppressionTracker,
    TrackedWindow, WindowBackend, WindowManager, WmCommand, WmEvent, WmStatusSnapshot,
    WorkspaceStatus, parse_hex_rgb,
};
pub use window_rules::{RuleAction, RuleVerdict, WindowDescriptor, WindowRule, WindowRuleEngine};
pub use workspace_manager::{PersistedWorkspaces, Workspace, WorkspaceLayoutState, WorkspaceManager};
