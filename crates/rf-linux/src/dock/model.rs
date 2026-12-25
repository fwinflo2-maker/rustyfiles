//! What the middle island shows and what a click on it does, on Linux.
//!
//! The pure decisions are the same as the Windows model's: pinned apps, running groups and places merge in the same order, and a
//! click starts, raises or minimises by the same rule. Linux has no Windows taskbar pins, AppUserModelIDs or shell icons, so the
//! platform-specific icon/name lookups are replaced with desktop-entry values.

use std::path::{Path, PathBuf};

use crate::tasklist::{Relaunch, Task};

/// How to start an app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Launch {
    /// Open this shortcut (`.lnk`/`.desktop`) like the desktop does.
    Link(PathBuf),
    /// Start this program.
    Exe { path: PathBuf, args: String },
    /// A packaged (Store) app by its AppUserModelID; on Linux, a `.desktop` entry id until the pin is resolved.
    Packaged(String),
}

impl Launch {
    /// The file on disk this app is started from: the shortcut or the program. `None` for a packaged app or a bare desktop id.
    pub fn file(&self) -> Option<&std::path::Path> {
        match self {
            Launch::Link(p) | Launch::Exe { path: p, .. } => Some(p),
            Launch::Packaged(_) => None,
        }
    }
}

/// Where an app's icon comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IconSource {
    /// A program, a document or a folder on disk.
    File(PathBuf),
    /// An icon stored in a file at an index (a Windows shortcut's icon location; kept for API compatibility).
    Resource { file: PathBuf, index: i32 },
    /// A packaged app by its AppUserModelID; on Linux, a `.desktop` entry id (or icon theme name when no entry exists).
    Packaged(String),
    /// A desktop place or icon theme name (`user-trash`, `folder-download`); shell parsing names on Windows.
    Shell(String),
    /// The icon a running window has set itself.
    Window(isize),
}

/// An app pinned to the dock's own list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinnedApp {
    pub name: String,
    pub aumid: Option<String>,
    pub exe: Option<String>,
    pub launch: Launch,
    pub icon: IconSource,
}

/// A place the dock links to after the apps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    RecycleBin,
    Downloads,
    TaskManager,
}

/// Linux has no registry icon for the Recycle Bin's two states; the desktop icon theme gives one picture.
pub fn recycle_bin_icon(_full: bool) -> Option<IconSource> {
    None
}

impl Place {
    /// The icon source the dock asks for.
    pub fn icon_source(self) -> IconSource {
        match self {
            Place::RecycleBin => IconSource::Shell("user-trash".into()),
            Place::Downloads => dirs::download_dir()
                .map(IconSource::File)
                .unwrap_or_else(|| IconSource::Shell("folder-download".into())),
            Place::TaskManager => IconSource::Shell("utilities-system-monitor".into()),
        }
    }

    /// The argument rustyfiles opens the place with.
    pub fn open_argument(self) -> String {
        match self {
            Place::RecycleBin => "shell:RecycleBinFolder".into(),
            Place::Downloads => dirs::download_dir()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| "shell:Downloads".into()),
            Place::TaskManager => "taskmgr".into(),
        }
    }
}

/// One app in the dock, pinned or only running.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DockApp {
    pub key: String,
    pub name: String,
    pub pinned: bool,
    pub launch: Option<Launch>,
    pub icon: IconSource,
    pub windows: Vec<isize>,
    pub active: bool,
}

impl DockApp {
    pub fn running(&self) -> bool {
        !self.windows.is_empty()
    }

    /// Everything its icon can come from, best first: the icon the app was given, its windows' icons, then the package icon.
    pub fn icon_chain(&self) -> Vec<IconSource> {
        let mut chain = vec![self.icon.clone()];
        for &w in self.windows.iter().take(3) {
            let src = IconSource::Window(w);
            if !chain.contains(&src) {
                chain.push(src);
            }
        }
        if looks_packaged(&self.key) && !chain.iter().any(|s| matches!(s, IconSource::Packaged(_))) {
            chain.push(IconSource::Packaged(self.key.clone()));
        }
        chain
    }
}

/// An item of the middle island, left to right.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DockItem {
    App(DockApp),
    Separator,
    Place(Place),
}

/// What a click does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClickAction {
    Start,
    Raise(isize),
    Minimize(isize),
}

/// What a middle click on an app's icon does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconMiddleClick {
    CloseLast,
    NewInstance,
}

/// The decision for a click on an app whose task windows are `windows` (last used first) while `foreground` is in front.
pub fn click_action(windows: &[isize], foreground: isize, foreground_minimized: bool) -> ClickAction {
    match windows.first() {
        None => ClickAction::Start,
        Some(&first) => {
            if windows.contains(&foreground) && !foreground_minimized {
                ClickAction::Minimize(foreground)
            } else if windows.contains(&foreground) {
                ClickAction::Raise(foreground)
            } else {
                ClickAction::Raise(first)
            }
        }
    }
}

/// A middle click: another instance, whether or not one is running.
pub fn middle_click_action() -> ClickAction {
    ClickAction::Start
}

/// The decision for a middle click on an app's icon.
pub fn icon_middle_click(running: bool, close: bool) -> IconMiddleClick {
    if running && close {
        IconMiddleClick::CloseLast
    } else {
        IconMiddleClick::NewInstance
    }
}

/// Whether a pinned app is the same app as a running group.
pub fn pin_matches(pin: &PinnedApp, group: &str, tasks: &[Task]) -> bool {
    if let Some(id) = &pin.aumid
        && id == group
    {
        return true;
    }
    let pin_publisher = pin.aumid.as_deref().and_then(|id| id.split_once('!').and_then(|(family, _)| family.rsplit_once('_').map(|(_, pubid)| pubid)));
    let group_publisher = group.split_once('!').and_then(|(family, _)| family.rsplit_once('_').map(|(_, pubid)| pubid));
    let same_publisher = pin_publisher.is_some()
        && pin_publisher == group_publisher
        && pin_publisher != Some("8wekyb3d8bbwe")
        && pin.aumid.as_deref().is_some_and(looks_packaged)
        && looks_packaged(group);
    if same_publisher
        && pin.exe.is_some()
        && pin.exe.as_deref() == tasks.first().and_then(|t| t.exe.as_deref()).map(|p| p.to_string_lossy().to_lowercase()).as_deref()
    {
        return true;
    }
    let firefox = pin.exe.as_deref().is_some_and(|exe| exe.ends_with("\\firefox.exe") || exe.ends_with("/firefox.exe"))
        || tasks.iter().any(|t| t.exe.as_deref().and_then(|exe| exe.file_name()).is_some_and(|name| name.eq_ignore_ascii_case("firefox.exe")));
    let firefox_site = firefox && (is_uuid(group) || pin.aumid.as_deref().is_some_and(is_uuid));
    if firefox_site
        || is_web_app(group)
        || (looks_packaged(group) && !same_publisher)
        || pin.aumid.as_deref().is_some_and(|id| is_web_app(id) || (looks_packaged(id) && !same_publisher))
    {
        return false;
    }
    if let Some(exe) = &pin.exe {
        if exe == group {
            return true;
        }
        let same = |p: &Path| p.to_string_lossy().to_lowercase() == *exe;
        return tasks
            .iter()
            .any(|t| t.exe.as_deref().is_some_and(same) || t.relaunch.as_ref().is_some_and(|r| same(&r.program)));
    }
    false
}

/// Whether an AppUserModelID (lower case) is a browser site window.
pub fn is_web_app(aumid: &str) -> bool {
    aumid.contains("._crx_") || aumid.contains(":taskbartab")
}

/// Whether the text is a UUID in its plain hyphenated form.
pub(super) fn is_uuid(text: &str) -> bool {
    let mut parts = text.split('-');
    [8, 4, 4, 4, 12]
        .into_iter()
        .all(|len| parts.next().is_some_and(|part| part.len() == len && part.bytes().all(|byte| byte.is_ascii_hexdigit())))
        && parts.next().is_none()
}

/// Whether the AppUserModelID of a packaged app looks like `Package.Name_publisherid!AppId`.
pub fn looks_packaged(aumid: &str) -> bool {
    let Some((family, app)) = aumid.split_once('!') else { return false };
    !app.is_empty() && family.contains('_') && !aumid.contains(char::is_whitespace) && !aumid.contains(['\\', '/', ':'])
}

/// What an app's jump list and its names are looked up by.
pub fn jump_identity(app: &DockApp) -> (Option<String>, Option<PathBuf>) {
    let aumid = match &app.launch {
        Some(Launch::Packaged(id)) => Some(id.clone()),
        _ if looks_packaged(&app.key) => Some(app.key.clone()),
        _ => None,
    };
    let exe = match &app.launch {
        Some(Launch::Exe { path, .. }) => Some(path.clone()),
        _ => match &app.icon {
            IconSource::File(p) if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) => Some(p.clone()),
            _ => None,
        },
    };
    (aumid, exe)
}

/// A name for a running app that has no pin to take it from.
pub fn fallback_name(tasks: &[Task]) -> String {
    let t = tasks.first();
    if let Some(name) = t.and_then(|t| t.relaunch.as_ref()).and_then(|r| r.name.clone()) {
        return name;
    }
    let program = t.and_then(|t| t.relaunch.as_ref().map(|r| &r.program).or(t.exe.as_ref()));
    if let Some(stem) = program.and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().into_owned()) {
        let mut c = stem.chars();
        return match c.next() {
            Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
            None => stem,
        };
    }
    if let Some(t) = t {
        if !t.title.is_empty() {
            return t.title.clone();
        }
        if let Some(id) = &t.app_id {
            return id.clone();
        }
    }
    String::new()
}

fn running_icon(first: Option<&Relaunch>, exe: Option<&PathBuf>, hwnd: isize) -> IconSource {
    if let Some(r) = first {
        return IconSource::File(r.program.clone());
    }
    match exe {
        Some(exe) => IconSource::File(exe.clone()),
        None => IconSource::Window(hwnd),
    }
}

/// The app for a running group.
fn running_app_with(group: &str, tasks: &[Task], foreground: isize) -> DockApp {
    let first = &tasks[0];
    let active = foreground != 0 && tasks.iter().any(|t| t.hwnd == foreground && !t.minimized);
    let windows: Vec<isize> = tasks.iter().map(|t| t.hwnd).collect();
    let by_id = first.app_id.as_deref().filter(|id| looks_packaged(id) || is_web_app(&id.to_lowercase()));
    let again = first.relaunch.as_ref();
    let launch = match (by_id, again, &first.exe) {
        (Some(id), _, _) => Some(Launch::Packaged(id.to_string())),
        (None, Some(r), _) => Some(Launch::Exe { path: r.program.clone(), args: r.args.clone() }),
        (None, None, Some(exe)) => Some(Launch::Exe { path: exe.clone(), args: String::new() }),
        (None, None, None) => None,
    };
    let icon = match by_id {
        Some(id) => IconSource::Packaged(id.to_string()),
        None => running_icon(again, first.exe.as_ref(), first.hwnd),
    };
    DockApp { key: group.to_string(), name: fallback_name(tasks), pinned: false, launch, icon, active, windows }
}

/// The middle island's items: pins in their order (with matching running groups), then unpinned running groups, then the places.
pub fn merge(pins: &[PinnedApp], groups: Vec<(String, Vec<Task>)>, foreground: isize) -> Vec<DockItem> {
    let mut groups: Vec<Option<(String, Vec<Task>)>> = groups.into_iter().filter(|(_, t)| !t.is_empty()).map(Some).collect();
    let mut items = Vec::new();
    for pin in pins {
        let hit = groups.iter().position(|g| g.as_ref().is_some_and(|(k, t)| pin_matches(pin, k, t)));
        let (key, windows, active) = match hit {
            Some(i) => {
                let (k, t) = groups[i].take().unwrap_or_default();
                if t.is_empty() {
                    (k, Vec::new(), false)
                } else {
                    let app = running_app_with(&k, &t, foreground);
                    (k, app.windows, app.active)
                }
            }
            None => (
                pin.aumid.clone().or_else(|| pin.exe.clone()).unwrap_or_else(|| pin.name.to_lowercase()),
                Vec::new(),
                false,
            ),
        };
        items.push(DockItem::App(DockApp {
            key,
            name: pin.name.clone(),
            pinned: true,
            launch: Some(pin.launch.clone()),
            icon: pin.icon.clone(),
            windows,
            active,
        }));
    }
    for (k, t) in groups.into_iter().flatten() {
        let app = running_app_with(&k, &t, foreground);
        items.push(DockItem::App(app));
    }
    items.push(DockItem::Separator);
    items.push(DockItem::Place(Place::RecycleBin));
    items.push(DockItem::Place(Place::Downloads));
    drop_lone_separator(&mut items);
    items
}

/// Which of the middle island's places are hidden.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HiddenPlaces {
    pub recycle_bin: bool,
    pub downloads: bool,
}

impl HiddenPlaces {
    pub const NONE: Self = Self { recycle_bin: false, downloads: false };
    pub const ALL: Self = Self { recycle_bin: true, downloads: true };

    pub fn hides(self, place: Place) -> bool {
        match place {
            Place::RecycleBin => self.recycle_bin,
            Place::Downloads => self.downloads,
            Place::TaskManager => false,
        }
    }
}

/// The middle island's items as the user wants them: hidden places, ignored apps, optional Task Manager and divider.
pub fn shape(items: Vec<DockItem>, hidden_places: HiddenPlaces, ignored: &str, divider: bool, show_task_manager: bool) -> Vec<DockItem> {
    let ignored: Vec<String> = ignored.split([',', ';']).map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty()).collect();
    let is_ignored = |a: &DockApp| {
        let file = match &a.launch {
            Some(Launch::Exe { path, .. }) => path.file_name().map(|n| n.to_string_lossy().to_lowercase()),
            Some(Launch::Link(path)) => path.file_stem().map(|n| n.to_string_lossy().to_lowercase()),
            _ => None,
        };
        let name = a.name.to_lowercase();
        ignored.iter().any(|i| {
            *i == name
                || i.strip_suffix(".exe") == Some(name.as_str())
                || file.as_deref().is_some_and(|f| f == i || f.strip_suffix(".exe") == Some(i.as_str()))
                || a.key.ends_with(&format!("\\{i}"))
                || a.key.ends_with(&format!("/{i}"))
                || a.key.ends_with(&format!("\\{i}.exe"))
                || a.key.ends_with(&format!("/{i}.exe"))
        })
    };
    let mut out: Vec<DockItem> = items
        .into_iter()
        .filter(|i| match i {
            DockItem::Place(p) => !hidden_places.hides(*p),
            DockItem::App(a) => !is_ignored(a),
            DockItem::Separator => true,
        })
        .collect();
    if !out.iter().any(|i| matches!(i, DockItem::Place(_))) {
        while matches!(out.last(), Some(DockItem::Separator)) {
            out.pop();
        }
    }
    if show_task_manager && !out.iter().any(|i| matches!(i, DockItem::Place(Place::TaskManager))) {
        if !out.is_empty() && !out.iter().any(|i| matches!(i, DockItem::Place(_))) && !matches!(out.last(), Some(DockItem::Separator)) {
            out.push(DockItem::Separator);
        }
        out.push(DockItem::Place(Place::TaskManager));
    }
    drop_lone_separator(&mut out);
    if divider {
        let last_pinned = out.iter().rposition(|i| matches!(i, DockItem::App(a) if a.pinned));
        let first_running = out.iter().position(|i| matches!(i, DockItem::App(a) if !a.pinned));
        if let (Some(lp), Some(fr)) = (last_pinned, first_running)
            && fr == lp + 1
        {
            out.insert(fr, DockItem::Separator);
        }
    }
    out
}

/// The separator stands between the apps and the places: with no app before it, it separates nothing and goes.
pub fn drop_lone_separator(items: &mut Vec<DockItem>) {
    if !items.iter().any(|i| matches!(i, DockItem::App(_))) {
        items.retain(|i| !matches!(i, DockItem::Separator));
    }
}

/// Puts the running groups in the order they were first seen in.
pub fn keep_order(seen: &mut Vec<String>, groups: Vec<(String, Vec<Task>)>) -> Vec<(String, Vec<Task>)> {
    seen.retain(|k| groups.iter().any(|(g, t)| g == k && !t.is_empty()));
    for (k, t) in &groups {
        if !t.is_empty() && !seen.contains(k) {
            seen.push(k.clone());
        }
    }
    let place = |k: &str| seen.iter().position(|s| s == k).unwrap_or(usize::MAX);
    let mut groups = groups;
    groups.sort_by_key(|(k, _)| place(k));
    groups
}

/// The `hover` slots of an item list.
pub fn slots(items: &[DockItem]) -> Vec<super::hover::Slot> {
    items.iter().map(|i| if matches!(i, DockItem::Separator) { super::hover::Slot::Separator } else { super::hover::Slot::Icon }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn click_actions_follow_the_foreground_window() {
        assert_eq!(click_action(&[], 0, false), ClickAction::Start);
        assert_eq!(click_action(&[10], 10, false), ClickAction::Minimize(10));
        assert_eq!(click_action(&[10], 10, true), ClickAction::Raise(10));
        assert_eq!(click_action(&[10], 0, false), ClickAction::Raise(10));
    }

    #[test]
    fn hidden_places_are_left_out_of_the_island() {
        let items = vec![DockItem::Separator, DockItem::Place(Place::RecycleBin), DockItem::Place(Place::Downloads)];
        let hidden = HiddenPlaces { recycle_bin: true, ..HiddenPlaces::default() };
        assert_eq!(shape(items, hidden, "", false, false), vec![DockItem::Place(Place::Downloads)]);
    }

    #[test]
    fn packing_a_wide_id_needs_an_app_id_and_a_family() {
        assert!(looks_packaged("spotifyab.spotifymusic_zpdnekdrzrea0!spotify"));
        assert!(!looks_packaged("firefox.desktop"));
    }
}
