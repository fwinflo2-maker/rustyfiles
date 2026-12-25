//! Discussion 5118. Control Panel and About start this same short-lived process.
//! It must work before the single instance check, even with a broken file picker.
use crate::t;
use rf_win::single_instance::{confirm_maintenance, notice};
use std::path::{Path, PathBuf};
use std::process::Command;

pub const ARG: &str = "--rustyfiles-maintenance";
const PURGE: &str = "RUSTYFILES_UNINSTALL_PROFILE";
const ENTRY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\rustyfiles";

fn updater(exe: &Path) -> Option<PathBuf> {
    let current = exe.parent()?;
    if !current.file_name()?.eq_ignore_ascii_case("current") || !exe.file_name()?.eq_ignore_ascii_case("rustyfiles.exe") {
        return None;
    }
    Some(current.parent()?.join("Update.exe"))
}

fn installed(exe: &Path) -> Option<PathBuf> {
    let update = updater(exe)?;
    let app = super::manager()?;
    (update.is_file() && !update.with_file_name(".msi-installed").exists()
        && app.get_app_id() == "rustyfiles" && !app.get_is_portable()
        && rf_win::portable::data_dir().is_none()).then_some(update)
}

fn isolated() -> bool {
    std::env::var_os("RUSTYFILES_CONFIG_DIR").is_some() || rf_win::package::is_packaged()
}

pub fn register() {
    if isolated() { return; }
    let Ok(exe) = std::env::current_exe() else { return };
    let Some(update) = installed(&exe) else { return };
    register_for(ENTRY, &exe, &update);
}

fn register_for(entry: &str, exe: &Path, update: &Path) {
    let Ok(key) = windows_registry::CURRENT_USER.options().read().write().open(entry) else { return };
    // Leave other installs and QuietUninstallString alone. Never execute a command read from HKCU.
    let original = format!("\"{}\" --uninstall", update.display());
    if key.get_string("UninstallString").is_ok_and(|s| s.eq_ignore_ascii_case(&original)) {
        if let Err(e) = key.set_string("UninstallString", format!("\"{}\" {ARG}", exe.display())) {
            log::warn!("Control Panel: {e}");
        }
    }
}

pub fn launch() {
    if let Err(e) = std::env::current_exe().and_then(|exe| Command::new(exe).arg(ARG).spawn()) {
        notice(t!("rustyfiles'ı kaldır"), &e.to_string());
    }
}

pub fn run() {
    rf_i18n::set(crate::settings::Settings::load_raw().language);
    let title = t!("rustyfiles'ı kaldır");
    let update = std::env::current_exe().ok().and_then(|exe| installed(&exe));
    let uninstall = if update.is_some() {
        let Some(answer) = confirm_maintenance(title, t!("Evet: rustyfiles'ı kaldır.\nHayır: Yalnızca Windows ayarlarını geri yükle.\nİptal: Hiçbir şeyi değiştirme.")) else { return };
        answer
    } else {
        if confirm_maintenance(title, t!("Kaldırıcı bulunamadı. Klasörleri, Aç / Kaydet pencerelerini ve başlangıç ayarlarını geri yüklemek ister misiniz? Dosyalarınız silinmez.")) != Some(true) { return; }
        false
    };
    let mut purge = false;
    if uninstall {
        let Some(keep) = confirm_maintenance(title, t!("Ayarlar, tema ve düzen yeniden kurulum için saklansın mı?\nEvet: Sakla ve kaldır.\nHayır: Ayarları da sil.\nİptal: Vazgeç.")) else { return };
        purge = !keep;
        if purge && confirm_maintenance(title, t!("rustyfiles ve tüm kişisel rustyfiles ayarları kalıcı olarak silinsin mi?")) != Some(true) { return; }
    }
    if isolated() {
        notice(title, t!("Özel ayar klasörü veya Store sürümü kullanılırken bu işlem yapılamaz."));
        return;
    }
    rf_win::shell::ensure_com();
    if uninstall && !crate::admin_helper::remove_for_uninstall() {
        notice(title, t!("Yardımcı kaldırılamadı. Kaldırma işlemi durduruldu."));
        return;
    }
    if let Err(e) = super::restore_windows() {
        notice(title, &format!("{}\n{e:#}", t!("Windows ayarları geri yüklenemedi. Yeniden deneyin.")));
        return;
    }
    if let Some(update) = update.filter(|_| uninstall) {
        // Velopack closes the running copy and starts the uninstall hook. Do not leave a marker
        // on disk that could turn a later, unrelated uninstall into a purge.
        if let Err(e) = Command::new(update).arg("--uninstall").env(PURGE, if purge { "remove" } else { "keep" }).spawn() {
            notice(title, &e.to_string());
        }
    } else {
        notice(title, t!("Windows ayarları geri yüklendi. Açık uygulamaları yeniden başlatın."));
    }
}

pub(super) fn clean_profile() {
    if isolated() || rf_win::portable::data_dir().is_some() { return; }
    let purge = std::env::var(PURGE).as_deref() == Ok("remove");
    for base in [dirs::data_dir(), dirs::data_local_dir()].into_iter().flatten() {
        let root = base.join("rustyfiles");
        if let Err(e) = clean(&root, purge) {
            log::warn!("uninstall: {}: {e}", root.display());
        }
    }
}

fn clean(root: &Path, purge: bool) -> std::io::Result<()> {
    use std::os::windows::fs::MetadataExt;
    // Never follow a junction, and never recurse into unknown files in a shared profile.
    if !root.try_exists()? { return Ok(()); }
    if root.symlink_metadata()?.file_attributes() & 0x400 != 0 {
        return Err(std::io::Error::other("profile is a reparse point"));
    }
    let mut error = None;
    for entry in std::fs::read_dir(root)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if purge && matches!(name, "themes" | "icon-themes") && entry.file_type()?.is_dir() && entry.metadata()?.file_attributes() & 0x400 == 0 {
            if let Err(e) = std::fs::remove_dir_all(entry.path()) { error = Some(e); }
            continue;
        }
        if !entry.file_type()?.is_file() { continue; }
        let transient = matches!(name, "rustyfiles.log" | "rustyfiles.log.old" | "crash.log" | "shell-guard.log" |
            "shell-guard.log.old" | "settings-catalogue.tsv" | "quicksearch.json" | "preview-trace.log" | "dialog.log" |
            "foldersizes.bin" | "network-last.txt");
        let preference = matches!(name, "settings.toml" | "directlook.toml" | "desktop-colour.txt" | "desktop-layout.json" |
            "arrivals.json" | "folder-columns.json" | "quicksearch-picks.json" | "shell-state.json" | "tags.json" |
            "bookmarks.json" | "layouts.json" | "organizer.json" | "hyperdownload-history.json" | "open-save-off")
            || name.starts_with("settings.toml.bak-");
        if (transient || purge && preference) && let Err(e) = std::fs::remove_file(entry.path()) {
            error = Some(e);
        }
    }
    if purge { let _ = std::fs::remove_dir(root); }
    error.map_or(Ok(()), Err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_panel_uses_the_same_entry_point_and_leaves_quiet_and_other_installs_alone() {
        use windows_registry::CURRENT_USER;
        let entry = format!(r"Software\rf-maintenance-{}", std::process::id());
        let key = CURRENT_USER.create(&entry).unwrap();
        let exe = Path::new(r"C:\Custom Folder\current\rustyfiles.exe");
        let update = updater(exe).unwrap();
        key.set_string("UninstallString", "other.exe").unwrap();
        key.set_string("QuietUninstallString", "silent").unwrap();
        register_for(&entry, exe, &update);
        assert_eq!(key.get_string("UninstallString").unwrap(), "other.exe");
        key.set_string("UninstallString", r#""C:\Custom Folder\Update.exe" --uninstall"#).unwrap();
        register_for(&entry, exe, &update);
        register_for(&entry, exe, &update);
        assert_eq!(key.get_string("UninstallString").unwrap(), format!("\"{}\" {ARG}", exe.display()));
        assert_eq!(key.get_string("QuietUninstallString").unwrap(), "silent");
        CURRENT_USER.remove_tree(entry).unwrap();
    }

    #[test]
    fn updater_belongs_to_the_running_install() {
        assert_eq!(updater(Path::new(r"D:\Custom Folder\current\rustyfiles.exe")), Some(PathBuf::from(r"D:\Custom Folder\Update.exe")));
        assert!(updater(Path::new(r"D:\Downloads\rustyfiles.exe")).is_none());
        assert!(updater(Path::new(r"D:\current\other.exe")).is_none());
    }

    #[test]
    fn only_owned_files_are_removed_and_preferences_require_consent() {
        let root = std::env::temp_dir().join(format!("rf-uninstall-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        std::fs::create_dir(root.join("themes")).unwrap();
        for name in ["settings.toml", "settings.toml.bak-2026-12-23", "rustyfiles.log", "notes.txt"] {
            std::fs::write(root.join(name), "test").unwrap();
        }
        clean(&root, false).unwrap();
        assert!(root.join("themes").is_dir());
        assert!(root.join("settings.toml").exists() && !root.join("rustyfiles.log").exists());
        clean(&root, true).unwrap();
        clean(&root, true).unwrap();
        assert!(!root.join("settings.toml").exists() && !root.join("settings.toml.bak-2026-12-23").exists());
        assert!(root.join("notes.txt").exists());
        assert!(!root.join("themes").exists());
        std::fs::remove_dir_all(root).unwrap();
    }
}
