//! Pinned apps on Linux: the dock's own pin file (`dock-pins.json`), seeded from the desktop's favourites the first time.
//!
//! A pin on Linux names its desktop entry by the `.desktop` file's id (`firefox.desktop`), as the app list and the launcher
//! do; the icon and the start command both resolve that id later. The pin file itself is the shared [`super::ownpins::PinFile`]
//! format the UI already reads and edits.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::model::{IconSource, Launch, PinnedApp};
use super::ownpins::{self, OwnPin, PinFile};

/// What a shortcut says: its target, its AppUserModelID, its arguments and its icon location.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct LinkFacts {
    pub target: PathBuf,
    pub aumid: Option<String>,
    pub args: String,
    pub icon_file: String,
    pub icon_index: i32,
}

/// The machine questions the pin rules ask of the disk and the shell, so the rules are pure and tested.
pub trait Disk {
    fn exists(&self, p: &Path) -> bool;
    fn folders(&self, dir: &Path) -> Vec<String>;
    fn registered(&self, exe_name: &str) -> Option<PathBuf>;
    fn start_menu(&self, exe_name: &str) -> Vec<PathBuf>;
}

/// Why a pin is left out of the dock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dead {
    NoTarget,
    TargetGone,
}

/// What a shortcut of the taskbar amounts to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fate {
    Alive,
    Moved(PathBuf),
    Dead(Dead),
}

/// The real machine for [`Disk`].
pub struct RealDisk;

impl Disk for RealDisk {
    fn exists(&self, p: &Path) -> bool {
        p.exists()
    }
    fn folders(&self, dir: &Path) -> Vec<String> {
        let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
        rd.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.file_name().to_string_lossy().into_owned()).collect()
    }
    fn registered(&self, _exe_name: &str) -> Option<PathBuf> {
        None
    }
    fn start_menu(&self, _exe_name: &str) -> Vec<PathBuf> {
        Vec::new()
    }
}

/// What the dock does with one pin, for the dock and for the probe.
#[derive(Clone, Debug)]
pub struct PinReport {
    pub file: String,
    pub facts: Option<LinkFacts>,
    pub fate: Fate,
    pub app: Option<PinnedApp>,
}

impl PinReport {
    pub fn unreadable(&self) -> bool {
        self.facts.is_none() && self.fate == Fate::Dead(Dead::NoTarget)
    }
}

/// The folder Windows keeps pinned shortcuts in. None on Linux.
pub fn pin_folder() -> Option<PathBuf> {
    None
}

/// Reads the taskbar's pinned shortcuts. Empty on Linux: the desktop's favourites are read by [`read_pins_checked`].
pub fn inspect_pins(_disk: &dyn Disk) -> Vec<PinReport> {
    Vec::new()
}

/// Where the user's configuration lives: `RUSTYFILES_CONFIG_DIR`, else `$XDG_CONFIG_HOME/rustyfiles` (or `~/.config/rustyfiles`).
fn config_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("RUSTYFILES_CONFIG_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(d));
    }
    dirs::config_dir().map(|d| d.join("rustyfiles"))
}

fn pins_path_in(dir: &Path) -> PathBuf {
    dir.join(ownpins::FILE)
}

/// The `.desktop` ids in a GNOME `gsettings` list (`['firefox.desktop', 'org.gnome.Terminal.desktop']`, or `@as []`).
pub(crate) fn parse_gnome_favorites(text: &str) -> Vec<String> {
    let trimmed = text.trim();
    let body = trimmed.strip_prefix("@as ").map(str::trim).unwrap_or(trimmed);
    let body = body.strip_prefix('[').and_then(|b| b.strip_suffix(']')).unwrap_or(body);
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for raw in body.split(',') {
        let token = raw.trim().trim_matches(|c| c == '\'' || c == '"').trim();
        if token.ends_with(".desktop") && seen.insert(token.to_string()) {
            out.push(token.to_string());
        }
    }
    out
}

/// The `.desktop` ids in a KDE favourites value (`applications:dolphin.desktop,applications:firefox.desktop`).
pub(crate) fn parse_kde_favorites(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for raw in text.split(',') {
        let Some(id) = raw.trim().strip_prefix("applications:") else { continue };
        if id.ends_with(".desktop") && seen.insert(id.to_string()) {
            out.push(id.to_string());
        }
    }
    out
}

/// The desktop's favourites as the running desktop records them: GNOME's `gsettings` list first, else KDE's `kdeglobals`.
fn desktop_favorites() -> Vec<String> {
    if let Ok(out) = std::process::Command::new("gsettings").args(["get", "org.gnome.shell", "favorite-apps"]).output()
        && out.status.success()
    {
        let list = parse_gnome_favorites(&String::from_utf8_lossy(&out.stdout));
        if !list.is_empty() {
            return list;
        }
    }
    if let Some(cfg) = dirs::config_dir()
        && let Ok(text) = std::fs::read_to_string(cfg.join("kdeglobals"))
    {
        let list = parse_kde_kdeglobals(&text);
        if !list.is_empty() {
            return list;
        }
    }
    Vec::new()
}

/// The `[Favorites]` value in a KDE `kdeglobals` file.
fn parse_kde_kdeglobals(text: &str) -> Vec<String> {
    let mut in_favorites = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_favorites = line == "[Favorites]";
            continue;
        }
        if !in_favorites {
            continue;
        }
        if let Some((key, value)) = line.split_once('=')
            && matches!(key.trim(), "ApplicationLauncherFavorites" | "FavoriteApps")
        {
            let list = parse_kde_favorites(value);
            if !list.is_empty() {
                return list;
            }
        }
    }
    Vec::new()
}

/// The pin for an installed desktop entry: its id is both its launch target and its icon's source.
fn pin_from_desktop_entry(app: &crate::apps::App) -> PinnedApp {
    PinnedApp {
        name: app.name.clone(),
        aumid: None,
        exe: None,
        launch: Launch::Exe { path: PathBuf::from(&app.id), args: String::new() },
        icon: IconSource::Packaged(app.id.clone()),
    }
}

/// The pins for the installed apps among `favorites`, in the desktop's order; unknown ids are skipped.
fn seed_pins_in(config_dir: &Path, favorites: &[String], apps: &[crate::apps::App]) -> Vec<PinnedApp> {
    let mut seen = HashSet::new();
    let mut pins = Vec::new();
    for id in favorites {
        if !seen.insert(id.as_str()) {
            continue;
        }
        if let Some(app) = apps.iter().find(|a| a.id == *id) {
            pins.push(pin_from_desktop_entry(app));
        }
    }
    let file = PinFile { version: 1, seeded: true, pins: pins.iter().map(OwnPin::from_pinned).collect(), left: Vec::new() };
    // (the file is the pins; keep an existing unreadable file untouched)
    if let Err(e) = ownpins::save(&pins_path_in(config_dir), &file) {
        log::warn!("dock: cannot write the bootstrapped pin file: {e}");
    }
    pins
}

/// Reads `dock-pins.json` from a configuration folder, seeding it from the desktop's favourites when it does not exist yet.
fn read_pins_in(config_dir: &Path) -> Option<Vec<PinnedApp>> {
    let path = pins_path_in(config_dir);
    match ownpins::load_checked(&path) {
        ownpins::Loaded::Found(file) => Some(file.pins.iter().map(OwnPin::to_pinned).collect()),
        ownpins::Loaded::Unreadable => None,
        ownpins::Loaded::Absent => {
            let apps = crate::apps::list().unwrap_or_default();
            Some(seed_pins_in(config_dir, &desktop_favorites(), &apps))
        }
    }
}

/// Reads the dock's pin list: the file if there is one, else the desktop's favourites saved into one. `None` when the file is
/// unreadable (the caller keeps what it showed before).
pub fn read_pins_checked() -> Option<Vec<PinnedApp>> {
    read_pins_in(&config_dir()?)
}

/// The dock's pins, or an empty list when there are none or the file cannot be read.
pub fn read_pins() -> Vec<PinnedApp> {
    read_pins_checked().unwrap_or_default()
}

pub(crate) fn read_link(_path: &Path) -> Option<LinkFacts> {
    None
}

/// The locale `.desktop` entries are read with (for the localized Name keys).
pub(crate) fn desktop_lang() -> String {
    std::env::var("LC_ALL").or_else(|_| std::env::var("LC_MESSAGES")).or_else(|_| std::env::var("LANG")).unwrap_or_default()
}

/// A pin read from a `.desktop` file (or desktop id): the entry's id names both the launcher and its icon.
pub fn pinned_from_shortcut(path: &Path, name: &str) -> Option<PinnedApp> {
    let (desktop_id, shown) = if path.is_file() {
        let id = path.file_name()?.to_str()?.to_string();
        let text = std::fs::read_to_string(path).ok()?;
        let entry = crate::openwith::parse_entry(&id, path, &text, &desktop_lang())?;
        let shown = if name.trim().is_empty() { entry.name } else { name.to_string() };
        (id, shown)
    } else {
        let text = path.to_string_lossy();
        let id = Path::new(text.as_ref()).file_name()?.to_str()?.to_string();
        if !id.ends_with(".desktop") {
            return None;
        }
        let apps = crate::apps::list().ok()?;
        let app = apps.into_iter().find(|a| a.id == id)?;
        let shown = if name.trim().is_empty() { app.name } else { name.to_string() };
        (id, shown)
    };
    Some(PinnedApp {
        name: shown,
        aumid: None,
        exe: None,
        launch: Launch::Exe { path: PathBuf::from(&desktop_id), args: String::new() },
        icon: IconSource::Packaged(desktop_id),
    })
}

/// The desktop entry's shown name for an id, when the app is installed.
pub fn packaged_name(id: &str) -> Option<String> {
    crate::apps::list().ok()?.into_iter().find(|a| a.id.eq_ignore_ascii_case(id)).map(|a| a.name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rf-pins-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn favorites_are_read_from_the_gnome_and_kde_spellings() {
        assert_eq!(
            parse_gnome_favorites(r#"['firefox.desktop', 'org.gnome.Terminal.desktop']"#),
            ["firefox.desktop", "org.gnome.Terminal.desktop"]
        );
        assert_eq!(parse_gnome_favorites("@as []"), Vec::<String>::new());
        assert_eq!(
            parse_kde_favorites("applications:dolphin.desktop,applications:firefox.desktop"),
            ["dolphin.desktop", "firefox.desktop"]
        );
        assert_eq!(parse_kde_favorites("preferred://browser,applications:firefox.desktop"), ["firefox.desktop"]);
        assert_eq!(
            parse_kde_kdeglobals("[General]\nfoo=bar\n[Favorites]\nApplicationLauncherFavorites=applications:dolphin.desktop,applications:firefox.desktop\n"),
            ["dolphin.desktop", "firefox.desktop"]
        );
    }

    #[test]
    fn seeding_writes_only_installed_favorites_and_reading_returns_them_again() {
        let dir = scratch("seed");
        let apps = vec![
            crate::apps::App { name: "Firefox".into(), id: "firefox.desktop".into() },
            crate::apps::App { name: "Terminal".into(), id: "org.gnome.Terminal.desktop".into() },
        ];
        let favorites = vec!["firefox.desktop".to_string(), "missing.desktop".to_string(), "org.gnome.Terminal.desktop".to_string()];
        let written = seed_pins_in(&dir, &favorites, &apps);
        assert_eq!(written.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Firefox", "Terminal"]);
        assert_eq!(written[0].launch, Launch::Exe { path: PathBuf::from("firefox.desktop"), args: String::new() });
        assert_eq!(written[0].icon, IconSource::Packaged("firefox.desktop".into()));
        assert!(written[0].aumid.is_none() && written[0].exe.is_none());
        let file = dir.join(ownpins::FILE);
        assert!(file.is_file(), "dock-pins.json was written");
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("\"firefox.desktop\"") && !text.contains("missing.desktop"));
        let read = read_pins_in(&dir).unwrap();
        assert_eq!(read, written);
        match ownpins::effective(&file, |f| f.exists()) {
            ownpins::Effective::Own(pins) => assert_eq!(pins.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Firefox", "Terminal"]),
            other => panic!("the seeded pins are not in force: {other:?}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_desktop_entry_gives_a_pin_pointing_at_its_id() {
        let dir = scratch("entry");
        let file = dir.join("test-app.desktop");
        std::fs::write(&file, "[Desktop Entry]\nType=Application\nName=Test App\nExec=/bin/true\n").unwrap();
        let pin = pinned_from_shortcut(&file, "Shown Name").unwrap();
        assert_eq!(pin.name, "Shown Name");
        assert_eq!(pin.launch, Launch::Exe { path: PathBuf::from("test-app.desktop"), args: String::new() });
        assert_eq!(pin.icon, IconSource::Packaged("test-app.desktop".into()));
        assert!(pinned_from_shortcut(Path::new("missing.desktop"), "Missing").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
