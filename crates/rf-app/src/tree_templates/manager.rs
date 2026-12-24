//! The template manager card: the list of saved templates on the left (with a search box);
//! on the right the selected template's name, description and its structure, edited either as
//! a graphical tree (folders and files, add / rename / reorder / remove, a file's content) or
//! as raw JSON. New, Duplicate, Delete, Save. The card is painted over the window by
//! `tree_templates::overlay`; Esc asks before closing when there are unsaved changes, Enter
//! or Ctrl+S saves, Ctrl+N starts a new template.

use std::collections::HashSet;

use gpui::*;
use rf_ui::input::{InputEvent, InputState};
use rf_ui::{FluentBuilder as _, Icon, IconName as L, h_flex, v_flex};
use rf_core::tree_templates::{NodeKind, TemplateNode, TreeTemplate, validate_structure, variables_in};

use crate::prompt::{Button, Kind};
use crate::t;
use crate::theme::{self, Palette};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Tree,
    Json,
}

#[derive(Clone, Copy)]
enum NodeAction {
    Select,
    Toggle,
    AddFolder,
    AddFile,
    Content,
    Rename,
    Up,
    Down,
    Delete,
}

pub(crate) struct ManagerView {
    /// The template being edited; `None` is a new one that has not been saved yet.
    selected: Option<u32>,
    search: Entity<InputState>,
    name: Entity<InputState>,
    description: Entity<InputState>,
    /// The raw JSON box (shown in the JSON tab; synced from the tree when the tab opens).
    structure: Entity<InputState>,
    /// Find & replace across the tree's names, contents and extensions.
    find: Entity<InputState>,
    replace: Entity<InputState>,
    match_case: bool,
    /// How many occurrences the last "Replace all" changed (shown until the query changes).
    replaced: Option<usize>,
    mode: Mode,
    /// The working tree. Its source of truth is the tree in `Mode::Tree` and the JSON box in
    /// `Mode::Json` (parsed back when the tree tab is chosen or the template is saved).
    root: TemplateNode,
    /// Path of indices from the root; empty is the root. Drives the tree such as `[0, 2, 1]`.
    selected_node: Vec<usize>,
    expanded: HashSet<Vec<usize>>,
    renaming: Option<Vec<usize>>,
    rename_input: Option<Entity<InputState>>,
    rename_subs: Vec<Subscription>,
    content_path: Option<Vec<usize>>,
    content_input: Option<Entity<InputState>>,
    content_subs: Vec<Subscription>,
    error: Option<String>,
    dirty: bool,
    /// A template to load at the next draw (a load needs the window), set from a button or a
    /// confirmation dialog.
    pending_load: Option<Option<u32>>,
    focus: FocusHandle,
    _subs: Vec<Subscription>,
}

fn node_ref<'a>(root: &'a TemplateNode, path: &[usize]) -> Option<&'a TemplateNode> {
    path.iter().try_fold(root, |n, &i| n.children.get(i))
}

fn node_mut<'a>(root: &'a mut TemplateNode, path: &[usize]) -> Option<&'a mut TemplateNode> {
    path.iter().try_fold(root, |n, &i| n.children.get_mut(i))
}

#[cfg(test)]
fn count_nodes(node: &TemplateNode) -> usize {
    1 + node.children.iter().map(count_nodes).sum::<usize>()
}

/// How many folders and how many files the tree holds (the root included).
fn count_kinds(node: &TemplateNode) -> (usize, usize) {
    let mut folders = 0;
    let mut files = 0;
    fn walk(n: &TemplateNode, folders: &mut usize, files: &mut usize) {
        if n.kind == NodeKind::Folder {
            *folders += 1;
            for child in &n.children {
                walk(child, folders, files);
            }
        } else {
            *files += 1;
        }
    }
    walk(node, &mut folders, &mut files);
    (folders, files)
}

fn collect_expanded(node: &TemplateNode, path: &mut Vec<usize>, out: &mut HashSet<Vec<usize>>) {
    if node.kind == NodeKind::Folder {
        out.insert(path.clone());
        for (i, child) in node.children.iter().enumerate() {
            path.push(i);
            collect_expanded(child, path, out);
            path.pop();
        }
    }
}

fn path_key(path: &[usize]) -> String {
    let mut key = String::from("root");
    for i in path {
        key.push('-');
        key.push_str(&i.to_string());
    }
    key
}

fn stats_words(folders: usize, files: usize) -> String {
    t!("{f} folders · {i} files").replace("{f}", &folders.to_string()).replace("{i}", &files.to_string())
}

fn vars_words(vars: usize) -> String {
    t!("{v} variables").replace("{v}", &vars.to_string())
}

fn watch_input(input: &Entity<InputState>, window: &mut Window, cx: &mut Context<ManagerView>) -> Subscription {
    cx.subscribe_in(input, window, |this: &mut ManagerView, _, ev: &InputEvent, window, cx| match ev {
        InputEvent::Change => {
            this.dirty = true;
            this.error = None;
            cx.notify();
        }
        // Enter in the name or the description saves, as it does in the organizer's editor
        InputEvent::PressEnter { .. } => this.save(window, cx),
        _ => {}
    })
}

fn watch_area(input: &Entity<InputState>, window: &mut Window, cx: &mut Context<ManagerView>) -> Subscription {
    cx.subscribe_in(input, window, |this: &mut ManagerView, _, ev: &InputEvent, _window, cx| {
        if let InputEvent::Change = ev {
            this.dirty = true;
            this.error = None;
            cx.notify();
        }
    })
}

fn watch_search(input: &Entity<InputState>, window: &mut Window, cx: &mut Context<ManagerView>) -> Subscription {
    cx.subscribe_in(input, window, |_this: &mut ManagerView, _, ev: &InputEvent, _window, cx| {
        if let InputEvent::Change = ev {
            cx.notify();
        }
    })
}

/// A find/replace box changes the count, never the template: no dirty mark.
fn watch_query(input: &Entity<InputState>, window: &mut Window, cx: &mut Context<ManagerView>) -> Subscription {
    cx.subscribe_in(input, window, |this: &mut ManagerView, _, ev: &InputEvent, _window, cx| {
        if let InputEvent::Change = ev {
            this.replaced = None;
            cx.notify();
        }
    })
}

/// Case-aware prefix match: returns how many bytes of `hay` the needle takes when it matches at
/// the start (case-insensitive comparison folds each character, so non-ASCII letters work too).
fn match_len(hay: &str, needle: &str, match_case: bool) -> Option<usize> {
    if match_case {
        return hay.starts_with(needle).then_some(needle.len());
    }
    let mut h = hay.chars();
    let mut n = needle.chars();
    let mut consumed = 0;
    loop {
        match n.next() {
            None => return Some(consumed),
            Some(nc) => {
                let hc = h.next()?;
                if !hc.to_lowercase().eq(nc.to_lowercase()) {
                    return None;
                }
                consumed += hc.len_utf8();
            }
        }
    }
}

/// Every non-overlapping match of `needle` in `text`, as byte ranges (left to right).
fn matches_of(text: &str, needle: &str, match_case: bool) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    if needle.is_empty() {
        return out;
    }
    let mut i = 0;
    while i < text.len() {
        if let Some(len) = match_len(&text[i..], needle, match_case) {
            out.push((i, i + len));
            i += len;
        } else {
            i += text[i..].chars().next().map_or(1, char::len_utf8);
        }
    }
    out
}

/// Replaces every occurrence in one text; returns the new text and how many were replaced.
fn replace_in_text(text: &str, needle: &str, replacement: &str, match_case: bool) -> (String, usize) {
    let hits = matches_of(text, needle, match_case);
    if hits.is_empty() {
        return (text.to_string(), 0);
    }
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (start, end) in &hits {
        out.push_str(&text[at..*start]);
        out.push_str(replacement);
        at = *end;
    }
    out.push_str(&text[at..]);
    (out, hits.len())
}

/// Occurrences of `needle` in the tree, and how many nodes (name, content or extension) hold them.
fn count_in_tree(node: &TemplateNode, needle: &str, match_case: bool) -> (usize, usize) {
    fn walk(n: &TemplateNode, needle: &str, match_case: bool, occ: &mut usize, elems: &mut usize) {
        let mut here = matches_of(&n.name, needle, match_case).len();
        if let Some(ext) = &n.extension {
            here += matches_of(ext, needle, match_case).len();
        }
        if let Some(content) = &n.content {
            here += matches_of(content, needle, match_case).len();
        }
        if here > 0 {
            *occ += here;
            *elems += 1;
        }
        for child in &n.children {
            walk(child, needle, match_case, occ, elems);
        }
    }
    let (mut occ, mut elems) = (0, 0);
    if !needle.is_empty() {
        walk(node, needle, match_case, &mut occ, &mut elems);
    }
    (occ, elems)
}

/// Replaces every occurrence in every folder and file name, extension and file content of the
/// tree; returns how many were replaced. An extension that becomes empty is removed.
fn replace_in_tree(node: &mut TemplateNode, needle: &str, replacement: &str, match_case: bool) -> usize {
    if needle.is_empty() {
        return 0;
    }
    let (name, mut n) = replace_in_text(&node.name, needle, replacement, match_case);
    node.name = name;
    if let Some(ext) = node.extension.clone() {
        let (new_ext, c) = replace_in_text(&ext, needle, replacement, match_case);
        node.extension = if new_ext.is_empty() { None } else { Some(new_ext) };
        n += c;
    }
    if let Some(content) = node.content.clone() {
        let (new_content, c) = replace_in_text(&content, needle, replacement, match_case);
        node.content = Some(new_content);
        n += c;
    }
    for child in &mut node.children {
        n += replace_in_tree(child, needle, replacement, match_case);
    }
    n
}

impl ManagerView {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let first = crate::tree_templates::sorted(cx).first().map(|t| t.id);
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Search templates")));
        let name = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Template name")));
        let description = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Description (optional)")));
        let structure = cx.new(|cx| InputState::new(window, cx).rows(14).placeholder(t!("Template structure in JSON")));
        let find = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Find in names and contents")));
        let replace = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Replace with")));
        let focus = cx.focus_handle();
        let mut me = Self {
            selected: first,
            search,
            name,
            description,
            structure,
            find,
            replace,
            match_case: false,
            replaced: None,
            mode: Mode::Tree,
            root: TemplateNode::folder("[client]"),
            selected_node: Vec::new(),
            expanded: HashSet::new(),
            renaming: None,
            rename_input: None,
            rename_subs: Vec::new(),
            content_path: None,
            content_input: None,
            content_subs: Vec::new(),
            error: None,
            dirty: false,
            pending_load: None,
            focus,
            _subs: Vec::new(),
        };
        me.apply_load(first, window, cx);
        me._subs = vec![
            watch_search(&me.search, window, cx),
            watch_query(&me.find, window, cx),
            watch_query(&me.replace, window, cx),
            watch_input(&me.name, window, cx),
            watch_input(&me.description, window, cx),
            watch_area(&me.structure, window, cx),
        ];
        me
    }

    fn expand_all(&mut self) {
        let mut set = HashSet::new();
        let mut path = Vec::new();
        collect_expanded(&self.root, &mut path, &mut set);
        self.expanded = set;
    }

    /// Closes the inline rename box and the file content box (no window needed: only state).
    fn close_node_editors(&mut self) {
        self.renaming = None;
        self.rename_input = None;
        self.rename_subs.clear();
        self.content_path = None;
        self.content_input = None;
        self.content_subs.clear();
    }

    /// Puts a template (or a blank new one for `None`) into the boxes and the tree.
    fn apply_load(&mut self, target: Option<u32>, window: &mut Window, cx: &mut Context<Self>) {
        let loaded = target.and_then(|id| {
            crate::tree_templates::state(cx).file.get(id).map(|t| (t.name.clone(), t.description.clone().unwrap_or_default(), t.structure.clone()))
        });
        let is_existing = loaded.is_some();
        self.selected = if is_existing { target } else { None };
        let (name, description, node) = loaded.unwrap_or_else(|| (String::new(), String::new(), TemplateNode::folder("[client]")));
        self.root = node.clone();
        self.expand_all();
        self.selected_node = Vec::new();
        self.close_node_editors();
        self.mode = Mode::Tree;
        self.name.update(cx, |s, cx| s.set_value(name, window, cx));
        self.description.update(cx, |s, cx| s.set_value(description, window, cx));
        let pretty = serde_json::to_string_pretty(&node).unwrap_or_default();
        self.structure.update(cx, |s, cx| s.set_value(pretty, window, cx));
        self.name.update(cx, |s, cx| s.focus(window, cx));
        self.error = None;
        self.dirty = false;
        self.replaced = None;
    }

    fn queue_load(&mut self, target: Option<u32>, cx: &mut Context<Self>) {
        self.pending_load = Some(target);
        cx.notify();
    }

    fn request_select(&mut self, target: u32, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected == Some(target) {
            return;
        }
        if !self.dirty {
            self.apply_load(Some(target), window, cx);
            cx.notify();
            return;
        }
        let me = cx.entity();
        crate::prompt::show(
            t!("Unsaved changes"),
            Some(t!("This template has changes that are not saved. Switch and lose them?").to_string()),
            None,
            vec![
                Button::new(t!("Discard changes"), Kind::Danger, move |_, _, cx| {
                    let _ = me.update(cx, |v, cx| v.queue_load(Some(target), cx));
                    Ok(())
                }),
                Button::cancel(),
            ],
            window,
            cx,
        );
    }

    fn request_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_none() && !self.dirty {
            return;
        }
        let start_new = |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            // (the search is cleared so the new template, once saved, is listed)
            this.search.update(cx, |s, cx| s.set_value("", window, cx));
            this.apply_load(None, window, cx);
            cx.notify();
        };
        if !self.dirty {
            start_new(self, window, cx);
            return;
        }
        let me = cx.entity();
        crate::prompt::show(
            t!("Unsaved changes"),
            Some(t!("This template has changes that are not saved. Switch and lose them?").to_string()),
            None,
            vec![
                Button::new(t!("Discard changes"), Kind::Danger, move |_, _, cx| {
                    let _ = me.update(cx, |v, cx| v.queue_load(None, cx));
                    Ok(())
                }),
                Button::cancel(),
            ],
            window,
            cx,
        );
    }

    // ------------------------------------------------------------ tree editing

    fn on_tree_action(&mut self, action: NodeAction, path: Vec<usize>, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            NodeAction::Select => {
                self.selected_node = path;
                cx.notify();
            }
            NodeAction::Toggle => {
                if node_ref(&self.root, &path).is_some_and(|n| n.kind == NodeKind::Folder) {
                    if !self.expanded.remove(&path) {
                        self.expanded.insert(path);
                    }
                }
                cx.notify();
            }
            NodeAction::AddFolder | NodeAction::AddFile => {
                let add_folder = matches!(action, NodeAction::AddFolder);
                let idx = {
                    let Some(parent) = node_mut(&mut self.root, &path) else { return };
                    if parent.kind != NodeKind::Folder {
                        return;
                    }
                    let node = if add_folder { TemplateNode::folder(t!("New folder")) } else { TemplateNode::file("new_file.txt") };
                    parent.children.push(node);
                    parent.children.len() - 1
                };
                let mut new_path = path;
                new_path.push(idx);
                self.expand_all();
                self.selected_node = new_path.clone();
                self.start_rename(new_path, window, cx);
                self.dirty = true;
                self.error = None;
                cx.notify();
            }
            NodeAction::Content => {
                let is_file = node_ref(&self.root, &path).is_some_and(|n| n.kind == NodeKind::File);
                if !is_file {
                    return;
                }
                if self.content_path.as_deref() == Some(path.as_slice()) {
                    self.content_path = None;
                    self.content_input = None;
                    self.content_subs.clear();
                } else {
                    self.selected_node = path.clone();
                    self.open_content(path, window, cx);
                }
                cx.notify();
            }
            NodeAction::Rename => {
                if node_ref(&self.root, &path).is_some() {
                    self.selected_node = path.clone();
                    self.start_rename(path, window, cx);
                    cx.notify();
                }
            }
            NodeAction::Up | NodeAction::Down => {
                let delta = if matches!(action, NodeAction::Up) { -1 } else { 1 };
                self.move_node(&path, delta, cx);
            }
            NodeAction::Delete => {
                if !path.is_empty() {
                    self.selected_node = path.clone();
                    self.confirm_delete_node(path, window, cx);
                }
            }
        }
    }

    fn start_rename(&mut self, path: Vec<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(node) = node_ref(&self.root, &path) else { return };
        let name = node.name.clone();
        let input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder(t!("Name"));
            s.set_value(name, window, cx);
            s.select_all(window, cx);
            s
        });
        let sub = cx.subscribe_in(&input, window, |_: &mut ManagerView, input, ev: &InputEvent, _window, cx| {
            if matches!(ev, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                let typed = input.read(cx).value().to_string();
                // (after this event: the field and its subscription go away with the edit)
                cx.spawn(async move |this, cx| {
                    let _ = this.update(cx, |v, cx| v.finish_rename(typed, cx));
                })
                .detach();
            }
        });
        input.update(cx, |s, cx| s.focus(window, cx));
        self.renaming = Some(path);
        self.rename_input = Some(input);
        self.rename_subs = vec![sub];
    }

    fn finish_rename(&mut self, typed: String, cx: &mut Context<Self>) {
        self.rename_input = None;
        self.rename_subs.clear();
        if let Some(path) = self.renaming.take() {
            let name = typed.trim().to_string();
            if !name.is_empty()
                && let Some(node) = node_mut(&mut self.root, &path)
                && node.name != name
            {
                node.name = name;
                self.dirty = true;
                self.error = None;
            }
        }
        cx.notify();
    }

    fn cancel_rename(&mut self, cx: &mut Context<Self>) {
        self.rename_input = None;
        self.rename_subs.clear();
        self.renaming = None;
        cx.notify();
    }

    fn open_content(&mut self, path: Vec<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(node) = node_ref(&self.root, &path) else { return };
        let text = node.content.clone().unwrap_or_default();
        let area = cx.new(|cx| {
            let mut s = InputState::new(window, cx).rows(4).placeholder(t!("File content (optional; [variables] allowed)"));
            s.set_value(text, window, cx);
            s
        });
        let sub = cx.subscribe_in(&area, window, |this: &mut ManagerView, area, ev: &InputEvent, _window, cx| {
            if let InputEvent::Change = ev {
                let text = area.read(cx).value().to_string();
                if let Some(path) = this.content_path.clone()
                    && let Some(node) = node_mut(&mut this.root, &path)
                {
                    node.content = if text.is_empty() { None } else { Some(text) };
                    this.dirty = true;
                    this.error = None;
                    cx.notify();
                }
            }
        });
        area.update(cx, |s, cx| s.focus(window, cx));
        self.content_path = Some(path);
        self.content_input = Some(area);
        self.content_subs = vec![sub];
    }

    fn move_node(&mut self, path: &[usize], delta: i32, cx: &mut Context<Self>) {
        let Some((&idx, parent_path)) = path.split_last() else { return };
        let Some(parent) = node_mut(&mut self.root, parent_path) else { return };
        if parent.kind != NodeKind::Folder {
            return;
        }
        let target = idx as i32 + delta;
        if target < 0 || target as usize >= parent.children.len() {
            return;
        }
        parent.children.swap(idx, target as usize);
        let mut new_path = parent_path.to_vec();
        new_path.push(target as usize);
        self.selected_node = new_path;
        self.close_node_editors();
        self.expand_all();
        self.dirty = true;
        self.error = None;
        cx.notify();
    }

    fn confirm_delete_node(&mut self, path: Vec<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(node) = node_ref(&self.root, &path) else { return };
        let name = node.name.clone();
        let me = cx.entity();
        let message = t!("Remove \"{name}\" and everything inside it from the template? Nothing is deleted on disk.").replace("{name}", &name);
        let path_for_delete = path.clone();
        crate::prompt::show(
            t!("Remove item"),
            Some(message),
            None,
            vec![
                Button::new(t!("Remove"), Kind::Danger, move |_, _, cx| {
                    let path = path_for_delete.clone();
                    let _ = me.update(cx, |this, cx| this.delete_node(&path, cx));
                    Ok(())
                }),
                Button::cancel(),
            ],
            window,
            cx,
        );
    }

    fn delete_node(&mut self, path: &[usize], cx: &mut Context<Self>) {
        let Some((&idx, parent_path)) = path.split_last() else { return };
        let Some(parent) = node_mut(&mut self.root, parent_path) else { return };
        if parent.kind != NodeKind::Folder || idx >= parent.children.len() {
            return;
        }
        parent.children.remove(idx);
        self.selected_node = parent_path.to_vec();
        self.close_node_editors();
        self.expand_all();
        self.dirty = true;
        self.error = None;
        cx.notify();
    }

    // ------------------------------------------------------------ tabs and saving

    fn set_mode(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        if self.mode == mode {
            return;
        }
        match mode {
            Mode::Json => {
                let pretty = serde_json::to_string_pretty(&self.root).unwrap_or_default();
                self.structure.update(cx, |s, cx| s.set_value(pretty, window, cx));
                self.close_node_editors();
                self.mode = Mode::Json;
                self.error = None;
                self.replaced = None;
                cx.notify();
            }
            Mode::Tree => {
                let text = self.structure.read(cx).value().to_string();
                if text.trim().is_empty() {
                    self.error = Some(t!("The structure is empty.").to_string());
                    cx.notify();
                    return;
                }
                match serde_json::from_str::<TemplateNode>(&text) {
                    Ok(node) => {
                        self.root = node;
                        self.expand_all();
                        self.selected_node = Vec::new();
                        self.close_node_editors();
                        self.mode = Mode::Tree;
                        self.dirty = true;
                        self.error = None;
                        self.replaced = None;
                    }
                    Err(e) => {
                        self.error = Some(format!("{}: {e}", t!("The structure is not valid JSON")));
                    }
                }
                cx.notify();
            }
        }
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().trim().to_string();
        if name.is_empty() {
            self.error = Some(t!("A template name is needed.").to_string());
            self.name.update(cx, |s, cx| s.focus(window, cx));
            cx.notify();
            return;
        }
        let node: TemplateNode = match self.mode {
            Mode::Tree => self.root.clone(),
            Mode::Json => {
                let text = self.structure.read(cx).value().to_string();
                match serde_json::from_str(&text) {
                    Ok(n) => n,
                    Err(e) => {
                        self.error = Some(format!("{}: {e}", t!("The structure is not valid JSON")));
                        cx.notify();
                        return;
                    }
                }
            }
        };
        if let Err(e) = validate_structure(&node) {
            self.error = Some(e.to_string());
            cx.notify();
            return;
        }
        let description = Some(self.description.read(cx).value().trim().to_string()).filter(|d| !d.is_empty());
        let id = self.selected;
        match crate::tree_templates::update(cx, |f| f.put(id, &name, description, node.clone())) {
            Ok(Ok(saved)) => {
                self.selected = Some(saved);
                if self.mode == Mode::Json {
                    // the tree tab follows what was just saved
                    self.root = node;
                    self.expand_all();
                    self.selected_node = Vec::new();
                    self.close_node_editors();
                }
                self.dirty = false;
                self.error = None;
            }
            Ok(Err(e)) => self.error = Some(e.to_string()),
            Err(e) => self.error = Some(e),
        }
        self.name.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    fn request_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.selected else { return };
        let Some(tpl) = crate::tree_templates::state(cx).file.get(id).cloned() else { return };
        let me = cx.entity();
        let message = t!("Delete the template \"{name}\"? This cannot be undone.").replace("{name}", &tpl.name);
        crate::prompt::show(
            t!("Delete template"),
            Some(message),
            None,
            vec![
                Button::new(t!("Delete"), Kind::Danger, move |_, _, cx| {
                    let outcome = crate::tree_templates::update(cx, |f| f.remove(id));
                    let _ = me.update(cx, |v, cx| {
                        match outcome {
                            Ok(Ok(())) => {
                                v.pending_load = Some(None);
                                v.selected = None;
                                v.dirty = false;
                                v.error = None;
                            }
                            Ok(Err(e)) => v.error = Some(e.to_string()),
                            Err(e) => v.error = Some(e),
                        }
                        cx.notify();
                    });
                    Ok(())
                }),
                Button::cancel(),
            ],
            window,
            cx,
        );
    }

    fn duplicate(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.selected else { return };
        if self.dirty {
            self.error = Some(t!("Save the current template before duplicating it.").to_string());
            cx.notify();
            return;
        }
        let Some(src) = crate::tree_templates::state(cx).file.get(id).cloned() else { return };
        let word = t!("copy");
        let mut n = 1;
        let candidate = loop {
            let cand = if n == 1 { format!("{} ({word})", src.name) } else { format!("{} ({word} {n})", src.name) };
            if !crate::tree_templates::state(cx).file.name_taken(&cand, None) {
                break cand;
            }
            n += 1;
            if n > 9999 {
                return;
            }
        };
        match crate::tree_templates::update(cx, |f| f.put(None, &candidate, src.description.clone(), src.structure.clone())) {
            Ok(Ok(new_id)) => self.queue_load(Some(new_id), cx),
            Ok(Err(e)) => {
                self.error = Some(e.to_string());
                cx.notify();
            }
            Err(e) => {
                self.error = Some(e);
                cx.notify();
            }
        }
    }

    fn toggle_match_case(&mut self, cx: &mut Context<Self>) {
        self.match_case = !self.match_case;
        self.replaced = None;
        cx.notify();
    }

    /// "Replace all" of the find bar: every occurrence in the tree's names, extensions and
    /// contents. The tree is changed in memory (dirty), nothing on disk until Save.
    fn replace_everywhere(&mut self, cx: &mut Context<Self>) {
        if self.mode != Mode::Tree {
            return;
        }
        let needle = self.find.read(cx).value().to_string();
        if needle.is_empty() {
            return;
        }
        let replacement = self.replace.read(cx).value().to_string();
        let n = replace_in_tree(&mut self.root, &needle, &replacement, self.match_case);
        if n > 0 {
            self.dirty = true;
            self.error = None;
            self.replaced = Some(n);
        }
        cx.notify();
    }

    fn request_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.dirty {
            super::close_manager(window, cx);
            return;
        }
        let message = t!("Close and lose the changes to this template?").to_string();
        crate::prompt::show(
            t!("Unsaved changes"),
            Some(message),
            None,
            vec![
                Button::new(t!("Discard changes"), Kind::Danger, |_, window, cx| {
                    super::close_manager(window, cx);
                    Ok(())
                }),
                Button::cancel(),
            ],
            window,
            cx,
        );
    }
}

// ---------------------------------------------------------------- drawing

fn label(p: &Palette, text: &'static str) -> Div {
    div().text_xs().font_weight(FontWeight::MEDIUM).text_color(p.text_secondary).child(text)
}

fn input_box(input: &Entity<InputState>, p: &Palette, focused: bool) -> Div {
    div()
        .h(px(34.))
        .px_2()
        .flex()
        .items_center()
        .rounded(theme::RADIUS_SM)
        .bg(p.content_bg)
        .border_1()
        .border_color(if focused { p.accent } else { p.border })
        .child(crate::text_menu::input(input).appearance(false))
}

fn button(id: (&'static str, usize), label: SharedString, tip: &'static str, primary: bool, p: &Palette) -> Stateful<Div> {
    let tip: SharedString = tip.into();
    div()
        .id(id)
        .h(px(32.))
        .px_4()
        .flex()
        .items_center()
        .justify_center()
        .rounded(theme::RADIUS_SM)
        .text_sm()
        .cursor_pointer()
        .tab_index(0)
        .when(primary, |d| d.bg(p.accent).text_color(p.accent_text).border_2().border_color(transparent_black()))
        .when(!primary, |d| d.bg(p.hover).border_1().border_color(p.border))
        .when(primary, |d| d.hover(|s| p.dialog_primary_hover(s)).active(|s| s.bg(p.dialog_colored_button(p.accent, true))))
        .when(!primary, |d| d.hover(|s| s.bg(p.dialog_button_hover())).active(|s| s.bg(p.dialog_button_pressed())))
        .tooltip(move |_, cx| rf_ui::tooltip::text(tip.clone(), cx))
        .child(label)
}

fn primary_mini_button(id: (&'static str, usize), label: SharedString, tip: &'static str, p: &Palette, run: impl Fn(&mut Window, &mut App) + 'static) -> Stateful<Div> {
    let tip: SharedString = tip.into();
    div()
        .id(id)
        .flex_1()
        .h(px(30.))
        .flex()
        .items_center()
        .justify_center()
        .gap_1()
        .rounded(theme::RADIUS_SM)
        .bg(p.accent)
        .text_color(p.accent_text)
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .tab_index(0)
        .hover(|s| p.dialog_primary_hover(s))
        .active(|s| s.bg(p.dialog_colored_button(p.accent, true)))
        .tooltip(move |_, cx| rf_ui::tooltip::text(tip.clone(), cx))
        .on_click(move |_, window, cx| run(window, cx))
        .child(Icon::new(L::CirclePlus).size(px(13.)))
        .child(label)
}

fn icon_mini_button(
    id: (&'static str, usize),
    icon: L,
    tip: &'static str,
    enabled: bool,
    p: &Palette,
    run: impl Fn(&mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let tip: SharedString = tip.into();
    div()
        .id(id)
        .size(px(30.))
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .rounded(theme::RADIUS_SM)
        .border_1()
        .border_color(p.border)
        .bg(p.hover)
        .text_color(if enabled { p.text } else { p.text_tertiary })
        .when(enabled, |d| {
            d.cursor_pointer()
                .tab_index(0)
                .hover(|s| s.bg(p.dialog_button_hover()))
                .active(|s| s.bg(p.dialog_button_pressed()))
                .on_click(move |_, window, cx| run(window, cx))
        })
        .tooltip(move |_, cx| rf_ui::tooltip::text(tip.clone(), cx))
        .child(Icon::new(icon).size(px(14.)))
}

fn tab(id: (&'static str, usize), label: SharedString, icon: L, active: bool, p: &Palette) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(28.))
        .px_3()
        .flex()
        .items_center()
        .gap_1p5()
        .rounded(theme::RADIUS_SM)
        .text_xs()
        .cursor_pointer()
        .tab_index(0)
        .when(active, |d| d.bg(p.accent).text_color(p.accent_text).font_weight(FontWeight::MEDIUM))
        .when(!active, |d| d.text_color(p.text_secondary).hover(|s| s.bg(p.pressed).text_color(p.text)))
        .child(Icon::new(icon).size(px(13.)))
        .child(label)
}

struct TreeUi<'a> {
    selected: &'a [usize],
    expanded: &'a HashSet<Vec<usize>>,
    renaming: Option<&'a [usize]>,
    rename_input: Option<&'a Entity<InputState>>,
    content_path: Option<&'a [usize]>,
    content_input: Option<&'a Entity<InputState>>,
}

#[allow(clippy::too_many_arguments)]
fn row_icon(me: &Entity<ManagerView>, id: String, icon: L, tip: &'static str, color: Hsla, action: NodeAction, path: &[usize], p: &Palette) -> Stateful<Div> {
    let (me2, path2) = (me.clone(), path.to_vec());
    div()
        .id(SharedString::from(id))
        .size(px(24.))
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .rounded(theme::RADIUS_SM)
        .cursor_pointer()
        .hover(|s| s.bg(p.pressed))
        .tooltip(move |_, cx| rf_ui::tooltip::label(tip, cx))
        .on_click(move |_, window, cx| {
            let _ = me2.update(cx, |this, cx| this.on_tree_action(action, path2.clone(), window, cx));
        })
        .child(Icon::new(icon).size(px(14.)).text_color(color))
}

#[allow(clippy::too_many_arguments)]
fn tree_node(node: &TemplateNode, path: Vec<usize>, depth: usize, ui: &TreeUi<'_>, p: &Palette, me: &Entity<ManagerView>) -> AnyElement {
    let is_root = path.is_empty();
    let selected = ui.selected == path.as_slice();
    let expanded = node.kind == NodeKind::Folder && ui.expanded.contains(&path);
    let renaming = ui.renaming == Some(path.as_slice());
    let key = path_key(&path);
    let fg = p.text_secondary;

    // indent guides: one thin line per ancestor level, so deep nodes read as a tree
    let mut guides: Vec<AnyElement> = Vec::with_capacity(depth);
    for _ in 0..depth {
        guides.push(
            div().size(px(0.)).w(px(14.)).h(px(28.)).flex_shrink_0().flex().justify_center().child(div().w(px(1.)).h_full().bg(p.divider)).into_any_element(),
        );
    }

    let chevron: AnyElement = if node.kind == NodeKind::Folder {
        let (me2, path2) = (me.clone(), path.clone());
        div()
            .id(SharedString::from(format!("tpl-chev-{key}")))
            .size(px(20.))
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .rounded(theme::RADIUS_SM)
            .cursor_pointer()
            .hover(|s| s.bg(p.pressed))
            .on_click(move |_, window, cx| {
                let _ = me2.update(cx, |this, cx| this.on_tree_action(NodeAction::Toggle, path2.clone(), window, cx));
            })
            .child(Icon::new(if expanded { L::ChevronDown } else { L::ChevronRight }).size(px(14.)).text_color(fg))
            .into_any_element()
    } else {
        div().size(px(20.)).flex_shrink_0().into_any_element()
    };

    let name: AnyElement = if renaming && let Some(input) = ui.rename_input {
        div()
            .flex_1()
            .min_w(px(80.))
            .h(px(24.))
            .px_1()
            .rounded(theme::RADIUS_SM)
            .bg(p.content_bg)
            .border_1()
            .border_color(p.accent)
            .child(crate::text_menu::input(input).appearance(false))
            .into_any_element()
    } else {
        div()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .text_ellipsis()
            .whitespace_nowrap()
            .text_sm()
            .text_color(p.text)
            .when(selected, |d| d.font_weight(FontWeight::MEDIUM))
            .child(node.name.clone())
            .into_any_element()
    };

    let kind_color = match node.kind {
        NodeKind::Folder => crate::theme::kind_color(crate::icons::Category::Folder, true),
        NodeKind::File => fg,
    };

    let mut row = h_flex()
        .id(SharedString::from(format!("tpl-node-{key}")))
        .w_full()
        .h(px(28.))
        .pl(px(6.))
        .pr_1()
        .gap_1()
        .items_center()
        .flex_shrink_0()
        .rounded(theme::RADIUS_SM)
        .cursor_pointer()
        .tab_index(0)
        .when(selected, |d| d.bg(p.selection))
        .when(!selected, |d| d.hover(|s| s.bg(p.hover)))
        .on_click({
            let (me2, path2) = (me.clone(), path.clone());
            move |_, window, cx| {
                let _ = me2.update(cx, |this, cx| this.on_tree_action(NodeAction::Select, path2.clone(), window, cx));
            }
        })
        .children(guides)
        .child(chevron)
        .child(Icon::new(if node.kind == NodeKind::Folder { L::Folder } else { L::FileText }).size(px(14.)).text_color(kind_color))
        .child(name);

    // the actions stand on the selected row only, so the tree stays quiet and easy to scan
    if selected {
        let mut acts = h_flex().gap_0p5().items_center().flex_shrink_0();
        if node.kind == NodeKind::Folder {
            acts = acts
                .child(row_icon(me, format!("tpl-addf-{key}"), L::FolderPlus, t!("Add subfolder"), fg, NodeAction::AddFolder, &path, p))
                .child(row_icon(me, format!("tpl-addfile-{key}"), L::FilePlus, t!("Add file"), fg, NodeAction::AddFile, &path, p));
        } else {
            let content_on = ui.content_path == Some(path.as_slice()) || node.content.is_some();
            let content_color = if content_on { p.accent } else { fg };
            acts = acts.child(row_icon(me, format!("tpl-content-{key}"), L::FileText, t!("Edit content"), content_color, NodeAction::Content, &path, p));
        }
        acts = acts.child(row_icon(me, format!("tpl-ren-{key}"), L::PencilLine, t!("Rename"), fg, NodeAction::Rename, &path, p));
        if !is_root {
            acts = acts
                .child(row_icon(me, format!("tpl-up-{key}"), L::ChevronUp, t!("Move up"), fg, NodeAction::Up, &path, p))
                .child(row_icon(me, format!("tpl-down-{key}"), L::ChevronDown, t!("Move down"), fg, NodeAction::Down, &path, p))
                .child(row_icon(me, format!("tpl-del-{key}"), L::Trash, t!("Remove from template"), fg, NodeAction::Delete, &path, p));
        }
        row = row.child(acts);
    } else if node.kind == NodeKind::Folder && !node.children.is_empty() {
        // a quiet count of what a folded folder holds
        row = row.child(div().pr_1().text_xs().text_color(p.text_tertiary).child(node.children.len().to_string()));
    }

    let mut col = v_flex().w_full().min_w_0().child(row);

    // the file's content box, under its row when opened
    if node.kind == NodeKind::File && ui.content_path == Some(path.as_slice()) && let Some(area) = ui.content_input {
        col = col.child(
            div().pl(px(12.0 + (depth + 1) as f32 * 14.0)).pr_1().pb_1().pt_0p5().child(
                div()
                    .p_2()
                    .rounded(theme::RADIUS_SM)
                    .bg(p.content_bg)
                    .border_1()
                    .border_color(p.accent)
                    .child(crate::text_menu::textarea(area, &p, None)),
            ),
        );
    }

    if node.kind == NodeKind::Folder && expanded {
        for (i, child) in node.children.iter().enumerate() {
            let mut child_path = path.clone();
            child_path.push(i);
            col = col.child(tree_node(child, child_path, depth + 1, ui, p, me));
        }
    }
    col.into_any_element()
}

fn template_meta(t: &TreeTemplate) -> String {
    let (folders, files) = count_kinds(&t.structure);
    let vars = variables_in(&t.structure).len();
    format!("{} · {}", stats_words(folders, files), vars_words(vars))
}

impl Render for ManagerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(target) = self.pending_load.take() {
            self.apply_load(target, window, cx);
        }
        let p = Palette::for_window(window);
        let selected = self.selected;
        let me = cx.entity();

        // --- the saved templates, narrowed by the search box
        let all = crate::tree_templates::sorted(cx);
        let total = all.len();
        let query = self.search.read(cx).value().trim().to_lowercase();
        let shown: Vec<TreeTemplate> = if query.is_empty() {
            all
        } else {
            all.into_iter()
                .filter(|t| t.name.to_lowercase().contains(&query) || t.description.as_deref().is_some_and(|d| d.to_lowercase().contains(&query)))
                .collect()
        };

        let mut rows = v_flex().id("tpl-rows").flex_1().min_h_0().overflow_y_scroll().gap_0p5().pr_1();
        if shown.is_empty() {
            let note = if total == 0 {
                t!("No saved templates yet. Fill in a name and a structure on the right and save the first one.")
            } else {
                t!("No templates match your search.")
            };
            rows = rows.child(div().px_2().py_2().text_xs().text_color(p.text_secondary).child(note));
        }
        for tpl in &shown {
            let id = tpl.id;
            let on = selected == Some(id);
            let second = tpl.description.clone().unwrap_or_else(|| template_meta(tpl));
            rows = rows.child(
                v_flex()
                    .id(("tpl-row", id as usize))
                    .w_full()
                    .gap_0p5()
                    .px_2()
                    .py_1p5()
                    .rounded(theme::RADIUS_SM)
                    .cursor_pointer()
                    .tab_index(0)
                    .when(on, |d| d.bg(p.selection))
                    .when(!on, |d| d.hover(|s| s.bg(p.hover)))
                    .when(on && self.dirty, |d| d.border_l_2().border_color(p.accent).pl(px(6.)))
                    .on_click(cx.listener(move |this, _, window, cx| this.request_select(id, window, cx)))
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .child(Icon::new(L::FolderTree).size(px(14.)).text_color(if on { p.accent } else { p.text_secondary }))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .text_sm()
                                    .text_color(p.text)
                                    .when(on, |d| d.font_weight(FontWeight::MEDIUM))
                                    .child(tpl.name.clone()),
                            )
                            .when(on && self.dirty, |d| d.child(div().size(px(6.)).rounded_full().flex_shrink_0().bg(p.accent))),
                    )
                    .child(div().pl(px(22.)).text_xs().text_color(p.text_secondary).overflow_hidden().text_ellipsis().whitespace_nowrap().child(second)),
            );
        }
        let search_focused = self.search.read(cx).focus_handle(cx).is_focused(window);
        let count_badge = if query.is_empty() { total.to_string() } else { format!("{}/{}", shown.len(), total) };
        let left = v_flex()
            .w(px(260.))
            .flex_shrink_0()
            .h_full()
            .gap_2()
            .p_3()
            .border_r_1()
            .border_color(p.divider)
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(div().flex_1().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.text_secondary).child(t!("Templates")))
                    .child(div().px_1p5().py_0p5().rounded(px(4.)).bg(p.hover).text_xs().text_color(p.text_secondary).child(count_badge)),
            )
            .child(
                div()
                    .h(px(30.))
                    .px_2()
                    .flex()
                    .items_center()
                    .rounded(theme::RADIUS_SM)
                    .bg(p.content_bg)
                    .border_1()
                    .border_color(if search_focused { p.accent } else { p.border })
                    .child(crate::text_menu::input(&self.search).appearance(false)),
            )
            .child(rows)
            .child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(
                        primary_mini_button(("tpl-new", 0), t!("New").into(), t!("New template  (Ctrl+N)"), &p, {
                            let me = me.clone();
                            move |window, cx| {
                                let _ = me.update(cx, |v, cx| v.request_new(window, cx));
                            }
                        }),
                    )
                    .child(icon_mini_button(("tpl-dup", 0), L::Copy, t!("Duplicate"), selected.is_some() && !self.dirty, &p, {
                        let me = me.clone();
                        move |_, cx| {
                            let _ = me.update(cx, |v, cx| v.duplicate(cx));
                        }
                    }))
                    .child(icon_mini_button(("tpl-del", 0), L::Trash, t!("Delete"), selected.is_some(), &p, {
                        let me = me.clone();
                        move |window, cx| {
                            let _ = me.update(cx, |v, cx| v.request_delete(window, cx));
                        }
                    })),
            );

        // --- the two tabs: the tree and the raw JSON
        let variables = if self.mode == Mode::Tree { variables_in(&self.root) } else { Vec::new() };
        let (folders, files) = count_kinds(&self.root);
        let tabs = h_flex()
            .gap_1()
            .items_center()
            .child(tab(("tpl-tab-tree", 0), t!("Tree").into(), L::FolderTree, self.mode == Mode::Tree, &p).on_click(cx.listener(|this, _, window, cx| this.set_mode(Mode::Tree, window, cx))))
            .child(tab(("tpl-tab-json", 0), "JSON".into(), L::FileCode, self.mode == Mode::Json, &p).on_click(cx.listener(|this, _, window, cx| this.set_mode(Mode::Json, window, cx))))
            .child(div().flex_1())
            .when(self.mode == Mode::Tree, |d| {
                d.child(
                    div()
                        .text_xs()
                        .text_color(p.text_secondary)
                        .whitespace_nowrap()
                        .child(format!("{} · {}", stats_words(folders, files), vars_words(variables.len()))),
                )
            })
            .children(variables.iter().take(5).map(|v| {
                div().px_1p5().py_0p5().rounded(px(4.)).bg(p.hover).text_xs().text_color(p.accent).child(format!("[{v}]"))
            }))
            .when(variables.len() > 5, |d| d.child(div().text_xs().text_color(p.text_secondary).child(format!("+{}", variables.len() - 5))));

        let has_error = self.error.is_some();

        // --- find & replace across the whole tree (names, extensions and contents)
        let find_text = self.find.read(cx).value().to_string();
        let (matches, matched_nodes) = if self.mode == Mode::Tree && !find_text.is_empty() {
            count_in_tree(&self.root, &find_text, self.match_case)
        } else {
            (0, 0)
        };
        let findbar: Option<AnyElement> = (self.mode == Mode::Tree).then(|| {
            let find_focused = self.find.read(cx).focus_handle(cx).is_focused(window);
            let replace_focused = self.replace.read(cx).focus_handle(cx).is_focused(window);
            let notice = self.replaced.filter(|_| matches == 0).map(|n| t!("{n} replaced").replace("{n}", &n.to_string()));
            let count = match (&notice, find_text.is_empty(), matches) {
                (Some(n), _, _) => n.clone(),
                (None, true, _) => String::new(),
                (None, false, 0) => t!("No matches").to_string(),
                (None, false, m) => t!("{n} matches in {k} elements").replace("{n}", &m.to_string()).replace("{k}", &matched_nodes.to_string()),
            };
            let count_color = if notice.is_some() { p.accent } else if !find_text.is_empty() && matches == 0 { p.danger } else { p.text_secondary };
            let can_replace = matches > 0;
            let me_case = me.clone();
            let me_replace = me.clone();
            v_flex()
                .gap_1p5()
                .p_2()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(p.border)
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(div().flex_1().min_w_0().child(input_box(&self.find, &p, find_focused)))
                        .child(
                            div()
                                .id("tpl-find-case")
                                .size(px(30.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .flex_shrink_0()
                                .rounded(theme::RADIUS_SM)
                                .border_1()
                                .border_color(if self.match_case { p.accent } else { p.border })
                                .bg(if self.match_case { p.selection } else { p.hover })
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(if self.match_case { p.accent } else { p.text_secondary })
                                .cursor_pointer()
                                .tab_index(0)
                                .tooltip(move |_, cx| rf_ui::tooltip::label(t!("Match case"), cx))
                                .on_click(move |_, _, cx| {
                                    let _ = me_case.update(cx, |v, cx| v.toggle_match_case(cx));
                                })
                                .child("Aa"),
                        )
                        .when(!count.is_empty(), |d| d.child(div().flex_shrink_0().whitespace_nowrap().text_xs().text_color(count_color).child(count))),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(div().flex_1().min_w_0().child(input_box(&self.replace, &p, replace_focused)))
                        .child(
                            div()
                                .id("tpl-replace-all")
                                .h(px(30.))
                                .px_3()
                                .flex()
                                .items_center()
                                .justify_center()
                                .flex_shrink_0()
                                .rounded(theme::RADIUS_SM)
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .border_1()
                                .when(can_replace, |d| {
                                    d.bg(p.accent)
                                        .text_color(p.accent_text)
                                        .border_color(transparent_black())
                                        .cursor_pointer()
                                        .tab_index(0)
                                        .hover(|s| p.dialog_primary_hover(s))
                                        .active(|s| s.bg(p.dialog_colored_button(p.accent, true)))
                                        .on_click(move |_, _, cx| {
                                            let _ = me_replace.update(cx, |v, cx| v.replace_everywhere(cx));
                                        })
                                })
                                .when(!can_replace, |d| d.bg(p.hover).text_color(p.text_tertiary).border_color(p.border))
                                .tooltip(move |_, cx| rf_ui::tooltip::label(t!("Replace every occurrence in names, contents and extensions"), cx))
                                .child(t!("Replace all")),
                        ),
                )
                .into_any_element()
        });

        let area: AnyElement = match self.mode {
            Mode::Tree => {
                let ui = TreeUi {
                    selected: &self.selected_node,
                    expanded: &self.expanded,
                    renaming: self.renaming.as_deref(),
                    rename_input: self.rename_input.as_ref(),
                    content_path: self.content_path.as_deref(),
                    content_input: self.content_input.as_ref(),
                };
                div()
                    .id("tpl-tree")
                    .w_full()
                    .flex_1()
                    .min_h(px(120.))
                    .p_1()
                    .rounded(theme::RADIUS_SM)
                    .bg(p.content_bg)
                    .border_1()
                    .border_color(if has_error { p.danger } else { p.border })
                    .overflow_y_scroll()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(tree_node(&self.root, Vec::new(), 0, &ui, &p, &me))
                    .into_any_element()
            }
            Mode::Json => div()
                .id("tpl-structure")
                .w_full()
                .flex_1()
                .min_h(px(120.))
                .p_2()
                .rounded(theme::RADIUS_SM)
                .bg(p.content_bg)
                .border_1()
                .border_color(if has_error { p.danger } else { p.border })
                .overflow_y_scroll()
                .child(crate::text_menu::textarea(&self.structure, &p, None))
                .into_any_element(),
        };

        let name_focused = self.name.read(cx).focus_handle(cx).is_focused(window);
        let desc_focused = self.description.read(cx).focus_handle(cx).is_focused(window);
        let right = v_flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .h_full()
            .gap_2()
            .p_4()
            .child(
                h_flex()
                    .gap_3()
                    .items_start()
                    .child(v_flex().flex_1().min_w_0().gap_1().child(label(&p, t!("Name"))).child(input_box(&self.name, &p, name_focused)))
                    .child(v_flex().flex_1().min_w_0().gap_1().child(label(&p, t!("Description (optional)"))).child(input_box(&self.description, &p, desc_focused))),
            )
            .child(tabs)
            .when_some(findbar, |d, bar| d.child(bar))
            .child(area);

        // --- header: the card's title and what the screen is for
        let header = h_flex()
            .px_5()
            .py_3p5()
            .gap_3()
            .items_center()
            .border_b_1()
            .border_color(p.divider)
            .child(
                div()
                    .size(px(34.))
                    .rounded(theme::RADIUS_SM)
                    .bg(p.selection)
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_shrink_0()
                    .child(Icon::new(L::FolderTree).size(px(18.)).text_color(p.accent)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(t!("Folder-tree templates")))
                    .child(
                        div()
                            .text_xs()
                            .text_color(p.text_secondary)
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .child(t!("Reusable folder trees: edit them here, then create them from the Templates button or the folder menu.")),
                    ),
            );

        // --- footer: where the template stands, what is wrong, and the actions
        let (dot, status) = if self.dirty {
            (p.accent, t!("Unsaved changes"))
        } else if selected.is_some() {
            (p.text_secondary, t!("Saved"))
        } else {
            (p.text_tertiary, t!("New template — not saved yet"))
        };
        let footer = h_flex()
            .px_5()
            .py_3()
            .gap_3()
            .items_center()
            .border_t_1()
            .border_color(p.divider)
            .child(
                h_flex()
                    .gap_1p5()
                    .items_center()
                    .flex_shrink_0()
                    .child(div().size(px(7.)).rounded_full().bg(dot))
                    .child(div().text_xs().text_color(p.text_secondary).child(status)),
            )
            .child(div().flex_1().min_w_0().text_sm().text_color(p.danger).overflow_hidden().text_ellipsis().child(self.error.clone().unwrap_or_default()))
            .child(button(("tpl-close", 0), t!("Close").into(), t!("Close  (Esc)"), false, &p).on_click(cx.listener(|this, _, window, cx| this.request_close(window, cx))))
            .child(button(("tpl-save", 0), t!("Save").into(), t!("Save  (Ctrl+S)"), true, &p).on_click(cx.listener(|this, _, window, cx| this.save(window, cx))));

        div()
            .id("tree-templates-manager")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(hsla(0., 0., 0., 0.35))
            .track_focus(&self.focus)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| match ev.keystroke.key.as_str() {
                "escape" => {
                    if this.renaming.is_some() {
                        this.cancel_rename(cx);
                    } else {
                        this.request_close(window, cx);
                    }
                    cx.stop_propagation();
                }
                "enter" if this.focus.is_focused(window) => {
                    this.save(window, cx);
                    cx.stop_propagation();
                }
                "s" if ev.keystroke.modifiers.control || ev.keystroke.modifiers.platform => {
                    this.save(window, cx);
                    cx.stop_propagation();
                }
                "n" if ev.keystroke.modifiers.control || ev.keystroke.modifiers.platform => {
                    this.request_new(window, cx);
                    cx.stop_propagation();
                }
                "f" if ev.keystroke.modifiers.control || ev.keystroke.modifiers.platform => {
                    this.find.update(cx, |s, cx| s.focus(window, cx));
                    cx.stop_propagation();
                }
                "h" if ev.keystroke.modifiers.control || ev.keystroke.modifiers.platform => {
                    this.replace.update(cx, |s, cx| s.focus(window, cx));
                    cx.stop_propagation();
                }
                _ => {}
            }))
            .child(
                v_flex()
                    .w(px(1020.))
                    .max_w(relative(0.96))
                    .h(px(700.))
                    .max_h(relative(0.94))
                    .rounded(theme::RADIUS)
                    .bg(p.card_bg)
                    .border_1()
                    .border_color(p.border)
                    .shadow_lg()
                    .overflow_hidden()
                    .text_color(p.text)
                    .child(header)
                    // (not `h_flex()`: its centred cross axis left the right side unbounded, so a big tree grew
                    // past the card and was clipped instead of scrolling; a stretching row bounds it)
                    .child(div().flex().flex_row().flex_1().min_h_0().w_full().child(left).child(right))
                    .child(footer),
            )
    }
}

#[cfg(test)]
mod tests {
    // (not `super::*`: the glob of the UI kit above carries its own `test` attribute)
    use std::collections::HashSet;

    use rf_core::tree_templates::{TemplateNode, variables_in};

    use super::{collect_expanded, count_in_tree, count_kinds, count_nodes, node_mut, node_ref, replace_in_text, replace_in_tree, stats_words, template_meta};

    fn sample() -> TemplateNode {
        let mut root = TemplateNode::folder("[client]");
        let mut docs = TemplateNode::folder("Documents");
        docs.children.push(TemplateNode::file("Contrat_[date].md"));
        root.children.push(docs);
        root.children.push(TemplateNode::file("notes.txt"));
        root
    }

    #[test]
    fn a_path_addresses_the_same_node_and_out_of_range_is_none() {
        let root = sample();
        assert_eq!(node_ref(&root, &[]).unwrap().name, "[client]");
        assert_eq!(node_ref(&root, &[0, 0]).unwrap().name, "Contrat_[date].md");
        assert_eq!(node_ref(&root, &[1]).unwrap().name, "notes.txt");
        assert!(node_ref(&root, &[2]).is_none());
        assert!(node_ref(&root, &[0, 1]).is_none());
    }

    #[test]
    fn moving_a_node_swaps_it_with_its_sibling_only_inside_its_parent() {
        let mut root = sample();
        let parent = node_mut(&mut root, &[]).unwrap();
        parent.children.swap(0, 1);
        assert_eq!(root.children[0].name, "notes.txt");
        assert_eq!(root.children[1].name, "Documents");
        assert_eq!(node_ref(&root, &[1, 0]).unwrap().name, "Contrat_[date].md");
    }

    #[test]
    fn removing_a_child_shifts_the_paths_after_it() {
        let mut root = sample();
        let parent = node_mut(&mut root, &[]).unwrap();
        parent.children.remove(0);
        assert_eq!(root.children.len(), 1);
        assert_eq!(node_ref(&root, &[0]).unwrap().name, "notes.txt");
        assert!(node_ref(&root, &[1]).is_none());
    }

    #[test]
    fn the_stats_count_every_node_and_the_expanded_set_holds_folder_paths() {
        let mut root = sample();
        assert_eq!(count_nodes(&root), 4);
        assert_eq!(count_kinds(&root), (2, 2));
        assert_eq!(variables_in(&root), vec!["client", "date"]);
        let meta = template_meta(&rf_core::tree_templates::TreeTemplate { id: 1, name: "x".into(), description: None, structure: root.clone() });
        assert!(meta.contains(&stats_words(2, 2)), "{meta}");
        assert!(meta.contains('2'), "{meta}");
        let mut set = HashSet::new();
        let mut path = Vec::new();
        collect_expanded(&root, &mut path, &mut set);
        assert!(set.contains(&Vec::<usize>::new()));
        assert!(set.contains(&vec![0]));
        assert!(!set.contains(&vec![1]));
        let file = node_mut(&mut root, &[1]).unwrap();
        file.name = "renamed.txt".into();
        assert_eq!(node_ref(&root, &[1]).unwrap().name, "renamed.txt");
    }

    #[test]
    fn find_and_replace_counts_every_occurrence_in_names_contents_and_extensions() {
        let mut root = TemplateNode::folder("[client]");
        let mut docs = TemplateNode::folder("Documents du client");
        let mut file = TemplateNode::file("Contrat_[client].CLIENT");
        file.extension = Some("client".into());
        file.content = Some("Le client signe. CLIENT approuve.\n".into());
        docs.children.push(file);
        root.children.push(docs);
        // case-insensitive: 1 in the root name, 1 in the folder name, 2 in the file name, 1 in the
        // extension, 2 in the content (three nodes hold them)
        assert_eq!(count_in_tree(&root, "client", false), (7, 3));
        assert_eq!(count_in_tree(&root, "client", true), (5, 3));
        assert_eq!(count_in_tree(&root, "absent", false), (0, 0));
        assert_eq!(count_in_tree(&root, "", false), (0, 0));

        let n = replace_in_tree(&mut root, "client", "Martin", true);
        assert_eq!(n, 5);
        assert_eq!(root.name, "[Martin]");
        let file = node_ref(&root, &[0, 0]).unwrap();
        assert_eq!(file.name, "Contrat_[Martin].CLIENT");
        assert_eq!(file.extension.as_deref(), Some("Martin"));
        assert_eq!(file.content.as_deref(), Some("Le Martin signe. CLIENT approuve.\n"));
        assert_eq!(count_in_tree(&root, "client", true), (0, 0));

        // case-insensitive: the remaining upper-case spellings go too
        let n = replace_in_tree(&mut root, "CLIENT", "Société", false);
        assert_eq!(n, 2);
        assert_eq!(root.name, "[Martin]");
        let file = node_ref(&root, &[0, 0]).unwrap();
        assert_eq!(file.name, "Contrat_[Martin].Société");
        assert_eq!(file.extension.as_deref(), Some("Martin"));
        assert_eq!(file.content.as_deref(), Some("Le Martin signe. Société approuve.\n"));
    }

    #[test]
    fn replacing_works_on_non_ascii_text_and_keeps_dollar_signs_literal() {
        let (out, n) = replace_in_text("Été, éTÉ et encore été", "été", "hiver", false);
        assert_eq!(n, 3);
        assert_eq!(out, "hiver, hiver et encore hiver");
        let (out, n) = replace_in_text("a $1 b", "$1", "$2", true);
        assert_eq!((out.as_str(), n), ("a $2 b", 1));
        // matches do not overlap, as in an editor's replace all
        let (out, n) = replace_in_text("aaaa", "aa", "b", true);
        assert_eq!((out.as_str(), n), ("bb", 2));
        // a needle with no match leaves the text alone
        assert_eq!(replace_in_text("abc", "zz", "y", false), ("abc".to_string(), 0));
    }

    #[test]
    fn clearing_an_extension_removes_the_field() {
        // a file name has no dot-ext here: the extension is appended when the template is created
        let mut root = TemplateNode::file("notes");
        root.extension = Some("md".into());
        assert_eq!(replace_in_tree(&mut root, "md", "", false), 1);
        assert_eq!(root.extension, None);
        assert_eq!(root.name, "notes");
    }
}
