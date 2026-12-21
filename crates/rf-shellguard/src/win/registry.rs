//! The real registry side. The guard reads the Shell value and, in the fall-back, verifies ownership
//! before restoring any backed-up prior shell or deleting our value. During emergency fallbacks and
//! `--recover`, it also independently restores rustyfiles-owned folder/Win+E and Open/Save COM dialog
//! registrations without requiring `rustyfiles.exe`.

use std::path::Path;

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_EXPAND_SZ, REG_OPTION_NON_VOLATILE, REG_SZ, REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW, RegDeleteTreeW,
    RegDeleteValueW, RegOpenKeyExW, RegQueryInfoKeyW, RegQueryValueExW, RegSetValueExW,
};
use windows::core::PCWSTR;

use super::wide;
use crate::sys::Registry;
use crate::winro;

const WINLOGON: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Winlogon";
const SHELL_BACKUP: &str = r"Software\rustyfiles\ShellSwitchBackup";
const CLASSES: &str = r"Software\Classes";
const GUARD_FILE: &str = "rustyfiles-shellguard.exe";
const DIALOG_DLL: &str = "rustyfiles_dialog.dll";
const WIN_E_CLSID: &str = r"CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}";
const RECYCLE_BIN_CLSID: &str = r"CLSID\{645FF040-5081-101B-9F08-00AA002F954E}";
const THIS_PC_CLSID: &str = r"CLSID\{20D04FE0-3AEA-1069-A2D8-08002B30309D}";
const DIALOG_CLSIDS: [&str; 2] = ["{DC1C5A9C-E88A-4dde-A5A1-60F82A20AEF7}", "{C0B4E2F3-BA21-4773-8DBA-335EC946EB8B}"];
const ARCHIVE_VERBS: [&str; 2] = [r"CompressedFolder\shell\open", r"ArchiveFolder\shell\open"];
const ARCHIVE_EXTS: [&str; 13] = [".zip", ".7z", ".rar", ".tar", ".tgz", ".txz", ".tzst", ".tbz2", ".tbz", ".gz", ".bz2", ".xz", ".zst"];
const PROGID: &str = "rustyfiles.Archive";
const APP_NAME: &str = "rustyfiles";

pub struct RealRegistry;

fn program_of(command: &str) -> Option<String> {
    let c = command.trim();
    let p = match c.strip_prefix('"') {
        Some(rest) => rest.split('"').next()?,
        None => c.split_whitespace().next()?,
    };
    (!p.is_empty()).then(|| expand_vars(p))
}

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

fn command_still_works(command: &str) -> bool {
    match program_of(command) {
        Some(p) => {
            let path = Path::new(&p);
            if path.is_absolute() { path.exists() } else { true }
        }
        None => false,
    }
}

/// Exact executable-name ownership check for `Winlogon\Shell`: only `rustyfiles-shellguard.exe` is ours.
pub fn is_our_shell_value(value: &str) -> bool {
    program_of(value)
        .and_then(|p| Path::new(&p).file_name().map(|n| n.to_string_lossy().into_owned()))
        .is_some_and(|n| n.eq_ignore_ascii_case(GUARD_FILE))
}

/// Exact executable-name ownership check for folder/Win+E commands.
pub fn is_our_exe_command(command: &str) -> bool {
    program_of(command)
        .and_then(|p| Path::new(&p).file_name().map(|n| n.to_string_lossy().into_owned()))
        .is_some_and(|n| {
            let low = n.to_ascii_lowercase();
            (low == "rustyfiles.exe" || low.starts_with("rustyfiles-")) && low.ends_with(".exe")
        })
}

/// Exact file-name ownership check for COM dialog `InprocServer32`.
pub fn is_our_dialog_dll(path: &str) -> bool {
    let clean = path.trim().trim_matches('"');
    Path::new(clean).file_name().and_then(|n| n.to_str()).is_some_and(|n| n.eq_ignore_ascii_case(DIALOG_DLL))
}

fn read_reg_string(sub: &str, name: &str) -> Result<Option<(String, REG_VALUE_TYPE)>, String> {
    let sub_w = wide(sub);
    let name_w = wide(name);
    let mut key = HKEY::default();
    let opened = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub_w.as_ptr()), None, KEY_QUERY_VALUE, &mut key) };
    if opened == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if opened != ERROR_SUCCESS {
        return Err(format!("opening {sub} failed ({})", opened.0));
    }
    let mut ty = REG_VALUE_TYPE::default();
    let mut size = 0u32;
    let probe = unsafe { RegQueryValueExW(key, PCWSTR(name_w.as_ptr()), None, Some(&mut ty), None, Some(&mut size)) };
    let res = if probe == ERROR_FILE_NOT_FOUND {
        Ok(None)
    } else if probe != ERROR_SUCCESS {
        Err(format!("reading {sub}\\{name} failed ({})", probe.0))
    } else if ty != REG_SZ && ty != REG_EXPAND_SZ {
        Ok(None)
    } else if size > 64 * 1024 {
        Err(format!("{sub}\\{name} is unreasonably large"))
    } else {
        let mut buf = vec![0u8; size as usize];
        let mut got = size;
        let r = unsafe { RegQueryValueExW(key, PCWSTR(name_w.as_ptr()), None, Some(&mut ty), Some(buf.as_mut_ptr()), Some(&mut got)) };
        if r != ERROR_SUCCESS {
            Err(format!("reading {sub}\\{name} failed ({})", r.0))
        } else {
            buf.truncate(got as usize);
            let units: Vec<u16> = buf.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
            Ok(Some((String::from_utf16_lossy(&units[..end]), ty)))
        }
    };
    unsafe {
        let _ = RegCloseKey(key);
    }
    res
}

fn write_reg_string(sub: &str, name: &str, value: &str, ty_tag: &str) -> Result<(), String> {
    let sub_w = wide(sub);
    let name_w = wide(name);
    let val_w = wide(value);
    let mut key = HKEY::default();
    let created = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sub_w.as_ptr()),
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE | KEY_QUERY_VALUE,
            None,
            &mut key,
            None,
        )
    };
    if created != ERROR_SUCCESS {
        return Err(format!("creating {sub} failed ({})", created.0));
    }
    let bytes: Vec<u8> = val_w.iter().flat_map(|u| u.to_le_bytes()).collect();
    let ty = if ty_tag == "REG_EXPAND_SZ" { REG_EXPAND_SZ } else { REG_SZ };
    let wrote = unsafe { RegSetValueExW(key, PCWSTR(name_w.as_ptr()), None, ty, Some(&bytes)) };
    unsafe {
        let _ = RegCloseKey(key);
    }
    if wrote != ERROR_SUCCESS {
        return Err(format!("writing {sub}\\{name} failed ({})", wrote.0));
    }
    Ok(())
}

fn delete_reg_value(sub: &str, name: &str) -> Result<bool, String> {
    let sub_w = wide(sub);
    let name_w = wide(name);
    let mut key = HKEY::default();
    let opened = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub_w.as_ptr()), None, KEY_SET_VALUE, &mut key) };
    if opened == ERROR_FILE_NOT_FOUND {
        return Ok(false);
    }
    if opened != ERROR_SUCCESS {
        return Err(format!("opening {sub} failed ({})", opened.0));
    }
    let deleted = unsafe { RegDeleteValueW(key, PCWSTR(name_w.as_ptr())) };
    unsafe {
        let _ = RegCloseKey(key);
    }
    if deleted == ERROR_SUCCESS {
        Ok(true)
    } else if deleted == ERROR_FILE_NOT_FOUND {
        Ok(false)
    } else {
        Err(format!("deleting {sub}\\{name} failed ({})", deleted.0))
    }
}

fn delete_reg_tree(sub: &str) -> Result<bool, String> {
    let sub_w = wide(sub);
    let r = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(sub_w.as_ptr())) };
    if r == ERROR_SUCCESS {
        Ok(true)
    } else if r == ERROR_FILE_NOT_FOUND {
        Ok(false)
    } else {
        Err(format!("removing {sub} failed ({})", r.0))
    }
}

fn key_is_empty(sub: &str) -> bool {
    let sub_w = wide(sub);
    let mut key = HKEY::default();
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub_w.as_ptr()), None, KEY_QUERY_VALUE, &mut key) } != ERROR_SUCCESS {
        return false;
    }
    let mut subkeys = 0u32;
    let mut values = 0u32;
    let ok = unsafe { RegQueryInfoKeyW(key, None, None, None, Some(&mut subkeys), None, None, Some(&mut values), None, None, None, None) } == ERROR_SUCCESS;
    unsafe {
        let _ = RegCloseKey(key);
    }
    ok && subkeys == 0 && values == 0
}

fn software_root(classes_root: &str) -> &str {
    classes_root.strip_suffix(r"\Classes").unwrap_or(classes_root)
}

/// Re-reads `winlogon_key\Shell`, refuses to touch a foreign shell, restores any backed-up prior shell (with its
/// original `REG_SZ`/`REG_EXPAND_SZ` type) or deletes our value, and removes `backup_key` only after confirming success.
pub fn delete_shell_value_in(winlogon_key: &str, backup_key: &str) -> Result<bool, String> {
    let current = read_reg_string(winlogon_key, "Shell")?;
    let Some((val, _)) = current else {
        if read_reg_string(backup_key, "PrevPresent").ok().flatten().map(|(v, _)| v).as_deref() == Some("0") {
            let _ = delete_reg_tree(backup_key);
        }
        return Ok(false);
    };
    if !is_our_shell_value(&val) {
        // Another shell is set here (never ours, or user changed it after us): do not delete it.
        return Ok(false);
    }
    let has_prev = read_reg_string(backup_key, "Saved").ok().flatten().is_some()
        && read_reg_string(backup_key, "PrevPresent").ok().flatten().map(|(v, _)| v).as_deref() == Some("1");
    if has_prev {
        let prev_val = read_reg_string(backup_key, "PrevValue")?.map(|(v, _)| v).unwrap_or_default();
        let prev_ty = read_reg_string(backup_key, "PrevType")?.map(|(v, _)| v).unwrap_or_else(|| "REG_SZ".into());
        write_reg_string(winlogon_key, "Shell", &prev_val, &prev_ty)?;
        let verified = read_reg_string(winlogon_key, "Shell")?.map(|(v, _)| v);
        if verified.as_deref() != Some(prev_val.as_str()) {
            return Err("Shell restore verification failed".into());
        }
        let _ = delete_reg_tree(backup_key);
        Ok(true)
    } else {
        let deleted = delete_reg_value(winlogon_key, "Shell")?;
        if read_reg_string(winlogon_key, "Shell")?.is_some() {
            return Err("Shell value remained after deletion".into());
        }
        let _ = delete_reg_tree(backup_key);
        Ok(deleted)
    }
}

fn restore_verb_in(classes_root: &str, backup_root: &str, verb_id: &str, verb_sub: &str) -> Result<bool, String> {
    let cmd_key = format!(r"{classes_root}\{verb_sub}\command");
    let Some((cur, _)) = read_reg_string(&cmd_key, "")? else { return Ok(false) };
    if !is_our_exe_command(&cur) {
        return Ok(false);
    }
    let bpath = format!(r"{backup_root}\{verb_id}");
    let has_prev = read_reg_string(&bpath, "Saved").ok().flatten().is_some()
        && read_reg_string(&bpath, "Present").ok().flatten().map(|(v, _)| v).as_deref() == Some("1");
    let mut restored = false;
    if has_prev {
        let prev_cmd = read_reg_string(&bpath, "Command")?.map(|(v, _)| v).unwrap_or_default();
        let prev_ty = read_reg_string(&bpath, "CommandType")?.map(|(v, _)| v).unwrap_or_else(|| "REG_SZ".into());
        if !prev_cmd.is_empty() && command_still_works(&prev_cmd) {
            write_reg_string(&cmd_key, "", &prev_cmd, &prev_ty)?;
            if read_reg_string(&bpath, "DelegatePresent").ok().flatten().map(|(v, _)| v).as_deref() == Some("1") {
                let dv = read_reg_string(&bpath, "DelegateValue")?.map(|(v, _)| v).unwrap_or_default();
                let dt = read_reg_string(&bpath, "DelegateType")?.map(|(v, _)| v).unwrap_or_else(|| "REG_SZ".into());
                write_reg_string(&cmd_key, "DelegateExecute", &dv, &dt)?;
            } else {
                let _ = delete_reg_value(&cmd_key, "DelegateExecute")?;
            }
            restored = true;
        }
    }
    if !restored {
        delete_reg_tree(&format!(r"{classes_root}\{verb_sub}"))?;
    }
    let _ = delete_reg_tree(&bpath);
    Ok(true)
}

/// Independently undoes rustyfiles-owned folder/Win+E verbs, `Directory`/`Drive` folder takeovers, archive app
/// registrations, and Open/Save COM dialog registrations under `classes_root`. Foreign entries and newer user
/// changes are preserved, and backups are deleted only after confirmation.
pub fn restore_integrations_in(classes_root: &str) -> Result<bool, String> {
    let sw = software_root(classes_root);
    let dfm_backup = format!(r"{sw}\rustyfiles\DefaultFmBackup");
    let folder_backup = format!(r"{sw}\rustyfiles\FolderHandlerBackup");
    let dialog_backup = format!(r"{sw}\rustyfiles\DialogRegBackup");
    let mut changed = false;
    let mut errors = Vec::new();

    for (id, sub) in [
        ("FolderOpen", r"Folder\shell\open"),
        ("FolderExplore", r"Folder\shell\explore"),
        ("ShellClass0", &format!(r"{RECYCLE_BIN_CLSID}\shell\open")),
        ("ShellClass1", &format!(r"{THIS_PC_CLSID}\shell\open")),
    ] {
        match restore_verb_in(classes_root, &dfm_backup, id, sub) {
            Ok(c) => changed |= c,
            Err(e) => errors.push(e),
        }
    }
    let win_e_verb = format!(r"{WIN_E_CLSID}\shell\opennewwindow");
    match restore_verb_in(classes_root, &dfm_backup, "WinE", &win_e_verb) {
        Ok(c) => {
            changed |= c;
            let win_e_shell = format!(r"{classes_root}\{WIN_E_CLSID}\shell");
            if key_is_empty(&win_e_shell) {
                let _ = delete_reg_tree(&win_e_shell);
            }
            let win_e_full = format!(r"{classes_root}\{WIN_E_CLSID}");
            if key_is_empty(&win_e_full) {
                let _ = delete_reg_tree(&win_e_full);
            }
        }
        Err(e) => errors.push(e),
    }

    // Directory / Drive takeovers.
    let mut folder_ok = true;
    let mut folder_had_backup = false;
    for (class, def_name, open_name, saved_name) in [
        ("Directory", "ShellDefault", "OpenCommand", "Saved"),
        ("Drive", "DriveShellDefault", "DriveOpenCommand", "DriveSaved"),
    ] {
        if read_reg_string(&folder_backup, saved_name).ok().flatten().is_none() {
            continue;
        }
        folder_had_backup = true;
        let open_cmd_key = format!(r"{classes_root}\{class}\shell\open\command");
        if let Ok(Some((cur, _))) = read_reg_string(&open_cmd_key, "")
            && !cur.trim().is_empty()
            && !is_our_exe_command(&cur)
        {
            continue;
        }
        let mut def = read_reg_string(&folder_backup, def_name).ok().flatten().map(|(v, _)| v).unwrap_or_default();
        let def_ty = read_reg_string(&folder_backup, &format!("{def_name}Type")).ok().flatten().map(|(v, _)| v).unwrap_or_else(|| "REG_SZ".into());
        let mut open = read_reg_string(&folder_backup, open_name).ok().flatten().map(|(v, _)| v).unwrap_or_default();
        let open_ty = read_reg_string(&folder_backup, &format!("{open_name}Type")).ok().flatten().map(|(v, _)| v).unwrap_or_else(|| "REG_SZ".into());
        let del_present = read_reg_string(&folder_backup, &format!("{open_name}DelegatePresent")).ok().flatten().map(|(v, _)| v).as_deref() == Some("1");
        let del_val = read_reg_string(&folder_backup, &format!("{open_name}DelegateValue")).ok().flatten().map(|(v, _)| v).unwrap_or_default();
        let del_ty = read_reg_string(&folder_backup, &format!("{open_name}DelegateType")).ok().flatten().map(|(v, _)| v).unwrap_or_else(|| "REG_SZ".into());
        if !open.is_empty() && !command_still_works(&open) {
            def.clear();
            open.clear();
        }
        let r: Result<(), String> = (|| {
            if open.is_empty() {
                delete_reg_tree(&format!(r"{classes_root}\{class}\shell\open"))?;
            } else {
                write_reg_string(&open_cmd_key, "", &open, &open_ty)?;
                if del_present {
                    write_reg_string(&open_cmd_key, "DelegateExecute", &del_val, &del_ty)?;
                } else {
                    let _ = delete_reg_value(&open_cmd_key, "DelegateExecute")?;
                }
            }
            let shell_key = format!(r"{classes_root}\{class}\shell");
            if def.is_empty() {
                let _ = delete_reg_value(&shell_key, "")?;
            } else {
                write_reg_string(&shell_key, "", &def, &def_ty)?;
            }
            Ok(())
        })();
        match r {
            Ok(()) => changed = true,
            Err(e) => {
                folder_ok = false;
                errors.push(e);
            }
        }
    }
    if folder_had_backup && folder_ok {
        let _ = delete_reg_tree(&folder_backup);
    }

    // Legacy archive verbs & archive ProgID/Capabilities.
    for v in ARCHIVE_VERBS {
        if let Ok(Some((cmd, _))) = read_reg_string(&format!(r"{classes_root}\{v}\command"), "")
            && is_our_exe_command(&cmd)
        {
            match delete_reg_tree(&format!(r"{classes_root}\{v}")) {
                Ok(c) => changed |= c,
                Err(e) => errors.push(e),
            }
        }
    }
    if let Ok(true) = delete_reg_tree(&format!(r"{classes_root}\{PROGID}")) {
        changed = true;
    }
    for ext in ARCHIVE_EXTS {
        if let Ok(true) = delete_reg_value(&format!(r"{classes_root}\{ext}\OpenWithProgids"), PROGID) {
            changed = true;
        }
    }
    let _ = delete_reg_tree(&format!(r"{sw}\rustyfiles\Capabilities"));
    let _ = delete_reg_value(&format!(r"{sw}\RegisteredApplications"), APP_NAME);

    // COM Open/Save dialogs.
    let mut dlg_ok = true;
    for clsid in DIALOG_CLSIDS {
        let spath = format!(r"{classes_root}\CLSID\{clsid}\InprocServer32");
        let cur = match read_reg_string(&spath, "") {
            Ok(v) => v,
            Err(e) => {
                dlg_ok = false;
                errors.push(e);
                continue;
            }
        };
        let Some((path, _)) = cur else { continue };
        if !is_our_dialog_dll(&path) {
            continue;
        }
        let bpath = format!(r"{dialog_backup}\{clsid}");
        let has_prev = read_reg_string(&bpath, "Saved").ok().flatten().is_some()
            && read_reg_string(&bpath, "Existed").ok().flatten().map(|(v, _)| v).as_deref() == Some("1");
        let r: Result<(), String> = (|| {
            let mut restored = false;
            if has_prev {
                let prev = read_reg_string(&bpath, "Default")?.map(|(v, _)| v).unwrap_or_default();
                let prev_ty = read_reg_string(&bpath, "DefaultType")?.map(|(v, _)| v).unwrap_or_else(|| "REG_SZ".into());
                let prev_path = Path::new(prev.trim().trim_matches('"'));
                if !prev.is_empty() && (!prev_path.is_absolute() || prev_path.exists()) {
                    write_reg_string(&spath, "", &prev, &prev_ty)?;
                    if read_reg_string(&bpath, "ThreadingPresent").ok().flatten().map(|(v, _)| v).as_deref() == Some("1") {
                        let tm = read_reg_string(&bpath, "ThreadingModel")?.map(|(v, _)| v).unwrap_or_default();
                        let tt = read_reg_string(&bpath, "ThreadingType")?.map(|(v, _)| v).unwrap_or_else(|| "REG_SZ".into());
                        write_reg_string(&spath, "ThreadingModel", &tm, &tt)?;
                    } else {
                        let _ = delete_reg_value(&spath, "ThreadingModel")?;
                    }
                    restored = true;
                }
            }
            if !restored {
                delete_reg_tree(&spath)?;
                let cpath = format!(r"{classes_root}\CLSID\{clsid}");
                if key_is_empty(&cpath) {
                    let _ = delete_reg_tree(&cpath);
                }
            }
            let _ = delete_reg_tree(&bpath);
            Ok(())
        })();
        match r {
            Ok(()) => changed = true,
            Err(e) => {
                dlg_ok = false;
                errors.push(e);
            }
        }
    }
    if dlg_ok && key_is_empty(&dialog_backup) {
        let _ = delete_reg_tree(&dialog_backup);
    }
    if errors.is_empty() && key_is_empty(&dfm_backup) {
        let _ = delete_reg_tree(&dfm_backup);
    }
    let rf_root = format!(r"{sw}\rustyfiles");
    if errors.is_empty() && key_is_empty(&rf_root) {
        let _ = delete_reg_tree(&rf_root);
    }
    if !errors.is_empty() {
        return Err(errors.join("; "));
    }
    Ok(changed)
}

impl Registry for RealRegistry {
    fn read_shell_value(&mut self) -> Result<Option<String>, String> {
        winro::read_shell_value()
    }

    fn read_override_policy(&mut self) -> Result<Option<u32>, String> {
        winro::read_override_policy()
    }

    fn is_our_shell(&self, value: &str) -> bool {
        is_our_shell_value(value)
    }

    fn delete_shell_value(&mut self) -> Result<bool, String> {
        delete_shell_value_in(WINLOGON, SHELL_BACKUP)
    }

    fn restore_integrations(&mut self) -> Result<bool, String> {
        restore_integrations_in(CLASSES)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_and_exe_ownership_checks_require_exact_filenames() {
        assert!(is_our_shell_value(r#""C:\Apps\rustyfiles-shellguard.exe""#));
        assert!(!is_our_shell_value(r#"C:\rustyfiles-shellguard.exe\other.exe"#));
        assert!(!is_our_shell_value("explorer.exe"));
        assert!(is_our_exe_command(r#""C:\Apps\rustyfiles.exe" "%1""#));
        assert!(!is_our_exe_command(r#""C:\Users\rustyfiles\other.exe" "%1""#));
        assert!(is_our_dialog_dll(r"C:\Apps\rustyfiles_dialog.dll"));
        assert!(!is_our_dialog_dll(r"C:\Apps\other_rustyfiles_dialog.dll"));
    }

    #[test]
    fn real_registry_refuses_to_delete_foreign_shell_and_restores_ours_and_integrations() {
        let base = format!(r"Software\rustyfiles-guard-reg-test-{}", std::process::id());
        let winlogon = format!(r"{base}\Winlogon");
        let backup = format!(r"{base}\ShellBackup");
        let classes = format!(r"{base}\Classes");
        let _ = delete_reg_tree(&base);

        // Foreign shell is never deleted.
        write_reg_string(&winlogon, "Shell", r"C:\Other\shell.exe", "REG_SZ").unwrap();
        assert_eq!(delete_shell_value_in(&winlogon, &backup).unwrap(), false);
        assert_eq!(read_reg_string(&winlogon, "Shell").unwrap().unwrap().0, r"C:\Other\shell.exe");

        // Our shell with a backed-up REG_EXPAND_SZ prior shell restores the prior shell and its type.
        write_reg_string(&backup, "Saved", "1", "REG_SZ").unwrap();
        write_reg_string(&backup, "PrevPresent", "1", "REG_SZ").unwrap();
        write_reg_string(&backup, "PrevValue", r"%SystemRoot%\custom.exe", "REG_EXPAND_SZ").unwrap();
        write_reg_string(&backup, "PrevType", "REG_EXPAND_SZ", "REG_SZ").unwrap();
        write_reg_string(&winlogon, "Shell", r#""C:\Apps\rustyfiles-shellguard.exe""#, "REG_SZ").unwrap();
        assert_eq!(delete_shell_value_in(&winlogon, &backup).unwrap(), true);
        let (restored, ty) = read_reg_string(&winlogon, "Shell").unwrap().unwrap();
        assert_eq!(restored, r"%SystemRoot%\custom.exe");
        assert_eq!(ty, REG_EXPAND_SZ);

        // Integrations: our Folder/open + Win+E + Dialog COM go; foreign Folder/explore + foreign COM stay.
        write_reg_string(&format!(r"{classes}\Folder\shell\open\command"), "", r#""C:\Apps\rustyfiles.exe" "%1""#, "REG_SZ").unwrap();
        write_reg_string(&format!(r"{classes}\Folder\shell\explore\command"), "", r#""C:\Other\fm.exe" "%1""#, "REG_SZ").unwrap();
        write_reg_string(&format!(r"{classes}\{WIN_E_CLSID}\shell\opennewwindow\command"), "", r#""C:\Apps\rustyfiles.exe""#, "REG_SZ").unwrap();
        write_reg_string(&format!(r"{classes}\CLSID\{}\InprocServer32", DIALOG_CLSIDS[0]), "", r"C:\Apps\rustyfiles_dialog.dll", "REG_SZ").unwrap();
        write_reg_string(&format!(r"{classes}\CLSID\{}\InprocServer32", DIALOG_CLSIDS[1]), "", r"C:\Other\other_dialog.dll", "REG_SZ").unwrap();

        assert_eq!(restore_integrations_in(&classes).unwrap(), true);
        assert!(read_reg_string(&format!(r"{classes}\Folder\shell\open\command"), "").unwrap().is_none());
        assert_eq!(read_reg_string(&format!(r"{classes}\Folder\shell\explore\command"), "").unwrap().unwrap().0, r#""C:\Other\fm.exe" "%1""#);
        assert!(read_reg_string(&format!(r"{classes}\{WIN_E_CLSID}\shell\opennewwindow\command"), "").unwrap().is_none());
        assert!(read_reg_string(&format!(r"{classes}\CLSID\{}\InprocServer32", DIALOG_CLSIDS[0]), "").unwrap().is_none());
        assert_eq!(read_reg_string(&format!(r"{classes}\CLSID\{}\InprocServer32", DIALOG_CLSIDS[1]), "").unwrap().unwrap().0, r"C:\Other\other_dialog.dll");

        let _ = delete_reg_tree(&base);
    }
}
