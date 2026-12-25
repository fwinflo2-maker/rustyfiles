//! Workspace model, window ownership, layout persistence, and workspace switching.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use super::bsp::BspTree;
use super::configuration::TilingConfig;
use super::layout_engine::{
    Direction, LayoutKind, LayoutParams, Placement, Rect, WindowId, WorkspaceId, compute_linear_layout,
};

/// Serializable layout settings for one workspace (persisted across restarts).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceLayoutState {
    pub id: WorkspaceId,
    pub name: String,
    pub layout: LayoutKind,
    pub master_ratio: f32,
    pub master_count: usize,
    pub spiral_ratio: f32,
}

/// Persisted snapshot of all workspace layouts.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PersistedWorkspaces {
    pub workspaces: Vec<WorkspaceLayoutState>,
}

/// Runtime state of a single workspace.
#[derive(Clone, Debug)]
pub struct Workspace {
    pub id: WorkspaceId,
    pub name: String,
    pub layout: LayoutKind,
    pub master_ratio: f32,
    pub master_count: usize,
    pub spiral_ratio: f32,
    pub bsp: BspTree,
    pub tiled: Vec<WindowId>,
    pub floating: Vec<WindowId>,
    pub minimized: Vec<WindowId>,
    pub fullscreen: Option<WindowId>,
    pub focused: Option<WindowId>,
    /// Most-recently-used focus history (most recent at the back).
    pub mru: Vec<WindowId>,
}

impl Workspace {
    pub fn new(id: WorkspaceId, cfg: &TilingConfig) -> Self {
        Self {
            id,
            name: format!("{}", id.0),
            layout: cfg.default_layout,
            master_ratio: cfg.master_ratio,
            master_count: cfg.master_count,
            spiral_ratio: cfg.spiral_ratio,
            bsp: BspTree::new(),
            tiled: Vec::new(),
            floating: Vec::new(),
            minimized: Vec::new(),
            fullscreen: None,
            focused: None,
            mru: Vec::new(),
        }
    }

    pub fn contains(&self, window: WindowId) -> bool {
        self.tiled.contains(&window)
            || self.floating.contains(&window)
            || self.minimized.contains(&window)
    }

    pub fn is_floating(&self, window: WindowId) -> bool {
        self.floating.contains(&window)
    }

    pub fn is_minimized(&self, window: WindowId) -> bool {
        self.minimized.contains(&window)
    }

    pub fn window_count(&self) -> usize {
        self.tiled.len() + self.floating.len() + self.minimized.len()
    }

    pub fn all_visible_windows(&self) -> impl Iterator<Item = WindowId> + '_ {
        self.tiled.iter().chain(self.floating.iter()).copied()
    }

    /// Adds `window` to this workspace as tiled or floating.
    pub fn insert(&mut self, window: WindowId, floating: bool, area: Rect) {
        if self.contains(window) {
            return;
        }
        let anchor = self.focused.filter(|f| self.tiled.contains(f));
        if floating {
            self.floating.push(window);
        } else {
            self.tiled.push(window);
            self.bsp.insert(window, anchor, None, area);
        }
        self.record_focus(window);
    }

    /// Removes `window` from every list in this workspace and restores focus via MRU.
    pub fn remove(&mut self, window: WindowId) -> bool {
        let mut found = false;
        if let Some(pos) = self.tiled.iter().position(|&w| w == window) {
            self.tiled.remove(pos);
            self.bsp.remove(window);
            found = true;
        }
        if let Some(pos) = self.floating.iter().position(|&w| w == window) {
            self.floating.remove(pos);
            found = true;
        }
        if let Some(pos) = self.minimized.iter().position(|&w| w == window) {
            self.minimized.remove(pos);
            found = true;
        }
        if self.fullscreen == Some(window) {
            self.fullscreen = None;
        }
        self.mru.retain(|&w| w != window);
        if self.focused == Some(window) {
            self.focused = self
                .mru
                .iter()
                .rev()
                .copied()
                .find(|&w| !self.minimized.contains(&w) && self.contains(w))
                .or_else(|| self.tiled.last().copied())
                .or_else(|| self.floating.last().copied());
        }
        found
    }

    /// Records `window` as focused in MRU order.
    pub fn record_focus(&mut self, window: WindowId) {
        if !self.contains(window) {
            return;
        }
        self.focused = Some(window);
        self.mru.retain(|&w| w != window);
        self.mru.push(window);
    }

    /// Toggles `window` between tiled and floating modes. Returns `Some(now_floating)`.
    pub fn toggle_floating(&mut self, window: WindowId, area: Rect) -> Option<bool> {
        if self.minimized.contains(&window) {
            return None;
        }
        if let Some(pos) = self.tiled.iter().position(|&w| w == window) {
            self.tiled.remove(pos);
            self.bsp.remove(window);
            self.floating.push(window);
            Some(true)
        } else if let Some(pos) = self.floating.iter().position(|&w| w == window) {
            self.floating.remove(pos);
            let anchor = self.focused.filter(|f| *f != window && self.tiled.contains(f));
            self.tiled.push(window);
            self.bsp.insert(window, anchor, None, area);
            Some(false)
        } else {
            None
        }
    }

    /// Marks `window` as minimized (removed from active tiling until restored) or restored.
    pub fn set_minimized(&mut self, window: WindowId, minimized: bool, was_floating: bool, area: Rect) -> bool {
        if minimized {
            if self.minimized.contains(&window) {
                return false;
            }
            let mut existed = false;
            if let Some(pos) = self.tiled.iter().position(|&w| w == window) {
                self.tiled.remove(pos);
                self.bsp.remove(window);
                existed = true;
            } else if let Some(pos) = self.floating.iter().position(|&w| w == window) {
                self.floating.remove(pos);
                existed = true;
            }
            if !existed {
                return false;
            }
            self.minimized.push(window);
            if self.fullscreen == Some(window) {
                self.fullscreen = None;
            }
            if self.focused == Some(window) {
                self.focused = self
                    .mru
                    .iter()
                    .rev()
                    .copied()
                    .find(|&w| w != window && !self.minimized.contains(&w) && self.contains(w))
                    .or_else(|| self.tiled.last().copied())
                    .or_else(|| self.floating.last().copied());
            }
            true
        } else {
            let Some(pos) = self.minimized.iter().position(|&w| w == window) else {
                return false;
            };
            self.minimized.remove(pos);
            if was_floating {
                self.floating.push(window);
            } else {
                let anchor = self.focused.filter(|f| self.tiled.contains(f));
                self.tiled.push(window);
                self.bsp.insert(window, anchor, None, area);
            }
            self.record_focus(window);
            true
        }
    }

    /// Switches layout algorithm, synchronizing the BSP tree if switching to `Bsp`.
    pub fn set_layout(&mut self, layout: LayoutKind, area: Rect) {
        self.layout = layout;
        if layout == LayoutKind::Bsp {
            self.bsp.sync_windows(&self.tiled, area);
        }
    }

    /// Swaps two tiled windows in both `tiled` order and `BspTree`.
    pub fn swap_tiled(&mut self, a: WindowId, b: WindowId) -> bool {
        let (Some(ia), Some(ib)) = (
            self.tiled.iter().position(|&w| w == a),
            self.tiled.iter().position(|&w| w == b),
        ) else {
            return false;
        };
        self.tiled.swap(ia, ib);
        self.bsp.swap(a, b);
        true
    }

    /// Adjusts split ratio in the active layout along `dir` for `window`.
    pub fn resize_window(&mut self, window: WindowId, dir: Direction, step: f32) -> bool {
        match self.layout {
            LayoutKind::Bsp => self.bsp.resize(window, dir, step),
            LayoutKind::MasterStack => {
                if !self.tiled.contains(&window) {
                    return false;
                }
                let is_master = self.tiled.iter().take(self.master_count).any(|&w| w == window);
                let signed = match (is_master, dir) {
                    (true, Direction::Right) | (false, Direction::Left) => step,
                    (true, Direction::Left) | (false, Direction::Right) => -step,
                    _ => return false,
                };
                let next = (self.master_ratio + signed).clamp(0.15, 0.85);
                if (next - self.master_ratio).abs() > f32::EPSILON {
                    self.master_ratio = next;
                    true
                } else {
                    false
                }
            }
            LayoutKind::Spiral => {
                let signed = if dir.is_positive() { step } else { -step };
                let next = (self.spiral_ratio + signed).clamp(0.2, 0.8);
                if (next - self.spiral_ratio).abs() > f32::EPSILON {
                    self.spiral_ratio = next;
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    /// Computes placements for all active tiled windows in this workspace into `out`.
    pub fn compute_placements(
        &self,
        area: Rect,
        cfg: &TilingConfig,
        out: &mut Vec<Placement>,
    ) {
        out.clear();
        if self.tiled.is_empty() || !area.is_valid() {
            return;
        }
        let params = LayoutParams {
            area,
            gaps: cfg.gaps,
            min_size: cfg.min_size,
            master_ratio: self.master_ratio,
            master_count: self.master_count,
            spiral_ratio: self.spiral_ratio,
            focused: self.focused,
        };
        if self.layout == LayoutKind::Bsp {
            self.bsp.compute_placements(&params, out);
        } else {
            compute_linear_layout(self.layout, &self.tiled, &params, out);
        }
    }

    pub fn layout_state(&self) -> WorkspaceLayoutState {
        WorkspaceLayoutState {
            id: self.id,
            name: self.name.clone(),
            layout: self.layout,
            master_ratio: self.master_ratio,
            master_count: self.master_count,
            spiral_ratio: self.spiral_ratio,
        }
    }
}

/// Manages all workspaces and window-to-workspace membership lookup.
#[derive(Clone, Debug)]
pub struct WorkspaceManager {
    workspaces: Vec<Workspace>,
    window_index: HashMap<WindowId, WorkspaceId>,
}

impl WorkspaceManager {
    pub fn new(cfg: &TilingConfig) -> Self {
        let count = cfg.workspace_count.max(1);
        let workspaces = (1..=count).map(|i| Workspace::new(WorkspaceId(i), cfg)).collect();
        Self {
            workspaces,
            window_index: HashMap::new(),
        }
    }

    pub fn workspaces(&self) -> &[Workspace] {
        &self.workspaces
    }

    pub fn get(&self, id: WorkspaceId) -> Option<&Workspace> {
        self.workspaces.iter().find(|w| w.id == id)
    }

    pub fn get_mut(&mut self, id: WorkspaceId) -> Option<&mut Workspace> {
        self.workspaces.iter_mut().find(|w| w.id == id)
    }

    pub fn workspace_of(&self, window: WindowId) -> Option<WorkspaceId> {
        self.window_index.get(&window).copied()
    }

    /// Ensures `count` workspaces exist without losing existing windows.
    pub fn resize_workspace_count(&mut self, count: u32, cfg: &TilingConfig) {
        let target = count.max(1);
        let cur = self.workspaces.len() as u32;
        if target > cur {
            for i in (cur + 1)..=target {
                self.workspaces.push(Workspace::new(WorkspaceId(i), cfg));
            }
        }
    }

    pub fn insert_window(
        &mut self,
        ws_id: WorkspaceId,
        window: WindowId,
        floating: bool,
        area: Rect,
    ) -> bool {
        if let Some(prev) = self.window_index.get(&window).copied() {
            if prev == ws_id {
                return false;
            }
            self.remove_window(window);
        }
        let Some(ws) = self.get_mut(ws_id) else {
            return false;
        };
        ws.insert(window, floating, area);
        self.window_index.insert(window, ws_id);
        true
    }

    pub fn remove_window(&mut self, window: WindowId) -> Option<WorkspaceId> {
        let ws_id = self.window_index.remove(&window)?;
        if let Some(ws) = self.get_mut(ws_id) {
            ws.remove(window);
        }
        Some(ws_id)
    }

    pub fn move_window(
        &mut self,
        window: WindowId,
        to_ws: WorkspaceId,
        floating: bool,
        area: Rect,
    ) -> Option<WorkspaceId> {
        let from_ws = self.workspace_of(window)?;
        if from_ws == to_ws || self.get(to_ws).is_none() {
            return None;
        }
        self.remove_window(window);
        self.insert_window(to_ws, window, floating, area);
        Some(from_ws)
    }

    pub fn snapshot_layouts(&self) -> PersistedWorkspaces {
        PersistedWorkspaces {
            workspaces: self.workspaces.iter().map(Workspace::layout_state).collect(),
        }
    }

    pub fn restore_layouts(&mut self, persisted: &PersistedWorkspaces, area: Rect) {
        for saved in &persisted.workspaces {
            if let Some(ws) = self.get_mut(saved.id) {
                ws.name = saved.name.clone();
                ws.master_ratio = saved.master_ratio.clamp(0.15, 0.85);
                ws.master_count = saved.master_count.clamp(1, 6);
                ws.spiral_ratio = saved.spiral_ratio.clamp(0.2, 0.8);
                ws.set_layout(saved.layout, area);
            }
        }
    }
}
