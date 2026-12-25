//! Native Windows Auto-Tiling Window Manager backend & service orchestrator.
//!
//! Runs completely off the GPUI UI thread:
//! * [`window_discovery`] enumerates monitors (Per-Monitor DPI Aware v2) and top-level windows with DWM border compensation.
//! * [`window_tracking`] receives out-of-context `SetWinEventHook` + display broadcast events on its own message loop.
//! * [`hotkeys`] registers configurable global `RegisterHotKey` bindings on its own message loop.
//! * [`windows_backend`] executes batched `DeferWindowPos` / `SetWindowPos`, DWM active borders, and panic-safe unhiding.

pub mod hotkeys;
pub mod window_discovery;
pub mod window_tracking;
pub mod windows_backend;

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::RwLock;
use rf_core::tiling::{
    PersistedWorkspaces, TilingConfig, WindowManager, WmCommand, WmEvent, WmStatusSnapshot,
};

use hotkeys::HotkeyManager;
use window_tracking::{EventWatcher, RawWinEventKind, TrackerSignal};
use windows_backend::WindowsBackend;

enum ServiceMsg {
    Raw {
        kind: RawWinEventKind,
        window: rf_core::tiling::WindowId,
        now_ms: u64,
    },
    Event(WmEvent),
    Command(WmCommand),
    UpdateConfig(TilingConfig),
    Stop,
}

/// Running instance of the Windows auto-tiling window manager.
pub struct TilingService {
    msg_tx: Sender<ServiceMsg>,
    status: Arc<RwLock<WmStatusSnapshot>>,
    watcher: Option<EventWatcher>,
    hotkeys: Option<HotkeyManager>,
    coord_thread: Option<std::thread::JoinHandle<()>>,
    relay_threads: Vec<std::thread::JoinHandle<()>>,
}

impl TilingService {
    /// Starts the tiling window manager off-thread and performs an initial desktop tile pass.
    pub fn start(
        config: TilingConfig,
        persist_path: Option<PathBuf>,
        on_status: impl Fn(WmStatusSnapshot) + Send + Sync + 'static,
    ) -> anyhow::Result<Self> {
        let started = Instant::now();
        let config = config.sanitized();
        let status = Arc::new(RwLock::new(WmStatusSnapshot::default()));
        let status_ref = status.clone();

        let (msg_tx, msg_rx): (Sender<ServiceMsg>, Receiver<ServiceMsg>) = std::sync::mpsc::channel();
        let (ev_tx, ev_rx): (Sender<TrackerSignal>, Receiver<TrackerSignal>) = std::sync::mpsc::channel();
        let (hk_tx, hk_rx): (Sender<WmCommand>, Receiver<WmCommand>) = std::sync::mpsc::channel();

        let watcher = EventWatcher::start(ev_tx, started, config.focus_follows_cursor)?;
        let initial_kb = config.hotkeys_enabled.then(|| config.keybindings.clone());
        let hotkeys = HotkeyManager::start(hk_tx, initial_kb)?;

        // Relay threads forward WinEvent signals & hotkeys into the single coordinator channel.
        let tx_ev = msg_tx.clone();
        let ev_relay = std::thread::Builder::new()
            .name("rf-tiling-ev-relay".into())
            .spawn(move || {
                while let Ok(sig) = ev_rx.recv() {
                    let msg = match sig {
                        TrackerSignal::Raw {
                            kind,
                            window,
                            now_ms,
                        } => ServiceMsg::Raw {
                            kind,
                            window,
                            now_ms,
                        },
                        TrackerSignal::Event(ev) => ServiceMsg::Event(ev),
                    };
                    if tx_ev.send(msg).is_err() {
                        break;
                    }
                }
            })?;

        let tx_hk = msg_tx.clone();
        let hk_relay = std::thread::Builder::new()
            .name("rf-tiling-hk-relay".into())
            .spawn(move || {
                while let Ok(cmd) = hk_rx.recv() {
                    if tx_hk.send(ServiceMsg::Command(cmd)).is_err() {
                        break;
                    }
                }
            })?;

        let on_status = Arc::new(on_status);
        let coord_thread = std::thread::Builder::new()
            .name("rf-tiling-core".into())
            .spawn(move || {
                let mut backend = WindowsBackend::new();
                let mut wm = WindowManager::new(config.clone());
                if config.persist_layouts {
                    if let Some(ref path) = persist_path {
                        if let Some(saved) = load_layouts(path) {
                            wm.restore_layouts(&saved);
                        }
                    }
                }
                wm.sync_desktop(&mut backend, started.elapsed().as_millis() as u64);
                publish_status(&wm, &status_ref, &*on_status);

                let mut last_persisted = Instant::now();
                let mut dirty_layout = false;

                loop {
                    let first = match msg_rx.recv_timeout(Duration::from_secs(2)) {
                        Ok(m) => m,
                        Err(RecvTimeoutError::Timeout) => {
                            if dirty_layout
                                && wm.config().persist_layouts
                                && last_persisted.elapsed() >= Duration::from_secs(3)
                            {
                                if let Some(ref path) = persist_path {
                                    save_layouts(path, &wm.snapshot_layouts());
                                }
                                dirty_layout = false;
                                last_persisted = Instant::now();
                            }
                            continue;
                        }
                        Err(RecvTimeoutError::Disconnected) => break,
                    };

                    // Coalesce bursty events up to 16ms so rapid window churn produces one clean layout pass.
                    let mut batch = vec![first];
                    let coalesce_until = Instant::now() + Duration::from_millis(16);
                    while batch.len() < 64 {
                        let left = coalesce_until.saturating_duration_since(Instant::now());
                        if left.is_zero() {
                            break;
                        }
                        match msg_rx.recv_timeout(left) {
                            Ok(m) => {
                                let is_stop = matches!(m, ServiceMsg::Stop);
                                batch.push(m);
                                if is_stop {
                                    break;
                                }
                            }
                            Err(_) => break,
                        }
                    }

                    let mut should_stop = false;
                    let mut latest_location: std::collections::HashMap<_, u64> =
                        std::collections::HashMap::new();
                    let mut latest_pointer = None;

                    for msg in batch {
                        match msg {
                            ServiceMsg::Stop => {
                                should_stop = true;
                                break;
                            }
                            ServiceMsg::Raw {
                                kind: RawWinEventKind::LocationChanged,
                                window,
                                now_ms,
                            } => {
                                latest_location.insert(window, now_ms);
                            }
                            ServiceMsg::Raw {
                                kind,
                                window,
                                now_ms,
                            } => {
                                if matches!(
                                    kind,
                                    RawWinEventKind::Destroyed
                                        | RawWinEventKind::Hidden
                                        | RawWinEventKind::MoveSizeEnd
                                ) {
                                    latest_location.remove(&window);
                                }
                                if let Some(ev) = resolve_raw_event(kind, window, now_ms) {
                                    wm.handle_event(ev, &mut backend);
                                    dirty_layout = true;
                                }
                            }
                            ServiceMsg::Event(WmEvent::LocationChanged(id, r, t)) => {
                                let _ = (r, t);
                                latest_location.insert(id, t);
                            }
                            ServiceMsg::Event(WmEvent::PointerMoved { x, y, now_ms }) => {
                                latest_pointer = Some((x, y, now_ms));
                            }
                            ServiceMsg::Event(ev) => {
                                wm.handle_event(ev, &mut backend);
                                dirty_layout = true;
                            }
                            ServiceMsg::Command(cmd) => {
                                let now_ms = started.elapsed().as_millis() as u64;
                                wm.handle_command(cmd, &mut backend, now_ms);
                                dirty_layout = true;
                            }
                            ServiceMsg::UpdateConfig(cfg) => {
                                let now_ms = started.elapsed().as_millis() as u64;
                                wm.handle_event(WmEvent::ConfigUpdated(cfg, now_ms), &mut backend);
                                dirty_layout = true;
                            }
                        }
                    }

                    if should_stop {
                        break;
                    }

                    for (id, t) in latest_location {
                        if let Some(r) = window_discovery::read_window_rect_by_id(id.0) {
                            wm.handle_event(WmEvent::LocationChanged(id, r, t), &mut backend);
                        }
                    }
                    if let Some((x, y, now_ms)) = latest_pointer {
                        wm.handle_event(WmEvent::PointerMoved { x, y, now_ms }, &mut backend);
                    }

                    publish_status(&wm, &status_ref, &*on_status);
                }

                if wm.config().persist_layouts {
                    if let Some(ref path) = persist_path {
                        save_layouts(path, &wm.snapshot_layouts());
                    }
                }
                wm.shutdown(&mut backend);
            })?;

        Ok(Self {
            msg_tx,
            status,
            watcher: Some(watcher),
            hotkeys: Some(hotkeys),
            coord_thread: Some(coord_thread),
            relay_threads: vec![ev_relay, hk_relay],
        })
    }

    pub fn update_config(&self, config: TilingConfig) {
        let config = config.sanitized();
        if let Some(w) = &self.watcher {
            w.set_cursor_watch(config.focus_follows_cursor);
        }
        if let Some(h) = &self.hotkeys {
            h.rebind(config.hotkeys_enabled.then(|| config.keybindings.clone()));
        }
        let _ = self.msg_tx.send(ServiceMsg::UpdateConfig(config));
    }

    pub fn dispatch(&self, cmd: WmCommand) {
        let _ = self.msg_tx.send(ServiceMsg::Command(cmd));
    }

    pub fn status(&self) -> WmStatusSnapshot {
        self.status.read().clone()
    }
}

impl Drop for TilingService {
    fn drop(&mut self) {
        // Tear down hooks and hotkeys first so relay channels close cleanly.
        self.watcher.take();
        self.hotkeys.take();
        let _ = self.msg_tx.send(ServiceMsg::Stop);
        if let Some(t) = self.coord_thread.take() {
            if t.thread().id() != std::thread::current().id() {
                let _ = t.join();
            }
        }
        for t in self.relay_threads.drain(..) {
            if t.thread().id() != std::thread::current().id() {
                let _ = t.join();
            }
        }
        // Final safety net in case any HWND remained hidden.
        windows_backend::restore_tracked_hidden_windows();
    }
}

fn publish_status(
    wm: &WindowManager,
    status_ref: &Arc<RwLock<WmStatusSnapshot>>,
    on_status: &dyn Fn(WmStatusSnapshot),
) {
    let snap = wm.status_snapshot();
    let changed = {
        let mut guard = status_ref.write();
        if *guard == snap {
            false
        } else {
            *guard = snap.clone();
            true
        }
    };
    if changed {
        on_status(snap);
    }
}

fn resolve_raw_event(
    kind: RawWinEventKind,
    window: rf_core::tiling::WindowId,
    now_ms: u64,
) -> Option<WmEvent> {
    match kind {
        RawWinEventKind::Destroyed => Some(WmEvent::WindowDestroyed(window, now_ms)),
        RawWinEventKind::Hidden => Some(WmEvent::WindowHidden(window, now_ms)),
        RawWinEventKind::Shown => window_discovery::inspect_window_by_id(window.0)
            .map(|w| WmEvent::WindowCreated(w, now_ms)),
        RawWinEventKind::Focused => Some(WmEvent::WindowFocused(window, now_ms)),
        RawWinEventKind::Minimized => Some(WmEvent::WindowMinimized(window, now_ms)),
        RawWinEventKind::Restored => Some(WmEvent::WindowRestored(window, now_ms)),
        RawWinEventKind::MoveSizeStart => Some(WmEvent::UserMoveSizeStart(window)),
        RawWinEventKind::MoveSizeEnd => window_discovery::read_window_rect_by_id(window.0)
            .map(|r| WmEvent::UserMoveSizeEnd(window, r, now_ms)),
        RawWinEventKind::LocationChanged => window_discovery::read_window_rect_by_id(window.0)
            .map(|r| WmEvent::LocationChanged(window, r, now_ms)),
    }
}

fn load_layouts(path: &Path) -> Option<PersistedWorkspaces> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

fn save_layouts(path: &Path, layouts: &PersistedWorkspaces) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(layouts) {
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, &json).is_ok() {
            let _ = std::fs::rename(&tmp, path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rf_core::tiling::{BackendPlacement, BorderInsets, Rect, WindowBackend, WindowId};

    #[test]
    fn windows_backend_discovers_and_places_real_test_window() {
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, SW_SHOWNOACTIVATE, ShowWindow, WINDOW_EX_STYLE,
            WS_OVERLAPPEDWINDOW,
        };
        let class = crate::wide::wide("STATIC");
        let title = crate::wide::wide("rf tiling integration test");
        let hwnd = unsafe {
            let h = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                windows::core::PCWSTR(class.as_ptr()),
                windows::core::PCWSTR(title.as_ptr()),
                WS_OVERLAPPEDWINDOW,
                100,
                100,
                400,
                300,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            h
        };
        let id = WindowId(hwnd.0 as isize);
        let mut backend = WindowsBackend::new();
        let discovered = backend.inspect_window(id).expect("test window should be discoverable");
        assert_eq!(discovered.descriptor.title, "rf tiling integration test");

        let target = Rect::from_xywh(160, 160, 520, 380);
        let outer = discovered.border_insets.expand(target);
        let res = backend.apply_placements(&[BackendPlacement {
            window: id,
            visible_rect: target,
            outer_rect: outer,
            restore_if_maximized: false,
        }]);
        assert_eq!(res, vec![(id, true)]);

        let after = backend.inspect_window(id).expect("window still exists");
        assert!((after.rect.left - target.left).abs() <= 4);
        assert!((after.rect.top - target.top).abs() <= 4);
        assert!((after.rect.width() - target.width()).abs() <= 8);

        let _ = BorderInsets::default();
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }
}
