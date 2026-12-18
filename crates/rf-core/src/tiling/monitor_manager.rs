//! Multi-monitor state tracking, topology reconciliation, and directional traversal.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use super::layout_engine::{Direction, MonitorId, Rect, WindowId, WorkspaceId};

/// Snapshot of a physical display reported by the platform backend.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MonitorSnapshot {
    pub name: String,
    pub rect: Rect,
    pub work_area: Rect,
    pub dpi: u32,
    pub primary: bool,
}

/// Managed monitor state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Monitor {
    pub id: MonitorId,
    pub name: String,
    pub rect: Rect,
    pub work_area: Rect,
    pub dpi: u32,
    pub primary: bool,
    pub active_workspace: WorkspaceId,
    pub fullscreen_window: Option<WindowId>,
}

impl Monitor {
    pub fn scale(&self) -> f32 {
        (self.dpi.max(96) as f32) / 96.0
    }
}

/// Result of reconciling current monitors with a fresh OS display list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TopologyDelta {
    pub added: Vec<MonitorId>,
    pub removed: Vec<MonitorId>,
    pub resized: Vec<MonitorId>,
}

/// Tracks active displays in deterministic reading order (primary first, then left-to-right, top-to-bottom).
#[derive(Clone, Debug, Default)]
pub struct MonitorManager {
    monitors: Vec<Monitor>,
    next_id: u32,
    /// Remembers the last active workspace per monitor device name across disconnects.
    remembered_workspace: HashMap<String, WorkspaceId>,
}

impl MonitorManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn monitors(&self) -> &[Monitor] {
        &self.monitors
    }

    pub fn primary(&self) -> Option<&Monitor> {
        self.monitors.iter().find(|m| m.primary).or_else(|| self.monitors.first())
    }

    pub fn get(&self, id: MonitorId) -> Option<&Monitor> {
        self.monitors.iter().find(|m| m.id == id)
    }

    pub fn get_mut(&mut self, id: MonitorId) -> Option<&mut Monitor> {
        self.monitors.iter_mut().find(|m| m.id == id)
    }

    pub fn by_name(&self, name: &str) -> Option<&Monitor> {
        self.monitors
            .iter()
            .find(|m| m.name.eq_ignore_ascii_case(name))
    }

    pub fn monitor_for_point(&self, x: i32, y: i32) -> Option<MonitorId> {
        self.monitors
            .iter()
            .find(|m| m.rect.contains(x, y))
            .map(|m| m.id)
    }

    pub fn monitor_for_rect(&self, rect: Rect) -> Option<MonitorId> {
        let (cx, cy) = rect.center();
        if let Some(id) = self.monitor_for_point(cx, cy) {
            return Some(id);
        }
        // Fallback: largest intersection area, then primary.
        self.monitors
            .iter()
            .filter_map(|m| {
                let l = m.rect.left.max(rect.left);
                let t = m.rect.top.max(rect.top);
                let r = m.rect.right.min(rect.right);
                let b = m.rect.bottom.min(rect.bottom);
                let area = (r - l).max(0) as i64 * (b - t).max(0) as i64;
                (area > 0).then_some((area, m.id))
            })
            .max_by_key(|(area, _)| *area)
            .map(|(_, id)| id)
            .or_else(|| self.primary().map(|m| m.id))
    }

    /// Reconciles the managed monitor list against a fresh snapshot from the backend.
    pub fn reconcile(&mut self, mut snapshots: Vec<MonitorSnapshot>, workspace_count: u32) -> TopologyDelta {
        let mut delta = TopologyDelta::default();
        if snapshots.is_empty() {
            return delta;
        }
        // Deterministic ordering: primary first, then left-to-right, top-to-bottom.
        snapshots.sort_by(|a, b| {
            b.primary
                .cmp(&a.primary)
                .then(a.rect.left.cmp(&b.rect.left))
                .then(a.rect.top.cmp(&b.rect.top))
                .then(a.name.cmp(&b.name))
        });

        let mut old_by_name: HashMap<String, Monitor> = self
            .monitors
            .drain(..)
            .map(|m| (m.name.to_ascii_lowercase(), m))
            .collect();

        let mut used_ws: Vec<WorkspaceId> = Vec::new();
        let ws_max = workspace_count.max(1);

        // First pass: restore existing monitors so they keep their IDs and workspaces.
        let mut next_list = Vec::with_capacity(snapshots.len());
        let mut pending_new = Vec::new();
        for snap in snapshots {
            let key = snap.name.to_ascii_lowercase();
            if let Some(mut existing) = old_by_name.remove(&key) {
                let changed = existing.work_area != snap.work_area
                    || existing.rect != snap.rect
                    || existing.dpi != snap.dpi;
                existing.rect = snap.rect;
                existing.work_area = snap.work_area;
                existing.dpi = snap.dpi;
                existing.primary = snap.primary;
                if changed {
                    delta.resized.push(existing.id);
                }
                used_ws.push(existing.active_workspace);
                self.remembered_workspace
                    .insert(key, existing.active_workspace);
                next_list.push(existing);
            } else {
                pending_new.push(snap);
            }
        }

        // Remaining entries in old_by_name were disconnected.
        for (_, old) in old_by_name {
            self.remembered_workspace
                .insert(old.name.to_ascii_lowercase(), old.active_workspace);
            delta.removed.push(old.id);
        }

        // Second pass: add newly connected monitors, assigning unused or remembered workspaces.
        for snap in pending_new {
            let id = MonitorId(self.next_id);
            self.next_id += 1;
            let key = snap.name.to_ascii_lowercase();
            let ws = self
                .remembered_workspace
                .get(&key)
                .copied()
                .filter(|w| !used_ws.contains(w) && w.0 <= ws_max)
                .unwrap_or_else(|| {
                    (1..=ws_max)
                        .map(WorkspaceId)
                        .find(|w| !used_ws.contains(w))
                        .unwrap_or(WorkspaceId(1))
                });
            used_ws.push(ws);
            self.remembered_workspace.insert(key, ws);
            delta.added.push(id);
            next_list.push(Monitor {
                id,
                name: snap.name,
                rect: snap.rect,
                work_area: snap.work_area,
                dpi: snap.dpi,
                primary: snap.primary,
                active_workspace: ws,
                fullscreen_window: None,
            });
        }

        next_list.sort_by(|a, b| {
            b.primary
                .cmp(&a.primary)
                .then(a.rect.left.cmp(&b.rect.left))
                .then(a.rect.top.cmp(&b.rect.top))
                .then(a.name.cmp(&b.name))
        });
        self.monitors = next_list;
        delta
    }

    /// Sets the active workspace for `monitor`, remembering it by device name.
    pub fn set_active_workspace(&mut self, monitor: MonitorId, ws: WorkspaceId) {
        let key = if let Some(m) = self.monitors.iter_mut().find(|m| m.id == monitor) {
            m.active_workspace = ws;
            Some(m.name.to_ascii_lowercase())
        } else {
            None
        };
        if let Some(k) = key {
            self.remembered_workspace.insert(k, ws);
        }
    }

    /// Finds the monitor currently displaying `ws`, if any.
    pub fn monitor_showing_workspace(&self, ws: WorkspaceId) -> Option<MonitorId> {
        self.monitors
            .iter()
            .find(|m| m.active_workspace == ws)
            .map(|m| m.id)
    }

    /// Cycles to the next/previous monitor in sorted reading order.
    pub fn cycle(&self, current: MonitorId, forward: bool) -> Option<MonitorId> {
        if self.monitors.len() < 2 {
            return None;
        }
        let idx = self.monitors.iter().position(|m| m.id == current)?;
        let next = if forward {
            (idx + 1) % self.monitors.len()
        } else {
            (idx + self.monitors.len() - 1) % self.monitors.len()
        };
        Some(self.monitors[next].id)
    }

    /// Finds the nearest monitor in `dir` from `current`'s center.
    pub fn adjacent(&self, current: MonitorId, dir: Direction) -> Option<MonitorId> {
        let origin = self.get(current)?;
        let (ox, oy) = origin.rect.center();
        self.monitors
            .iter()
            .filter(|m| m.id != current)
            .filter_map(|m| {
                let (cx, cy) = m.rect.center();
                let dx = cx - ox;
                let dy = cy - oy;
                let valid = match dir {
                    Direction::Left => dx < 0,
                    Direction::Right => dx > 0,
                    Direction::Up => dy < 0,
                    Direction::Down => dy > 0,
                };
                if !valid {
                    return None;
                }
                let primary_dist = match dir {
                    Direction::Left | Direction::Right => dx.abs(),
                    Direction::Up | Direction::Down => dy.abs(),
                };
                let cross_dist = match dir {
                    Direction::Left | Direction::Right => dy.abs(),
                    Direction::Up | Direction::Down => dx.abs(),
                };
                let score = (primary_dist as i64) + (cross_dist as i64) * 2;
                Some((score, m.id))
            })
            .min_by_key(|(score, _)| *score)
            .map(|(_, id)| id)
    }
}
