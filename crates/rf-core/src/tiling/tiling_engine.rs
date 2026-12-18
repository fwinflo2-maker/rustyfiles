//! Window tracking, event-loop feedback suppression, backend abstraction,
//! core WindowManager orchestrator, and deterministic SimulatedBackend.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::configuration::TilingConfig;
use super::focus_manager::{FocusManager, find_neighbor_in_placements};
use super::layout_engine::{
    Direction, LayoutKind, MonitorId, Placement, Rect, WindowId, WorkspaceId,
};
use super::monitor_manager::{MonitorManager, MonitorSnapshot};
use super::window_rules::{WindowDescriptor, WindowRuleEngine};
use super::workspace_manager::{PersistedWorkspaces, WorkspaceManager};

/// Invisible DWM frame padding (`GetWindowRect` minus `DWMWA_EXTENDED_FRAME_BOUNDS`)
/// so tiled windows align cleanly to exact pixel gaps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BorderInsets {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl BorderInsets {
    /// Expands a desired visible rectangle into the Win32 outer `SetWindowPos` rectangle.
    pub const fn expand(self, visible: Rect) -> Rect {
        Rect::new(
            visible.left - self.left,
            visible.top - self.top,
            visible.right + self.right,
            visible.bottom + self.bottom,
        )
    }

    /// Shrinks a Win32 outer `GetWindowRect` rectangle into its visible frame rectangle.
    pub const fn shrink(self, outer: Rect) -> Rect {
        Rect::new(
            outer.left + self.left,
            outer.top + self.top,
            outer.right - self.right,
            outer.bottom - self.bottom,
        )
    }
}

/// Window metadata discovered from the OS or simulated backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveredWindow {
    pub id: WindowId,
    pub pid: u32,
    pub rect: Rect,
    pub border_insets: BorderInsets,
    pub minimized: bool,
    pub maximized: bool,
    pub fullscreen: bool,
    pub descriptor: WindowDescriptor,
}

/// Tracked runtime state for a managed window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrackedWindow {
    pub id: WindowId,
    pub pid: u32,
    pub descriptor: WindowDescriptor,
    pub rect: Rect,
    pub floating_rect: Rect,
    pub border_insets: BorderInsets,
    pub monitor: MonitorId,
    pub workspace: WorkspaceId,
    pub floating: bool,
    pub minimized: bool,
    pub maximized: bool,
    pub fullscreen: bool,
    pub hidden_by_wm: bool,
    pub user_moving: bool,
    /// Number of consecutive failed placement attempts (stops retrying elevated/locked windows).
    pub placement_failures: u8,
}

/// Placement instruction handed to [`WindowBackend::apply_placements`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BackendPlacement {
    pub window: WindowId,
    /// Visible target rectangle in physical screen coordinates.
    pub visible_rect: Rect,
    /// Actual OS target rectangle including [`BorderInsets`].
    pub outer_rect: Rect,
    pub restore_if_maximized: bool,
}

/// Prevents infinite feedback loops when `SetWindowPos` emits `LocationChanged` events.
#[derive(Clone, Debug, Default)]
pub struct SuppressionTracker {
    entries: HashMap<WindowId, (Rect, u64)>,
}

impl SuppressionTracker {
    /// Records that `window` was programmatically moved to `outer_rect` at `now_ms`.
    pub fn record(&mut self, window: WindowId, outer_rect: Rect, now_ms: u64) {
        self.entries.insert(window, (outer_rect, now_ms.saturating_add(300)));
    }

    /// Returns `true` if `rect` matches an in-flight programmatic placement that has not expired.
    pub fn is_suppressed(&mut self, window: WindowId, rect: Rect, now_ms: u64) -> bool {
        let Some(&(expected, until_ms)) = self.entries.get(&window) else {
            return false;
        };
        if now_ms > until_ms {
            self.entries.remove(&window);
            return false;
        }
        // Tolerate 2px DPI rounding jitter.
        let near = (rect.left - expected.left).abs() <= 2
            && (rect.top - expected.top).abs() <= 2
            && (rect.right - expected.right).abs() <= 2
            && (rect.bottom - expected.bottom).abs() <= 2;
        if near {
            return true;
        }
        false
    }

    pub fn clear(&mut self, window: WindowId) {
        self.entries.remove(&window);
    }

    pub fn prune(&mut self, now_ms: u64) {
        self.entries.retain(|_, &mut (_, until)| now_ms <= until);
    }
}

/// Events fed into [`WindowManager`] from Win32 hooks or test scripts.
#[derive(Clone, Debug, PartialEq)]
pub enum WmEvent {
    SyncDesktop { now_ms: u64 },
    WindowCreated(DiscoveredWindow, u64),
    WindowUpdated(DiscoveredWindow, u64),
    WindowDestroyed(WindowId, u64),
    WindowHidden(WindowId, u64),
    WindowMinimized(WindowId, u64),
    WindowRestored(WindowId, u64),
    WindowFocused(WindowId, u64),
    UserMoveSizeStart(WindowId),
    UserMoveSizeEnd(WindowId, Rect, u64),
    LocationChanged(WindowId, Rect, u64),
    MonitorTopologyChanged(u64),
    PointerMoved { x: i32, y: i32, now_ms: u64 },
    ConfigUpdated(TilingConfig, u64),
}

/// User or UI commands dispatched to [`WindowManager`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WmCommand {
    FocusDirection(Direction),
    MoveDirection(Direction),
    ResizeDirection(Direction),
    SetLayout(LayoutKind),
    CycleLayout { forward: bool },
    ToggleFloating,
    ToggleFullscreen,
    ToggleSplit,
    Balance,
    Retile,
    SwitchWorkspace(WorkspaceId),
    MoveWindowToWorkspace(WorkspaceId),
    FocusMonitor { forward: bool },
    MoveWindowToMonitor { forward: bool },
    FocusWindow(WindowId),
    SetWindowFloating { window: WindowId, floating: bool },
}

/// Read-only status summary exposed to GPUI UI.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkspaceStatus {
    pub id: WorkspaceId,
    pub name: String,
    pub layout: LayoutKind,
    pub window_count: usize,
    pub tiled_count: usize,
    pub floating_count: usize,
    pub active_on_monitor: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WmStatusSnapshot {
    pub active_workspace: WorkspaceId,
    pub active_layout: LayoutKind,
    pub focused_window: Option<WindowId>,
    pub focused_floating: bool,
    pub monitor_count: usize,
    pub managed_windows: usize,
    pub workspaces: Vec<WorkspaceStatus>,
}

/// Platform abstraction for window discovery and manipulation.
pub trait WindowBackend {
    fn monitors(&self) -> Vec<MonitorSnapshot>;
    fn discover_windows(&self) -> Vec<DiscoveredWindow>;
    fn inspect_window(&self, window: WindowId) -> Option<DiscoveredWindow>;
    fn foreground_window(&self) -> Option<WindowId>;
    fn window_under_cursor(&self) -> Option<(WindowId, (i32, i32))>;
    fn apply_placements(&mut self, ops: &[BackendPlacement]) -> Vec<(WindowId, bool)>;
    fn show_window(&mut self, window: WindowId, visible: bool);
    fn focus_window(&mut self, window: WindowId) -> bool;
    fn warp_cursor(&mut self, x: i32, y: i32);
    fn set_active_border(&mut self, active: Option<WindowId>, color_rgb: u32);
    fn restore_all_hidden(&mut self, windows: &[WindowId]);
}

/// Pure tiling window manager state machine operating against a [`WindowBackend`].
pub struct WindowManager {
    config: TilingConfig,
    monitors: MonitorManager,
    workspaces: WorkspaceManager,
    focus: FocusManager,
    rules: WindowRuleEngine,
    windows: HashMap<WindowId, TrackedWindow>,
    ignored_windows: HashSet<WindowId>,
    suppression: SuppressionTracker,
    active_monitor: Option<MonitorId>,
    placement_scratch: Vec<Placement>,
    backend_ops_scratch: Vec<BackendPlacement>,
    last_border_window: Option<WindowId>,
}

impl WindowManager {
    pub fn new(config: TilingConfig) -> Self {
        let config = config.sanitized();
        let rules = WindowRuleEngine::new(config.rules.clone());
        let workspaces = WorkspaceManager::new(&config);
        Self {
            config,
            monitors: MonitorManager::new(),
            workspaces,
            focus: FocusManager::new(),
            rules,
            windows: HashMap::new(),
            ignored_windows: HashSet::new(),
            suppression: SuppressionTracker::default(),
            active_monitor: None,
            placement_scratch: Vec::with_capacity(32),
            backend_ops_scratch: Vec::with_capacity(32),
            last_border_window: None,
        }
    }

    pub fn config(&self) -> &TilingConfig {
        &self.config
    }

    pub fn tracked_windows(&self) -> &HashMap<WindowId, TrackedWindow> {
        &self.windows
    }

    pub fn monitors(&self) -> &MonitorManager {
        &self.monitors
    }

    pub fn workspaces(&self) -> &WorkspaceManager {
        &self.workspaces
    }

    pub fn snapshot_layouts(&self) -> PersistedWorkspaces {
        self.workspaces.snapshot_layouts()
    }

    pub fn restore_layouts(&mut self, persisted: &PersistedWorkspaces) {
        let area = self
            .monitors
            .primary()
            .map(|m| m.work_area)
            .unwrap_or(Rect::from_xywh(0, 0, 1920, 1080));
        self.workspaces.restore_layouts(persisted, area);
    }

    pub fn status_snapshot(&self) -> WmStatusSnapshot {
        let active_mon = self
            .active_monitor
            .and_then(|id| self.monitors.get(id))
            .or_else(|| self.monitors.primary());
        let active_ws = active_mon.map(|m| m.active_workspace).unwrap_or(WorkspaceId(1));
        let active_layout = self
            .workspaces
            .get(active_ws)
            .map(|w| w.layout)
            .unwrap_or(self.config.default_layout);
        let focused = self.focus.active_window;
        let focused_floating = focused
            .and_then(|id| self.windows.get(&id))
            .is_some_and(|w| w.floating);

        let workspaces = self
            .workspaces
            .workspaces()
            .iter()
            .map(|ws| {
                let active_on = self
                    .monitors
                    .monitors()
                    .iter()
                    .find(|m| m.active_workspace == ws.id)
                    .map(|m| m.name.clone());
                WorkspaceStatus {
                    id: ws.id,
                    name: ws.name.clone(),
                    layout: ws.layout,
                    window_count: ws.window_count(),
                    tiled_count: ws.tiled.len(),
                    floating_count: ws.floating.len(),
                    active_on_monitor: active_on,
                }
            })
            .collect();

        WmStatusSnapshot {
            active_workspace: active_ws,
            active_layout,
            focused_window: focused,
            focused_floating,
            monitor_count: self.monitors.monitors().len(),
            managed_windows: self.windows.len(),
            workspaces,
        }
    }

    /// Reconciles monitors, discovers existing desktop windows, and tiles visible workspaces.
    pub fn sync_desktop(&mut self, backend: &mut dyn WindowBackend, now_ms: u64) {
        self.reconcile_monitors(backend, now_ms);
        let discovered = backend.discover_windows();
        let live_ids: HashSet<WindowId> = discovered.iter().map(|w| w.id).collect();

        // Remove windows that vanished.
        let stale: Vec<WindowId> = self
            .windows
            .keys()
            .copied()
            .filter(|id| !live_ids.contains(id))
            .collect();
        for id in stale {
            self.remove_window_internal(id);
        }
        self.ignored_windows.retain(|id| live_ids.contains(id));

        for win in discovered {
            self.upsert_discovered(win, now_ms);
        }

        if let Some(fg) = backend.foreground_window() {
            if self.windows.contains_key(&fg) {
                self.set_focused_internal(fg);
            }
        }

        self.retile_all_visible(backend, now_ms);
        self.sync_active_border(backend);
    }

    /// Restores any windows hidden on inactive workspaces before shutting down.
    pub fn shutdown(&mut self, backend: &mut dyn WindowBackend) {
        let mut hidden = Vec::new();
        for win in self.windows.values_mut() {
            if win.hidden_by_wm {
                hidden.push(win.id);
                win.hidden_by_wm = false;
            }
        }
        if !hidden.is_empty() {
            backend.restore_all_hidden(&hidden);
        }
        if self.last_border_window.take().is_some() {
            backend.set_active_border(None, 0);
        }
    }

    /// Handles an incoming OS or test event.
    pub fn handle_event(&mut self, event: WmEvent, backend: &mut dyn WindowBackend) {
        match event {
            WmEvent::SyncDesktop { now_ms } => self.sync_desktop(backend, now_ms),
            WmEvent::MonitorTopologyChanged(now_ms) => {
                self.reconcile_monitors(backend, now_ms);
                self.retile_all_visible(backend, now_ms);
                self.sync_active_border(backend);
            }
            WmEvent::WindowCreated(win, now_ms) | WmEvent::WindowUpdated(win, now_ms) => {
                let id = win.id;
                let ws_before = self.windows.get(&id).map(|w| w.workspace);
                if self.upsert_discovered(win, now_ms) {
                    if let Some(w) = self.windows.get(&id).cloned() {
                        self.ensure_visibility_for_window(id, backend);
                        self.retile_workspace(w.workspace, backend, now_ms);
                        if let Some(prev_ws) = ws_before.filter(|&p| p != w.workspace) {
                            self.retile_workspace(prev_ws, backend, now_ms);
                        }
                    }
                    self.sync_active_border(backend);
                }
            }
            WmEvent::WindowDestroyed(id, now_ms) => {
                self.ignored_windows.remove(&id);
                self.suppression.clear(id);
                if let Some(removed) = self.remove_window_internal(id) {
                    self.retile_workspace(removed.workspace, backend, now_ms);
                    self.sync_active_border(backend);
                }
            }
            WmEvent::WindowHidden(id, now_ms) => {
                // Switching workspaces issues ShowWindowAsync(SW_HIDE), which causes Windows to emit
                // EVENT_OBJECT_HIDE; keep hidden_by_wm windows tracked on their inactive workspace.
                if self.windows.get(&id).is_some_and(|w| w.hidden_by_wm) {
                    return;
                }
                self.ignored_windows.remove(&id);
                self.suppression.clear(id);
                if let Some(removed) = self.remove_window_internal(id) {
                    self.retile_workspace(removed.workspace, backend, now_ms);
                    self.sync_active_border(backend);
                }
            }
            WmEvent::WindowMinimized(id, now_ms) => {
                let Some(win) = self.windows.get_mut(&id) else {
                    return;
                };
                if win.minimized {
                    return;
                }
                win.minimized = true;
                win.fullscreen = false;
                let ws_id = win.workspace;
                let mon_id = win.monitor;
                if let Some(ws) = self.workspaces.get_mut(ws_id) {
                    ws.set_minimized(id, true, win.floating, Rect::default());
                }
                if let Some(m) = self.monitors.get_mut(mon_id) {
                    if m.fullscreen_window == Some(id) {
                        m.fullscreen_window = None;
                    }
                }
                self.retile_workspace(ws_id, backend, now_ms);
                self.sync_active_border(backend);
            }
            WmEvent::WindowRestored(id, now_ms) => {
                if let Some(fresh) = backend.inspect_window(id) {
                    let was_min = self.windows.get(&id).is_some_and(|w| w.minimized);
                    if was_min {
                        let area = self.workspace_area(
                            self.windows.get(&id).map(|w| w.workspace).unwrap_or(WorkspaceId(1)),
                        );
                        if let Some(win) = self.windows.get_mut(&id) {
                            win.minimized = false;
                            win.maximized = fresh.maximized;
                            win.fullscreen = fresh.fullscreen;
                            let ws_id = win.workspace;
                            let floating = win.floating;
                            if let Some(ws) = self.workspaces.get_mut(ws_id) {
                                ws.set_minimized(id, false, floating, area);
                            }
                            self.retile_workspace(ws_id, backend, now_ms);
                            self.sync_active_border(backend);
                            return;
                        }
                    }
                    self.handle_event(WmEvent::WindowUpdated(fresh, now_ms), backend);
                }
            }
            WmEvent::WindowFocused(id, now_ms) => {
                if !self.windows.contains_key(&id) {
                    if !self.ignored_windows.contains(&id) {
                        if let Some(fresh) = backend.inspect_window(id) {
                            self.upsert_discovered(fresh, now_ms);
                        }
                    }
                }
                if let Some((ws_id, hidden)) = self.windows.get(&id).map(|w| (w.workspace, w.hidden_by_wm)) {
                    if !self.is_workspace_visible(ws_id) {
                        self.switch_workspace_internal(ws_id, backend, now_ms);
                    }
                    if hidden {
                        if let Some(win) = self.windows.get_mut(&id) {
                            if win.hidden_by_wm {
                                backend.show_window(id, true);
                                win.hidden_by_wm = false;
                            }
                        }
                    }
                    self.set_focused_internal(id);
                    // Monocle layout switches active visible window when focus changes.
                    if self.workspaces.get(ws_id).is_some_and(|w| w.layout == LayoutKind::Monocle) {
                        self.retile_workspace(ws_id, backend, now_ms);
                    }
                    self.sync_active_border(backend);
                }
            }
            WmEvent::UserMoveSizeStart(id) => {
                if let Some(win) = self.windows.get_mut(&id) {
                    win.user_moving = true;
                }
            }
            WmEvent::UserMoveSizeEnd(id, new_outer_rect, now_ms) => {
                let Some(mut win) = self.windows.get_mut(&id).cloned() else {
                    return;
                };
                win.user_moving = false;
                win.rect = win.border_insets.shrink(new_outer_rect);
                if win.floating {
                    win.floating_rect = win.rect;
                    if let Some(mon) = self.monitors.monitor_for_rect(win.rect) {
                        win.monitor = mon;
                        if let Some(m) = self.monitors.get(mon) {
                            win.workspace = m.active_workspace;
                        }
                    }
                    self.windows.insert(id, win);
                    return;
                }
                if let Some(w_mut) = self.windows.get_mut(&id) {
                    w_mut.user_moving = false;
                    w_mut.rect = win.rect;
                }
                // If user dragged a tiled window across another tiled window on the same workspace, swap them!
                let (cx, cy) = win.rect.center();
                let target_ws = self
                    .monitors
                    .monitor_for_point(cx, cy)
                    .and_then(|m| self.monitors.get(m))
                    .map(|m| m.active_workspace)
                    .unwrap_or(win.workspace);

                if target_ws != win.workspace {
                    self.move_window_to_workspace_internal(id, target_ws, backend, now_ms);
                    return;
                }

                let area = self.workspace_area(win.workspace);
                let mut swap_target = None;
                if let Some(ws) = self.workspaces.get(win.workspace) {
                    ws.compute_placements(area, &self.config, &mut self.placement_scratch);
                    swap_target = self
                        .placement_scratch
                        .iter()
                        .find(|p| p.window != id && p.rect.contains(cx, cy))
                        .map(|p| p.window);
                }
                if let Some(other) = swap_target {
                    if let Some(ws) = self.workspaces.get_mut(win.workspace) {
                        ws.swap_tiled(id, other);
                    }
                }
                self.retile_workspace(win.workspace, backend, now_ms);
            }
            WmEvent::LocationChanged(id, outer_rect, now_ms) => {
                if self.suppression.is_suppressed(id, outer_rect, now_ms) {
                    return;
                }
                let Some((ws_id, mon_id, was_special, visible, floating)) = self.windows.get_mut(&id).and_then(|win| {
                    if win.user_moving {
                        return None;
                    }
                    let visible = win.border_insets.shrink(outer_rect);
                    win.rect = visible;
                    if win.floating {
                        win.floating_rect = visible;
                    }
                    Some((
                        win.workspace,
                        win.monitor,
                        win.fullscreen || win.maximized,
                        visible,
                        win.floating,
                    ))
                }) else {
                    return;
                };
                // Re-inspect when a window enters monitor-covering bounds (native F11/fullscreen/maximize)
                // or leaves fullscreen/maximized state so tiling suspends and resumes reliably.
                let mon_covers = self.monitors.get(mon_id).is_some_and(|m| {
                    visible.left <= m.rect.left
                        && visible.top <= m.rect.top
                        && visible.right >= m.rect.right
                        && visible.bottom >= m.rect.bottom
                });
                if !floating && (was_special || mon_covers) {
                    if let Some(fresh) = backend.inspect_window(id) {
                        if self.upsert_discovered(fresh, now_ms) {
                            self.retile_workspace(ws_id, backend, now_ms);
                            self.sync_active_border(backend);
                        }
                    }
                }
            }
            WmEvent::PointerMoved { x, y, now_ms } => {
                if !self.config.focus_follows_cursor {
                    return;
                }
                if let Some(mon_id) = self.monitors.monitor_for_point(x, y) {
                    self.active_monitor = Some(mon_id);
                }
                let Some((under, _)) = backend.window_under_cursor() else {
                    return;
                };
                if !self.windows.contains_key(&under) {
                    return;
                }
                if self.focus.should_focus_under_cursor(under, now_ms) {
                    if backend.focus_window(under) {
                        self.set_focused_internal(under);
                        self.sync_active_border(backend);
                    }
                }
            }
            WmEvent::ConfigUpdated(cfg, now_ms) => {
                let sanitized = cfg.sanitized();
                let count_changed = sanitized.workspace_count != self.config.workspace_count;
                let rules_changed = sanitized.rules != self.config.rules;
                self.config = sanitized;
                if count_changed {
                    self.workspaces
                        .resize_workspace_count(self.config.workspace_count, &self.config);
                }
                if rules_changed {
                    self.rules.set_rules(self.config.rules.clone());
                    self.ignored_windows.clear();
                    self.sync_desktop(backend, now_ms);
                    return;
                }
                self.retile_all_visible(backend, now_ms);
                self.sync_active_border(backend);
            }
        }
    }

    /// Executes a user command against the tiling state.
    pub fn handle_command(
        &mut self,
        cmd: WmCommand,
        backend: &mut dyn WindowBackend,
        now_ms: u64,
    ) {
        match cmd {
            WmCommand::FocusDirection(dir) => self.cmd_focus_direction(dir, backend, now_ms),
            WmCommand::MoveDirection(dir) => self.cmd_move_direction(dir, backend, now_ms),
            WmCommand::ResizeDirection(dir) => self.cmd_resize_direction(dir, backend, now_ms),
            WmCommand::SetLayout(kind) => {
                if let Some(ws_id) = self.active_workspace_id() {
                    let area = self.workspace_area(ws_id);
                    if let Some(ws) = self.workspaces.get_mut(ws_id) {
                        ws.set_layout(kind, area);
                    }
                    self.retile_workspace(ws_id, backend, now_ms);
                }
            }
            WmCommand::CycleLayout { forward } => {
                if let Some(ws_id) = self.active_workspace_id() {
                    let area = self.workspace_area(ws_id);
                    if let Some(ws) = self.workspaces.get_mut(ws_id) {
                        let next = if forward { ws.layout.next() } else { ws.layout.prev() };
                        ws.set_layout(next, area);
                    }
                    self.retile_workspace(ws_id, backend, now_ms);
                }
            }
            WmCommand::ToggleFloating => {
                if let Some(focused) = self.focus.active_window {
                    if let Some(win) = self.windows.get(&focused) {
                        let next = !win.floating;
                        self.set_window_floating_internal(focused, next, backend, now_ms);
                    }
                }
            }
            WmCommand::SetWindowFloating { window, floating } => {
                self.set_window_floating_internal(window, floating, backend, now_ms);
            }
            WmCommand::ToggleFullscreen => {
                if let Some(focused) = self.focus.active_window {
                    if let Some(win) = self.windows.get_mut(&focused) {
                        win.fullscreen = !win.fullscreen;
                        let fs = win.fullscreen;
                        let ws_id = win.workspace;
                        let mon_id = win.monitor;
                        let mon_rect = self.monitors.get(mon_id).map(|m| m.rect);
                        let insets = win.border_insets;
                        if let Some(ws) = self.workspaces.get_mut(ws_id) {
                            ws.fullscreen = if fs { Some(focused) } else { None };
                        }
                        if let Some(mon) = self.monitors.get_mut(mon_id) {
                            mon.fullscreen_window = if fs { Some(focused) } else { None };
                        }
                        if fs {
                            if let Some(r) = mon_rect {
                                let outer = insets.expand(r);
                                self.suppression.record(focused, outer, now_ms);
                                let op = BackendPlacement {
                                    window: focused,
                                    visible_rect: r,
                                    outer_rect: outer,
                                    restore_if_maximized: true,
                                };
                                let res = backend.apply_placements(&[op]);
                                if res.first().is_some_and(|(_, ok)| *ok) {
                                    if let Some(w_mut) = self.windows.get_mut(&focused) {
                                        w_mut.rect = r;
                                        w_mut.maximized = false;
                                    }
                                }
                            }
                        } else {
                            self.retile_workspace(ws_id, backend, now_ms);
                        }
                    }
                }
            }
            WmCommand::ToggleSplit => {
                if let Some(focused) = self.focus.active_window {
                    if let Some(ws_id) = self.workspaces.workspace_of(focused) {
                        if let Some(ws) = self.workspaces.get_mut(ws_id) {
                            if ws.bsp.toggle_split(focused) {
                                self.retile_workspace(ws_id, backend, now_ms);
                            }
                        }
                    }
                }
            }
            WmCommand::Balance => {
                if let Some(ws_id) = self.active_workspace_id() {
                    if let Some(ws) = self.workspaces.get_mut(ws_id) {
                        if ws.bsp.balance() {
                            self.retile_workspace(ws_id, backend, now_ms);
                        }
                    }
                }
            }
            WmCommand::Retile => {
                self.retile_all_visible(backend, now_ms);
            }
            WmCommand::SwitchWorkspace(target_ws) => {
                self.switch_workspace_internal(target_ws, backend, now_ms);
            }
            WmCommand::MoveWindowToWorkspace(target_ws) => {
                if let Some(focused) = self.focus.active_window {
                    self.move_window_to_workspace_internal(focused, target_ws, backend, now_ms);
                }
            }
            WmCommand::FocusMonitor { forward } => {
                let Some(cur) = self.active_monitor_id() else {
                    return;
                };
                let Some(next) = self.monitors.cycle(cur, forward) else {
                    return;
                };
                self.focus_monitor_internal(next, backend, now_ms);
            }
            WmCommand::MoveWindowToMonitor { forward } => {
                let Some(focused) = self.focus.active_window else {
                    return;
                };
                let Some(cur_mon) = self.windows.get(&focused).map(|w| w.monitor) else {
                    return;
                };
                let Some(next_mon) = self.monitors.cycle(cur_mon, forward) else {
                    return;
                };
                let Some(target_ws) = self.monitors.get(next_mon).map(|m| m.active_workspace) else {
                    return;
                };
                self.move_window_to_workspace_internal(focused, target_ws, backend, now_ms);
                self.focus_window_and_warp(focused, backend, now_ms);
            }
            WmCommand::FocusWindow(id) => {
                if self.windows.contains_key(&id) {
                    if let Some(win) = self.windows.get(&id) {
                        let ws = win.workspace;
                        if !self.is_workspace_visible(ws) {
                            self.switch_workspace_internal(ws, backend, now_ms);
                        }
                    }
                    self.focus_window_and_warp(id, backend, now_ms);
                }
            }
        }
        self.sync_active_border(backend);
    }

    fn active_monitor_id(&self) -> Option<MonitorId> {
        self.active_monitor
            .filter(|id| self.monitors.get(*id).is_some())
            .or_else(|| self.monitors.primary().map(|m| m.id))
    }

    fn active_workspace_id(&self) -> Option<WorkspaceId> {
        self.active_monitor_id()
            .and_then(|id| self.monitors.get(id))
            .map(|m| m.active_workspace)
    }

    fn is_workspace_visible(&self, ws_id: WorkspaceId) -> bool {
        self.monitors
            .monitors()
            .iter()
            .any(|m| m.active_workspace == ws_id)
    }

    fn workspace_area(&self, ws_id: WorkspaceId) -> Rect {
        self.monitors
            .monitors()
            .iter()
            .find(|m| m.active_workspace == ws_id)
            .or_else(|| self.monitors.primary())
            .map(|m| m.work_area)
            .unwrap_or(Rect::from_xywh(0, 0, 1920, 1080))
    }

    fn monitor_for_workspace(&self, ws_id: WorkspaceId) -> Option<MonitorId> {
        self.monitors
            .monitor_showing_workspace(ws_id)
            .or_else(|| self.monitors.primary().map(|m| m.id))
    }

    fn reconcile_monitors(&mut self, backend: &dyn WindowBackend, _now_ms: u64) {
        let snaps = backend.monitors();
        let delta = self.monitors.reconcile(snaps, self.config.workspace_count);
        if self.active_monitor.is_none_or(|id| self.monitors.get(id).is_none()) {
            self.active_monitor = self.monitors.primary().map(|m| m.id);
        }

        // If a monitor disappeared, migrate any windows still pointing to it onto the primary monitor.
        if !delta.removed.is_empty() {
            if let Some(fallback) = self.monitors.primary().map(|m| (m.id, m.active_workspace, m.work_area)) {
                let visible_ws: HashSet<WorkspaceId> = self
                    .monitors
                    .monitors()
                    .iter()
                    .map(|m| m.active_workspace)
                    .collect();
                let mut rehomed = Vec::new();
                for win in self.windows.values_mut() {
                    if delta.removed.contains(&win.monitor) {
                        win.monitor = fallback.0;
                        if !visible_ws.contains(&win.workspace) {
                            rehomed.push((win.id, win.floating));
                            win.workspace = fallback.1;
                        }
                    }
                }
                for (id, floating) in rehomed {
                    self.workspaces.move_window(id, fallback.1, floating, fallback.2);
                }
            }
        }
    }

    fn upsert_discovered(&mut self, d: DiscoveredWindow, _now_ms: u64) -> bool {
        let verdict = self.rules.evaluate(&d.descriptor);
        if !verdict.managed {
            self.ignored_windows.insert(d.id);
            self.remove_window_internal(d.id);
            return false;
        }
        self.ignored_windows.remove(&d.id);

        if let Some(existing) = self.windows.get(&d.id).map(|w| {
            (w.workspace, w.monitor, w.floating, w.fullscreen, w.minimized, w.maximized)
        }) {
            let (ws_id, mon_id, floating, prev_fs, prev_min, prev_max) = existing;
            if let Some(w_mut) = self.windows.get_mut(&d.id) {
                w_mut.rect = d.rect;
                w_mut.border_insets = d.border_insets;
                w_mut.minimized = d.minimized;
                w_mut.maximized = d.maximized;
                w_mut.fullscreen = d.fullscreen;
                w_mut.descriptor = d.descriptor;
                if d.fullscreen != prev_fs || d.minimized != prev_min {
                    w_mut.placement_failures = 0;
                }
            }
            if d.minimized != prev_min {
                let area = self.workspace_area(ws_id);
                if let Some(ws) = self.workspaces.get_mut(ws_id) {
                    ws.set_minimized(d.id, d.minimized, floating, area);
                }
            }
            if d.fullscreen != prev_fs {
                if let Some(ws) = self.workspaces.get_mut(ws_id) {
                    if d.fullscreen {
                        ws.fullscreen = Some(d.id);
                    } else if ws.fullscreen == Some(d.id) {
                        ws.fullscreen = None;
                    }
                }
                if let Some(m) = self.monitors.get_mut(mon_id) {
                    if d.fullscreen {
                        m.fullscreen_window = Some(d.id);
                    } else if m.fullscreen_window == Some(d.id) {
                        m.fullscreen_window = None;
                    }
                }
            }
            return d.fullscreen != prev_fs || d.minimized != prev_min || (d.maximized && !prev_max);
        }

        let target_monitor = verdict
            .monitor_name
            .as_deref()
            .and_then(|name| self.monitors.by_name(name))
            .map(|m| m.id)
            .or_else(|| self.monitors.monitor_for_rect(d.rect))
            .or_else(|| self.monitors.primary().map(|m| m.id))
            .unwrap_or(MonitorId(0));

        let target_ws = verdict
            .workspace
            .filter(|w| self.workspaces.get(*w).is_some())
            .or_else(|| self.monitors.get(target_monitor).map(|m| m.active_workspace))
            .unwrap_or(WorkspaceId(1));

        let effective_monitor = self.monitor_for_workspace(target_ws).unwrap_or(target_monitor);
        let area = self.workspace_area(target_ws);

        let tracked = TrackedWindow {
            id: d.id,
            pid: d.pid,
            descriptor: d.descriptor,
            rect: d.rect,
            floating_rect: d.rect,
            border_insets: d.border_insets,
            monitor: effective_monitor,
            workspace: target_ws,
            floating: verdict.floating,
            minimized: d.minimized,
            maximized: d.maximized,
            fullscreen: d.fullscreen,
            hidden_by_wm: false,
            user_moving: false,
            placement_failures: 0,
        };
        self.windows.insert(d.id, tracked);
        if d.minimized {
            self.workspaces.insert_window(target_ws, d.id, verdict.floating, area);
            if let Some(ws) = self.workspaces.get_mut(target_ws) {
                ws.set_minimized(d.id, true, verdict.floating, area);
            }
        } else {
            self.workspaces.insert_window(target_ws, d.id, verdict.floating, area);
        }
        if d.fullscreen {
            if let Some(ws) = self.workspaces.get_mut(target_ws) {
                ws.fullscreen = Some(d.id);
            }
            if let Some(m) = self.monitors.get_mut(effective_monitor) {
                m.fullscreen_window = Some(d.id);
            }
        }
        true
    }

    fn remove_window_internal(&mut self, id: WindowId) -> Option<TrackedWindow> {
        let removed = self.windows.remove(&id)?;
        self.workspaces.remove_window(id);
        if let Some(m) = self.monitors.get_mut(removed.monitor) {
            if m.fullscreen_window == Some(id) {
                m.fullscreen_window = None;
            }
        }
        if self.focus.active_window == Some(id) {
            let next = self
                .workspaces
                .get(removed.workspace)
                .and_then(|w| w.focused);
            self.focus.set_active(next);
        }
        Some(removed)
    }

    fn set_focused_internal(&mut self, id: WindowId) {
        let Some(win) = self.windows.get(&id) else {
            return;
        };
        self.active_monitor = Some(win.monitor);
        let ws_id = win.workspace;
        if let Some(ws) = self.workspaces.get_mut(ws_id) {
            ws.record_focus(id);
        }
        self.focus.set_active(Some(id));
    }

    fn focus_window_and_warp(
        &mut self,
        id: WindowId,
        backend: &mut dyn WindowBackend,
        now_ms: u64,
    ) {
        if backend.focus_window(id) {
            self.focus.note_programmatic_focus(id, now_ms);
            if let Some(win) = self.windows.get(&id) {
                self.active_monitor = Some(win.monitor);
                let ws_id = win.workspace;
                let (cx, cy) = win.rect.center();
                if let Some(ws) = self.workspaces.get_mut(ws_id) {
                    ws.record_focus(id);
                }
                if self.config.cursor_follows_focus {
                    backend.warp_cursor(cx, cy);
                }
            }
        }
    }

    fn ensure_visibility_for_window(&mut self, id: WindowId, backend: &mut dyn WindowBackend) {
        let Some(ws_id) = self.windows.get(&id).map(|w| w.workspace) else {
            return;
        };
        let visible = self.is_workspace_visible(ws_id);
        if let Some(win) = self.windows.get_mut(&id) {
            if !visible && !win.hidden_by_wm {
                backend.show_window(id, false);
                win.hidden_by_wm = true;
            } else if visible && win.hidden_by_wm {
                backend.show_window(id, true);
                win.hidden_by_wm = false;
            }
        }
    }

    fn set_window_floating_internal(
        &mut self,
        id: WindowId,
        floating: bool,
        backend: &mut dyn WindowBackend,
        now_ms: u64,
    ) {
        let Some(win) = self.windows.get(&id).cloned() else {
            return;
        };
        if win.floating == floating {
            return;
        }
        let area = self.workspace_area(win.workspace);
        if let Some(ws) = self.workspaces.get_mut(win.workspace) {
            let Some(now_floating) = ws.toggle_floating(id, area) else {
                return;
            };
            if let Some(w) = self.windows.get_mut(&id) {
                w.floating = now_floating;
                if now_floating {
                    let restore = w.floating_rect.fit_inside(area);
                    let outer = w.border_insets.expand(restore);
                    self.suppression.record(id, outer, now_ms);
                    let _ = backend.apply_placements(&[BackendPlacement {
                        window: id,
                        visible_rect: restore,
                        outer_rect: outer,
                        restore_if_maximized: true,
                    }]);
                }
            }
        }
        self.retile_workspace(win.workspace, backend, now_ms);
    }

    fn switch_workspace_internal(
        &mut self,
        target_ws: WorkspaceId,
        backend: &mut dyn WindowBackend,
        now_ms: u64,
    ) {
        if self.workspaces.get(target_ws).is_none() {
            return;
        }
        let Some(cur_mon) = self.active_monitor_id() else {
            return;
        };
        let Some(prev_ws) = self.monitors.get(cur_mon).map(|m| m.active_workspace) else {
            return;
        };
        if prev_ws == target_ws {
            return;
        }

        // Never allow two monitors to claim the same active workspace concurrently.
        if let Some(other_mon) = self.monitors.monitor_showing_workspace(target_ws) {
            if other_mon != cur_mon {
                if self.config.per_monitor_workspaces {
                    self.monitors.set_active_workspace(other_mon, prev_ws);
                    self.monitors.set_active_workspace(cur_mon, target_ws);
                    self.reassign_workspace_monitor(prev_ws, other_mon);
                    self.reassign_workspace_monitor(target_ws, cur_mon);
                    self.retile_workspace(prev_ws, backend, now_ms);
                    self.retile_workspace(target_ws, backend, now_ms);
                    if let Some(f) = self.workspaces.get(target_ws).and_then(|w| w.focused) {
                        self.focus_window_and_warp(f, backend, now_ms);
                    }
                } else {
                    self.focus_monitor_internal(other_mon, backend, now_ms);
                }
                return;
            }
        }

        // Hide windows on `prev_ws` and reveal windows on `target_ws`.
        let mut to_hide = Vec::new();
        let mut to_show = Vec::new();
        for win in self.windows.values_mut() {
            if win.workspace == prev_ws && !win.minimized && !win.hidden_by_wm {
                to_hide.push(win.id);
                win.hidden_by_wm = true;
            } else if win.workspace == target_ws {
                win.monitor = cur_mon;
                if win.hidden_by_wm {
                    to_show.push(win.id);
                    win.hidden_by_wm = false;
                }
            }
        }
        for id in to_hide {
            backend.show_window(id, false);
        }
        for id in to_show {
            backend.show_window(id, true);
        }

        self.monitors.set_active_workspace(cur_mon, target_ws);
        self.retile_workspace(target_ws, backend, now_ms);

        let next_focus = self.workspaces.get(target_ws).and_then(|w| w.focused);
        if let Some(f) = next_focus {
            self.focus_window_and_warp(f, backend, now_ms);
        } else {
            self.focus.set_active(None);
        }
    }

    fn reassign_workspace_monitor(&mut self, ws_id: WorkspaceId, monitor: MonitorId) {
        for win in self.windows.values_mut() {
            if win.workspace == ws_id {
                win.monitor = monitor;
            }
        }
    }

    fn move_window_to_workspace_internal(
        &mut self,
        id: WindowId,
        target_ws: WorkspaceId,
        backend: &mut dyn WindowBackend,
        now_ms: u64,
    ) {
        if self.workspaces.get(target_ws).is_none() {
            return;
        }
        let Some(win) = self.windows.get(&id).cloned() else {
            return;
        };
        if win.workspace == target_ws {
            return;
        }
        let area = self.workspace_area(target_ws);
        let Some(from_ws) = self
            .workspaces
            .move_window(id, target_ws, win.floating, area)
        else {
            return;
        };

        let target_visible = self.is_workspace_visible(target_ws);
        let target_mon = self.monitor_for_workspace(target_ws).unwrap_or(win.monitor);
        if let Some(w_mut) = self.windows.get_mut(&id) {
            w_mut.workspace = target_ws;
            w_mut.monitor = target_mon;
            if !target_visible && !w_mut.hidden_by_wm {
                backend.show_window(id, false);
                w_mut.hidden_by_wm = true;
            } else if target_visible && w_mut.hidden_by_wm {
                backend.show_window(id, true);
                w_mut.hidden_by_wm = false;
            }
        }

        self.retile_workspace(from_ws, backend, now_ms);
        if target_visible {
            self.retile_workspace(target_ws, backend, now_ms);
        }
        if self.focus.active_window == Some(id) && !target_visible {
            let fallback = self.workspaces.get(from_ws).and_then(|w| w.focused);
            if let Some(f) = fallback {
                self.focus_window_and_warp(f, backend, now_ms);
            } else {
                self.focus.set_active(None);
            }
        }
    }

    fn cmd_focus_direction(&mut self, dir: Direction, backend: &mut dyn WindowBackend, now_ms: u64) {
        let Some(focused) = self.focus.active_window else {
            if let Some(ws_id) = self.active_workspace_id() {
                if let Some(first) = self.workspaces.get(ws_id).and_then(|w| w.tiled.first().copied()) {
                    self.focus_window_and_warp(first, backend, now_ms);
                }
            }
            return;
        };
        let Some(win) = self.windows.get(&focused) else {
            return;
        };
        let ws_id = win.workspace;
        let mon_id = win.monitor;
        let area = self.workspace_area(ws_id);
        let mut target = None;
        if let Some(ws) = self.workspaces.get(ws_id) {
            if ws.layout == LayoutKind::Monocle && ws.tiled.len() > 1 {
                if let Some(pos) = ws.tiled.iter().position(|&w| w == focused) {
                    let next_idx = if dir.is_positive() {
                        (pos + 1) % ws.tiled.len()
                    } else {
                        (pos + ws.tiled.len() - 1) % ws.tiled.len()
                    };
                    target = Some(ws.tiled[next_idx]);
                }
            } else {
                ws.compute_placements(area, &self.config, &mut self.placement_scratch);
                target = find_neighbor_in_placements(focused, dir, &self.placement_scratch);
            }
        }
        if let Some(next_id) = target {
            self.focus_window_and_warp(next_id, backend, now_ms);
            if self.workspaces.get(ws_id).is_some_and(|w| w.layout == LayoutKind::Monocle) {
                self.retile_workspace(ws_id, backend, now_ms);
            }
        } else if let Some(adj_mon) = self.monitors.adjacent(mon_id, dir) {
            self.focus_monitor_internal(adj_mon, backend, now_ms);
        }
    }

    fn cmd_move_direction(&mut self, dir: Direction, backend: &mut dyn WindowBackend, now_ms: u64) {
        let Some(focused) = self.focus.active_window else {
            return;
        };
        let Some(win) = self.windows.get(&focused) else {
            return;
        };
        if win.floating {
            return;
        }
        let ws_id = win.workspace;
        let mon_id = win.monitor;
        let area = self.workspace_area(ws_id);
        let neighbor = if let Some(ws) = self.workspaces.get(ws_id) {
            ws.compute_placements(area, &self.config, &mut self.placement_scratch);
            find_neighbor_in_placements(focused, dir, &self.placement_scratch)
        } else {
            None
        };
        if let Some(other) = neighbor {
            if let Some(ws) = self.workspaces.get_mut(ws_id) {
                ws.swap_tiled(focused, other);
            }
            self.retile_workspace(ws_id, backend, now_ms);
            if self.config.cursor_follows_focus {
                if let Some(r) = self.windows.get(&focused).map(|w| w.rect) {
                    let (cx, cy) = r.center();
                    backend.warp_cursor(cx, cy);
                }
            }
        } else if let Some(adj_mon) = self.monitors.adjacent(mon_id, dir) {
            if let Some(target_ws) = self.monitors.get(adj_mon).map(|m| m.active_workspace) {
                self.move_window_to_workspace_internal(focused, target_ws, backend, now_ms);
                self.focus_window_and_warp(focused, backend, now_ms);
            }
        }
    }

    fn cmd_resize_direction(&mut self, dir: Direction, backend: &mut dyn WindowBackend, now_ms: u64) {
        let Some(focused) = self.focus.active_window else {
            return;
        };
        let Some(ws_id) = self.workspaces.workspace_of(focused) else {
            return;
        };
        let step = self.config.resize_step;
        let changed = self
            .workspaces
            .get_mut(ws_id)
            .is_some_and(|ws| ws.resize_window(focused, dir, step));
        if changed {
            self.retile_workspace(ws_id, backend, now_ms);
        }
    }

    fn focus_monitor_internal(
        &mut self,
        mon_id: MonitorId,
        backend: &mut dyn WindowBackend,
        now_ms: u64,
    ) {
        self.active_monitor = Some(mon_id);
        let Some(mon) = self.monitors.get(mon_id).cloned() else {
            return;
        };
        if let Some(f) = self.workspaces.get(mon.active_workspace).and_then(|w| w.focused) {
            self.focus_window_and_warp(f, backend, now_ms);
        } else if self.config.cursor_follows_focus {
            let (cx, cy) = mon.work_area.center();
            backend.warp_cursor(cx, cy);
        }
    }

    fn retile_all_visible(&mut self, backend: &mut dyn WindowBackend, now_ms: u64) {
        let visible_ws: Vec<WorkspaceId> = self
            .monitors
            .monitors()
            .iter()
            .map(|m| m.active_workspace)
            .collect();
        for ws_id in visible_ws {
            self.retile_workspace(ws_id, backend, now_ms);
        }
    }

    fn retile_workspace(
        &mut self,
        ws_id: WorkspaceId,
        backend: &mut dyn WindowBackend,
        now_ms: u64,
    ) {
        if !self.is_workspace_visible(ws_id) {
            return;
        }
        let mon_id = self.monitor_for_workspace(ws_id);
        // Smart fullscreen handling: if a fullscreen window is active on this workspace/monitor,
        // suspend tiling on this workspace so we never resize/cover the fullscreen app.
        if self.config.respect_fullscreen {
            let has_fs = self
                .workspaces
                .get(ws_id)
                .and_then(|w| w.fullscreen)
                .is_some()
                || mon_id
                    .and_then(|id| self.monitors.get(id))
                    .and_then(|m| m.fullscreen_window)
                    .is_some();
            if has_fs {
                return;
            }
        }

        let area = self.workspace_area(ws_id);
        let is_monocle = self
            .workspaces
            .get(ws_id)
            .is_some_and(|w| w.layout == LayoutKind::Monocle);

        let Some(ws) = self.workspaces.get(ws_id) else {
            return;
        };
        ws.compute_placements(area, &self.config, &mut self.placement_scratch);
        if self.placement_scratch.is_empty() {
            return;
        }

        self.backend_ops_scratch.clear();
        for p in &self.placement_scratch {
            // In Monocle mode, only reposition the active window (others stay beneath or hidden).
            if is_monocle && !p.focused {
                continue;
            }
            let Some(win) = self.windows.get(&p.window) else {
                continue;
            };
            if win.user_moving || win.hidden_by_wm || win.minimized || win.placement_failures >= 3 {
                continue;
            }
            // Skip Win32 SetWindowPos calls when the window already matches target rect (minimal Win32 calls!).
            if win.rect == p.rect && !win.maximized {
                continue;
            }
            let outer_rect = win.border_insets.expand(p.rect);
            self.suppression.record(p.window, outer_rect, now_ms);
            self.backend_ops_scratch.push(BackendPlacement {
                window: p.window,
                visible_rect: p.rect,
                outer_rect,
                restore_if_maximized: win.maximized,
            });
        }

        if self.backend_ops_scratch.is_empty() {
            return;
        }
        let results = backend.apply_placements(&self.backend_ops_scratch);
        for (id, ok) in results {
            if let Some(win) = self.windows.get_mut(&id) {
                if ok {
                    win.placement_failures = 0;
                    win.maximized = false;
                    if let Some(p) = self.placement_scratch.iter().find(|x| x.window == id) {
                        win.rect = p.rect;
                    }
                } else {
                    win.placement_failures = win.placement_failures.saturating_add(1);
                    self.suppression.clear(id);
                }
            }
        }
        self.suppression.prune(now_ms);
    }

    fn sync_active_border(&mut self, backend: &mut dyn WindowBackend) {
        let target = if self.config.active_border {
            self.focus
                .active_window
                .filter(|id| self.windows.get(id).is_some_and(|w| !w.fullscreen && !w.minimized))
        } else {
            None
        };
        if target != self.last_border_window {
            let color = parse_hex_rgb(&self.config.active_border_color).unwrap_or(0x4C8BF5);
            backend.set_active_border(target, color);
            self.last_border_window = target;
        }
    }
}

pub fn parse_hex_rgb(text: &str) -> Option<u32> {
    let hex = text.trim().strip_prefix('#').unwrap_or(text.trim());
    if hex.len() != 6 {
        return None;
    }
    u32::from_str_radix(hex, 16).ok()
}

/// Deterministic in-memory [`WindowBackend`] for testing and benchmarking without Win32.
#[derive(Clone, Debug, Default)]
pub struct SimulatedBackend {
    pub monitors: Vec<MonitorSnapshot>,
    pub windows: HashMap<WindowId, DiscoveredWindow>,
    pub hidden: HashSet<WindowId>,
    pub foreground: Option<WindowId>,
    pub cursor: (i32, i32),
    pub refused_windows: HashSet<WindowId>,
    pub active_border: Option<(WindowId, u32)>,
    pub placement_calls: usize,
    pub focus_calls: usize,
    pub show_calls: Vec<(WindowId, bool)>,
}

impl SimulatedBackend {
    pub fn single_monitor(w: i32, h: i32) -> Self {
        Self {
            monitors: vec![MonitorSnapshot {
                name: r"\\.\DISPLAY1".into(),
                rect: Rect::from_xywh(0, 0, w, h),
                work_area: Rect::from_xywh(0, 0, w, h),
                dpi: 96,
                primary: true,
            }],
            ..Default::default()
        }
    }

    pub fn dual_monitor(w: i32, h: i32) -> Self {
        Self {
            monitors: vec![
                MonitorSnapshot {
                    name: r"\\.\DISPLAY1".into(),
                    rect: Rect::from_xywh(0, 0, w, h),
                    work_area: Rect::from_xywh(0, 0, w, h),
                    dpi: 96,
                    primary: true,
                },
                MonitorSnapshot {
                    name: r"\\.\DISPLAY2".into(),
                    rect: Rect::from_xywh(w, 0, w, h),
                    work_area: Rect::from_xywh(w, 0, w, h),
                    dpi: 144,
                    primary: false,
                },
            ],
            ..Default::default()
        }
    }

    pub fn add_window(&mut self, id: isize, exe: &str, title: &str, rect: Rect) -> DiscoveredWindow {
        let win = DiscoveredWindow {
            id: WindowId(id),
            pid: id as u32 + 1000,
            rect,
            border_insets: BorderInsets::default(),
            minimized: false,
            maximized: false,
            fullscreen: false,
            descriptor: WindowDescriptor {
                exe: exe.into(),
                class: "TestWindowClass".into(),
                title: title.into(),
                is_resizable: true,
                ..Default::default()
            },
        };
        self.windows.insert(WindowId(id), win.clone());
        win
    }
}

impl WindowBackend for SimulatedBackend {
    fn monitors(&self) -> Vec<MonitorSnapshot> {
        self.monitors.clone()
    }

    fn discover_windows(&self) -> Vec<DiscoveredWindow> {
        let mut list: Vec<_> = self.windows.values().cloned().collect();
        list.sort_by_key(|w| w.id);
        list
    }

    fn inspect_window(&self, window: WindowId) -> Option<DiscoveredWindow> {
        self.windows.get(&window).cloned()
    }

    fn foreground_window(&self) -> Option<WindowId> {
        self.foreground
    }

    fn window_under_cursor(&self) -> Option<(WindowId, (i32, i32))> {
        let (cx, cy) = self.cursor;
        self.windows
            .values()
            .find(|w| !self.hidden.contains(&w.id) && !w.minimized && w.rect.contains(cx, cy))
            .map(|w| (w.id, self.cursor))
    }

    fn apply_placements(&mut self, ops: &[BackendPlacement]) -> Vec<(WindowId, bool)> {
        self.placement_calls += ops.len();
        ops.iter()
            .map(|op| {
                if self.refused_windows.contains(&op.window) {
                    (op.window, false)
                } else {
                    if let Some(w) = self.windows.get_mut(&op.window) {
                        w.rect = op.visible_rect;
                        if op.restore_if_maximized {
                            w.maximized = false;
                        }
                    }
                    (op.window, true)
                }
            })
            .collect()
    }

    fn show_window(&mut self, window: WindowId, visible: bool) {
        self.show_calls.push((window, visible));
        if visible {
            self.hidden.remove(&window);
        } else {
            self.hidden.insert(window);
        }
    }

    fn focus_window(&mut self, window: WindowId) -> bool {
        self.focus_calls += 1;
        if self.windows.contains_key(&window) && !self.hidden.contains(&window) {
            self.foreground = Some(window);
            true
        } else {
            false
        }
    }

    fn warp_cursor(&mut self, x: i32, y: i32) {
        self.cursor = (x, y);
    }

    fn set_active_border(&mut self, active: Option<WindowId>, color_rgb: u32) {
        self.active_border = active.map(|w| (w, color_rgb));
    }

    fn restore_all_hidden(&mut self, windows: &[WindowId]) {
        for &w in windows {
            self.show_window(w, true);
        }
    }
}
