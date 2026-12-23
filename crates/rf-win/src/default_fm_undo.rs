//! The undoing half of the default file manager (`default_fm`): the keys it writes and `disable`, which takes them away again. Its
//! own file, with nothing but the registry crate, so that the Store edition's launcher (crates/rf-launcher, `rustyfiles-open`) can
//! compile it in and undo the registration after the package is gone: an MSIX uninstall runs none of our code, and a folder verb
//! left pointing at a removed program leaves Windows unable to open any folder (notes/design/2026-12-16-store-uninstall-safety.md).

use windows_registry::CURRENT_USER;

pub const CLASSES: &str = r"Software\Classes";
pub const WIN_E_CLSID: &str = r"CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}";
/// The Recycle Bin and This PC classes. Their desktop icons run the open verb (issue 2577).
pub const RECYCLE_BIN_CLSID: &str = r"CLSID\{645FF040-5081-101B-9F08-00AA002F954E}";
pub const THIS_PC_CLSID: &str = r"CLSID\{20D04FE0-3AEA-1069-A2D8-08002B30309D}";
/// Shell classes whose open verb points at rustyfiles with a fixed shell name. The app maps
/// each name to its own view.
pub const SHELL_CLASS_VERBS: [(&str, &str); 2] = [
    (RECYCLE_BIN_CLSID, "shell:RecycleBinFolder"),
    (THIS_PC_CLSID, "shell:MyComputerFolder"),
];
/// zip (CompressedFolder) and 7z, rar, tar, gz… (ArchiveFolder): their `open` verbs. Earlier
/// versions pointed these at rustyfiles; no more: "Open with" then merged Windows' own handler
/// ("File Explorer") with ours into one entry with Explorer's name. Ours are removed.
pub const ARCHIVE_VERBS: [&str; 2] = [r"CompressedFolder\shell\open", r"ArchiveFolder\shell\open"];

/// Archive types rustyfiles browses, offered in Windows' Default apps and "Open with". Which
/// app opens them is the user's choice (Windows keeps it signed; no program may set it).
/// (Windows types a file by its last extension: a `.tar.gz` is a `.gz` to it.)
pub const ARCHIVE_EXTS: [&str; 13] = [".zip", ".7z", ".rar", ".tar", ".tgz", ".txz", ".tzst", ".tbz2", ".tbz", ".gz", ".bz2", ".xz", ".zst"];
pub const PROGID: &str = "rustyfiles.Archive";
/// Name under RegisteredApplications (`ms-settings:defaultapps?registeredAppUser=rustyfiles`).
pub const APP_NAME: &str = "rustyfiles";

/// `Software` for `Software\Classes` (tests use a scratch root).
pub fn software_root(classes_root: &str) -> &str {
    classes_root.strip_suffix(r"\Classes").unwrap_or(classes_root)
}

pub fn unregister_app(classes_root: &str) {
    let Ok(base) = CURRENT_USER.create(classes_root) else { return };
    let _ = base.remove_tree(PROGID);
    for e in ARCHIVE_EXTS {
        // (`open` is read-only in windows-registry, so removing a value through it failed silently: issue 2194)
        if let Ok(k) = base.options().read().write().open(format!(r"{e}\OpenWithProgids")) {
            let _ = k.remove_value(PROGID);
        }
    }
    let root = software_root(classes_root);
    let _ = CURRENT_USER.remove_tree(format!(r"{root}\rustyfiles\Capabilities"));
    if let Ok(k) = CURRENT_USER.options().read().write().open(format!(r"{root}\RegisteredApplications")) {
        let _ = k.remove_value(APP_NAME);
    }
}

pub fn verb_command(classes_root: &str, verb: &str) -> Option<String> {
    CURRENT_USER.open(format!(r"{classes_root}\{verb}\command")).and_then(|k| k.get_string("")).ok()
}

pub fn ours(classes_root: &str, verb: &str) -> bool {
    verb_command(classes_root, verb).and_then(|v| program_of(&v)).is_some_and(|exe| {
        exe.file_name().is_some_and(|name| name.eq_ignore_ascii_case("rustyfiles.exe") || name.eq_ignore_ascii_case("rustyfiles-open.exe"))
            || std::env::current_exe().is_ok_and(|me| me == exe)
    })
}

/// Our old archive verb overrides go (another app's own ones stay).
pub fn remove_archive_verbs(classes_root: &str) -> bool {
    let Ok(base) = CURRENT_USER.create(classes_root) else { return false };
    let mut removed = false;
    for v in ARCHIVE_VERBS {
        if ours(classes_root, v) {
            removed |= base.remove_tree(v).is_ok();
        }
    }
    removed
}

/// The classes another program's handler is looked for in, and what the backup calls each one's two values. `Directory` is a
/// folder on a disk; `Drive` is a drive itself, and a program that registers for folders registers for it too (Discord, 2026-12-18:
/// File Pilot's `Drive\shell\open` stayed after `Directory` had been taken over (`default_fm::take_over_folders`), so `D:` and the folders programs open through it
/// still went to an exe that was gone).
pub const HANDLER_CLASSES: [(&str, &str, &str, &str); 2] =
    [("Directory", "ShellDefault", "OpenCommand", "Saved"), ("Drive", "DriveShellDefault", "DriveOpenCommand", "DriveSaved")];

/// Where the other handler's values are kept while ours stand in their place (see [`take_over_folders`]).
pub fn backup_key(classes_root: &str) -> String {
    format!(r"{}\rustyfiles\FolderHandlerBackup", software_root(classes_root))
}

/// The program a command line starts: the quoted first part, or up to the first space; `%VARIABLES%` in it are expanded.
pub fn program_of(command: &str) -> Option<std::path::PathBuf> {
    let c = command.trim();
    let p = match c.strip_prefix('"') {
        Some(rest) => rest.split('"').next()?,
        None => c.split(' ').next()?,
    };
    (!p.is_empty()).then(|| expand_vars(p).into())
}

/// `%NAME%` replaced by the environment variable's value; a name with no value is left as it is. Std only (see the module).
fn expand_vars(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(start) = rest.find('%') {
        let Some(len) = rest[start + 1..].find('%') else { break };
        let name = &rest[start + 1..start + 1 + len];
        out.push_str(&rest[..start]);
        match std::env::var(name) {
            Ok(v) if !name.is_empty() => out.push_str(&v),
            _ => out.push_str(&rest[start..start + len + 2]),
        }
        rest = &rest[start + len + 2..];
    }
    out.push_str(rest);
    out
}

/// Whether the program a saved folder command starts is still there. A command whose program is not a full path (`explorer.exe`)
/// cannot be told and counts as there.
pub fn command_still_works(command: &str) -> bool {
    match program_of(command) {
        Some(p) if p.is_absolute() => p.exists(),
        Some(_) => true,
        None => false,
    }
}

/// Puts back what [`take_over_folders`] replaced (nothing when it never ran).
///
/// Only a handler whose program is still on the disk is put back. The other file manager is often uninstalled while ours stands in
/// its place, and its values put back then made Windows start a program that is gone for every folder: Explorer's windows failed
/// and the user had to edit the registry (issue 4454). With the program gone, our values go and Windows' own folder handling takes
/// over, as when there was nothing to give back.
pub fn give_back_folders(classes_root: &str) -> windows_registry::Result<()> {
    let Ok(backup) = CURRENT_USER.open(backup_key(classes_root)) else { return Ok(()) };
    let base = CURRENT_USER.create(classes_root)?;
    // (each class that was taken over, `Directory` and `Drive`: see `HANDLER_CLASSES`)
    for (class, default_name, open_name, saved_name) in HANDLER_CLASSES {
        if backup.get_string(saved_name).is_err() || !ours(classes_root, &format!(r"{class}\shell\open")) {
            continue;
        }
        let (mut default, mut open) = (backup.get_string(default_name).unwrap_or_default(), backup.get_string(open_name).unwrap_or_default());
        if !open.is_empty() && !command_still_works(&open) {
            // (the default verb was that program's choice too: Windows' own takes over with it)
            (default, open) = (String::new(), String::new());
        }
        // A later choice of file manager must survive turning ours off (issue 5543).
        let auto = if class == "Directory" { backup.get_string("AutoDirectory").ok() } else { None };
        if auto.as_ref().is_some_and(|saved| verb_command(classes_root, r"Directory\shell\open").as_ref() != Some(saved)) {
            continue;
        }
        let shell = base.create(format!(r"{class}\shell"))?;
        if shell.get_string("").is_ok_and(|v| v == "open") {
            if default.is_empty() { shell.remove_value("")?; } else { shell.set_string("", &default)?; }
        }
        if open.is_empty() {
            restore_command(&base, classes_root, &format!(r"{class}\shell\open"))?;
        } else {
            let k = base.create(format!(r"{class}\shell\open\command"))?;
            if k.get_string("DelegateExecute").is_ok_and(|v| v.is_empty()) {
                k.remove_value("DelegateExecute")?;
            }
            k.set_string("", &open)?;
        }
    }
    CURRENT_USER.remove_tree(backup_key(classes_root))
}

/// Removes our overrides (the system defaults under HKLM take over again), and gives another program's folder handler back when we
/// had taken its place.
pub fn disable(classes_root: &str) -> anyhow::Result<()> {
    let base = CURRENT_USER.create(classes_root)?;
    for verb in managed_verbs() {
        if ours(classes_root, &verb) {
            restore_command(&base, classes_root, &verb)?;
        }
    }
    let _ = CURRENT_USER.remove_tree(saved_commands(classes_root));
    give_back_folders(classes_root)?;
    // An older or incomplete install may no longer have the Directory/Drive backup.
    for (class, ..) in HANDLER_CLASSES {
        let verb = format!(r"{class}\shell\open");
        if ours(classes_root, &verb) { restore_command(&base, classes_root, &verb)?; }
    }
    remove_archive_verbs(classes_root);
    unregister_app(classes_root);
    Ok(())
}

fn managed_verbs() -> Vec<String> {
    let mut verbs = vec![r"Folder\shell\open".into(), r"Folder\shell\explore".into(), format!(r"{WIN_E_CLSID}\shell\opennewwindow")];
    verbs.extend(SHELL_CLASS_VERBS.iter().map(|(id, _)| format!(r"{id}\shell\open")));
    verbs
}

fn saved_commands(root: &str) -> String {
    format!(r"{}\rustyfiles\PreviousCommands", software_root(root))
}

// Discussion 5118: an update re-registers the same verbs. Keep the original command across updates.
pub fn save_commands(root: &str) -> windows_registry::Result<()> {
    for verb in managed_verbs() {
        if ours(root, &verb) { continue; }
        let saved = format!(r"{}\{verb}", saved_commands(root));
        if CURRENT_USER.open(&saved).is_ok() { CURRENT_USER.remove_tree(&saved)?; }
        if let Ok(key) = CURRENT_USER.open(format!(r"{root}\{verb}\command")) {
            let backup = CURRENT_USER.create(&saved)?;
            for name in ["", "DelegateExecute"] {
                if let Ok(value) = key.get_value(name) { backup.set_value(name, &value)?; }
            }
        }
    }
    Ok(())
}

fn restore_command(base: &windows_registry::Key, root: &str, verb: &str) -> windows_registry::Result<()> {
    let path = format!(r"{verb}\command");
    let key = base.options().read().write().open(&path)?;
    let saved = CURRENT_USER.open(format!(r"{}\{verb}", saved_commands(root))).ok()
        .filter(|k| k.get_string("").map_or(true, |s| s.is_empty() || command_still_works(&s)));
    for name in ["DelegateExecute", ""] {
        if !name.is_empty() && !key.get_string(name).is_ok_and(|s| s.is_empty()) { continue; }
        if let Some(value) = saved.as_ref().and_then(|k| k.get_value(name).ok()) {
            key.set_value(name, &value)?;
        } else {
            key.remove_value(name)?;
        }
    }
    if key.values()?.next().is_none() && key.keys()?.next().is_none() {
        base.remove_tree(&path)?;
        let parent = base.open(verb)?;
        if parent.values()?.next().is_none() && parent.keys()?.next().is_none() { base.remove_tree(verb)?; }
    }
    Ok(())
}

pub fn is_enabled(classes_root: &str) -> bool {
    ours(classes_root, r"Folder\shell\open")
}
