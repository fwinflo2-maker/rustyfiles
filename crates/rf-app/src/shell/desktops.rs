//! Native Windows Virtual Desktops coordinator for the shell host / Dock (issues 3343, 4151).
//!
//! Talks directly to Windows' own virtual desktop manager (`rf_win::shellhost::desktops` via `ImmersiveShell` /
//! `IVirtualDesktopManagerInternal`, which is hosted by `ShellAppRuntime.exe` even when `explorer.exe` is not running).
//!
//! * All COM calls run off the GPUI UI thread (`cx.background_executor()`).
//! * `LeftIsland` reads lock-free atomics (`active_number`, `desktop_count`) during render.
//! * An event-driven `RegWatch` on `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\VirtualDesktops` keeps the cache and
//!   Dock indicators in sync whenever Windows switches, creates, renames, or removes a desktop from any source (0% CPU at rest).

use std::collections::HashSet;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use futures::StreamExt as _;
use gpui_kit::App;
use parking_lot::Mutex;
use rf_win::desktop::regnotify::RegWatch;
use rf_win::shellhost::ShellMode;
use rf_win::shellhost::desktops::{self as native, DesktopId, DesktopSnapshot, DesktopSummary};

static AVAILABLE: AtomicBool = AtomicBool::new(false);
static ACTIVE_NUMBER: AtomicUsize = AtomicUsize::new(1);
static DESKTOP_COUNT: AtomicUsize = AtomicUsize::new(1);
static CACHE: LazyLock<Mutex<DesktopSnapshot>> = LazyLock::new(|| {
    Mutex::new(DesktopSnapshot {
        desktops: Vec::new(),
        active_id: DesktopId([0; 16]),
        active_number: 1,
        pinned_hwnds: HashSet::new(),
    })
});
static WATCH: Mutex<Option<RegWatch>> = Mutex::new(None);

/// Whether Windows' native virtual desktop COM engine (`IVirtualDesktopManagerInternal`) is available.
pub fn available() -> bool {
    AVAILABLE.load(Ordering::Relaxed)
}

/// Whether rustyfiles is running as the Windows shell without Explorer (so rustyfiles provides the Task View overlay and
/// virtual desktop hotkeys on top of Windows' native virtual desktops).
pub fn shell_mode() -> bool {
    super::live::current() == Some(ShellMode::Shell)
}

/// Lock-free 1-based position of Windows' active virtual desktop (1, 2, ...).
pub fn active_number() -> usize {
    ACTIVE_NUMBER.load(Ordering::Relaxed)
}

/// Lock-free count of Windows virtual desktops (>= 1).
pub fn desktop_count() -> usize {
    DESKTOP_COUNT.load(Ordering::Relaxed)
}

/// Current active Windows desktop GUID from the cache.
pub fn active_id() -> DesktopId {
    CACHE.lock().active_id
}

/// Cached desktop list for fast UI reads (Dock app menus); non-blocking.
pub fn cached_summaries() -> Vec<DesktopSummary> {
    CACHE.lock().desktops.clone()
}

fn store_snapshot(snap: DesktopSnapshot) {
    AVAILABLE.store(true, Ordering::Relaxed);
    ACTIVE_NUMBER.store(snap.active_number.max(1), Ordering::Relaxed);
    DESKTOP_COUNT.store(snap.desktops.len().max(1), Ordering::Relaxed);
    *CACHE.lock() = snap;
}

/// Refreshes the cached snapshot off the UI thread and updates the Dock and any open Task View if anything changed.
pub fn refresh_async(cx: &mut App) {
    if !available() {
        return;
    }
    cx.spawn(async move |cx| {
        let changed = cx
            .background_executor()
            .spawn(async {
                let Some(snap) = native::snapshot() else { return false };
                let differs = *CACHE.lock() != snap;
                store_snapshot(snap);
                differs
            })
            .await;
        if changed {
            cx.update(notify_ui);
        }
    })
    .detach();
}

/// Whether `hwnd` is natively pinned across all Windows virtual desktops (cached — never blocks the UI thread).
pub fn is_pinned(hwnd: isize) -> bool {
    CACHE.lock().pinned_hwnds.contains(&hwnd)
}

/// Desktop label: Windows' custom desktop name when set, otherwise localized `"Desktop {n}"`.
pub fn label_of(summary: &DesktopSummary) -> String {
    match &summary.name {
        Some(name) if !name.trim().is_empty() => name.clone(),
        _ => crate::t!("Desktop {n}").replace("{n}", &summary.number.to_string()),
    }
}

/// Starts the initial native probe and event-driven registry watcher for Windows virtual desktop changes.
pub fn start(cx: &mut App) {
    let (tx, mut rx) = futures::channel::mpsc::unbounded::<()>();
    // Initial probe off the UI thread so startup never waits on COM.
    cx.spawn(async move |cx| {
        let snap = cx.background_executor().spawn(async { native::snapshot() }).await;
        if let Some(snap) = snap {
            log::info!(
                "desktops: Windows native virtual desktops ready ({} desktops, active #{})",
                snap.desktops.len(),
                snap.active_number
            );
            store_snapshot(snap);
            cx.update(|cx| crate::dock::notify_desktop_changed(cx));
        } else {
            log::info!("desktops: Windows native virtual desktop manager unavailable");
        }
    })
    .detach();

    // Zero-CPU watch on Windows' VirtualDesktops registry key so external switches/renames update our badge and Task View.
    *WATCH.lock() = Some(native::watch(move || {
        let _ = tx.unbounded_send(());
    }));

    cx.spawn(async move |cx| {
        while rx.next().await.is_some() {
            // Coalesce rapid registry writes during a desktop switch or creation.
            cx.background_executor().timer(Duration::from_millis(60)).await;
            while rx.try_recv().is_ok() {}
            let changed = cx
                .background_executor()
                .spawn(async {
                    let Some(snap) = native::snapshot() else { return false };
                    let differs = *CACHE.lock() != snap;
                    store_snapshot(snap);
                    differs
                })
                .await;
            if changed {
                cx.update(notify_ui);
            }
        }
    })
    .detach();
}

/// Stops the registry watcher on Dock shutdown (Windows owns all desktops natively; nothing to restore).
pub fn stop() {
    *WATCH.lock() = None;
}

fn notify_ui(cx: &mut App) {
    crate::dock::notify_desktop_changed(cx);
    super::switcher::refresh_if_open(cx);
}

fn run_action(cx: &mut App, job: impl FnOnce() -> bool + Send + 'static) {
    let switcher_open = super::switcher::is_open(cx);
    if switcher_open {
        super::switcher::hold_for_desktop_change(cx);
    }
    cx.spawn(async move |cx| {
        let ok = cx
            .background_executor()
            .spawn(async move {
                let changed = job();
                if changed
                    && let Some(snap) = native::snapshot()
                {
                    store_snapshot(snap);
                }
                changed
            })
            .await;
        if ok {
            // Give DWM a brief beat to finish cloaking/uncloaking views when refreshing an open Task View.
            if switcher_open {
                cx.background_executor().timer(Duration::from_millis(40)).await;
                let _ = cx
                    .background_executor()
                    .spawn(async {
                        if let Some(snap) = native::snapshot() {
                            store_snapshot(snap);
                        }
                    })
                    .await;
            }
            cx.update(notify_ui);
        }
    })
    .detach();
}

/// Creates a new native Windows virtual desktop and optionally switches to it.
pub fn create_desktop(switch: bool, cx: &mut App) {
    if !available() {
        return;
    }
    run_action(cx, move || native::create_desktop(switch).is_some());
}

/// Switches Windows to virtual desktop `id`.
pub fn switch_to(id: DesktopId, cx: &mut App) {
    if !available() {
        return;
    }
    run_action(cx, move || native::switch_to(id));
}

/// Switches Windows to the previous (`-1`) or next (`+1`) virtual desktop.
pub fn switch_adjacent(delta: isize, cx: &mut App) {
    if !available() {
        return;
    }
    run_action(cx, move || native::switch_adjacent(delta));
}

/// Removes Windows virtual desktop `id`, letting Windows migrate its windows to the neighbor desktop.
pub fn close_desktop(id: DesktopId, cx: &mut App) {
    if !available() {
        return;
    }
    run_action(cx, move || native::remove_desktop(id));
}

/// Removes Windows' currently active virtual desktop (`Win+Ctrl+F4`).
pub fn close_active_desktop(cx: &mut App) {
    close_desktop(active_id(), cx);
}

/// Moves window `hwnd` to native Windows virtual desktop `target`.
pub fn move_window(hwnd: isize, target: DesktopId, cx: &mut App) {
    if !available() {
        return;
    }
    run_action(cx, move || native::move_window(hwnd, target));
}

/// Moves a group of windows belonging to an app (from the Dock app menu) to native Windows virtual desktop `target`.
pub fn move_windows(hwnds: Vec<isize>, target: DesktopId, cx: &mut App) {
    if !available() || hwnds.is_empty() {
        return;
    }
    run_action(cx, move || {
        let mut any = false;
        for hwnd in hwnds {
            any |= native::move_window(hwnd, target);
        }
        any
    });
}

/// Creates a new native Windows virtual desktop (without switching away) and moves `hwnd` onto it.
pub fn move_window_to_new_desktop(hwnd: isize, cx: &mut App) {
    if !available() {
        return;
    }
    run_action(cx, move || {
        let Some(new_id) = native::create_desktop(false) else {
            return false;
        };
        native::move_window(hwnd, new_id)
    });
}

/// Toggles Windows' native "Show this window on all desktops" pin for `hwnd`.
pub fn toggle_pin_window(hwnd: isize, cx: &mut App) {
    if !available() {
        return;
    }
    run_action(cx, move || native::toggle_pin_window(hwnd).is_some());
}

/// Toggles Windows' native "Show on all desktops" pin for a group of windows belonging to an app.
pub fn toggle_pin_windows(hwnds: Vec<isize>, cx: &mut App) {
    if !available() || hwnds.is_empty() {
        return;
    }
    run_action(cx, move || {
        let all_pinned = hwnds.iter().all(|&h| native::is_window_pinned(h));
        let mut any = false;
        for hwnd in hwnds {
            if native::is_window_pinned(hwnd) == all_pinned {
                any |= native::toggle_pin_window(hwnd).is_some();
            }
        }
        any
    });
}
