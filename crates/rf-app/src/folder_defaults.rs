use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use gpui_kit::*;
use serde::{Deserialize, Serialize};

use crate::layouts::{self, FolderLayout, WriteJob};
use crate::settings::ColumnPrefs;
use crate::t;

const MAX: usize = 4000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Snapshot {
    pub layout: FolderLayout,
    pub columns: ColumnPrefs,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct Rules(HashMap<String, Snapshot>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    Individual,
    Folder(PathBuf),
    Global,
}

pub(crate) struct ResolvedValue<T> {
    pub value: Option<T>,
    pub source: Source,
}

impl<T: Clone> ResolvedValue<T> {
    fn choose(own: Option<T>, inherited: Option<(&Path, &T)>) -> Self {
        match (own, inherited) {
            (Some(value), _) => Self { value: Some(value), source: Source::Individual },
            (None, Some((path, value))) => Self { value: Some(value.clone()), source: Source::Folder(path.to_path_buf()) },
            (None, None) => Self { value: None, source: Source::Global },
        }
    }
}

pub(crate) struct Resolved {
    pub layout: ResolvedValue<FolderLayout>,
    pub columns: ResolvedValue<ColumnPrefs>,
}

fn key(path: &Path) -> String {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(normalized.components().next_back(), Some(Component::Normal(_))) {
                    normalized.pop();
                }
            }
            component => normalized.push(component.as_os_str()),
        }
    }
    normalized.to_string_lossy().to_lowercase()
}

impl Rules {
    fn set(&mut self, path: &Path, snapshot: Snapshot) -> Result<(), String> {
        let key = key(path);
        if !self.0.contains_key(&key) && self.0.len() >= MAX {
            return Err(t!("The 4,000-folder defaults limit has been reached.").to_string());
        }
        self.0.insert(key, snapshot);
        Ok(())
    }

    fn remove(&mut self, path: &Path) {
        self.0.remove(&key(path));
    }

    fn inherited(&self, path: &Path) -> Option<(PathBuf, &Snapshot)> {
        let path = PathBuf::from(key(path));
        path.ancestors().find_map(|p| self.0.get(&key(p)).map(|snapshot| (p.to_path_buf(), snapshot)))
    }

    fn resolve(&self, path: &Path, own_layout: Option<FolderLayout>, own_columns: Option<ColumnPrefs>) -> Resolved {
        let inherited = if own_layout.is_none() || own_columns.is_none() { self.inherited(path) } else { None };
        Resolved {
            layout: ResolvedValue::choose(own_layout, inherited.as_ref().map(|(p, s)| (p.as_path(), &s.layout))),
            columns: ResolvedValue::choose(own_columns, inherited.as_ref().map(|(p, s)| (p.as_path(), &s.columns))),
        }
    }

    fn resolve_layout(&self, path: &Path, own: Option<FolderLayout>) -> ResolvedValue<FolderLayout> {
        let inherited = if own.is_none() { self.inherited(path) } else { None };
        ResolvedValue::choose(own, inherited.as_ref().map(|(p, s)| (p.as_path(), &s.layout)))
    }
}

#[derive(Default)]
pub(crate) struct Defaults {
    rules: Rules,
    ready: bool,
    pending: bool,
    error: Option<String>,
    revision: u64,
    changed: Option<PathBuf>,
    recursive: bool,
}
impl Global for Defaults {}

impl Defaults {
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn affects(&self, path: &Path) -> bool {
        self.changed.as_ref().is_none_or(|changed| {
            let path = PathBuf::from(key(path));
            let changed = PathBuf::from(key(changed));
            if self.recursive { path.starts_with(changed) } else { path == changed }
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FolderKind {
    Pending,
    Directory,
    Other,
}

impl FolderKind {
    pub fn initial(location: &rf_core::Location) -> Self {
        match location {
            rf_core::Location::Path(path) if path.is_absolute() => {
                if crate::nav_touch::may_hold_archive(path) { Self::Pending } else { Self::Directory }
            }
            _ => Self::Other,
        }
    }

    pub fn read(path: &Path) -> Self {
        if path.is_absolute() && path.is_dir() { Self::Directory } else { Self::Other }
    }
}

pub(crate) fn path(location: &rf_core::Location, kind: FolderKind) -> Option<&Path> {
    match location {
        rf_core::Location::Path(path) if kind == FolderKind::Directory && path.is_absolute() => Some(path),
        _ => None,
    }
}

pub(crate) fn ready(cx: &App) -> bool {
    cx.try_global::<Defaults>().is_some_and(|s| s.ready && !s.pending)
}

pub(crate) fn error(cx: &App) -> Option<&str> {
    cx.try_global::<Defaults>().and_then(|s| s.error.as_deref())
}

pub(crate) fn contains(path: &Path, cx: &App) -> bool {
    cx.try_global::<Defaults>().is_some_and(|s| s.rules.0.contains_key(&key(path)))
}

pub(crate) fn resolve(path: &Path, cx: &mut App) -> Resolved {
    let own_layout = layouts::get(path, cx);
    let own_columns = layouts::columns(path, cx);
    cx.global::<Defaults>().rules.resolve(path, own_layout, own_columns)
}

pub(crate) fn resolve_layout(path: &Path, cx: &mut App) -> ResolvedValue<FolderLayout> {
    let own = layouts::get(path, cx);
    cx.global::<Defaults>().rules.resolve_layout(path, own)
}

fn file() -> Result<PathBuf, String> {
    crate::settings::app_dir().map(|dir| dir.join("folder-defaults.json"))
        .ok_or_else(|| t!("No configuration directory is available.").to_string())
}

fn read(path: &Path) -> Result<Rules, String> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Rules::default()),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    let rules: Rules = serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    if rules.0.len() > MAX {
        return Err(t!("The 4,000-folder defaults limit has been reached.").to_string());
    }
    Ok(Rules(rules.0.into_iter().map(|(p, s)| (key(Path::new(&p)), s)).collect()))
}

pub(crate) fn init(cx: &mut App) {
    if cx.has_global::<Defaults>() {
        return;
    }
    cx.set_global(Defaults::default());
    let file = file();
    cx.spawn(async move |cx| {
        let result = cx.background_spawn(async move { file.and_then(|p| read(&p)) }).await;
        let _ = cx.update(|cx| {
            let state = cx.global_mut::<Defaults>();
            match result {
                Ok(rules) => {
                    state.rules = rules;
                    state.ready = true;
                    state.revision += 1;
                }
                Err(error) => {
                    state.error = Some(error.clone());
                    notice(error, None, cx);
                }
            }
        });
    }).detach();
}

fn notice(error: String, owner: Option<AnyWindowHandle>, cx: &mut App) {
    log::error!("folder defaults: {error}");
    if let Some(owner) = owner.or_else(|| cx.active_window()).or_else(|| cx.windows().into_iter().next()) {
        let _ = owner.update(cx, |_, window, cx| {
            prompt_error(error, window, cx);
        });
    }
}

fn prompt_error(error: String, window: &mut Window, cx: &mut App) {
    crate::prompt::notice(t!("Folder defaults could not be saved or loaded"), error, window, cx);
}

fn notify(path: PathBuf, recursive: bool, cx: &mut App) {
    let state = cx.global_mut::<Defaults>();
    state.revision += 1;
    state.changed = Some(path);
    state.recursive = recursive;
}

pub(crate) fn change(path: PathBuf, snapshot: Option<Snapshot>, window: &mut Window, cx: &mut App) {
    if !ready(cx) || cx.global::<crate::settings::Settings>().sync_layout {
        return;
    }
    let mut rules = cx.global::<Defaults>().rules.clone();
    let result = match snapshot {
        Some(snapshot) => rules.set(&path, snapshot),
        None => { rules.remove(&path); Ok(()) }
    };
    let file = match result.and_then(|_| file()) {
        Ok(file) => file,
        Err(error) => { prompt_error(error, window, cx); return; }
    };
    cx.global_mut::<Defaults>().pending = true;
    let reply = layouts::write_reported(vec![WriteJob::Defaults(file, rules.clone())]);
    let owner = window.window_handle();
    cx.spawn(async move |cx| {
        let result = cx.background_spawn(async move { reply.recv().unwrap_or_else(|e| Err(e.to_string())) }).await;
        let _ = cx.update(|cx| {
            let state = cx.global_mut::<Defaults>();
            state.pending = false;
            match result {
                Ok(()) => {
                    state.rules = rules;
                    state.error = None;
                    notify(path, true, cx);
                }
                Err(error) => {
                    state.error = Some(error.clone());
                    notice(error, Some(owner), cx);
                }
            }
        });
    }).detach();
}

pub(crate) fn reset(path: PathBuf, window: &mut Window, cx: &mut App) {
    if !ready(cx) || cx.global::<crate::settings::Settings>().sync_layout {
        return;
    }
    let reply = match layouts::reset(&path, cx) {
        Ok(reply) => reply,
        Err(error) => { prompt_error(error, window, cx); return; }
    };
    notify(path, false, cx);
    let owner = window.window_handle();
    cx.spawn(async move |cx| {
        let result = cx.background_spawn(async move { reply.recv().unwrap_or_else(|e| Err(e.to_string())) }).await;
        let _ = cx.update(|cx| {
            if let Err(error) = result {
                notice(error, Some(owner), cx);
            }
        });
    }).detach();
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::layouts::FolderLayout;
    use crate::settings::ColumnPrefs;
    use super::{Defaults, FolderKind, Rules, Snapshot, Source, MAX, key, path, read};

    fn snapshot(view: u8) -> Snapshot {
        Snapshot {
            layout: FolderLayout {
                view, sort: rf_core::SortKey::Name, desc: false, dirs_first: true, files_first: false,
                row_size: 1, grid_size: 4, list_size: Some(2), group: 0, then: rf_core::SortThen::NONE,
            },
            columns: ColumnPrefs { name_width: 300, ..ColumnPrefs::default() },
        }
    }

    #[test]
    fn folders_inherit_the_nearest_saved_default_without_being_recorded() {
        let mut rules = Rules::default();
        rules.set(Path::new(r"C:\Photos"), snapshot(1)).unwrap();
        rules.set(Path::new(r"C:\Photos\Documents"), snapshot(0)).unwrap();
        for (path, view, root) in [
            (r"C:\Photos", 1, r"c:\photos"),
            (r"C:\Photos\New\Future", 1, r"c:\photos"),
            (r"C:\Photos\Documents\Nested", 0, r"c:\photos\documents"),
        ] {
            let resolved = rules.resolve(Path::new(path), None, None);
            assert_eq!(resolved.layout.value.unwrap().view, view);
            assert_eq!(resolved.layout.source, Source::Folder(root.into()));
            assert_eq!(resolved.columns.value.unwrap().name_width, 300);
        }
        assert_eq!(rules.0.len(), 2);
        let sibling = rules.resolve(Path::new(r"C:\Photos2\Nested"), None, None);
        assert!(sibling.layout.value.is_none());
        assert_eq!(sibling.layout.source, Source::Global);
    }

    #[test]
    fn individual_layout_and_columns_override_inheritance_independently() {
        let mut rules = Rules::default();
        rules.set(Path::new(r"C:\Photos"), snapshot(1)).unwrap();
        let child = Path::new(r"C:\Photos\Child");
        let own_columns = ColumnPrefs { name_width: 450, ..ColumnPrefs::default() };
        let layout_only = rules.resolve(child, Some(snapshot(4).layout), None);
        assert_eq!(layout_only.layout.value.unwrap().view, 4);
        assert_eq!(layout_only.layout.source, Source::Individual);
        assert_eq!(layout_only.columns.value.unwrap().name_width, 300);
        let columns_only = rules.resolve(child, None, Some(own_columns));
        assert_eq!(columns_only.layout.value.unwrap().view, 1);
        assert_eq!(columns_only.columns.value.unwrap().name_width, 450);
        assert_eq!(columns_only.columns.source, Source::Individual);
    }

    #[test]
    fn layout_only_resolution_preserves_the_same_priority_and_source() {
        let mut rules = Rules::default();
        rules.set(Path::new(r"C:\Photos"), snapshot(1)).unwrap();
        rules.set(Path::new(r"C:\Photos\Documents"), snapshot(4)).unwrap();
        for path in [r"C:\Photos\Child", r"C:\Photos\Documents\Child", r"C:\Other"] {
            for own in [None, Some(snapshot(0).layout)] {
                let layout = rules.resolve_layout(Path::new(path), own);
                let full = rules.resolve(Path::new(path), own, Some(ColumnPrefs::default()));
                assert_eq!(layout.value, full.layout.value);
                assert_eq!(layout.source, full.layout.source);
            }
        }
    }

    #[test]
    fn updating_and_removing_a_parent_keeps_nested_defaults() {
        let mut rules = Rules::default();
        let parent = Path::new(r"C:\Photos");
        let nested = Path::new(r"C:\Photos\Documents");
        rules.set(parent, snapshot(1)).unwrap();
        rules.set(nested, snapshot(0)).unwrap();
        rules.set(parent, snapshot(4)).unwrap();
        assert_eq!(rules.resolve(nested, None, None).layout.value.unwrap().view, 0);
        rules.remove(parent);
        assert_eq!(rules.resolve(nested, None, None).layout.value.unwrap().view, 0);
        assert!(rules.resolve(Path::new(r"C:\Photos\Other"), None, None).layout.value.is_none());
        rules.set(parent, snapshot(1)).unwrap();
        rules.remove(nested);
        assert_eq!(rules.resolve(nested, None, None).layout.value.unwrap().view, 1);
    }

    #[test]
    fn path_keys_preserve_drive_and_share_roots_and_normalize_separators() {
        assert_eq!(key(Path::new(r"C:\")), r"c:\");
        assert_eq!(key(Path::new("C:/Photos/")), key(Path::new(r"c:\photos")));
        assert_eq!(key(Path::new(r"C:\Photos\..\Work\.\Child")), r"c:\work\child");
        let mut rules = Rules::default();
        rules.set(Path::new(r"\\Server\Share\"), snapshot(1)).unwrap();
        assert_eq!(rules.resolve(Path::new(r"\\server\share\new"), None, None).layout.value.unwrap().view, 1);
        assert!(rules.resolve(Path::new(r"\\server\share2\new"), None, None).layout.value.is_none());
        assert!(rules.resolve(Path::new(r"Z:\new"), None, None).layout.value.is_none());
    }

    #[test]
    fn the_limit_rejects_new_roots_but_allows_updates_and_removal() {
        let mut rules = Rules::default();
        for i in 0..MAX {
            rules.set(Path::new(&format!(r"C:\{i}")), snapshot(1)).unwrap();
        }
        assert!(rules.set(Path::new(r"C:\Extra"), snapshot(0)).is_err());
        rules.set(Path::new(r"C:\0"), snapshot(4)).unwrap();
        assert_eq!(rules.0.len(), MAX);
        rules.remove(Path::new(r"C:\1"));
        rules.set(Path::new(r"C:\Extra"), snapshot(0)).unwrap();
    }

    #[test]
    fn defaults_round_trip_without_losing_sizes_or_columns() {
        let mut rules = Rules::default();
        rules.set(Path::new(r"C:\Photos"), snapshot(5)).unwrap();
        let saved = serde_json::to_vec(&rules).unwrap();
        let restored: Rules = serde_json::from_slice(&saved).unwrap();
        let actual = restored.inherited(Path::new(r"C:\Photos\Child")).unwrap().1;
        assert_eq!(actual, &snapshot(5));
        assert!(read(Path::new(r"C:\no-such-folder-defaults-test\missing.json")).unwrap().0.is_empty());
        assert!(serde_json::from_slice::<Rules>(b"{broken").is_err());
    }

    #[test]
    fn saved_and_removed_defaults_are_restored_from_disk() {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let directory = std::env::temp_dir().join(format!("rustyfiles-folder-defaults-{}-{stamp}", std::process::id()));
        let file = directory.join("folder-defaults.json");
        let root = Path::new(r"C:\Photos");
        let mut rules = Rules::default();
        rules.set(root, snapshot(5)).unwrap();
        let write = crate::layouts::WriteJob::Defaults(file.clone(), rules.clone());
        crate::layouts::write_reported(vec![write]).recv().unwrap().unwrap();
        let restored = read(&file).unwrap();
        assert_eq!(restored.resolve(root, None, None).layout.value.unwrap().view, 5);
        rules.remove(root);
        let write = crate::layouts::WriteJob::Defaults(file.clone(), rules);
        crate::layouts::write_reported(vec![write]).recv().unwrap().unwrap();
        assert!(read(&file).unwrap().resolve(root, None, None).layout.value.is_none());
        std::fs::write(&file, b"not json").unwrap();
        assert!(read(&file).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), b"not json");
        std::fs::remove_file(file).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn virtual_locations_and_remote_protocols_do_not_inherit_filesystem_defaults() {
        for value in [r"C:\Photos\Child", r"\\server\share\Child"] {
            let location = rf_core::Location::Path(value.into());
            assert!(path(&location, FolderKind::initial(&location)).is_some());
        }
        assert!(path(&rf_core::Location::Home, FolderKind::Directory).is_none());
        assert!(path(&rf_core::Location::Tag(1), FolderKind::Directory).is_none());
        for value in ["ftp://server/folder", "sftp://server/folder", r"relative\folder"] {
            let location = rf_core::Location::Path(value.into());
            assert!(path(&location, FolderKind::initial(&location)).is_none(), "{value}");
        }
        for value in [r"C:\Archive.zip\Child", r"C:\Archive.zip", r"C:\backup.001\Child", r"C:\backup.001"] {
            let location = rf_core::Location::Path(value.into());
            assert_eq!(FolderKind::initial(&location), FolderKind::Pending);
            assert!(path(&location, FolderKind::Pending).is_none());
            assert!(path(&location, FolderKind::Other).is_none());
        }
    }

    #[test]
    fn archive_names_are_resolved_from_the_filesystem_before_inheriting() {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("rustyfiles-folder-kind-{}-{stamp}", std::process::id()));
        let child = root.join("backup.zip").join("Child");
        let numbered_folder = root.join("folder.001");
        let archive = root.join("backup.001");
        std::fs::create_dir_all(&child).unwrap();
        std::fs::create_dir(&numbered_folder).unwrap();
        let mut zip = [0u8; 22];
        zip[..4].copy_from_slice(b"PK\x05\x06");
        std::fs::write(&archive, zip).unwrap();
        let mut rules = Rules::default();
        rules.set(&root, snapshot(4)).unwrap();
        for directory in [child.parent().unwrap(), child.as_path(), numbered_folder.as_path()] {
            let location = rf_core::Location::Path(directory.into());
            assert_eq!(FolderKind::initial(&location), FolderKind::Pending);
            let kind = FolderKind::read(directory);
            assert_eq!(kind, FolderKind::Directory);
            let directory = path(&location, kind).unwrap();
            assert_eq!(rules.resolve(directory, None, None).layout.value.unwrap().view, 4);
        }
        assert!(crate::archive_view::is_browsable(&archive));
        for file in [archive.clone(), archive.join("Child")] {
            let location = rf_core::Location::Path(file.clone());
            assert_eq!(FolderKind::read(&file), FolderKind::Other);
            assert!(path(&location, FolderKind::read(&file)).is_none());
        }
        std::fs::remove_file(archive).unwrap();
        std::fs::remove_dir(numbered_folder).unwrap();
        std::fs::remove_dir(&child).unwrap();
        std::fs::remove_dir(child.parent().unwrap()).unwrap();
        std::fs::remove_dir(root).unwrap();
    }

    #[test]
    fn change_notifications_target_the_folder_or_its_descendants() {
        let mut state = Defaults { changed: Some(r"C:\Photos".into()), recursive: true, ..Defaults::default() };
        assert!(state.affects(Path::new(r"c:\photos\child")));
        assert!(state.affects(Path::new(r"C:\Photos")));
        assert!(!state.affects(Path::new(r"C:\Photos2")));
        state.recursive = false;
        assert!(!state.affects(Path::new(r"C:\Photos\Child")));
        assert!(state.affects(Path::new(r"C:\Photos")));
    }
}
