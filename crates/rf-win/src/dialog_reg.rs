//! "rustyfiles in Open / Save dialogs": registers rustyfiles_dialog.dll (crates/rf-dialog) as the
//! COM server of Windows' FileOpenDialog and FileSaveDialog classes, per user (HKCU, no admin).
//! Apps running as administrator don't read per-user COM registrations and keep Windows' own
//! dialog; so do 32-bit apps (nothing is registered under WOW6432Node).

use windows_registry::CURRENT_USER;

pub const CLASSES: &str = r"Software\Classes";
pub const DLL_NAME: &str = "rustyfiles_dialog.dll";
const CLSIDS: [&str; 2] = ["{DC1C5A9C-E88A-4dde-A5A1-60F82A20AEF7}", "{C0B4E2F3-BA21-4773-8DBA-335EC946EB8B}"];

fn server_key(classes_root: &str, clsid: &str) -> String {
    format!(r"{classes_root}\CLSID\{clsid}\InprocServer32")
}

fn registered(classes_root: &str, clsid: &str) -> Option<String> {
    CURRENT_USER.open(server_key(classes_root, clsid)).and_then(|k| k.get_string("")).ok()
}

fn ours(path: &str) -> bool {
    std::path::Path::new(path).file_name().is_some_and(|n| n.eq_ignore_ascii_case(DLL_NAME))
}

fn previous(root: &str, clsid: &str) -> String {
    format!(r"{}\rustyfiles\PreviousDialogs\{clsid}", root.strip_suffix(r"\Classes").unwrap_or(root))
}

/// Points both classes at `dll`.
pub fn enable(dll: &str, classes_root: &str) -> anyhow::Result<()> {
    anyhow::ensure!(std::path::Path::new(dll).exists(), "{dll} not found");
    for c in CLSIDS {
        let k = CURRENT_USER.create(server_key(classes_root, c))?;
        if !registered(classes_root, c).is_some_and(|p| ours(&p)) {
            let saved = previous(classes_root, c);
            if CURRENT_USER.open(&saved).is_ok() { CURRENT_USER.remove_tree(&saved)?; }
            if let Ok(server) = k.get_value("") {
                let backup = CURRENT_USER.create(&saved)?;
                backup.set_value("", &server)?;
                if let Ok(model) = k.get_value("ThreadingModel") { backup.set_value("ThreadingModel", &model)?; }
            }
        }
        k.set_string("", dll)?;
        k.set_string("ThreadingModel", "Apartment")?;
    }
    Ok(())
}

/// Removes our registrations (Windows' own dialog comes back); someone else's stays.
pub fn disable(classes_root: &str) -> anyhow::Result<()> {
    for c in CLSIDS {
        let saved = previous(classes_root, c);
        if registered(classes_root, c).is_some_and(|p| ours(&p)) {
            let path = server_key(classes_root, c);
            let k = CURRENT_USER.options().read().write().open(&path)?;
            let backup = CURRENT_USER.open(&saved).ok()
                .filter(|b| b.get_string("").is_ok_and(|p| std::path::Path::new(&p).is_file()));
            for name in ["ThreadingModel", ""] {
                if !name.is_empty() && !k.get_string(name).is_ok_and(|s| s == "Apartment") { continue; }
                if let Some(value) = backup.as_ref().and_then(|b| b.get_value(name).ok()) {
                    k.set_value(name, &value)?;
                } else {
                    k.remove_value(name)?;
                }
            }
            // Other programs can have unrelated values under this same CLSID.
            for key in [path, format!(r"{classes_root}\CLSID\{c}")] {
                let parent = CURRENT_USER.open(&key)?;
                if parent.keys()?.next().is_none() && parent.values()?.next().is_none() {
                    CURRENT_USER.remove_tree(key)?;
                }
            }
        }
        let _ = CURRENT_USER.remove_tree(saved);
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
    stale && is_enabled(classes_root) && std::path::Path::new(dll).exists() && enable(dll, classes_root).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_restores_a_working_server_and_leaves_a_later_choice_alone() {
        let scratch = format!(r"Software\rf-recovery-{}", std::process::id());
        let root = format!(r"{scratch}\Classes");
        let dir = std::env::temp_dir().join(format!("rf-recovery-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let dll = dir.join(DLL_NAME);
        let other = dir.join("other.dll");
        for path in [&dll, &other] { std::fs::write(path, b"test").unwrap(); }
        let a = CURRENT_USER.create(server_key(&root, CLSIDS[0])).unwrap();
        a.set_string("", other.to_str().unwrap()).unwrap();
        a.set_string("ThreadingModel", "Both").unwrap();
        enable(dll.to_str().unwrap(), &root).unwrap();
        enable(dll.to_str().unwrap(), &root).unwrap();
        let b = CURRENT_USER.create(server_key(&root, CLSIDS[1])).unwrap();
        b.set_string("", "later.dll").unwrap();
        std::fs::remove_file(&dll).unwrap();
        assert!(drop_dangling(&root));
        disable(&root).unwrap();
        assert_eq!(a.get_string("").unwrap(), other.to_str().unwrap());
        assert_eq!(a.get_string("ThreadingModel").unwrap(), "Both");
        assert_eq!(b.get_string("").unwrap(), "later.dll");
        CURRENT_USER.remove_tree(scratch).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }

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
}
