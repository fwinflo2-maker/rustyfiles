//! Per-context command placement (#285). Carry IDs alongside rows until the shell answers.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use rf_ui::IconName as L;
use gpui::App;
use crate::ctx_menu::{command_key, item_title, variable_names};
use crate::fluent_menu::{expand_sides, quick_into_rows, without_stray_separators, Item, Menu, MenuIcon, Pending, Quick, Sub};
use crate::settings::{MenuCommand, MenuLayout, MenuPlace as Place, MenuPrefs, Settings};
use crate::t;

#[derive(Default)]
pub(crate) struct Rows(pub Vec<(&'static str, Item)>);

impl Rows {
    pub fn push(&mut self, id: &'static str, item: Item) {
        self.0.push((id, item));
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }
}

pub(crate) fn inherited(p: &MenuPrefs, scene: &str, id: &str) -> bool {
    // The old switches applied to different commands in each menu (#285).
    match scene {
        "desktop_item" => return !matches!(id, "compress" | "extract") || p.compress,
        "desktop_background" if !matches!(id, "sort" | "refresh" | "terminal" | "admin_terminal") => return true,
        "sidebar" if !matches!(id, "tags" | "clear_tags") => return true,
        "background" if id == "quick.properties" => return true,
        "background" if matches!(id, "inalterm" | "admin_inalterm") => return p.terminal,
        _ => {}
    }
    match id {
        "open" => p.open,
        "new_tab" => p.open_in_new_tab,
        "background_tab" => p.open_in_background_tab,
        "new_window" => p.open_in_new_window,
        "copy_path" | "quoted_path" => p.copy_path,
        "copy_name" | "stem" => p.copy_path && p.copy_name,
        "disk" => p.disk_usage,
        "sort" => p.sort,
        "group" => p.group_by,
        "shortcut" => p.create_shortcut,
        "pin" => p.pin,
        "compress" | "extract" => p.compress,
        "convert" => p.convert,
        "tags" | "clear_tags" => p.tags,
        "select" => p.select,
        "shelf" => p.shelf,
        "terminal" | "admin_terminal" => p.terminal,
        "send_to" => p.send_to,
        "print" => p.print,
        "move_to" => p.move_to,
        "git" => p.git_menu,
        "properties" | "quick.properties" => p.properties,
        "refresh" => p.refresh,
        "hidden" => p.show_hidden,
        _ => true,
    }
}

pub(crate) fn enabled(p: &MenuPrefs, scene: &str, id: &str) -> bool {
    match p.layouts.get(scene).and_then(|l| l.places.get(id)) {
        Some(Place::Hidden) => false,
        Some(_) => true,
        None => inherited(p, scene, id),
    }
}

pub(crate) const QUICK_ACTIONS: &[(&str, L)] = &[
    ("quick.cut", L::Scissors),
    ("quick.copy", L::Copy),
    ("quick.paste", L::ClipboardPaste),
    ("quick.rename", L::TextCursorInput),
    ("quick.share", L::Share2),
    ("quick.delete", L::Trash),
    ("quick.properties", L::Wrench),
];

fn quick_id(q: &Quick) -> &'static str {
    QUICK_ACTIONS.iter().find(|(_, icon)| *icon == q.icon).map_or("quick.other", |(id, _)| id)
}

fn args(command: &MenuCommand, paths: &[PathBuf], dir: &Path) -> Vec<std::ffi::OsString> {
    let mut result = Vec::new();
    for arg in &command.args {
        match arg.as_str() {
            "{paths}" if paths.is_empty() => result.push(dir.as_os_str().to_owned()),
            "{paths}" => result.extend(paths.iter().map(|p| p.as_os_str().to_owned())),
            "{path}" => result.push(paths.first().map_or(dir, PathBuf::as_path).as_os_str().to_owned()),
            "{dir}" => result.push(dir.as_os_str().to_owned()),
            _ => result.push(arg.into()),
        }
    }
    result
}

fn custom_item(command: &MenuCommand, paths: &[PathBuf], dir: &Path) -> Item {
    let program = command.program.clone();
    let args = args(command, paths, dir);
    Item::action(command.name.clone(), MenuIcon::Lucide(L::AppWindow), move |_, _| {
        let (program, args) = (program.clone(), args.clone());
        std::thread::spawn(move || {
            if let Err(e) = std::process::Command::new(&program).args(args).spawn() {
                log::warn!("{program}: {e}");
            }
        });
    })
}

type Entries = Vec<(String, Item)>;

fn rank(order: &[String], id: &str) -> usize {
    order.iter().position(|key| key == id).unwrap_or(usize::MAX)
}

fn ordered(mut rows: Entries, order: &[String]) -> Vec<Item> {
    if !order.is_empty() {
        rows.retain(|(_, it)| !matches!(it, Item::Separator));
        for id in order.iter().filter(|id| id.starts_with('#')) {
            rows.push((id.clone(), Item::Separator));
        }
        rows.sort_by_key(|(id, _)| rank(order, id));
    }
    without_stray_separators(rows.into_iter().map(|(_, row)| row).collect())
}

fn place(layout: &MenuLayout, id: &str, shift: bool, default: Place) -> Place {
    match layout.places.get(id).copied().unwrap_or(default) {
        Place::Shift if shift => Place::Main,
        Place::Shift => Place::Hidden,
        other => other,
    }
}

/// Capture the modifiers and command targets at the click, before asynchronous shell work.
pub(crate) struct ShellLayout {
    pub(crate) started: std::time::Instant,
    layout: MenuLayout,
    main: Entries,
    more: Entries,
    prefix: Vec<Item>,
    names: Vec<String>,
    shift: bool,
    submenu: bool,
    sides: bool,
    has_buttons: bool,
}

impl ShellLayout {
    pub fn has_more(&self) -> bool {
        !self.more.is_empty()
    }

    pub fn merge(mut self, shell: Pending, late: bool, pending: &HashMap<&'static str, Pending>) -> Vec<Item> {
        let mut inline = Vec::new();
        if let Pending::Ready(items) = shell {
            for row in items.iter() {
                let Some(title) = item_title(row) else {
                    inline.push((String::new(), Item::Separator));
                    self.more.push((String::new(), Item::Separator));
                    continue;
                };
                let id = format!("shell.{}", command_key(&title, &self.names).0);
                let default = if self.submenu { Place::More } else { Place::Main };
                match place(&self.layout, &id, self.shift, default) {
                    Place::Main => inline.push((id, row.clone())),
                    Place::More => self.more.push((id, row.clone())),
                    _ => {}
                }
            }
        }
        let ready = |(_, row): &(String, Item)| !matches!(row, Item::Sub { items: Sub::Pending {key, fallback: None}, click: None, .. }
            if matches!(pending.get(key), Some(Pending::Ready(items)) if items.is_empty()));
        self.main.retain(ready);
        self.more.retain(ready);
        let order = &self.layout.order;
        let more = ordered(self.more, order);
        // Once visible, never insert a late extension above the pointer (#1998).
        if !late {
            self.main.push((String::new(), Item::Separator));
            self.main.append(&mut inline);
        }
        let mut root = ordered(self.main, order);
        if !more.is_empty() {
            root.push(Item::Separator);
            root.push(Item::sub(t!("Diğer seçenekleri göster"), MenuIcon::Lucide(L::Ellipsis), more));
        }
        if !inline.is_empty() {
            root.push(Item::Separator);
            root.extend(ordered(inline, order));
        }
        self.prefix.extend(root);
        if self.prefix.is_empty() && !self.has_buttons {
            self.prefix.push(Item::action(t!("Komut yok"), MenuIcon::None, |_, _| {}).enabled(false));
        }
        if self.sides { self.prefix } else { expand_sides(self.prefix) }
    }
}

pub(crate) fn build(scene: &str, rows: Rows, quick: Vec<Quick>, paths: &[PathBuf], dir: &Path, cx: &App) -> (Menu, Option<ShellLayout>) {
    let settings = cx.global::<Settings>();
    let prefs = &settings.menu;
    let Some(layout) = prefs.layouts.get(scene).filter(|l| **l != MenuLayout::default()).cloned() else {
        // Keep the original rows, including paired actions, when this menu has no overrides (#285).
        let mut items: Vec<_> = rows.0.into_iter().map(|(_, item)| item).collect();
        if !scene.starts_with("desktop") {
            crate::ctx_menu::own_access_keys_for(&mut items);
        }
        return (Menu { quick, items }, None);
    };
    let shift = crate::ctx_menu::shift_down();
    let mut main = Vec::new();
    let mut more = Vec::new();
    let mut buttons = Vec::new();
    let mut quick = quick;
    quick.sort_by_key(|q| rank(&layout.quick_order, quick_id(q)));
    for q in quick {
        let id = quick_id(&q);
        if !enabled(prefs, scene, id) { continue; }
        match place(&layout, id, shift, Place::Main) {
            Place::Main => buttons.push(q),
            Place::More => {
                let row = quick_into_rows(Menu { quick: vec![q], items: Vec::new() }).items.remove(0);
                more.push((id.to_owned(), row));
            }
            _ => {}
        }
    }
    let mut shell = None;
    for (id, item) in rows.0 {
        if id == "more" {
            shell = Some(item);
            continue;
        }
        let side = match &item {
            Item::Action { side: Some(s), .. } => match s.icon {
                L::SquarePlus => Some("new_tab"),
                L::ShieldCheck if id == "open" => Some("runas"),
                L::Quote => Some("quoted_path"),
                L::TextCursorInput => Some("stem"),
                L::MoveRight => Some("move_other"),
                _ if id == "terminal" => Some("admin_terminal"),
                _ if id == "inalterm" => Some("admin_inalterm"),
                _ => None,
            },
            Item::Pair { .. } => Some("rotate_left"),
            _ => None,
        };
        let mut add = |id: &str, item: Item| {
            if !enabled(prefs, scene, id) { return; }
            let default = if id == "rustyfiles" && prefs.shell_submenu { Place::More } else { Place::Main };
            match place(&layout, id, shift, default) {
                Place::Main => main.push((id.to_owned(), item)),
                Place::More => more.push((id.to_owned(), item)),
                _ => {}
            }
        };
        if let Some(other) = side && (!layout.order.is_empty() || layout.places.contains_key(id) || layout.places.contains_key(other)) {
            let mut split = expand_sides(vec![item]).into_iter();
            add(id, split.next().unwrap());
            add(other, split.next().unwrap());
        } else {
            add(id, item);
        }
    }
    if !scene.starts_with("desktop") {
        crate::ctx_menu::own_access_keys_for(main.iter_mut().chain(&mut more).map(|(_, item)| item));
    }
    for (id, cmd) in layout.commands.iter().filter(|_| !scene.starts_with("desktop") || !dir.as_os_str().is_empty()) {
        let row = (id.clone(), custom_item(cmd, paths, dir));
        match place(&layout, id, shift, Place::Main) {
            Place::Main => main.push(row),
            Place::More => more.push(row),
            _ => {}
        }
    }
    let mut items = ordered(main.clone(), &layout.order);
    if let Some(mut placeholder) = shell {
        if let Item::Sub { items: Sub::Pending { fallback, .. }, .. } = &mut placeholder && !more.is_empty() {
            *fallback = Some(Rc::new(ordered(more.clone(), &layout.order)));
        }
        items.push(Item::Separator);
        items.push(placeholder);
    }
    let mut prefix = Vec::new();
    if prefs.quick_as_rows && !buttons.is_empty() {
        prefix = quick_into_rows(Menu { quick: buttons.clone(), items: Vec::new() }).items;
        prefix.push(Item::Separator);
    }
    // Match the sidebar shell filter's key even when a command mentions the parent folder (#285).
    let names_dir = if scene == "sidebar" { dir.parent().unwrap_or(dir) } else { dir };
    let plan = ShellLayout {
        started: std::time::Instant::now(),
        layout, main, more, prefix, names: variable_names(paths, names_dir), shift,
        submenu: scene == "sidebar" || prefs.shell_submenu,
        sides: settings.menu_side_buttons,
        has_buttons: !buttons.is_empty(),
    };
    (Menu { quick: buttons, items }, Some(plan))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str) -> (String, Item) {
        (id.into(), Item::action(id.to_owned(), MenuIcon::None, |_, _| {}))
    }

    fn titles(items: &[Item]) -> Vec<String> {
        items.iter().map(|item| item_title(item).unwrap_or_else(|| "-".into())).collect()
    }

    #[test]
    fn tag_and_archive_commands_can_override_their_shared_switch_separately() {
        let mut prefs = MenuPrefs { tags: false, compress: false, ..Default::default() };
        for (scene, group, action) in [("sidebar", "tags", "clear_tags"), ("folder", "tags", "clear_tags"), ("desktop_item", "compress", "extract")] {
            assert!(!enabled(&prefs, scene, action));
            prefs.layouts.entry(scene.into()).or_default().places.insert(action.into(), Place::Main);
            assert!(enabled(&prefs, scene, action));
            assert!(!enabled(&prefs, scene, group));
        }
    }

    #[test]
    fn new_and_repeated_commands_survive_stable_ordering() {
        let rows = vec![row("open"), row("new"), row("pin"), row("pin"), row("other")];
        let order = ["#1", "pin", "#2", "gone", "#3", "open"].map(String::from);
        assert_eq!(titles(&ordered(rows, &order)), ["pin", "pin", "-", "open", "new", "other"]);
    }

    #[test]
    fn overrides_are_local_and_shift_is_explicit() {
        let mut p = MenuPrefs { properties: false, copy_path: false, ..Default::default() };
        let l = p.layouts.entry("file".into()).or_default();
        l.places.insert("quick.properties".into(), Place::Shift);
        l.places.insert("copy_name".into(), Place::Main);
        assert_eq!(place(l, "quick.properties", false, Place::Main), Place::Hidden);
        assert_eq!(place(l, "quick.properties", true, Place::Hidden), Place::Main);
        assert!(enabled(&p, "file", "copy_name"));
        assert!(!enabled(&p, "folder", "copy_name"));
        assert!(!enabled(&p, "background", "copy_name"));
        assert!(enabled(&p, "sidebar", "quick.properties"));
    }

    #[test]
    fn background_commands_inherit_global_switches_until_overridden_here() {
        let mut prefs = MenuPrefs { pin: false, copy_path: false, refresh: false, terminal: false, sort: false, group_by: false, disk_usage: false, ..Default::default() };
        for id in ["pin", "copy_path", "copy_name", "refresh", "terminal", "admin_terminal", "sort", "group", "disk"] {
            assert!(!enabled(&prefs, "background", id), "{id}");
        }
        for id in ["refresh", "terminal", "admin_terminal", "sort"] {
            assert!(!enabled(&prefs, "desktop_background", id));
            prefs.layouts.entry("desktop_background".into()).or_default().places.insert(id.into(), Place::Main);
            assert!(enabled(&prefs, "desktop_background", id));
            assert!(!enabled(&prefs, "background", id));
        }
        prefs.layouts.entry("background".into()).or_default().places.insert("copy_name".into(), Place::More);
        assert!(enabled(&prefs, "background", "copy_name"));
        assert!(!enabled(&prefs, "background", "copy_path"));
        assert!(!enabled(&prefs, "folder", "copy_name"));
    }

    #[test]
    fn hiding_copy_name_keeps_copy_path_and_respects_local_overrides() {
        let mut prefs = MenuPrefs { copy_path: true, copy_name: false, ..Default::default() };
        assert!(enabled(&prefs, "file", "copy_path"));
        assert!(!enabled(&prefs, "file", "stem"));
        assert!(!enabled(&prefs, "background", "copy_name"));
        prefs.layouts.entry("file".into()).or_default().places.insert("copy_name".into(), Place::Main);
        assert!(enabled(&prefs, "file", "copy_name"));
        assert!(!enabled(&prefs, "folder", "copy_name"));
    }

    fn plan() -> ShellLayout {
        let mut layout = MenuLayout::default();
        layout.order = ["shell.7-zip", "open", "copy"].map(String::from).to_vec();
        layout.places.insert("shell.7-zip".into(), Place::Main);
        layout.places.insert("shell.hide".into(), Place::Hidden);
        ShellLayout { started: std::time::Instant::now(), layout, main: vec![row("open")], more: vec![row("copy")], prefix: Vec::new(), names: Vec::new(),
            shift: false, submenu: true, sides: false, has_buttons: false }
    }

    #[test]
    fn shell_commands_can_be_pinned_without_moving_visible_rows() {
        let shell = || Pending::Ready(Rc::new(vec![row("&7-Zip").1, row("Hide").1, row("Other").1]));
        let fast = plan().merge(shell(), false, &HashMap::new());
        assert_eq!(titles(&fast)[..2], ["&7-Zip", "open"]);
        let late = plan().merge(shell(), true, &HashMap::new());
        assert_eq!(titles(&late)[0], "open");
        assert_eq!(titles(&late).last().unwrap(), "&7-Zip");
        let Item::Sub { items: Sub::Items(more), .. } = &late[2] else { panic!() };
        assert_eq!(titles(more), ["copy", "Other"]);
        let failed = plan().merge(Pending::Failed, false, &HashMap::new());
        let Item::Sub { items: Sub::Items(more), .. } = &failed[2] else { panic!() };
        assert_eq!(titles(more), ["copy"]);
    }

    #[test]
    fn paths_are_passed_as_separate_literal_arguments() {
        let command = MenuCommand { name: "Test".into(), program: "example.exe".into(),
            args: ["{paths}", "{dir}", "{path}", "--flag"].map(String::from).to_vec() };
        let paths = [PathBuf::from("a b.txt"), PathBuf::from("c&d.txt")];
        assert_eq!(args(&command, &paths, Path::new("folder")), ["a b.txt", "c&d.txt", "folder", "a b.txt", "--flag"]);
    }
}
