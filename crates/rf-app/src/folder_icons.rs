//! Per-folder Lucide icons (issue 349). Only the resolved names live on the paint path.
//! The table has one key per folder so the settings writer can merge edits from other processes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use gpui::{AnyElement, App, AppContext, Hsla, IntoElement, Pixels};
use parking_lot::{Mutex, RwLock};
use rf_settings::merge;
use rf_ui::{Icon, IconName};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    pub icon: IconName,
    /// None follows the current theme's accent, including after a theme change.
    pub color: Option<u32>,
}

impl Choice {
    pub fn tint(self, accent: Hsla) -> Hsla {
        self.color.map_or(accent, crate::tags::color)
    }

    pub fn render(self, size: Pixels, accent: Hsla) -> AnyElement {
        Icon::new(self.icon).size(size).text_color(self.tint(accent)).into_any_element()
    }
}

#[derive(Serialize, Deserialize)]
struct Saved {
    icon: String,
    color: Option<u32>,
}

type Icons = HashMap<String, Choice>;
static ICONS: LazyLock<RwLock<Icons>> = LazyLock::new(Default::default);
static BASELINE: merge::BaselineCell = Mutex::new(None);

fn key(path: &Path) -> String {
    #[cfg(windows)]
    { rf_core::navtree::norm(path) }
    #[cfg(not(windows))]
    { path.to_string_lossy().trim_end_matches('/').to_owned() }
}

fn file() -> Option<PathBuf> {
    crate::settings::app_dir().map(|d| d.join("folder_icons.toml"))
}

fn decode(table: &toml::Table) -> Icons {
    table.iter().filter_map(|(path, value)| {
        let saved: Saved = value.clone().try_into().ok()?;
        let icon = IconName::from_stem(&saved.icon)?;
        Some((key(Path::new(path)), Choice { icon, color: saved.color.filter(|c| *c <= 0xffffff) }))
    }).collect()
}

fn encode(icons: &Icons) -> toml::Table {
    icons.iter().map(|(path, choice)| {
        let saved = Saved { icon: choice.icon.stem().into(), color: choice.color };
        (path.clone(), toml::Value::try_from(saved).expect("a name and an optional RGB value"))
    }).collect()
}

// Workers only. A change made while the file is still loading wins over its saved value.
fn read_once() {
    static READ: std::sync::Once = std::sync::Once::new();
    READ.call_once(|| {
        let Some(path) = file() else { return };
        if let merge::FileState::Table(table) = merge::read_state(&path) {
            let icons = decode(&table);
            // Ignore unknown names without erasing them when a different folder is edited.
            merge::follow(&BASELINE, encode(&icons));
            let mut current = ICONS.write();
            for (path, choice) in icons {
                current.entry(path).or_insert(choice);
            }
        }
    });
}

pub fn load(cx: &mut App) {
    cx.spawn(async move |cx| {
        cx.background_spawn(async { read_once() }).await;
        if ICONS.read().is_empty() { return }
        cx.update(|cx| cx.refresh_windows());
        // As with tags, allow removable drives to be absent at startup.
        cx.background_executor().timer(std::time::Duration::from_secs(20)).await;
        let changed = cx.background_spawn(async {
            let paths = ICONS.read().keys().map(PathBuf::from).collect();
            forget_missing(paths)
        }).await;
        if changed { cx.update(|cx| cx.refresh_windows()); }
    }).detach();
}

fn save() {
    std::thread::spawn(|| {
        read_once();
        // Snapshot after taking the writer lock so a late worker cannot overwrite a newer choice.
        static WRITER: Mutex<()> = Mutex::new(());
        let _writer = WRITER.lock();
        let Some(path) = file() else { return };
        let icons = ICONS.read().clone();
        if matches!(merge::save_tracked(&BASELINE, &path, encode(&icons), toml::Table::new), merge::Saved::Failed | merge::Saved::Unreadable) {
            log::warn!("could not save folder icons");
        }
    });
}

pub fn get(path: &Path) -> Option<Choice> {
    let icons = ICONS.read();
    if icons.is_empty() { return None }
    icons.get(&key(path)).copied()
}

pub fn for_entry(entry: &rf_core::Entry, path: Option<&Path>) -> Option<Choice> {
    get(path.filter(|_| entry.is_dir())?)
}

pub fn row(entry: &rf_core::Entry, path: Option<&Path>, accent: Hsla) -> Option<AnyElement> {
    for_entry(entry, path).map(|c| c.render(rf_ui::tokens::icon::MD, accent))
}

fn change(icons: &mut Icons, path: &Path, choice: Option<Choice>) -> bool {
    let path = key(path);
    let old = match choice {
        Some(c) => icons.insert(path, c),
        None => icons.remove(&path),
    };
    old != choice
}

pub fn set(path: &Path, choice: Option<Choice>, cx: &mut App) {
    if change(&mut ICONS.write(), path, choice) {
        save();
        cx.refresh_windows();
    }
}

fn under(icons: &Icons, roots: &[PathBuf]) -> Vec<PathBuf> {
    if icons.is_empty() { return Vec::new() }
    let roots: Vec<String> = roots.iter().map(|p| key(p)).collect();
    icons.keys().filter(|k| roots.iter().any(|r| Path::new(k).starts_with(r))).map(PathBuf::from).collect()
}

pub fn paths_under(roots: &[PathBuf]) -> Vec<PathBuf> {
    under(&ICONS.read(), roots)
}

pub fn forget_deleted(cx: &mut App, roots: &[PathBuf]) {
    let paths = paths_under(roots);
    if paths.is_empty() { return }
    cx.spawn(async move |cx| {
        if cx.background_spawn(async move { forget_missing(paths) }).await {
            cx.update(|cx| cx.refresh_windows());
        }
    }).detach();
}

fn forget_missing(paths: Vec<PathBuf>) -> bool {
    let mut changed = false;
    for path in paths {
        if !path.is_absolute() || path.to_string_lossy().starts_with(r"\\") || rf_win::drives::is_network_path(&path) {
            continue;
        }
        if std::fs::symlink_metadata(&path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
            && path.ancestors().last().is_some_and(Path::exists)
        {
            changed |= ICONS.write().remove(&key(&path)).is_some();
        }
    }
    if changed { save(); }
    changed
}

// Remove every source first: bulk rename can swap two folders, and a child may have
// its own "Keep both" destination distinct from the one inferred from the parent.
fn relocate(icons: &mut Icons, moves: &[(PathBuf, PathBuf)]) -> bool {
    let moved: Vec<_> = moves.iter().filter_map(|(from, to)| {
        icons.remove(&key(from)).map(|choice| (key(to), choice))
    }).collect();
    let changed = !moved.is_empty();
    icons.extend(moved);
    changed
}

pub fn follow(moves: &[(PathBuf, PathBuf)]) {
    if !moves.is_empty() && relocate(&mut ICONS.write(), moves) {
        save();
    }
}

pub fn renamed(pairs: impl IntoIterator<Item = (PathBuf, PathBuf)>) {
    if ICONS.read().is_empty() { return }
    let pairs: Vec<_> = pairs.into_iter().collect();
    let roots: Vec<_> = pairs.iter().map(|(from, _)| from.clone()).collect();
    follow(&rf_core::tags::moved_to(&paths_under(&roots), &pairs));
}

#[cfg(test)]
mod tests {
    use super::*;

    const STAR: Choice = Choice { icon: IconName::Star, color: Some(0x107c10) };
    const BOOK: Choice = Choice { icon: IconName::Bookmark, color: None };

    #[test]
    fn restore_only_removes_the_selected_folder_and_preserves_other_writers() {
        let a = Path::new("one");
        let mut icons = Icons::new();
        assert!(change(&mut icons, a, Some(STAR)));
        assert!(!change(&mut icons, a, Some(STAR)));
        let baseline = encode(&icons);
        let mut disk = baseline.clone();
        disk.extend(encode(&Icons::from([("two".into(), BOOK)])));
        assert!(change(&mut icons, a, None));
        assert!(!change(&mut icons, a, None));
        let saved = merge::apply(disk, &merge::changes(&baseline, &encode(&icons)));
        assert_eq!(decode(&saved), Icons::from([("two".into(), BOOK)]));
    }

    #[cfg(windows)]
    #[test]
    fn keep_both_uses_the_result_path_and_an_unmoved_sibling_keeps_its_icon() {
        let mut icons = Icons::new();
        change(&mut icons, Path::new(r"C:\Projects\Logo"), Some(STAR));
        change(&mut icons, Path::new(r"C:\Projects\Other"), Some(BOOK));
        let paths = under(&icons, &["c:/projects/logo/".into()]);
        let pairs = [(r"C:\Projects\Logo".into(), r"D:\Work\Logo (2)".into())];
        assert!(relocate(&mut icons, &rf_core::tags::moved_to(&paths, &pairs)));
        assert_eq!(icons[&key(Path::new(r"\\?\D:\Work\Logo (2)"))], STAR);
        assert_eq!(icons[&key(Path::new("C:/Projects/Other"))], BOOK);
        assert_eq!(icons.len(), 2);
    }

    #[test]
    fn stable_names_round_trip_and_bad_entries_fall_back_independently() {
        let items = Icons::from([("one".into(), STAR), ("two".into(), BOOK)]);
        let text = toml::to_string(&encode(&items)).unwrap();
        let mut table = toml::from_str::<toml::Table>(&text).unwrap();
        table.insert("bad".into(), toml::toml! { icon = "missing-icon" }.into());
        table.insert("broken".into(), 42.into());
        assert_eq!(decode(&table), items);
        assert_eq!(BOOK.tint(gpui::blue()), gpui::blue());
        assert_eq!(STAR.tint(gpui::blue()), crate::tags::color(0x107c10));
    }

    #[test]
    fn parent_renames_follow_children_and_swaps_do_not_lose_an_icon() {
        let mut icons = Icons::from([("a".into(), STAR), ("b".into(), BOOK), ("ab".into(), STAR), (key(Path::new("a/sub")), BOOK)]);
        let paths = under(&icons, &["a".into(), "b".into()]);
        assert_eq!(paths.len(), 3);
        let pairs = [("a".into(), "b".into()), ("b".into(), "a".into())];
        assert!(relocate(&mut icons, &rf_core::tags::moved_to(&paths, &pairs)));
        assert_eq!(icons["a"], BOOK);
        assert_eq!(icons["b"], STAR);
        assert_eq!(icons[&key(Path::new("b/sub"))], BOOK);
        assert_eq!(icons["ab"], STAR);
        assert_eq!(icons.len(), 4);
    }
}
