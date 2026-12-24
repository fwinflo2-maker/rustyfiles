//! Folder-tree templates in the app: the saved list as a global, saved to `templates.json` in
//! the settings folder.
//!
//! The pure model, the file format and the generation engine are in
//! `rf_core::tree_templates`; this module keeps them loaded, and the screens live in `dialog.rs`.

use std::path::PathBuf;
use std::sync::Mutex;

use gpui::*;
use rf_core::tree_templates::{LoadOutcome, TemplatesFile, TreeTemplate};

use crate::t;

pub mod dialog;
mod manager;

pub struct TreeTemplates {
    pub file: TemplatesFile,
    /// The file could not be read or set aside: nothing is written over it this session.
    blocked: bool,
}

impl Global for TreeTemplates {}

fn file_path() -> Option<PathBuf> {
    crate::settings::app_dir().map(|d| d.join("templates.json"))
}

/// Loads `templates.json` once (a small file, read on first use).
pub fn ensure(cx: &mut App) {
    if cx.has_global::<TreeTemplates>() {
        return;
    }
    let (file, blocked) = match file_path().map(|p| TemplatesFile::load(&p)) {
        Some(LoadOutcome::Loaded(f)) => (f, false),
        Some(LoadOutcome::Corrupt { moved_to, reason }) => {
            log::warn!("templates.json is unreadable ({reason}); kept aside: {moved_to:?}");
            // A damaged file that could not be set aside is still lying where templates are
            // saved: a later save would wipe what could still be recovered by hand.
            (TemplatesFile::default(), moved_to.is_none())
        }
        Some(LoadOutcome::Unreadable { reason }) => {
            log::warn!("templates.json cannot be read: {reason}");
            (TemplatesFile::default(), true)
        }
        Some(LoadOutcome::Missing) | None => (TemplatesFile::default(), false),
    };
    cx.set_global(TreeTemplates { file, blocked });
}

pub fn state(cx: &mut App) -> &TreeTemplates {
    ensure(cx);
    cx.global::<TreeTemplates>()
}

/// Every template, in name order (natural, case ignored) for the lists and menus.
pub fn sorted(cx: &mut App) -> Vec<TreeTemplate> {
    let mut list = state(cx).file.templates.clone();
    list.sort_by(|a, b| rf_core::sort::natural_cmp(&a.name.to_lowercase(), &b.name.to_lowercase()));
    list
}

/// Changes the list, saves it in the background and refreshes the windows. Fails when the file
/// could not be read at start-up, so it is not overwritten.
pub fn update<R>(cx: &mut App, f: impl FnOnce(&mut TemplatesFile) -> R) -> Result<R, String> {
    ensure(cx);
    if cx.global::<TreeTemplates>().blocked {
        return Err(t!("templates.json could not be read; restart rustyfiles to save templates").to_string());
    }
    let mut out = None;
    cx.update_global::<TreeTemplates, _>(|s, _| {
        out = Some(f(&mut s.file));
    });
    save(cx);
    cx.refresh_windows();
    Ok(out.expect("the update closure ran"))
}

fn save(cx: &mut App) {
    static SERIAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    static WRITTEN: Mutex<u64> = Mutex::new(0);
    let s = cx.global::<TreeTemplates>();
    if s.blocked {
        return;
    }
    let snapshot = s.file.clone();
    let mine = SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    std::thread::spawn(move || {
        // saves finish in the order they were asked for: an older one never lands on a newer
        let mut last = WRITTEN.lock().unwrap();
        if *last > mine {
            return;
        }
        *last = mine;
        if let Some(p) = file_path()
            && let Err(e) = snapshot.save(&p)
        {
            log::warn!("templates.json save: {e}");
        }
    });
}

// ---------------------------------------------------------------- the manager screen

/// The one manager card that is open, the window it is in, and what had the focus.
#[derive(Clone)]
struct ManagerLayer {
    window: AnyWindowHandle,
    view: Entity<manager::ManagerView>,
    restore: Option<FocusHandle>,
}

struct ManagerHost(Option<ManagerLayer>);
impl Global for ManagerHost {}

/// Opens the template manager over `window` (the list of templates and their editor).
pub fn open_manager(window: &mut Window, cx: &mut App) {
    ensure(cx);
    let restore = window.focused(cx);
    let view = cx.new(|cx| manager::ManagerView::new(window, cx));
    cx.set_global(ManagerHost(Some(ManagerLayer { window: window.window_handle(), view, restore })));
    window.refresh();
}

/// Closes the manager and gives the focus back to where it was.
pub fn close_manager(window: &mut Window, cx: &mut App) {
    let Some(Some(host)) = cx.try_global::<ManagerHost>().map(|h| h.0.clone()) else { return };
    if host.window != window.window_handle() {
        return;
    }
    cx.set_global(ManagerHost(None));
    if let Some(f) = host.restore {
        window.focus(&f, cx);
    }
    window.refresh();
}

/// The manager card to paint over the window (the workspace puts it last so it covers the
/// folder and the dialogs of the moment; a confirmation prompt goes above it).
pub fn overlay(window: &Window, cx: &App) -> Option<AnyElement> {
    let host = cx.try_global::<ManagerHost>()?.0.as_ref()?;
    if host.window != window.window_handle() {
        return None;
    }
    Some(host.view.clone().into_any_element())
}

pub fn is_open(window: &Window, cx: &App) -> bool {
    cx.try_global::<ManagerHost>().and_then(|h| h.0.as_ref()).is_some_and(|h| h.window == window.window_handle())
}
