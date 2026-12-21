//! "rustyfiles in Open / Save dialogs": registers rustyfiles_dialog.dll (crates/rf-dialog) as the
//! COM server of Windows' FileOpenDialog and FileSaveDialog classes, per user (HKCU, no admin).
//! Apps running as administrator don't read per-user COM registrations and keep Windows' own
//! dialog; so do 32-bit apps (nothing is registered under WOW6432Node).

use std::path::Path;

use windows_registry::{CURRENT_USER, Key};

pub const CLASSES: &str = r"Software\Classes";
pub const DLL_NAME: &str = "rustyfiles_dialog.dll";
const CLSIDS: [&str; 2] = ["{DC1C5A9C-E88A-4dde-A5A1-60F82A20AEF7}", "{C0B4E2F3-BA21-4773-8DBA-335EC946EB8B}"];
const ERROR_FILE_NOT_FOUND_HR: i32 = 0x8007_0002u32 as i32;

fn is_not_found(err: &windows::core::Error) -> bool {
    err.code().0 == ERROR_FILE_NOT_FOUND_HR
}

fn software_root(classes_root: &str) -> &str {
    classes_root.strip_suffix(r"\Classes").unwrap_or(classes_root)
}

fn backup_root(classes_root: &str) -> String {
    format!(r"{}\rustyfiles\DialogRegBackup", software_root(classes_root))
}

fn backup_key(classes_root: &str, clsid: &str) -> String {
    format!(r"{}\{clsid}", backup_root(classes_root))
}

fn server_key(classes_root: &str, clsid: &str) -> String {
    format!(r"{classes_root}\CLSID\{clsid}\InprocServer32")
}

fn clsid_key(classes_root: &str, clsid: &str) -> String {
    format!(r"{classes_root}\CLSID\{clsid}")
}

fn value_type_tag(ty: windows_registry::Type) -> &'static str {
    if matches!(ty, windows_registry::Type::ExpandString) { "REG_EXPAND_SZ" } else { "REG_SZ" }
}

fn read_typed_string(key: &Key, name: &str) -> anyhow::Result<Option<(String, &'static str)>> {
    match key.get_value(name) {
        Ok(raw) => {
            let ty = value_type_tag(raw.ty());
            Ok(Some((key.get_string(name)?, ty)))
        }
        Err(e) if is_not_found(&e) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn set_typed_string(key: &Key, name: &str, value: &str, ty: &str) -> anyhow::Result<()> {
    if ty == "REG_EXPAND_SZ" {
        key.set_expand_string(name, value)?;
    } else {
        key.set_string(name, value)?;
    }
    Ok(())
}

fn key_is_empty(path: &str) -> bool {
    let Ok(k) = CURRENT_USER.open(path) else { return false };
    let no_subkeys = k.keys().map(|mut it| it.next().is_none()).unwrap_or(false);
    let no_values = k.values().map(|mut it| it.next().is_none()).unwrap_or(false);
    no_subkeys && no_values
}

fn registered(classes_root: &str, clsid: &str) -> Option<String> {
    CURRENT_USER.open(server_key(classes_root, clsid)).and_then(|k| k.get_string("")).ok()
}

/// Ownership check by exact file name, not substring/suffix (a DLL named `other_rustyfiles_dialog.dll` is not ours).
fn ours(path: &str) -> bool {
    let clean = path.trim().trim_matches('"');
    Path::new(clean).file_name().and_then(|n| n.to_str()).is_some_and(|n| n.eq_ignore_ascii_case(DLL_NAME))
}

fn backup_clsid_if_needed(classes_root: &str, clsid: &str) -> anyhow::Result<()> {
    let bpath = backup_key(classes_root, clsid);
    if CURRENT_USER.open(&bpath).and_then(|k| k.get_string("Saved")).is_ok() {
        return Ok(());
    }
    let spath = server_key(classes_root, clsid);
    let existing = match CURRENT_USER.open(&spath) {
        Ok(k) => Some(k),
        Err(e) if is_not_found(&e) => None,
        Err(e) => return Err(e.into()),
    };
    let backup = CURRENT_USER.create(&bpath)?;
    if let Some(k) = existing {
        let def = read_typed_string(&k, "")?;
        let tm = read_typed_string(&k, "ThreadingModel")?;
        if let Some((path, ty)) = def {
            if !ours(&path) {
                backup.set_string("Existed", "1")?;
                backup.set_string("Default", &path)?;
                backup.set_string("DefaultType", ty)?;
                match tm {
                    Some((v, t)) => {
                        backup.set_string("ThreadingPresent", "1")?;
                        backup.set_string("ThreadingModel", &v)?;
                        backup.set_string("ThreadingType", t)?;
                    }
                    None => {
                        backup.set_string("ThreadingPresent", "0")?;
                    }
                }
                backup.set_string("Saved", "1")?;
                return Ok(());
            }
        }
    }
    backup.set_string("Existed", "0")?;
    backup.set_string("Saved", "1")?;
    Ok(())
}

fn restore_clsid(classes_root: &str, clsid: &str) -> anyhow::Result<()> {
    let spath = server_key(classes_root, clsid);
    let current = match CURRENT_USER.open(&spath) {
        Ok(k) => read_typed_string(&k, "")?,
        Err(e) if is_not_found(&e) => None,
        Err(e) => return Err(e.into()),
    };
    let Some((cur_path, _)) = current else {
        let _ = CURRENT_USER.remove_tree(backup_key(classes_root, clsid));
        return Ok(());
    };
    if !ours(&cur_path) {
        // Another COM server now owns this CLSID: leave it untouched.
        return Ok(());
    }
    let bpath = backup_key(classes_root, clsid);
    let restored = if let Ok(backup) = CURRENT_USER.open(&bpath)
        && backup.get_string("Saved").is_ok()
        && backup.get_string("Existed").as_deref() == Ok("1")
    {
        let prev = backup.get_string("Default").unwrap_or_default();
        let prev_ty = backup.get_string("DefaultType").unwrap_or_else(|_| "REG_SZ".into());
        let prev_path = Path::new(prev.trim().trim_matches('"'));
        let usable = !prev.is_empty() && (!prev_path.is_absolute() || prev_path.exists());
        if usable {
            let k = CURRENT_USER.create(&spath)?;
            set_typed_string(&k, "", &prev, &prev_ty)?;
            if backup.get_string("ThreadingPresent").as_deref() == Ok("1") {
                let tm = backup.get_string("ThreadingModel").unwrap_or_default();
                let tm_ty = backup.get_string("ThreadingType").unwrap_or_else(|_| "REG_SZ".into());
                set_typed_string(&k, "ThreadingModel", &tm, &tm_ty)?;
            } else {
                match k.remove_value("ThreadingModel") {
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
        // Remove only our InprocServer32 key; remove CLSID\{c} only if nothing unrelated remains under it.
        match CURRENT_USER.remove_tree(&spath) {
            Ok(()) => {}
            Err(e) if is_not_found(&e) => {}
            Err(e) => return Err(e.into()),
        }
        let cpath = clsid_key(classes_root, clsid);
        if key_is_empty(&cpath) {
            let _ = CURRENT_USER.remove_tree(&cpath);
        }
    }
    let _ = CURRENT_USER.remove_tree(&bpath);
    Ok(())
}

/// Points both classes at `dll`, preserving any prior COM `InprocServer32` registrations and rolling back on partial failure.
pub fn enable(dll: &str, classes_root: &str) -> anyhow::Result<()> {
    anyhow::ensure!(Path::new(dll).is_file(), "{dll} not found");
    for c in CLSIDS {
        backup_clsid_if_needed(classes_root, c)?;
    }
    let mut written: Vec<&str> = Vec::new();
    for c in CLSIDS {
        let write_one: anyhow::Result<()> = (|| {
            let k = CURRENT_USER.create(server_key(classes_root, c))?;
            k.set_string("", dll)?;
            k.set_string("ThreadingModel", "Apartment")?;
            Ok(())
        })();
        if let Err(e) = write_one {
            for prev in written {
                let _ = restore_clsid(classes_root, prev);
            }
            return Err(e);
        }
        written.push(c);
    }
    Ok(())
}

/// Removes our registrations (restoring backed-up prior COM servers or Windows' own dialog); someone else's stays.
pub fn disable(classes_root: &str) -> anyhow::Result<()> {
    let mut errors = Vec::new();
    for c in CLSIDS {
        if let Err(e) = restore_clsid(classes_root, c) {
            errors.push(format!("{c}: {e:#}"));
        }
    }
    if errors.is_empty() && key_is_empty(&backup_root(classes_root)) {
        let _ = CURRENT_USER.remove_tree(backup_root(classes_root));
    }
    if !errors.is_empty() {
        anyhow::bail!("dialog registration disable incomplete: {}", errors.join("; "));
    }
    Ok(())
}

/// The DLL paths the two classes are registered with now (ours or someone else's).
pub fn registered_paths(classes_root: &str) -> Vec<String> {
    CLSIDS.iter().filter_map(|c| registered(classes_root, c)).collect()
}

/// Whether either class is registered with our DLL (working or not).
pub fn any_ours(classes_root: &str) -> bool {
    CLSIDS.iter().any(|c| registered(classes_root, c).is_some_and(|p| ours(&p)))
}

/// Removes a registration of ours whose DLL no longer exists: on it every app's Open/Save dialog fails, and some apps crash
/// (issue 82). Windows' own dialog comes back. True when it removed one.
pub fn drop_dangling(classes_root: &str) -> bool {
    let dangling = CLSIDS.iter().any(|c| registered(classes_root, c).is_some_and(|p| ours(&p) && !std::path::Path::new(&p).exists()));
    dangling && disable(classes_root).is_ok()
}

pub fn is_enabled(classes_root: &str) -> bool {
    CLSIDS.iter().all(|c| registered(classes_root, c).is_some_and(|p| ours(&p)))
}

/// While enabled: registers `dll` if the registration points anywhere else (a newer build, a
/// new install). True when it changed something.
pub fn point_to(dll: &str, classes_root: &str) -> bool {
    let differs = CLSIDS.iter().any(|c| registered(classes_root, c).is_none_or(|p| !p.eq_ignore_ascii_case(dll)));
    is_enabled(classes_root) && differs && enable(dll, classes_root).is_ok()
}

/// While enabled, a DLL that moved (reinstalled elsewhere, rebuilt) would leave every app's
/// file dialog broken: point the registration at `dll`. True when it changed something.
pub fn heal(dll: &str, classes_root: &str) -> bool {
    let stale = CLSIDS.iter().any(|c| registered(classes_root, c).is_some_and(|p| ours(&p) && !p.eq_ignore_ascii_case(dll) && !std::path::Path::new(&p).exists()));
    stale && std::path::Path::new(dll).exists() && enable(dll, classes_root).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enable_disable_heal_in_scratch_key() {
        let root = format!(r"Software\rustyfiles-dlg-test-{}\Classes", std::process::id());
        let dir = std::env::temp_dir().join(format!("rf-dlg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let dll = dir.join(DLL_NAME);
        std::fs::write(&dll, b"x").unwrap();
        let dll = dll.to_string_lossy().into_owned();
        assert!(!is_enabled(&root));
        enable(&dll, &root).unwrap();
        assert!(is_enabled(&root));
        assert_eq!(CURRENT_USER.open(server_key(&root, CLSIDS[1])).unwrap().get_string("ThreadingModel").unwrap(), "Apartment");
        // the DLL moved: heal points at the new one
        let moved = dir.join("yeni").join(DLL_NAME);
        std::fs::create_dir_all(moved.parent().unwrap()).unwrap();
        std::fs::rename(&dll, &moved).unwrap();
        let moved = moved.to_string_lossy().into_owned();
        assert!(heal(&moved, &root));
        assert_eq!(registered(&root, CLSIDS[0]).as_deref(), Some(moved.as_str()));
        assert!(!heal(&moved, &root));
        // the DLL vanished (a virus scanner, a broken update): the registration goes rather than breaking every app's dialog
        assert!(!drop_dangling(&root));
        std::fs::remove_file(&moved).unwrap();
        assert!(drop_dangling(&root));
        assert!(!any_ours(&root) && registered_paths(&root).is_empty());
        std::fs::write(&moved, b"x").unwrap();
        enable(&moved, &root).unwrap();
        disable(&root).unwrap();
        assert!(!is_enabled(&root));
        // someone else's server stays
        let k = CURRENT_USER.create(server_key(&root, CLSIDS[0])).unwrap();
        k.set_string("", r"C:\Other\dialog.dll").unwrap();
        disable(&root).unwrap();
        assert!(registered(&root, CLSIDS[0]).is_some());
        let _ = CURRENT_USER.remove_tree(format!(r"Software\rustyfiles-dlg-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ownership_is_exact_filename_and_previous_com_server_and_sibling_keys_are_preserved() {
        let software = format!(r"Software\rustyfiles-dlg-p1-{}", std::process::id());
        let root = format!(r"{software}\Classes");
        let _ = CURRENT_USER.remove_tree(&software);
        let dir = std::env::temp_dir().join(format!("rf-dlg-p1-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dll = dir.join(DLL_NAME);
        std::fs::write(&dll, b"x").unwrap();
        let prev_dll = dir.join("other_dialog.dll");
        std::fs::write(&prev_dll, b"y").unwrap();

        // Suffix-only match must not be mistaken for ours.
        assert!(ours(r"C:\Apps\rustyfiles_dialog.dll"));
        assert!(!ours(r"C:\Apps\fake_rustyfiles_dialog.dll"));
        assert!(!ours(r"C:\rustyfiles_dialog.dll\other.dll"));

        // Pre-existing COM server on CLSIDS[0] (with REG_EXPAND_SZ + Both threading model) and unrelated subkey on CLSIDS[1].
        let k0 = CURRENT_USER.create(server_key(&root, CLSIDS[0])).unwrap();
        k0.set_expand_string("", &prev_dll.to_string_lossy()).unwrap();
        k0.set_string("ThreadingModel", "Both").unwrap();
        CURRENT_USER.create(format!(r"{root}\CLSID\{}\CustomProp", CLSIDS[1])).unwrap().set_string("", "keep").unwrap();

        enable(&dll.to_string_lossy(), &root).unwrap();
        assert!(is_enabled(&root));
        // Enabling again (e.g. heal/update) must not overwrite backup with our own DLL.
        enable(&dll.to_string_lossy(), &root).unwrap();

        disable(&root).unwrap();
        assert!(!any_ours(&root));
        // CLSIDS[0] restored with original path, REG_EXPAND_SZ type, and ThreadingModel.
        let r0 = CURRENT_USER.open(server_key(&root, CLSIDS[0])).unwrap();
        assert_eq!(r0.get_string("").unwrap(), prev_dll.to_string_lossy());
        assert!(matches!(r0.get_value("").unwrap().ty(), windows_registry::Type::ExpandString));
        assert_eq!(r0.get_string("ThreadingModel").unwrap(), "Both");
        // CLSIDS[1] had its InprocServer32 removed, while its unrelated CustomProp subkey survived.
        assert!(CURRENT_USER.open(server_key(&root, CLSIDS[1])).is_err());
        assert_eq!(CURRENT_USER.open(format!(r"{root}\CLSID\{}\CustomProp", CLSIDS[1])).unwrap().get_string("").unwrap(), "keep");

        let _ = CURRENT_USER.remove_tree(&software);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
