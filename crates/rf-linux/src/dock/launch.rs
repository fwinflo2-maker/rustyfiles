//! What a click on a desktop application does on Linux: start a `.desktop` entry's program (through [`crate::apps`]) or a
//! program of its own. Everything can wait on another program, so callers run it on a worker thread, never on the UI thread.

use std::path::{Path, PathBuf};

use anyhow::Context as _;

use super::model::{ClickAction, IconSource, Launch};

fn is_desktop_file(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("desktop"))
}

/// Starts the `.desktop` entry `id` found in the desktop's data folders, using the same command parsing as the app list.
fn start_desktop_id(id: &str, args: &str) -> anyhow::Result<()> {
    let apps = crate::apps::list()?;
    let app = apps
        .into_iter()
        .find(|a| a.id == id || a.id.eq_ignore_ascii_case(id))
        .ok_or_else(|| anyhow::anyhow!("{id}: no application entry"))?;
    if !args.trim().is_empty() {
        log::debug!("launch: desktop entry {} starts without extra arguments on Linux", app.id);
    }
    crate::apps::launch(&app)
}

/// Starts the `.desktop` file at `path` directly (a link or a pin from outside the data folders).
fn start_desktop_file(path: &Path, args: &str) -> anyhow::Result<()> {
    let id = path.file_name().and_then(|n| n.to_str()).unwrap_or("app.desktop");
    let text = std::fs::read_to_string(path).with_context(|| format!("{}: cannot read the desktop entry", path.display()))?;
    let entry = crate::openwith::parse_entry(id, path, &text, &super::pins::desktop_lang())
        .ok_or_else(|| anyhow::anyhow!("{}: not a runnable desktop entry", path.display()))?;
    let mut argv = crate::openwith::command_lines(&entry, &[]).into_iter().next().unwrap_or_default();
    if !args.trim().is_empty() {
        argv.extend(crate::thumbnails::split_args(args));
    }
    let program = argv.first().ok_or_else(|| anyhow::anyhow!("{id}: empty Exec="))?;
    if program.trim().is_empty() {
        anyhow::bail!("{id}: empty Exec=");
    }
    crate::shell::spawn_detached(Path::new(program), argv.iter().skip(1), None)
}

/// Starts an app: a `.desktop` id (`Launch::Packaged` or an `Exe` whose path is the id), a `.desktop` file, or a program.
pub fn start(launch: &Launch) -> anyhow::Result<()> {
    match launch {
        Launch::Packaged(id) => start_desktop_id(id, ""),
        Launch::Exe { path, args } => {
            if path.is_file() {
                if is_desktop_file(path) {
                    return start_desktop_file(path, args);
                }
                return crate::shell::run_program(path, args, path.parent());
            }
            if is_desktop_file(path) {
                let id = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
                return start_desktop_id(id, args);
            }
            anyhow::bail!("{}: no such program", path.display())
        }
        Launch::Link(path) => {
            if !path.is_file() {
                anyhow::bail!("{}: no such desktop entry", path.display());
            }
            if !is_desktop_file(path) {
                anyhow::bail!("{}: not a desktop entry", path.display());
            }
            start_desktop_file(path, "")
        }
    }
}

/// Starts an executable and asks for its task window to come forward. Stage 1 has no window activation, so this is [`start`].
pub fn start_and_activate(launch: &Launch, _front: isize) -> anyhow::Result<()> {
    start(launch)
}

/// Opens `files` with an app. Files cannot be handed to apps on Linux in stage 1.
pub fn open_files(_launch: &Launch, files: &[PathBuf]) -> anyhow::Result<()> {
    anyhow::ensure!(!files.is_empty(), "no files");
    log::debug!("launch: opening files with an app is not supported on Linux yet");
    Ok(())
}

/// The program behind a running window. None on Linux until window tracking arrives.
pub fn program_of_window(_hwnd: isize) -> Option<PathBuf> {
    None
}

/// Starts a packaged app by its AppUserModelID (on Linux, its `.desktop` id).
pub fn start_packaged_with(aumid: &str, _args: &str) -> anyhow::Result<()> {
    start_desktop_id(aumid, "")
}

/// How a click brings a running window forward: the front or the Alt+Tab route. Kept for parity with the Windows API.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// The ordinary calls.
    Front,
    /// A window that refused the restore: switched to through the Alt+Tab way.
    AltTab,
}

/// [`Way`] for a click on a window (pure).
pub fn way(minimized: bool, restore_taken: bool) -> Way {
    if minimized && !restore_taken { Way::AltTab } else { Way::Front }
}

/// Whether the restore goes without its animation. Kept for parity with the Windows API.
pub fn restore_without_animation(_shell: bool, _win11: bool) -> bool {
    false
}

/// Brings a window forward. No-op on Linux until window tracking arrives.
pub fn activate(_hwnd: isize) {}

/// Minimizes a window. No-op on Linux until window tracking arrives.
pub fn minimize(_hwnd: isize) {}

/// What a click on an app does, once decided by [`super::model::click_action`]. `launch` is the app's way to start (needed for
/// [`ClickAction::Start`]; an app that cannot be started again just does nothing).
pub fn perform(action: ClickAction, launch: Option<&Launch>) -> anyhow::Result<()> {
    match action {
        ClickAction::Start => match launch {
            Some(l) => start(l),
            None => Ok(()),
        },
        ClickAction::Raise(h) => {
            activate(h);
            Ok(())
        }
        ClickAction::Minimize(h) => {
            minimize(h);
            Ok(())
        }
    }
}

/// What the app is called for a tooltip: the desktop entry's name, a program's file stem, else nothing.
pub fn friendly_name(icon: &IconSource) -> Option<String> {
    match icon {
        IconSource::Packaged(id) => super::pins::packaged_name(id),
        IconSource::File(p) | IconSource::Resource { file: p, .. } => p.file_stem().map(|s| s.to_string_lossy().into_owned()),
        IconSource::Shell(_) | IconSource::Window(_) => None,
    }
}

/// What the shell can say about an app's name, the two sources the app menu prefers over the bare file name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KnownNames {
    /// The name "All apps" shows for a packaged app.
    pub display: Option<String>,
    /// The program file's description.
    pub description: Option<String>,
}

/// Asks for the names of an app. On Linux the desktop entry gives the display name; there is no file description source yet.
pub fn known_names(packaged: Option<&str>, _exe: Option<&Path>) -> KnownNames {
    KnownNames { display: packaged.and_then(super::pins::packaged_name), description: None }
}

/// The packaged part of a jump-list identity's AppUserModelID.
pub fn packaged_id(aumid: Option<&str>) -> Option<&str> {
    aumid.filter(|a| super::model::looks_packaged(a))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_packaged_apps_id_is_asked_for_a_display_name() {
        assert_eq!(packaged_id(Some("Microsoft.Paint_8wekyb3d8bbwe!App")), Some("Microsoft.Paint_8wekyb3d8bbwe!App"));
        assert_eq!(packaged_id(Some("Microsoft.VisualStudioCode")), None);
        assert_eq!(packaged_id(None), None);
    }

    #[test]
    fn nothing_to_start_is_not_an_error() {
        assert!(perform(ClickAction::Start, None).is_ok());
        assert!(start(&Launch::Packaged("missing.desktop".into())).is_err());
    }
}

#[cfg(test)]
mod linux_launch_tests {
    use super::*;

    #[test]
    fn a_desktop_file_starts_its_exec_line() {
        let dir = std::env::temp_dir().join(format!("rf-launch-desktop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mark = dir.join("started");
        let file = dir.join("probe.desktop");
        std::fs::write(
            &file,
            format!("[Desktop Entry]\nType=Application\nName=Probe\nExec=/bin/sh -c \"echo hi > {}\"\n", mark.display()),
        )
        .unwrap();
        start(&Launch::Link(file)).unwrap();
        for _ in 0..100 {
            if std::fs::read_to_string(&mark).is_ok_and(|s| s == "hi\n") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(std::fs::read_to_string(&mark).unwrap(), "hi\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unknown_desktop_app_is_an_error_not_a_panic() {
        assert!(start(&Launch::Packaged("no-such.desktop".into())).is_err());
        assert!(start(&Launch::Exe { path: PathBuf::from("no-such.desktop"), args: String::new() }).is_err());
        assert!(start(&Launch::Link(PathBuf::from("no-such.desktop"))).is_err());
    }

    #[test]
    fn a_broken_or_hidden_desktop_entry_is_an_error_not_a_panic() {
        let dir = std::env::temp_dir().join(format!("rf-launch-broken-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (name, body) in [
            ("empty.desktop", "[Desktop Entry]\nType=Application\nName=Empty\nExec=\n"),
            ("hidden.desktop", "[Desktop Entry]\nType=Application\nHidden=true\nName=Hidden\nExec=/bin/true\n"),
            ("tryexec.desktop", "[Desktop Entry]\nType=Application\nName=No\nExec=/bin/true\nTryExec=/nonexistent/program\n"),
        ] {
            let file = dir.join(name);
            std::fs::write(&file, body).unwrap();
            assert!(start(&Launch::Link(file)).is_err(), "{name}");
            assert!(super::super::pins::pinned_from_shortcut(&dir.join(name), name).is_none(), "{name}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_desktop_id_starts_through_the_app_list() {
        let dir = std::env::temp_dir().join(format!("rf-launch-id-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let apps = dir.join("applications");
        std::fs::create_dir_all(&apps).unwrap();
        let mark = dir.join("started");
        std::fs::write(
            apps.join("rf-dock-launch-test.desktop"),
            format!("[Desktop Entry]\nType=Application\nName=Launch Test\nExec=/bin/sh -c \"echo id > {}\"\n", mark.display()),
        )
        .unwrap();
        // SAFETY: this test sets the variable and restores it; no other test reads it at the same moment.
        let old = std::env::var_os("XDG_DATA_HOME");
        unsafe { std::env::set_var("XDG_DATA_HOME", &dir) };
        let started = start(&Launch::Packaged("rf-dock-launch-test.desktop".into()));
        unsafe {
            match old {
                Some(v) => std::env::set_var("XDG_DATA_HOME", v),
                None => std::env::remove_var("XDG_DATA_HOME"),
            }
        }
        started.unwrap();
        for _ in 0..100 {
            if std::fs::read_to_string(&mark).is_ok_and(|s| s == "id\n") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(std::fs::read_to_string(&mark).unwrap(), "id\n");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
