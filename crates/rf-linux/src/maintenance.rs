//! Per-user repair for the Linux builds (discussion 5118). No package script edits users' homes.
use std::{fs, path::{Path, PathBuf}, process::Command};
use anyhow::{Context, Result, ensure};
use crate::default_fm::{DESKTOP_ID, without_us};

pub(crate) fn ours(id: &str) -> bool {
    matches!(id, DESKTOP_ID | "rustyfiles.desktop")
}

fn backup() -> Result<PathBuf> {
    Ok(dirs::config_dir().context("XDG_CONFIG_HOME")?.join("rustyfiles/previous-folder-app"))
}

pub(crate) fn remember(id: &str) -> Result<()> {
    let path = backup()?;
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(path, id)?;
    Ok(())
}

fn valid(id: &str) -> bool {
    id.ends_with(".desktop") && !ours(id) && !id.starts_with('-') && !id.contains('/')
        && !id.chars().any(char::is_control)
}

fn available(id: &str) -> bool {
    let system = std::env::var_os("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    valid(id) && dirs::data_dir().into_iter().chain(std::env::split_paths(&system))
        .filter(|root| root.is_absolute()).any(|root| root.join("applications").join(id).is_file())
}

fn remove_file(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        other => Ok(other?),
    }
}

fn clean_list(path: &Path) -> Result<()> {
    if !path.try_exists()? { return Ok(()); }
    let text = fs::read_to_string(path)?;
    let new = without_us(&text);
    if new != text && text.lines().any(|l| l.trim().strip_prefix("inode/directory=").is_some_and(|v| v.split(';').any(ours))) {
        ensure!(!path.is_symlink(), "Linked MIME preferences: {}", path.display());
        fs::write(path, new)?;
    }
    Ok(())
}

pub(crate) fn restore(current: Option<&str>) -> Result<()> {
    let saved = backup()?;
    let config = dirs::config_dir().context("XDG_CONFIG_HOME")?;
    let apps = dirs::data_dir().context("XDG_DATA_HOME")?.join("applications");
    // Restore only while we're still the default. A failed restore leaves the record for another attempt.
    if current.is_some_and(ours) && saved.try_exists()? {
        let old = fs::read_to_string(&saved)?;
        if available(&old) {
            ensure!(Command::new("xdg-mime").args(["default", &old, "inode/directory"]).status()?.success(),
                "Could not restore {old}");
        }
    }
    for dir in [&config, &apps] {
        clean_list(&dir.join("mimeapps.list"))?;
        for de in std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().split(':') {
            if !de.is_empty() && !de.contains('/') {
                clean_list(&dir.join(format!("{}-mimeapps.list", de.to_ascii_lowercase())))?;
            }
        }
    }
    remove_file(&saved)
}

fn integrations(current: Option<&str>) -> Result<()> {
    restore(current)?;
    let startup = dirs::config_dir().context("XDG_CONFIG_HOME")?.join("autostart").join(DESKTOP_ID);
    if startup.try_exists()? && !startup.is_symlink() {
        let text = fs::read_to_string(&startup)?;
        if text.lines().any(|l| l == "Name=rustyfiles") && text.lines().any(|l| l == "Icon=rustyfiles") {
            crate::dialogs::set_start_with_windows(Path::new(""), false)?;
        }
    }
    let apps = dirs::data_dir().context("XDG_DATA_HOME")?.join("applications");
    let marker = apps.join(".rustyfiles-generated-entry");
    let desktop = apps.join(DESKTOP_ID);
    if marker.try_exists()? {
        if desktop.try_exists()? && fs::read(&desktop)? == fs::read(&marker)? { remove_file(&desktop)?; }
        remove_file(&marker)?;
    }
    Ok(())
}

fn owns(program: &str, args: &[&str], expected: &str) -> bool {
    Command::new(program).args(args).output().is_ok_and(|out| {
        out.status.success() && String::from_utf8_lossy(&out.stdout).trim() == expected
    })
}

fn uninstall() -> Result<()> {
    let exe = std::env::current_exe()?.canonicalize()?;
    let mut cmd = if exe == Path::new("/usr/bin/rustyfiles") {
        let mut auth = Command::new("/usr/bin/pkexec");
        // Ask the owning package manager to remove only this package. No shell or automatic dependency removal.
        if owns("/usr/bin/dpkg-query", &["-S", "/usr/bin/rustyfiles"], "rustyfiles: /usr/bin/rustyfiles") {
            auth.args(["/usr/bin/dpkg", "--remove", "rustyfiles"]);
        } else if owns("/usr/bin/rpm", &["-qf", "/usr/bin/rustyfiles", "--qf", "%{NAME}"], "rustyfiles") {
            auth.args(["/usr/bin/rpm", "-e", "rustyfiles"]);
        } else {
            anyhow::bail!("Use the package manager that installed rustyfiles.");
        }
        auth
    } else {
        let image = std::env::var_os("APPIMAGE").map(PathBuf::from);
        let mount = std::env::var_os("APPDIR").map(PathBuf::from);
        let (Some(image), Some(mount)) = (image, mount) else {
            anyhow::bail!("Use Repair only, then remove the unpackaged executable at {}", exe.display());
        };
        ensure!(mount.is_absolute() && exe == mount.join("usr/bin/rustyfiles") && image.is_absolute() && image.is_file()
            && !image.is_symlink() && image.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().ends_with(".appimage")),
            "Cannot identify the running AppImage");
        // An inherited APPIMAGE variable alone must never select a file for removal.
        let status = fs::read_to_string("/proc/self/status")?;
        let parent = status.lines().find_map(|l| l.strip_prefix("PPid:")).context("AppImage parent")?.trim().parse::<u32>()?;
        ensure!(fs::read_link(format!("/proc/{parent}/exe"))? == image.canonicalize()?,
            "Cannot verify the AppImage runtime. Use Repair only, then move the AppImage to Trash.");
        let mut trash = Command::new("/usr/bin/gio");
        trash.arg("trash").arg("--").arg(image);
        trash
    };
    ensure!(cmd.status().context("Could not start the system uninstaller")?.success(), "Removal cancelled or failed");
    Ok(())
}

pub fn run(remove: bool, purge: bool) -> Result<()> {
    ensure!(std::env::var_os("RUSTYFILES_CONFIG_DIR").is_none(), "Custom profile: desktop settings left unchanged");
    let current = crate::default_fm::query();
    if remove { uninstall()?; }
    integrations(current.as_deref())?;
    if remove {
        for base in [dirs::config_dir(), dirs::data_dir(), dirs::cache_dir()].into_iter().flatten() {
            clean(&base.join("rustyfiles"), purge)?;
        }
    }
    Ok(())
}

fn clean(dir: &Path, purge: bool) -> Result<()> {
    if !dir.try_exists()? { return Ok(()); }
    ensure!(!dir.is_symlink(), "Linked profile: {}", dir.display());
    for item in fs::read_dir(dir)? {
        let item = item?;
        let name = item.file_name();
        let Some(name) = name.to_str() else { continue };
        let kind = item.file_type()?;
        if purge && kind.is_dir() && matches!(name, "themes" | "icon-themes" | "addons") {
            fs::remove_dir_all(item.path())?;
        }
        if kind.is_file() && (matches!(name, "rustyfiles.log" | "rustyfiles.log.old" | "crash.log" | "quicksearch.json" | "foldersizes.bin")
            || purge && (matches!(name, "settings.toml" | "layouts.json" | "folder-columns.json" | "folder_history.json"
                | "bookmarks.json" | "quicksearch-picks.json" | "tags.json" | "organizer.json" | "arrivals.json")
                || name.starts_with("settings.toml.bak-"))) {
            remove_file(&item.path())?;
        }
    }
    let _ = fs::remove_dir(dir);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_ids_cannot_escape_or_select_us() {
        assert!(valid("org.kde.dolphin.desktop"));
        for id in ["../x.desktop", "-x.desktop", DESKTOP_ID, "rustyfiles.desktop"] { assert!(!valid(id)); }
        assert_eq!(without_us("inode/directory=rustyfiles.desktop;thunar.desktop;\n"), "inode/directory=thunar.desktop;\n");
    }

    #[test]
    fn cleanup_keeps_unknown_files_and_does_not_follow_links() {
        let dir = std::env::temp_dir().join(format!("rf-clean-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        for name in ["rustyfiles.log", "settings.toml", "mine.txt"] { fs::write(dir.join(name), "x").unwrap(); }
        std::os::unix::fs::symlink(&dir, dir.join("themes")).unwrap();
        clean(&dir, false).unwrap();
        assert!(!dir.join("rustyfiles.log").exists() && dir.join("settings.toml").exists());
        clean(&dir, true).unwrap();
        assert!(!dir.join("settings.toml").exists() && dir.join("mine.txt").exists() && dir.join("themes").is_symlink());
        fs::remove_dir_all(dir).unwrap();
    }
}
