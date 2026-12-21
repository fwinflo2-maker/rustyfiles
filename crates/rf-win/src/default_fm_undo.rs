//! The undoing half of the default file manager (`default_fm`): the keys it writes and `disable`, which takes them away again. Its
//! own file, with nothing but the registry crate, so that the Store edition's launcher (crates/rf-launcher, `rustyfiles-open`) can
//! compile it in and undo the registration after the package is gone: an MSIX uninstall runs none of our code, and a folder verb
//! left pointing at a removed program leaves Windows unable to open any folder (notes/design/2026-12-16-store-uninstall-safety.md).

use windows_registry::{CURRENT_USER, Key};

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

const ERROR_FILE_NOT_FOUND_HR: i32 = 0x8007_0002u32 as i32;

pub fn is_not_found(err: &windows::core::Error) -> bool {
    err.code().0 == ERROR_FILE_NOT_FOUND_HR
}

pub fn value_type_tag(ty: windows_registry::Type) -> &'static str {
    if matches!(ty, windows_registry::Type::ExpandString) { "REG_EXPAND_SZ" } else { "REG_SZ" }
}

pub fn read_typed_string(key: &Key, name: &str) -> anyhow::Result<Option<(String, &'static str)>> {
    match key.get_value(name) {
        Ok(raw) => {
            let ty = value_type_tag(raw.ty());
            let s = key.get_string(name)?;
            Ok(Some((s, ty)))
        }
        Err(e) if is_not_found(&e) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

pub fn set_typed_string(key: &Key, name: &str, value: &str, ty: &str) -> anyhow::Result<()> {
    if ty == "REG_EXPAND_SZ" {
        key.set_expand_string(name, value)?;
    } else {
        key.set_string(name, value)?;
    }
    Ok(())
}

pub fn key_is_empty(path: &str) -> bool {
    let Ok(k) = CURRENT_USER.open(path) else { return false };
    let no_subkeys = k.keys().map(|mut it| it.next().is_none()).unwrap_or(false);
    let no_values = k.values().map(|mut it| it.next().is_none()).unwrap_or(false);
    no_subkeys && no_values
}

/// `Software` for `Software\Classes` (tests use a scratch root).
pub fn software_root(classes_root: &str) -> &str {
    classes_root.strip_suffix(r"\Classes").unwrap_or(classes_root)
}

/// Where pre-existing `Folder`/`Win+E`/shell-class verb values are preserved while rustyfiles is enabled.
pub fn default_fm_backup_key(classes_root: &str) -> String {
    format!(r"{}\rustyfiles\DefaultFmBackup", software_root(classes_root))
}

/// Whether `path` names a rustyfiles executable (`rustyfiles.exe` or `rustyfiles-*.exe`, not merely a folder containing the word).
pub fn is_our_exe_path(path: &std::path::Path) -> bool {
    path.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
        let low = n.to_ascii_lowercase();
        (low == "rustyfiles.exe" || low.starts_with("rustyfiles-")) && low.ends_with(".exe")
    })
}

/// Whether `command` launches a rustyfiles executable.
pub fn is_our_command(command: &str) -> bool {
    program_of(command).is_some_and(|p| is_our_exe_path(&p))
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
    // Only remove Capabilities; sibling backup keys (ShellSwitchBackup, DialogRegBackup, FolderHandlerBackup, DefaultFmBackup) must survive!
    let _ = CURRENT_USER.remove_tree(format!(r"{root}\rustyfiles\Capabilities"));
    let rf_root = format!(r"{root}\rustyfiles");
    if key_is_empty(&rf_root) {
        let _ = CURRENT_USER.remove_tree(&rf_root);
    }
    if let Ok(k) = CURRENT_USER.options().read().write().open(format!(r"{root}\RegisteredApplications")) {
        let _ = k.remove_value(APP_NAME);
    }
}

pub fn verb_command(classes_root: &str, verb: &str) -> Option<String> {
    CURRENT_USER.open(format!(r"{classes_root}\{verb}\command")).and_then(|k| k.get_string("")).ok()
}

pub fn ours(classes_root: &str, verb: &str) -> bool {
    verb_command(classes_root, verb).is_some_and(|v| is_our_command(&v))
}

/// Whether ANY default file manager entry of ours is present (even if `Folder\shell\open` itself was removed or overwritten).
pub fn any_ours(classes_root: &str) -> bool {
    if ours(classes_root, r"Folder\shell\open")
        || ours(classes_root, r"Folder\shell\explore")
        || ours(classes_root, &format!(r"{WIN_E_CLSID}\shell\opennewwindow"))
        || SHELL_CLASS_VERBS.iter().any(|(clsid, _)| ours(classes_root, &format!(r"{clsid}\shell\open")))
        || HANDLER_CLASSES.iter().any(|(class, ..)| ours(classes_root, &format!(r"{class}\shell\open")))
        || ARCHIVE_VERBS.iter().any(|v| ours(classes_root, v))
        || CURRENT_USER.open(format!(r"{classes_root}\{PROGID}")).is_ok()
        || CURRENT_USER.open(backup_key(classes_root)).is_ok()
        || CURRENT_USER.open(default_fm_backup_key(classes_root)).is_ok()
    {
        return true;
    }
    let root = software_root(classes_root);
    CURRENT_USER.open(format!(r"{root}\RegisteredApplications")).and_then(|k| k.get_string(APP_NAME)).is_ok()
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

/// Saves the current non-ours state of `verb_sub\command` under `DefaultFmBackup\<verb_id>` before overwriting it.
/// Never overwrites an existing backup so re-enabling cannot replace the original third-party values with ours.
pub fn backup_verb_if_needed(classes_root: &str, verb_id: &str, verb_sub: &str) -> anyhow::Result<()> {
    let sub_backup_path = format!(r"{}\{verb_id}", default_fm_backup_key(classes_root));
    if CURRENT_USER.open(&sub_backup_path).and_then(|k| k.get_string("Saved")).is_ok() {
        return Ok(());
    }
    let cmd_path = format!(r"{classes_root}\{verb_sub}\command");
    let existing = match CURRENT_USER.open(&cmd_path) {
        Ok(k) => Some(k),
        Err(e) if is_not_found(&e) => None,
        Err(e) => return Err(e.into()),
    };
    let backup = CURRENT_USER.create(&sub_backup_path)?;
    if let Some(k) = existing {
        let cmd = read_typed_string(&k, "")?;
        let del = read_typed_string(&k, "DelegateExecute")?;
        if let Some((c, c_ty)) = cmd {
            if !is_our_command(&c) {
                backup.set_string("Present", "1")?;
                backup.set_string("Command", &c)?;
                backup.set_string("CommandType", c_ty)?;
                match del {
                    Some((d, d_ty)) => {
                        backup.set_string("DelegatePresent", "1")?;
                        backup.set_string("DelegateValue", &d)?;
                        backup.set_string("DelegateType", d_ty)?;
                    }
                    None => {
                        backup.set_string("DelegatePresent", "0")?;
                    }
                }
                backup.set_string("Saved", "1")?;
                return Ok(());
            }
        }
    }
    backup.set_string("Present", "0")?;
    backup.set_string("Saved", "1")?;
    Ok(())
}

/// Restores a previously backed-up verb or removes ours; leaves any foreign/newer user command untouched.
fn restore_or_remove_verb(base: &Key, classes_root: &str, verb_id: &str, verb_sub: &str) -> anyhow::Result<()> {
    let sub_backup_path = format!(r"{}\{verb_id}", default_fm_backup_key(classes_root));
    if !ours(classes_root, verb_sub) {
        // Either missing or replaced by another program after us: never clobber a newer user choice.
        return Ok(());
    }
    let restored = if let Ok(backup) = CURRENT_USER.open(&sub_backup_path)
        && backup.get_string("Saved").is_ok()
        && backup.get_string("Present").as_deref() == Ok("1")
    {
        let prev_cmd = backup.get_string("Command").unwrap_or_default();
        let prev_ty = backup.get_string("CommandType").unwrap_or_else(|_| "REG_SZ".into());
        if !prev_cmd.is_empty() && command_still_works(&prev_cmd) {
            let k = base.create(format!(r"{verb_sub}\command"))?;
            set_typed_string(&k, "", &prev_cmd, &prev_ty)?;
            if backup.get_string("DelegatePresent").as_deref() == Ok("1") {
                let d_val = backup.get_string("DelegateValue").unwrap_or_default();
                let d_ty = backup.get_string("DelegateType").unwrap_or_else(|_| "REG_SZ".into());
                set_typed_string(&k, "DelegateExecute", &d_val, &d_ty)?;
            } else {
                match k.remove_value("DelegateExecute") {
                    Ok(()) => {}
                    Err(e) if is_not_found(&e) => {}
                    Err(e) => return Err(e.into()),
                }
            }
            true
        } else {
            false
        }
    } else {
        false
    };
    if !restored {
        match base.remove_tree(verb_sub) {
            Ok(()) => {}
            Err(e) if is_not_found(&e) => {}
            Err(e) => return Err(e.into()),
        }
    }
    // Remove per-verb backup only after restore/removal succeeded.
    let _ = CURRENT_USER.remove_tree(&sub_backup_path);
    Ok(())
}

/// Puts back what [`take_over_folders`] replaced (nothing when it never ran).
///
/// Only a handler whose program is still on the disk is put back. The other file manager is often uninstalled while ours stands in
/// its place, and its values put back then made Windows start a program that is gone for every folder: Explorer's windows failed
/// and the user had to edit the registry (issue 4454). With the program gone, our values go and Windows' own folder handling takes
/// over, as when there was nothing to give back.
///
/// Preserves newer third-party changes (will not overwrite a non-ours command), restores exact value types and `DelegateExecute`,
/// and keeps the backup intact if any restore operation fails.
pub fn give_back_folders(classes_root: &str) -> anyhow::Result<()> {
    let backup = match CURRENT_USER.open(backup_key(classes_root)) {
        Ok(k) => k,
        Err(e) if is_not_found(&e) => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    let base = CURRENT_USER.create(classes_root)?;
    let mut errors = Vec::new();
    // (each class that was taken over, `Directory` and `Drive`: see `HANDLER_CLASSES`)
    for (class, default_name, open_name, saved_name) in HANDLER_CLASSES {
        if backup.get_string(saved_name).is_err() {
            continue;
        }
        // If another program took over `class\shell\open` after us, do not clobber the user's newer choice.
        let open_verb = format!(r"{class}\shell\open");
        if let Some(current) = verb_command(classes_root, &open_verb)
            && !current.trim().is_empty()
            && !is_our_command(&current)
        {
            continue;
        }
        let default_ty_name = format!("{default_name}Type");
        let open_ty_name = format!("{open_name}Type");
        let del_present_name = format!("{open_name}DelegatePresent");
        let del_val_name = format!("{open_name}DelegateValue");
        let del_ty_name = format!("{open_name}DelegateType");

        let (mut default, mut open) = (backup.get_string(default_name).unwrap_or_default(), backup.get_string(open_name).unwrap_or_default());
        let default_ty = backup.get_string(&default_ty_name).unwrap_or_else(|_| "REG_SZ".into());
        let open_ty = backup.get_string(&open_ty_name).unwrap_or_else(|_| "REG_SZ".into());
        let del_present = backup.get_string(&del_present_name).as_deref() == Ok("1");
        let del_val = backup.get_string(&del_val_name).unwrap_or_default();
        let del_ty = backup.get_string(&del_ty_name).unwrap_or_else(|_| "REG_SZ".into());

        if !open.is_empty() && !command_still_works(&open) {
            // (the default verb was that program's choice too: Windows' own takes over with it)
            (default, open) = (String::new(), String::new());
        }
        let step_res: anyhow::Result<()> = (|| {
            if open.is_empty() {
                match base.remove_tree(&open_verb) {
                    Ok(()) => {}
                    Err(e) if is_not_found(&e) => {}
                    Err(e) => return Err(e.into()),
                }
            } else {
                let k = base.create(format!(r"{open_verb}\command"))?;
                set_typed_string(&k, "", &open, &open_ty)?;
                if del_present {
                    set_typed_string(&k, "DelegateExecute", &del_val, &del_ty)?;
                } else {
                    match k.remove_value("DelegateExecute") {
                        Ok(()) => {}
                        Err(e) if is_not_found(&e) => {}
                        Err(e) => return Err(e.into()),
                    }
                }
            }
            let shell = base.create(format!(r"{class}\shell"))?;
            if default.is_empty() {
                match shell.remove_value("") {
                    Ok(()) => {}
                    Err(e) if is_not_found(&e) => {}
                    Err(e) => return Err(e.into()),
                }
            } else {
                set_typed_string(&shell, "", &default, &default_ty)?;
            }
            Ok(())
        })();
        if let Err(e) = step_res {
            errors.push(format!("{class}: {e:#}"));
        }
    }
    drop(backup);
    if !errors.is_empty() {
        anyhow::bail!("failed to restore folder handler backup (backup kept): {}", errors.join("; "));
    }
    let _ = CURRENT_USER.remove_tree(backup_key(classes_root));
    Ok(())
}

/// Removes ONLY our overrides (the system defaults under HKLM or previously backed-up handlers take over again), and gives
/// another program's folder handler back when we had taken its place. Never deletes third-party handlers or backups on error.
pub fn disable(classes_root: &str) -> anyhow::Result<()> {
    let base = CURRENT_USER.create(classes_root)?;
    let mut errors = Vec::new();
    for (id, sub) in [
        ("FolderOpen", r"Folder\shell\open"),
        ("FolderExplore", r"Folder\shell\explore"),
    ] {
        if let Err(e) = restore_or_remove_verb(&base, classes_root, id, sub) {
            errors.push(format!("{sub}: {e:#}"));
        }
    }
    let win_e_verb = format!(r"{WIN_E_CLSID}\shell\opennewwindow");
    if let Err(e) = restore_or_remove_verb(&base, classes_root, "WinE", &win_e_verb) {
        errors.push(format!("{win_e_verb}: {e:#}"));
    } else {
        // Clean up empty parent keys under WIN_E_CLSID only if nothing else lives there.
        let win_e_shell = format!(r"{classes_root}\{WIN_E_CLSID}\shell");
        if key_is_empty(&win_e_shell) {
            let _ = CURRENT_USER.remove_tree(&win_e_shell);
        }
        let win_e_full = format!(r"{classes_root}\{WIN_E_CLSID}");
        if key_is_empty(&win_e_full) {
            let _ = CURRENT_USER.remove_tree(&win_e_full);
        }
    }
    // Only our open verbs go. The rest of each class may hold a choice of the user.
    for (i, (clsid, _)) in SHELL_CLASS_VERBS.iter().enumerate() {
        let sub = format!(r"{clsid}\shell\open");
        if let Err(e) = restore_or_remove_verb(&base, classes_root, &format!("ShellClass{i}"), &sub) {
            errors.push(format!("{sub}: {e:#}"));
        }
    }
    if let Err(e) = give_back_folders(classes_root) {
        errors.push(format!("{e:#}"));
    }
    remove_archive_verbs(classes_root);
    if errors.is_empty() && key_is_empty(&default_fm_backup_key(classes_root)) {
        let _ = CURRENT_USER.remove_tree(default_fm_backup_key(classes_root));
    }
    unregister_app(classes_root);
    if !errors.is_empty() {
        anyhow::bail!("default file manager disable incomplete: {}", errors.join("; "));
    }
    Ok(())
}

pub fn is_enabled(classes_root: &str) -> bool {
    ours(classes_root, r"Folder\shell\open")
}
