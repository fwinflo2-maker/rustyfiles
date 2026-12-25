//! Configuration types for the auto-tiling window manager.

use serde::{Deserialize, Serialize};

use super::layout_engine::{Gaps, LayoutKind, MinSize};
use super::window_rules::WindowRule;

/// Configurable keyboard shortcuts in GPUI key syntax (e.g. `"alt-h"`, `"alt-shift-left"`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TilingKeybindings {
    pub focus_left: String,
    pub focus_right: String,
    pub focus_up: String,
    pub focus_down: String,
    pub move_left: String,
    pub move_right: String,
    pub move_up: String,
    pub move_down: String,
    pub resize_left: String,
    pub resize_right: String,
    pub resize_up: String,
    pub resize_down: String,
    pub toggle_floating: String,
    pub toggle_fullscreen: String,
    pub cycle_layout: String,
    pub toggle_split: String,
    pub retile: String,
    pub workspace_1: String,
    pub workspace_2: String,
    pub workspace_3: String,
    pub workspace_4: String,
    pub workspace_5: String,
    pub workspace_6: String,
    pub move_to_workspace_1: String,
    pub move_to_workspace_2: String,
    pub move_to_workspace_3: String,
    pub move_to_workspace_4: String,
    pub move_to_workspace_5: String,
    pub move_to_workspace_6: String,
    pub focus_prev_monitor: String,
    pub focus_next_monitor: String,
    pub move_to_prev_monitor: String,
    pub move_to_next_monitor: String,
}

impl Default for TilingKeybindings {
    fn default() -> Self {
        Self {
            focus_left: "alt-h".into(),
            focus_right: "alt-l".into(),
            focus_up: "alt-k".into(),
            focus_down: "alt-j".into(),
            move_left: "alt-shift-h".into(),
            move_right: "alt-shift-l".into(),
            move_up: "alt-shift-k".into(),
            move_down: "alt-shift-j".into(),
            resize_left: "alt-ctrl-h".into(),
            resize_right: "alt-ctrl-l".into(),
            resize_up: "alt-ctrl-k".into(),
            resize_down: "alt-ctrl-j".into(),
            toggle_floating: "alt-shift-f".into(),
            toggle_fullscreen: "alt-f".into(),
            cycle_layout: "alt-shift-space".into(),
            toggle_split: "alt-s".into(),
            retile: "alt-shift-r".into(),
            workspace_1: "alt-1".into(),
            workspace_2: "alt-2".into(),
            workspace_3: "alt-3".into(),
            workspace_4: "alt-4".into(),
            workspace_5: "alt-5".into(),
            workspace_6: "alt-6".into(),
            move_to_workspace_1: "alt-shift-1".into(),
            move_to_workspace_2: "alt-shift-2".into(),
            move_to_workspace_3: "alt-shift-3".into(),
            move_to_workspace_4: "alt-shift-4".into(),
            move_to_workspace_5: "alt-shift-5".into(),
            move_to_workspace_6: "alt-shift-6".into(),
            focus_prev_monitor: "alt-comma".into(),
            focus_next_monitor: "alt-period".into(),
            move_to_prev_monitor: "alt-shift-comma".into(),
            move_to_next_monitor: "alt-shift-period".into(),
        }
    }
}

/// Complete configuration for the auto-tiling window manager.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TilingConfig {
    /// Master switch; off by default so existing RustyFiles users are unaffected until opted in.
    pub enabled: bool,
    pub default_layout: LayoutKind,
    pub gaps: Gaps,
    pub min_size: MinSize,
    pub master_ratio: f32,
    pub master_count: usize,
    pub spiral_ratio: f32,
    pub resize_step: f32,
    pub workspace_count: u32,
    /// When true, each monitor maintains independent workspace visibility (COSMIC-style outputs).
    pub per_monitor_workspaces: bool,
    /// Automatically move OS focus to whichever window lies under the pointer.
    pub focus_follows_cursor: bool,
    /// Warp pointer to center of newly focused window when navigating via keyboard.
    pub cursor_follows_focus: bool,
    /// Suspend tiling on a monitor while a fullscreen window is active on it.
    pub respect_fullscreen: bool,
    /// Highlight the active tiled window via DWM border accent on Windows 11+.
    pub active_border: bool,
    /// Border highlight color in `#RRGGBB`.
    pub active_border_color: String,
    /// Persist workspace layouts (BSP tree & layout kind) across restarts.
    pub persist_layouts: bool,
    /// Register global hotkeys via `RegisterHotKey` while enabled.
    pub hotkeys_enabled: bool,
    pub rules: Vec<WindowRule>,
    pub keybindings: TilingKeybindings,
}

impl Default for TilingConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            default_layout: LayoutKind::Bsp,
            gaps: Gaps::default(),
            min_size: MinSize::default(),
            master_ratio: 0.55,
            master_count: 1,
            spiral_ratio: 0.55,
            resize_step: 0.05,
            workspace_count: 6,
            per_monitor_workspaces: true,
            focus_follows_cursor: false,
            cursor_follows_focus: false,
            respect_fullscreen: true,
            active_border: true,
            active_border_color: "#4C8BF5".into(),
            persist_layouts: true,
            hotkeys_enabled: true,
            rules: Vec::new(),
            keybindings: TilingKeybindings::default(),
        }
    }
}

impl TilingConfig {
    /// Clamps numeric fields to safe ranges.
    pub fn sanitized(mut self) -> Self {
        self.gaps.inner = self.gaps.inner.clamp(0, 96);
        self.gaps.outer_top = self.gaps.outer_top.clamp(0, 128);
        self.gaps.outer_bottom = self.gaps.outer_bottom.clamp(0, 128);
        self.gaps.outer_left = self.gaps.outer_left.clamp(0, 128);
        self.gaps.outer_right = self.gaps.outer_right.clamp(0, 128);
        self.min_size.width = self.min_size.width.clamp(64, 1200);
        self.min_size.height = self.min_size.height.clamp(64, 900);
        self.master_ratio = self.master_ratio.clamp(0.15, 0.85);
        self.master_count = self.master_count.clamp(1, 6);
        self.spiral_ratio = self.spiral_ratio.clamp(0.2, 0.8);
        self.resize_step = self.resize_step.clamp(0.01, 0.25);
        self.workspace_count = self.workspace_count.clamp(1, 12);
        self
    }
}
