//! RustyFiles integration for the auto-tiling window manager (`rf_core::tiling` + `rf_win::tiling`).
//!
//! Ownership follows the same single-owner rule as `cursor_blur`:
//! * When the Dock / Shell host is running (`dock_enabled`), the Dock process runs [`TilingService`].
//! * When the Dock is off, the primary RustyFiles process (`cursor_blur::MAIN_OWNER`) runs it.
//! * Never runs in side processes (`--pick`, `--quick-search`, `--bar-preview`, `--snip`, DirectLook).
//! * Nothing blocks the GPUI UI thread: lifecycle transitions and commands are sent to a supervisor thread.

use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Mutex, OnceLock};

use parking_lot::RwLock;
use rf_core::tiling::{
    Direction, Gaps, LayoutKind, MinSize, RuleAction, TilingConfig, TilingKeybindings, WindowRule,
    WmCommand, WmStatusSnapshot,
};

use crate::settings::Settings;

/// Cached status snapshot for GPUI views (updated asynchronously off-thread).
static STATUS: OnceLock<RwLock<WmStatusSnapshot>> = OnceLock::new();

fn status_cell() -> &'static RwLock<WmStatusSnapshot> {
    STATUS.get_or_init(|| RwLock::new(WmStatusSnapshot::default()))
}

pub fn status() -> WmStatusSnapshot {
    status_cell().read().clone()
}

/// Converts RustyFiles [`Settings`] into the core [`TilingConfig`].
pub fn config_from_settings(s: &Settings) -> TilingConfig {
    TilingConfig {
        enabled: s.tiling_enabled,
        default_layout: s.tiling_layout,
        gaps: Gaps::uniform(s.tiling_inner_gap as i32, s.tiling_outer_gap as i32, s.tiling_smart_gaps),
        min_size: MinSize {
            width: i32::from(s.tiling_min_width),
            height: i32::from(s.tiling_min_height),
        },
        master_ratio: (f32::from(s.tiling_master_percent.clamp(20, 80)) / 100.0),
        master_count: 1,
        spiral_ratio: 0.55,
        resize_step: 0.05,
        workspace_count: u32::from(s.tiling_workspace_count.clamp(1, 12)),
        per_monitor_workspaces: s.tiling_per_monitor_workspaces,
        focus_follows_cursor: s.tiling_focus_follows_cursor,
        cursor_follows_focus: s.tiling_cursor_follows_focus,
        respect_fullscreen: s.tiling_respect_fullscreen,
        active_border: s.tiling_active_border,
        active_border_color: s.tiling_active_border_color.clone(),
        persist_layouts: s.tiling_persist_layouts,
        hotkeys_enabled: s.tiling_hotkeys_enabled,
        rules: s.tiling_rules.clone(),
        keybindings: s.tiling_keybindings.clone(),
    }
    .sanitized()
}

/// Whether this process owns the live [`TilingService`] for `s`.
pub fn owner(s: &Settings) -> bool {
    if crate::background::DOCK_PROCESS.load(std::sync::atomic::Ordering::Relaxed) {
        #[cfg(windows)]
        let is_shell = std::env::var_os(rf_win::shellhost::ready::VAR).is_some();
        #[cfg(not(windows))]
        let is_shell = false;
        return s.dock_enabled || is_shell;
    }
    crate::cursor_blur::MAIN_OWNER.load(std::sync::atomic::Ordering::Relaxed) && !s.dock_enabled
}

enum SupervisorMsg {
    Want(Option<TilingConfig>),
    Command(WmCommand),
    Stop(Sender<()>),
}

static TX: OnceLock<Sender<SupervisorMsg>> = OnceLock::new();
static LAST_WANT: Mutex<Option<TilingConfig>> = Mutex::new(None);

fn supervisor_tx() -> &'static Sender<SupervisorMsg> {
    TX.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = std::thread::Builder::new()
            .name("rf-tiling-sup".into())
            .spawn(move || run_supervisor(rx));
        tx
    })
}

/// Synchronizes the tiling service state with `s`. Safe and non-blocking from any thread.
pub fn sync(s: &Settings) {
    let want = (s.tiling_enabled && owner(s)).then(|| config_from_settings(s));
    {
        let mut last = LAST_WANT.lock().unwrap_or_else(|e| e.into_inner());
        if *last == want {
            return;
        }
        *last = want.clone();
    }
    let _ = supervisor_tx().send(SupervisorMsg::Want(want));
}

/// Stops any local [`TilingService`] cleanly, waiting briefly for hidden windows to restore.
pub fn stop() {
    if let Ok(mut last) = LAST_WANT.lock() {
        *last = None;
    }
    if let Some(tx) = TX.get() {
        let (ack_tx, ack_rx) = std::sync::mpsc::channel();
        if tx.send(SupervisorMsg::Stop(ack_tx)).is_ok() {
            let _ = ack_rx.recv_timeout(std::time::Duration::from_millis(1500));
        }
    }
    #[cfg(windows)]
    rf_win::tiling::windows_backend::restore_tracked_hidden_windows();
}

/// Dispatches a window-manager command either locally or over the Dock pipe when the Dock owns tiling.
pub fn dispatch(cmd: WmCommand, s: &Settings) {
    if !s.tiling_enabled {
        return;
    }
    if owner(s) {
        let _ = supervisor_tx().send(SupervisorMsg::Command(cmd));
    } else if s.dock_enabled {
        #[cfg(windows)]
        {
            let encoded = encode_pipe_command(&cmd);
            std::thread::spawn(move || {
                let _ = rf_win::single_instance::send_to(crate::dock::control::APP, &encoded);
            });
        }
    }
}

/// Encodes a [`WmCommand`] for forwarding over the Dock single-instance pipe.
pub fn encode_pipe_command(cmd: &WmCommand) -> String {
    let json = serde_json::to_string(cmd).unwrap_or_default();
    format!("tiling:{json}")
}

/// Parses a forwarded `tiling:<json>` pipe command.
pub fn parse_pipe_command(line: &str) -> Option<WmCommand> {
    let rest = line.trim().strip_prefix("tiling:")?;
    serde_json::from_str(rest).ok()
}

/// Dispatches a locally received pipe command on the Dock host.
pub fn dispatch_local(cmd: WmCommand) {
    let _ = supervisor_tx().send(SupervisorMsg::Command(cmd));
}

#[cfg(windows)]
fn run_supervisor(rx: Receiver<SupervisorMsg>) {
    let persist_path = crate::settings::local_data_dir().map(|d| d.join("tiling-layouts.json"));
    let mut service: Option<rf_win::tiling::TilingService> = None;

    while let Ok(msg) = rx.recv() {
        match msg {
            SupervisorMsg::Stop(ack) => {
                service.take();
                *status_cell().write() = WmStatusSnapshot::default();
                let _ = ack.send(());
            }
            SupervisorMsg::Want(None) => {
                if service.take().is_some() {
                    log::info!("tiling: stopped");
                }
                *status_cell().write() = WmStatusSnapshot::default();
            }
            SupervisorMsg::Want(Some(cfg)) => {
                if let Some(svc) = service.as_ref() {
                    svc.update_config(cfg);
                } else {
                    match rf_win::tiling::TilingService::start(cfg, persist_path.clone(), |snap| {
                        *status_cell().write() = snap;
                    }) {
                        Ok(svc) => {
                            log::info!("tiling: started");
                            *status_cell().write() = svc.status();
                            service = Some(svc);
                        }
                        Err(e) => {
                            log::warn!("tiling: failed to start: {e:#}");
                        }
                    }
                }
            }
            SupervisorMsg::Command(cmd) => {
                if let Some(svc) = service.as_ref() {
                    svc.dispatch(cmd);
                }
            }
        }
    }
}

#[cfg(not(windows))]
fn run_supervisor(rx: Receiver<SupervisorMsg>) {
    use rf_core::tiling::WorkspaceId;
    while let Ok(msg) = rx.recv() {
        match msg {
            SupervisorMsg::Stop(ack) => {
                *status_cell().write() = WmStatusSnapshot::default();
                let _ = ack.send(());
            }
            SupervisorMsg::Want(None) => {
                *status_cell().write() = WmStatusSnapshot::default();
            }
            SupervisorMsg::Want(Some(cfg)) => {
                let mut snap = WmStatusSnapshot::default();
                snap.active_workspace = WorkspaceId(1);
                snap.active_layout = cfg.default_layout;
                *status_cell().write() = snap;
            }
            SupervisorMsg::Command(WmCommand::SwitchWorkspace(ws)) => {
                status_cell().write().active_workspace = ws;
            }
            SupervisorMsg::Command(WmCommand::SetLayout(l)) => {
                status_cell().write().active_layout = l;
            }
            SupervisorMsg::Command(_) => {}
        }
    }
}

/// Helper constructors for common rule presets used in Settings UI.
pub fn sample_float_rule(exe: &str) -> WindowRule {
    WindowRule {
        name: format!("Float {exe}"),
        enabled: true,
        exe: Some(exe.to_string()),
        class: None,
        title: None,
        action: RuleAction::Float,
    }
}

/// Summarizes keybindings for display in Settings.
pub fn keybinding_rows(kb: &TilingKeybindings) -> Vec<(&'static str, String)> {
    vec![
        ("Sola odaklan", kb.focus_left.clone()),
        ("Sağa odaklan", kb.focus_right.clone()),
        ("Yukarı odaklan", kb.focus_up.clone()),
        ("Aşağı odaklan", kb.focus_down.clone()),
        ("Pencereyi sola taşı", kb.move_left.clone()),
        ("Pencereyi sağa taşı", kb.move_right.clone()),
        ("Pencereyi yukarı taşı", kb.move_up.clone()),
        ("Pencereyi aşağı taşı", kb.move_down.clone()),
        ("Yüzer / döşeli değiştir", kb.toggle_floating.clone()),
        ("Tam ekranı aç/kapat", kb.toggle_fullscreen.clone()),
        ("Döşeme düzenini değiştir", kb.cycle_layout.clone()),
        ("Bölme yönünü çevir", kb.toggle_split.clone()),
        ("Pencereleri yeniden döşe", kb.retile.clone()),
        ("Çalışma alanı 1–6", format!("{} … {}", kb.workspace_1, kb.workspace_6)),
        ("Çalışma alanına taşı 1–6", format!("{} … {}", kb.move_to_workspace_1, kb.move_to_workspace_6)),
        ("Sonraki monitöre odaklan", kb.focus_next_monitor.clone()),
        ("Pencereyi sonraki monitöre taşı", kb.move_to_next_monitor.clone()),
    ]
}

/// Helper for command palette actions.
pub fn layout_display_name(kind: LayoutKind) -> &'static str {
    match kind {
        LayoutKind::Bsp => crate::t!("İkili bölme (BSP)"),
        LayoutKind::MasterStack => crate::t!("Ana + Yığın (Master + Stack)"),
        LayoutKind::VerticalColumns => crate::t!("Dikey sütunlar"),
        LayoutKind::HorizontalRows => crate::t!("Yatay satırlar"),
        LayoutKind::Grid => crate::t!("Izgara"),
        LayoutKind::Monocle => crate::t!("Tek pencere (Monocle)"),
        LayoutKind::Spiral => crate::t!("Sarmal"),
    }
}

/// Convenience direction helper for UI/actions.
pub fn cmd_focus(dir: Direction) -> WmCommand {
    WmCommand::FocusDirection(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipe_command_roundtrips() {
        for cmd in [
            WmCommand::CycleLayout { forward: true },
            WmCommand::ToggleFloating,
            WmCommand::SwitchWorkspace(rf_core::tiling::WorkspaceId(3)),
            WmCommand::FocusDirection(Direction::Left),
        ] {
            let wire = encode_pipe_command(&cmd);
            assert_eq!(parse_pipe_command(&wire), Some(cmd));
        }
        assert_eq!(parse_pipe_command("reload"), None);
    }

    #[test]
    fn config_conversion_respects_defaults_and_bounds() {
        let s = Settings::default();
        assert!(!s.tiling_enabled, "auto-tiling must be off by default");
        let cfg = config_from_settings(&s);
        assert!(!cfg.enabled);
        assert_eq!(cfg.workspace_count, 6);
        assert_eq!(cfg.gaps.inner, 8);
    }
}
