//! Folder-tree templates: a saved arborescence of folders and files that can be created in any
//! folder in one go.
//!
//! A template is a tree of [`TemplateNode`]s: folders (the default) and files (with an optional
//! extension and initial content). Names and content may hold `[variable]` placeholders, which
//! are filled in when the template is materialised. Templates live in `templates.json` in the
//! settings folder (see [`TemplatesFile`]), the same way the organizer's rules do.
//!
//! Ported from the Explorateur_Parfait project (`template_store.rs` and the template half of
//! `fs_ops.rs`), minus its SQLite storage: rustyfiles keeps small settings files as JSON.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::rename::{self, RenameError};

/// The format this build writes. A file with a higher number was written by a newer build.
pub const VERSION: u32 = 1;

// ---------------------------------------------------------------------------
// Template data model
// ---------------------------------------------------------------------------

/// One node of a template: a folder (may have children) or a file (a leaf with optional content).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateNode {
    /// Name on disk; may contain `[variables]`.
    pub name: String,
    /// `folder` when omitted, as in the original schema.
    #[serde(default = "default_kind")]
    pub kind: NodeKind,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<TemplateNode>,
    /// Initial content for a file; may contain `[variables]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    /// File extension, appended when `name` does not already carry one (for example `md`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extension: Option<String>,
}

impl TemplateNode {
    /// A folder node with no children.
    pub fn folder(name: impl Into<String>) -> Self {
        Self { name: name.into(), kind: NodeKind::Folder, children: Vec::new(), content: None, extension: None }
    }

    /// A file node with no content.
    pub fn file(name: impl Into<String>) -> Self {
        Self { name: name.into(), kind: NodeKind::File, children: Vec::new(), content: None, extension: None }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NodeKind {
    #[default]
    Folder,
    File,
}

fn default_kind() -> NodeKind {
    NodeKind::Folder
}

/// A saved template: its identity in the list and the tree it creates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreeTemplate {
    pub id: u32,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub structure: TemplateNode,
}

/// What went wrong while editing the list of templates (saving, deleting).
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TemplateError {
    #[error("A template name cannot be empty")]
    EmptyName,
    #[error("A template named '{0}' already exists")]
    NameConflict(String),
    #[error("Template not found: {0}")]
    NotFound(u32),
    #[error("The name '{node}' is not valid: {reason}")]
    InvalidName { node: String, reason: RenameError },
    #[error("The extension '{0}' is not valid")]
    InvalidExtension(String),
}

/// Checks the parts of a structure that can be checked without the variable values: every name
/// must be a name Windows can hold, and so must every extension. The `[variables]` themselves
/// are left for [`generate`], once they have been filled in.
pub fn validate_structure(node: &TemplateNode) -> Result<(), TemplateError> {
    rename::validate(&node.name).map_err(|reason| TemplateError::InvalidName { node: node.name.clone(), reason })?;
    if node.kind == NodeKind::File && let Some(ext) = &node.extension {
        let bad = ext.is_empty()
            || ext.ends_with('.')
            || ext.ends_with(' ')
            || ext.chars().any(|c| matches!(c, '/' | '\\' | '<' | '>' | ':' | '"' | '|' | '?' | '*') || (c as u32) < 32);
        if bad {
            return Err(TemplateError::InvalidExtension(ext.clone()));
        }
    }
    for child in &node.children {
        validate_structure(child)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Templates file (templates.json in the settings folder)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TemplatesFile {
    pub version: u32,
    /// The id the next new template gets.
    pub next_id: u32,
    pub templates: Vec<TreeTemplate>,
}

impl Default for TemplatesFile {
    fn default() -> Self {
        Self { version: VERSION, next_id: 1, templates: Vec::new() }
    }
}

/// What loading `templates.json` leaves us with.
#[derive(Debug, Clone, PartialEq)]
pub enum LoadOutcome {
    Missing,
    Loaded(TemplatesFile),
    /// The file is broken (or from a newer build): it was renamed to `moved_to` (None when the
    /// rename failed too) and nothing was loaded.
    Corrupt { moved_to: Option<PathBuf>, reason: String },
    /// The file could not be read at all (locked, no access): left where it is.
    Unreadable { reason: String },
}

impl TemplatesFile {
    pub fn get(&self, id: u32) -> Option<&TreeTemplate> {
        self.templates.iter().find(|t| t.id == id)
    }

    /// Whether another template already goes by `name`, ignoring case the way Windows' names do.
    pub fn name_taken(&self, name: &str, except: Option<u32>) -> bool {
        let wanted = name.trim().to_lowercase();
        self.templates.iter().any(|t| Some(t.id) != except && t.name.trim().to_lowercase() == wanted)
    }

    /// Inserts a new template (`id == None`) or replaces the one with `id`, returning its id.
    /// The name must be non-empty and unique (case-insensitive); the structure is validated.
    pub fn put(&mut self, id: Option<u32>, name: &str, description: Option<String>, structure: TemplateNode) -> Result<u32, TemplateError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(TemplateError::EmptyName);
        }
        validate_structure(&structure)?;
        let description = description.map(|d| d.trim().to_string()).filter(|d| !d.is_empty());
        match id {
            Some(id) => {
                if self.get(id).is_none() {
                    return Err(TemplateError::NotFound(id));
                }
                if self.name_taken(name, Some(id)) {
                    return Err(TemplateError::NameConflict(name.to_string()));
                }
                let slot = self.templates.iter_mut().find(|t| t.id == id).expect("checked above");
                slot.name = name.to_string();
                slot.description = description;
                slot.structure = structure;
                Ok(id)
            }
            None => {
                if self.name_taken(name, None) {
                    return Err(TemplateError::NameConflict(name.to_string()));
                }
                let id = self.next_id.max(self.templates.iter().map(|t| t.id + 1).max().unwrap_or(1)).max(1);
                self.next_id = id + 1;
                self.templates.push(TreeTemplate { id, name: name.to_string(), description, structure });
                Ok(id)
            }
        }
    }

    pub fn remove(&mut self, id: u32) -> Result<(), TemplateError> {
        let before = self.templates.len();
        self.templates.retain(|t| t.id != id);
        if self.templates.len() == before { Err(TemplateError::NotFound(id)) } else { Ok(()) }
    }

    /// A copy of the template with `id` under `new_name` (the caller words and proves the name).
    pub fn copy_of(&mut self, id: u32, new_name: &str) -> Result<u32, TemplateError> {
        let Some(src) = self.get(id).cloned() else {
            return Err(TemplateError::NotFound(id));
        };
        self.put(None, new_name, src.description, src.structure)
    }

    /// Reads `path`; a broken file is renamed aside, never silently replaced by an empty list.
    pub fn load(path: &Path) -> LoadOutcome {
        let text = match crate::read_config(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return LoadOutcome::Missing,
            // not valid UTF-8 text: a broken file, not a locked one
            Err(e) if e.kind() == std::io::ErrorKind::InvalidData => return corrupt(path, e.to_string()),
            Err(e) => return LoadOutcome::Unreadable { reason: e.to_string() },
        };
        let text = text.trim_start_matches('\u{feff}');
        let value: serde_json::Value = match serde_json::from_str(text) {
            Ok(v) => v,
            Err(e) => return corrupt(path, e.to_string()),
        };
        // (serde would take a bare list for the struct's fields in order)
        if !value.is_object() {
            return corrupt(path, "the file is not a JSON object".into());
        }
        let version = value.get("version").and_then(serde_json::Value::as_u64).unwrap_or(1);
        if version > VERSION as u64 {
            return corrupt(path, format!("version {version}, this build reads up to {VERSION}"));
        }
        match serde_json::from_value::<TemplatesFile>(value) {
            Ok(mut f) => {
                f.version = VERSION;
                // ids must be unique and below next_id, whatever the file says
                let mut seen = HashSet::new();
                let mut next = f.next_id.max(1);
                for t in &mut f.templates {
                    if t.id == 0 || !seen.insert(t.id) {
                        t.id = next;
                        next += 1;
                        seen.insert(t.id);
                    }
                    next = next.max(t.id + 1);
                }
                f.next_id = next;
                LoadOutcome::Loaded(f)
            }
            Err(e) => corrupt(path, e.to_string()),
        }
    }

    /// Writes the whole file through a temporary file so a crash cannot leave half of it.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        static LOCK: parking_lot::Mutex<u64> = parking_lot::Mutex::new(0);
        let mut n = LOCK.lock();
        *n += 1;
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        let tmp = path.with_extension(format!("json.{}.{}.tmp", std::process::id(), *n));
        let bytes = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(&tmp, path).inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })
    }
}

/// Renames the broken file to `<name>.bozuk-<ms>`; the user can mend and put it back.
fn corrupt(path: &Path, reason: String) -> LoadOutcome {
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let mut name = path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(format!(".bozuk-{ms}"));
    let aside = path.with_file_name(name);
    let moved_to = std::fs::rename(path, &aside).ok().map(|_| aside);
    LoadOutcome::Corrupt { moved_to, reason }
}

// ---------------------------------------------------------------------------
// Variables
// ---------------------------------------------------------------------------

/// A placeholder is `[name]` where `name` is one or more ASCII letters, digits, `_` or `-`.
fn is_var_key(key: &str) -> bool {
    !key.is_empty() && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Replaces every `[name]` placeholder in `input` with its value from `vars`. A placeholder with
/// no value is an error, so a literal `[client]` never lands on disk by accident. Brackets that
/// do not form a placeholder (a markdown link's `[text](url)`) are left alone.
pub fn substitute(input: &str, vars: &HashMap<String, String>) -> Result<String, GenerateError> {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(ch) = rest.chars().next() {
        if ch == '[' && let Some(end) = rest[1..].find(']') {
            let key = &rest[1..1 + end];
            if is_var_key(key) {
                match vars.get(key) {
                    Some(val) => out.push_str(val),
                    None => return Err(GenerateError::UndefinedVariable { node: input.to_string(), var: key.to_string() }),
                }
                rest = &rest[1 + end + 1..];
                continue;
            }
        }
        out.push(ch);
        rest = &rest[ch.len_utf8()..];
    }
    Ok(out)
}

/// Every distinct `[variable]` in the template's names and contents, in the order they first
/// appear. Used to ask the person for values before generating.
pub fn variables_in(structure: &TemplateNode) -> Vec<String> {
    let mut seen = Vec::new();
    collect_vars(structure, &mut seen);
    seen
}

fn collect_vars(node: &TemplateNode, seen: &mut Vec<String>) {
    scan_vars(&node.name, seen);
    if let Some(content) = &node.content {
        scan_vars(content, seen);
    }
    for child in &node.children {
        collect_vars(child, seen);
    }
}

fn scan_vars(text: &str, seen: &mut Vec<String>) {
    let mut rest = text;
    while let Some(ch) = rest.chars().next() {
        if ch == '[' && let Some(end) = rest[1..].find(']') {
            let key = &rest[1..1 + end];
            if is_var_key(key) {
                if !seen.iter().any(|s| s == key) {
                    seen.push(key.to_string());
                }
                rest = &rest[1 + end + 1..];
                continue;
            }
        }
        rest = &rest[ch.len_utf8()..];
    }
}

// ---------------------------------------------------------------------------
// Materialising a template on disk
// ---------------------------------------------------------------------------

/// How to react when a target path already exists on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConflictPolicy {
    /// Append a numeric suffix (`_1`, `_2`, ...) until a free name is found.
    #[default]
    Rename,
    /// Replace the existing entry.
    Overwrite,
    /// Stop as soon as a conflict is encountered.
    Abort,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GenerationReport {
    /// Paths that did not exist before and were made.
    pub created: Vec<PathBuf>,
    /// Paths made under a suffixed name because the wanted one was taken.
    pub renamed: Vec<PathBuf>,
    /// Paths that existed and were replaced (`Overwrite` only).
    pub overwritten: Vec<PathBuf>,
    /// Reserved for paths left untouched; empty for now (no policy skips a node).
    pub skipped: Vec<PathBuf>,
    /// What the first node (the template's root) resolves to.
    pub root_path: Option<PathBuf>,
    pub dry_run: bool,
}

impl GenerationReport {
    /// How many paths the run makes or replaces.
    pub fn total(&self) -> usize {
        self.created.len() + self.renamed.len() + self.overwritten.len()
    }
}

#[derive(Debug, Error)]
pub enum GenerateError {
    #[error("The destination path is not absolute: {}", .0.display())]
    RelativeBasePath(PathBuf),
    #[error("The destination folder does not exist: {}", .0.display())]
    BaseNotFound(PathBuf),
    #[error("The destination is not a folder: {}", .0.display())]
    BaseNotDirectory(PathBuf),
    #[error("Template node '{node}' uses an undefined variable '{var}'")]
    UndefinedVariable { node: String, var: String },
    #[error("The name '{name}' cannot be created: {reason}")]
    InvalidName { name: String, reason: RenameError },
    #[error("'{path}' already exists")]
    Conflict { path: PathBuf },
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Created,
    Renamed,
    Overwritten,
}

/// Splits `name` into `(stem, Option<extension>)` for the rename helper. A dot at the start
/// (`.gitignore`) is part of the stem, not an extension.
fn split_name(name: &str) -> (String, Option<String>) {
    match name.rfind('.') {
        Some(pos) if pos > 0 => (name[..pos].to_string(), Some(name[pos + 1..].to_string())),
        _ => (name.to_string(), None),
    }
}

/// Removes whatever stands at `target` (file, folder or link). Read-only files are made
/// writable first so the replacement is not refused for their attribute.
#[allow(clippy::permissions_set_readonly_false)] // Windows needs the write bit cleared to delete a read-only file
fn remove_existing(target: &Path) -> std::io::Result<()> {
    let meta = fs::symlink_metadata(target)?;
    let ft = meta.file_type();
    if ft.is_symlink() {
        // On Windows a directory link goes with remove_dir, a file link with remove_file.
        if fs::remove_file(target).is_err() {
            fs::remove_dir(target)?;
        }
    } else if ft.is_dir() {
        fs::remove_dir_all(target)?;
    } else if let Err(e) = fs::remove_file(target) {
        let mut perms = meta.permissions();
        if perms.readonly() {
            perms.set_readonly(false);
            let _ = fs::set_permissions(target, perms);
            if fs::remove_file(target).is_ok() {
                return Ok(());
            }
        }
        return Err(e);
    }
    Ok(())
}

/// Picks the path a node will take under `parent`. `fresh` says the parent was just made (or
/// wiped) in this run, so nothing inside it can exist yet. In a dry run nothing is removed or
/// created, even under `Overwrite`.
fn resolve_conflict(parent: &Path, name: &str, policy: ConflictPolicy, fresh: bool, dry_run: bool) -> Result<(PathBuf, Outcome), GenerateError> {
    let target = parent.join(name);
    if fresh || fs::symlink_metadata(&target).is_err() {
        return Ok((target, Outcome::Created));
    }
    match policy {
        ConflictPolicy::Abort => Err(GenerateError::Conflict { path: target }),
        ConflictPolicy::Overwrite => {
            if !dry_run {
                remove_existing(&target)?;
            }
            Ok((target, Outcome::Overwritten))
        }
        ConflictPolicy::Rename => {
            let (stem, ext) = split_name(name);
            for attempt in 1..=9999u32 {
                let candidate_name = match &ext {
                    Some(e) => format!("{stem}_{attempt}.{e}"),
                    None => format!("{stem}_{attempt}"),
                };
                rename::validate(&candidate_name).map_err(|reason| GenerateError::InvalidName { name: candidate_name.clone(), reason })?;
                let candidate = parent.join(&candidate_name);
                if fs::symlink_metadata(&candidate).is_err() {
                    return Ok((candidate, Outcome::Renamed));
                }
            }
            Err(GenerateError::Conflict { path: target })
        }
    }
}

/// Creates `structure` under `base` (the template's root becomes a child of `base`), filling
/// `[variables]` from `vars`. With `dry_run` nothing on disk is touched and the report lists
/// what would happen.
pub fn generate(
    structure: &TemplateNode,
    base: &Path,
    vars: &HashMap<String, String>,
    policy: ConflictPolicy,
    dry_run: bool,
) -> Result<GenerationReport, GenerateError> {
    if !base.is_absolute() {
        return Err(GenerateError::RelativeBasePath(base.to_path_buf()));
    }
    if !base.exists() {
        return Err(GenerateError::BaseNotFound(base.to_path_buf()));
    }
    if !base.is_dir() {
        return Err(GenerateError::BaseNotDirectory(base.to_path_buf()));
    }
    let mut report = GenerationReport { dry_run, ..Default::default() };
    materialise_node(structure, base, vars, policy, dry_run, false, &mut report)?;
    Ok(report)
}

#[allow(clippy::too_many_arguments)]
fn materialise_node(
    node: &TemplateNode,
    parent: &Path,
    vars: &HashMap<String, String>,
    policy: ConflictPolicy,
    dry_run: bool,
    fresh: bool,
    report: &mut GenerationReport,
) -> Result<(), GenerateError> {
    let mut name = substitute(&node.name, vars)?;
    if node.kind == NodeKind::File && let Some(ext) = &node.extension && split_name(&name).1.is_none() {
        name.push('.');
        name.push_str(ext);
    }
    rename::validate(&name).map_err(|reason| GenerateError::InvalidName { name: name.clone(), reason })?;
    let (target, outcome) = resolve_conflict(parent, &name, policy, fresh, dry_run)?;
    if report.root_path.is_none() {
        report.root_path = Some(target.clone());
    }

    match node.kind {
        NodeKind::Folder => {
            if !dry_run {
                fs::create_dir_all(&target)?;
            }
        }
        NodeKind::File => {
            let body = match &node.content {
                Some(c) => substitute(c, vars)?,
                None => String::new(),
            };
            if !dry_run {
                if let Some(parent_dir) = target.parent() {
                    fs::create_dir_all(parent_dir)?;
                }
                fs::write(&target, body)?;
            }
        }
    }

    match outcome {
        Outcome::Created => report.created.push(target.clone()),
        Outcome::Renamed => report.renamed.push(target.clone()),
        Outcome::Overwritten => report.overwritten.push(target.clone()),
    }

    if node.kind == NodeKind::Folder {
        // A folder is never merged into an existing one: it was newly made, renamed aside or
        // replaced, so everything below it is fresh as well.
        for child in &node.children {
            materialise_node(child, &target, vars, policy, dry_run, true, report)?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Capturing an existing folder as a template
// ---------------------------------------------------------------------------

#[derive(Debug, Error)]
pub enum CaptureError {
    #[error("The folder '{}' has no name to give the template", .0.display())]
    NoName(PathBuf),
    #[error("'{}' is not a folder", .0.display())]
    NotAFolder(PathBuf),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

/// Takes the arborescence of `root` as a template: the root folder becomes the template's root
/// node, folders keep their children and files become empty leaves (their content is not
/// copied, only their names; a file named `notes.md` stays `notes.md`, so no extension field is
/// needed). Links and junctions are not followed, so a template can never capture a loop or a
/// drive behind a shortcut. Names are put in natural order so the editor reads like Explorer.
pub fn capture_tree(root: &Path) -> Result<TemplateNode, CaptureError> {
    let meta = fs::metadata(root)?;
    if !meta.is_dir() {
        return Err(CaptureError::NotAFolder(root.to_path_buf()));
    }
    let name = root
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty())
        .ok_or_else(|| CaptureError::NoName(root.to_path_buf()))?;
    let mut node = TemplateNode::folder(name);
    fill_capture(&mut node, root)?;
    Ok(node)
}

fn fill_capture(folder: &mut TemplateNode, dir: &Path) -> Result<(), CaptureError> {
    let mut entries: Vec<(String, PathBuf, bool)> = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        // `DirEntry::file_type` does not traverse links: a symlink or junction is skipped.
        let ft = entry.file_type()?;
        if ft.is_symlink() {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        if ft.is_dir() {
            entries.push((name, entry.path(), true));
        } else if ft.is_file() {
            entries.push((name, entry.path(), false));
        }
    }
    entries.sort_by(|a, b| crate::sort::natural_cmp(&a.0.to_lowercase(), &b.0.to_lowercase()));
    for (name, path, is_dir) in entries {
        if is_dir {
            let mut child = TemplateNode::folder(name);
            fill_capture(&mut child, &path)?;
            folder.children.push(child);
        } else {
            folder.children.push(TemplateNode::file(name));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_captured_as_a_skeleton_template_and_creates_the_same_tree() {
        let dir = temp("capture");
        let src = dir.join("Client");
        fs::create_dir_all(src.join("Documents").join("Modèles")).unwrap();
        fs::write(src.join("Documents").join("Contrat.md"), "secret content is not copied").unwrap();
        fs::write(src.join("lire-moi.txt"), "hello").unwrap();
        let node = capture_tree(&src).unwrap();
        assert_eq!(node.name, "Client");
        assert_eq!(node.kind, NodeKind::Folder);
        assert_eq!(node.children.len(), 2);
        assert_eq!(node.children[0].name, "Documents");
        assert_eq!(node.children[0].children[0], TemplateNode::file("Contrat.md"));
        assert_eq!(node.children[0].children[1].name, "Modèles");
        assert_eq!(node.children[1], TemplateNode::file("lire-moi.txt"));
        assert!(node.children[1].content.is_none());

        // the skeleton generates the same folders and empty files under another base
        let back = dir.join("back");
        fs::create_dir_all(&back).unwrap();
        let out = generate(&node, &back, &HashMap::new(), ConflictPolicy::Rename, false).unwrap();
        assert_eq!(out.total(), 5);
        assert_eq!(fs::read_to_string(back.join("Client").join("Documents").join("Contrat.md")).unwrap(), "");
        assert!(back.join("Client").join("Documents").join("Modèles").is_dir());
        let _ = fs::remove_dir_all(&dir);
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rf-tree-templates-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn vars(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    fn sample() -> TemplateNode {
        TemplateNode {
            name: "[client]".into(),
            kind: NodeKind::Folder,
            children: vec![
                TemplateNode {
                    name: "Contrat_[date]".into(),
                    kind: NodeKind::File,
                    children: vec![],
                    content: Some("# Contrat [client]\nDate : [date]\n".into()),
                    extension: Some("md".into()),
                },
                TemplateNode {
                    name: "Documents".into(),
                    kind: NodeKind::Folder,
                    children: vec![TemplateNode::folder("Modèles")],
                    content: None,
                    extension: None,
                },
            ],
            content: None,
            extension: None,
        }
    }

    #[test]
    fn variables_are_found_once_in_order_first_name_then_content_then_children() {
        let v = variables_in(&sample());
        assert_eq!(v, vec!["client", "date"]);
    }

    #[test]
    fn brackets_that_are_not_placeholders_are_left_alone() {
        let mut n = TemplateNode::file("notes.md");
        n.content = Some("See [the guide](https://example.com) and [x] plus [a-b_1].".into());
        assert_eq!(variables_in(&n), vec!["x", "a-b_1"]);
        let out = substitute(&n.content.clone().unwrap(), &vars(&[("x", "1"), ("a-b_1", "2")])).unwrap();
        assert_eq!(out, "See [the guide](https://example.com) and 1 plus 2.");
    }

    #[test]
    fn a_missing_variable_stops_substitution() {
        let err = substitute("Bonjour [client]", &HashMap::new()).unwrap_err();
        assert!(matches!(&err, GenerateError::UndefinedVariable { var, .. } if var == "client"));
    }

    #[test]
    fn substitution_keeps_non_ascii_text() {
        let out = substitute("Résumé de [client] – été", &vars(&[("client", "Éléonore")])).unwrap();
        assert_eq!(out, "Résumé de Éléonore – été");
    }

    #[test]
    fn generate_creates_the_tree_with_variables_and_content() {
        let dir = temp("generate");
        let out = generate(&sample(), &dir, &vars(&[("client", "Martin"), ("date", "2026-12-20")]), ConflictPolicy::Rename, false).unwrap();
        assert!(out.renamed.is_empty() && out.overwritten.is_empty());
        assert_eq!(out.created.len(), 4);
        assert_eq!(out.root_path.as_deref(), Some(dir.join("Martin").as_path()));
        let file = dir.join("Martin").join("Contrat_2026-12-20.md");
        assert_eq!(fs::read_to_string(&file).unwrap(), "# Contrat Martin\nDate : 2026-12-20\n");
        assert!(dir.join("Martin").join("Documents").join("Modèles").is_dir());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_extension_is_only_appended_when_the_name_has_none() {
        let dir = temp("ext");
        let node = TemplateNode {
            name: "root".into(),
            kind: NodeKind::Folder,
            children: vec![
                TemplateNode { name: "a".into(), kind: NodeKind::File, children: vec![], content: None, extension: Some("txt".into()) },
                TemplateNode { name: "b.log".into(), kind: NodeKind::File, children: vec![], content: None, extension: Some("txt".into()) },
                TemplateNode::file(".gitignore"),
            ],
            content: None,
            extension: None,
        };
        generate(&node, &dir, &HashMap::new(), ConflictPolicy::Rename, false).unwrap();
        assert!(dir.join("root").join("a.txt").is_file());
        assert!(dir.join("root").join("b.log").is_file());
        assert!(dir.join("root").join(".gitignore").is_file());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn dry_run_touches_nothing_even_under_overwrite() {
        let dir = temp("dry");
        // the sample's root folder is named after [client], which is filled with X below
        let existing = dir.join("X");
        fs::create_dir_all(existing.join("keep")).unwrap();
        fs::write(existing.join("keep").join("me.txt"), "do not lose").unwrap();
        let out = generate(&sample(), &dir, &vars(&[("client", "X"), ("date", "D")]), ConflictPolicy::Overwrite, true).unwrap();
        assert!(out.dry_run);
        // the root folder is replaced as a whole, so the nodes inside it count as made
        assert_eq!(out.overwritten, vec![existing.clone()]);
        assert_eq!(out.created.len(), 3);
        assert_eq!(out.root_path.as_deref(), Some(existing.as_path()));
        assert_eq!(fs::read_to_string(existing.join("keep").join("me.txt")).unwrap(), "do not lose");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rename_policy_suffixes_before_the_extension() {
        let dir = temp("rename");
        fs::create_dir_all(dir.join("Martin")).unwrap();
        fs::write(dir.join("Martin").join("keep.txt"), "old").unwrap();
        let out = generate(&sample(), &dir, &vars(&[("client", "Martin"), ("date", "2026-12-20")]), ConflictPolicy::Rename, false).unwrap();
        assert_eq!(out.renamed, vec![dir.join("Martin_1")]);
        assert_eq!(out.created.len(), 3);
        // the folder that was already there is left as it was
        assert_eq!(fs::read_to_string(dir.join("Martin").join("keep.txt")).unwrap(), "old");

        // a file at the root gets its suffix before the dot
        let mut report = TemplateNode::file("Rapport_[date]");
        report.extension = Some("md".into());
        fs::write(dir.join("Rapport_2026-12-20.md"), "old").unwrap();
        let out = generate(&report, &dir, &vars(&[("date", "2026-12-20")]), ConflictPolicy::Rename, false).unwrap();
        assert_eq!(out.renamed, vec![dir.join("Rapport_2026-12-20_1.md")]);
        assert_eq!(out.created.len(), 0);
        assert_eq!(fs::read_to_string(dir.join("Rapport_2026-12-20.md")).unwrap(), "old");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn overwrite_replaces_the_whole_folder() {
        let dir = temp("overwrite");
        fs::create_dir_all(dir.join("Martin").join("keep")).unwrap();
        fs::write(dir.join("Martin").join("keep").join("me.txt"), "gone").unwrap();
        let out = generate(&sample(), &dir, &vars(&[("client", "Martin"), ("date", "D")]), ConflictPolicy::Overwrite, false).unwrap();
        assert_eq!(out.overwritten, vec![dir.join("Martin")]);
        assert_eq!(out.created.len(), 3);
        assert!(!dir.join("Martin").join("keep").exists());
        assert!(dir.join("Martin").join("Documents").join("Modèles").is_dir());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn abort_stops_at_the_first_conflict_without_touching_anything() {
        let dir = temp("abort");
        fs::write(dir.join("Martin"), "a file in the way").unwrap();
        let err = generate(&sample(), &dir, &vars(&[("client", "Martin"), ("date", "D")]), ConflictPolicy::Abort, false).unwrap_err();
        assert!(matches!(err, GenerateError::Conflict { .. }));
        assert_eq!(fs::read_to_string(dir.join("Martin")).unwrap(), "a file in the way");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_variable_cannot_escape_the_destination_folder() {
        let dir = temp("escape");
        let out = generate(&sample(), &dir, &vars(&[("client", r"..\evil"), ("date", "D")]), ConflictPolicy::Rename, false);
        assert!(matches!(out, Err(GenerateError::InvalidName { .. })));
        assert!(!dir.parent().unwrap().join("evil").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_relative_or_missing_destination_is_refused() {
        let structure = TemplateNode::folder("root");
        assert!(matches!(generate(&structure, Path::new("relative"), &HashMap::new(), ConflictPolicy::Rename, false), Err(GenerateError::RelativeBasePath(_))));
        let missing = std::env::temp_dir().join("rf-tree-templates-does-not-exist-xyz");
        assert!(matches!(generate(&structure, &missing, &HashMap::new(), ConflictPolicy::Rename, false), Err(GenerateError::BaseNotFound(_))));
    }

    #[test]
    fn validate_refuses_bad_names_and_extensions() {
        let mut n = TemplateNode::folder("ok");
        n.children.push(TemplateNode::folder("a/b"));
        assert!(matches!(validate_structure(&n), Err(TemplateError::InvalidName { .. })));
        let mut f = TemplateNode::file("ok");
        f.extension = Some("m/d".into());
        assert!(matches!(validate_structure(&f), Err(TemplateError::InvalidExtension(_))));
        // the original's starter template: a variable as the whole name is valid before filling
        assert!(validate_structure(&TemplateNode::folder("[client]")).is_ok());
    }

    #[test]
    fn templates_round_trip_and_keep_unique_names_and_ids() {
        let dir = temp("store");
        let path = dir.join("templates.json");
        assert_eq!(TemplatesFile::load(&path), LoadOutcome::Missing);

        let mut f = TemplatesFile::default();
        let a = f.put(None, "Client", Some("  dossier client  ".into()), sample()).unwrap();
        let b = f.put(None, "Projet", None, TemplateNode::folder("Projet")).unwrap();
        assert_ne!(a, b);
        assert_eq!(f.get(a).unwrap().description.as_deref(), Some("dossier client"));

        // names ignore case, both on insert and on update
        assert_eq!(f.put(None, "client", None, TemplateNode::folder("x")), Err(TemplateError::NameConflict("client".into())));
        let mut other = TemplateNode::folder("Autre");
        other.children.push(TemplateNode::file("x"));
        assert_eq!(f.put(Some(a), "PROJET", None, other.clone()), Err(TemplateError::NameConflict("PROJET".into())));
        // updating itself under its own name is fine, and a missing id is NotFound
        assert_eq!(f.put(Some(a), "Client", None, other.clone()).unwrap(), a);
        assert_eq!(f.put(Some(999), "Z", None, other.clone()), Err(TemplateError::NotFound(999)));

        // a copy gets its own id and refuses a taken name
        let c = f.copy_of(a, "Client (copie)").unwrap();
        assert!(![a, b].contains(&c));
        assert_eq!(f.copy_of(a, "client"), Err(TemplateError::NameConflict("client".into())));

        f.save(&path).unwrap();
        let LoadOutcome::Loaded(back) = TemplatesFile::load(&path) else { panic!("expected loaded") };
        assert_eq!(back, f);
        assert_eq!(back.get(a).unwrap().structure, other);

        let mut f2 = back.clone();
        f2.remove(c).unwrap();
        assert_eq!(f2.remove(c), Err(TemplateError::NotFound(c)));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_broken_or_future_file_is_moved_aside_not_overwritten() {
        let dir = temp("corrupt");
        let path = dir.join("templates.json");
        fs::write(&path, "{ not json").unwrap();
        let LoadOutcome::Corrupt { moved_to, .. } = TemplatesFile::load(&path) else { panic!("expected corrupt") };
        let moved = moved_to.expect("renamed aside");
        assert!(!path.exists());
        assert!(moved.exists());

        fs::write(&path, r#"{"version": 99, "templates": []}"#).unwrap();
        let LoadOutcome::Corrupt { moved_to: Some(_), reason } = TemplatesFile::load(&path) else { panic!("expected corrupt") };
        assert!(reason.contains("99"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_list_that_is_not_an_object_is_corrupt() {
        let dir = temp("array");
        let path = dir.join("templates.json");
        fs::write(&path, "[]").unwrap();
        assert!(matches!(TemplatesFile::load(&path), LoadOutcome::Corrupt { .. }));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn duplicate_or_zero_ids_are_renumbered_on_load() {
        let dir = temp("ids");
        let path = dir.join("templates.json");
        fs::write(&path, r#"{"version":1,"next_id":0,"templates":[
            {"id":0,"name":"a","structure":{"name":"a"}},
            {"id":5,"name":"b","structure":{"name":"b"}},
            {"id":5,"name":"c","structure":{"name":"c"}}
        ]}"#).unwrap();
        let LoadOutcome::Loaded(f) = TemplatesFile::load(&path) else { panic!("expected loaded") };
        let ids: Vec<u32> = f.templates.iter().map(|t| t.id).collect();
        assert_eq!(ids, vec![1, 5, 6]);
        assert_eq!(f.next_id, 7);
        // the schema's defaults hold: omitted kind is a folder and omitted children are empty
        assert_eq!(f.templates[0].structure.kind, NodeKind::Folder);
        assert!(f.templates[0].structure.children.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }
}
