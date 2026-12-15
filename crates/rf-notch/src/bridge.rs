//! Bridge between RustyFiles' native Settings UI and the notch's `config.toml`.
//!
//! RustyFiles runs its Settings in the main process (GPUI), while the notch runs in
//! `--notch` and watches `config.toml` for changes. Reading and writing `config.toml`
//! directly from the main process updates the running notch live without opening
//! PixelPerch's separate Settings window.

use std::path::Path;

pub use crate::config::Config;
pub use crate::settings::edit::toml_string;
pub use crate::settings::model::{Control, Page, Row, chosen_language, languages, shown_pages, slider_toml, toggle_panel};

/// Applies a language code (`"tr"`, `"en"`, `"system"`, ...) to `rf-notch`'s translator.
pub fn sync_lang(code: &str) {
    crate::i18n::apply(code);
}

/// Translates a key from `settings::model` into the active language.
pub fn tr(key: &'static str) -> &'static str {
    crate::i18n::tr(key)
}

/// Loads the notch config from `dir/config.toml` (falling back to `FIRST_CONFIG` if missing).
pub fn load_config(dir: &Path) -> Config {
    let path = dir.join("config.toml");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|_| crate::FIRST_CONFIG.to_string());
    crate::config::parse(&text).unwrap_or_default().without_dock()
}

/// Writes one or more `key = value` entries inside `[table]` (`""` for top-level) in `dir/config.toml`.
/// Validates the resulting TOML before replacing the file on disk.
pub fn save_keys(dir: &Path, table: &str, keys: &[(&str, &str)]) -> Result<Config, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("can't create notch folder: {e}"))?;
    let path = dir.join("config.toml");
    let old = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => crate::FIRST_CONFIG.to_string(),
        Err(e) => return Err(format!("can't read notch settings: {e}")),
    };
    let new = keys.iter().fold(old, |text, (key, value)| crate::settings::edit::set_value(&text, table, key, value));
    let cfg = crate::config::parse(&new).map_err(|e| format!("refused {table} {keys:?}: {e}"))?.without_dock();
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, &new).map_err(|e| format!("save failed: {e}"))?;
    if std::fs::rename(&tmp, &path).is_err() {
        // On Windows rename over an existing file can briefly fail if the watcher holds it; fall back to direct write.
        let _ = std::fs::remove_file(&tmp);
        std::fs::write(&path, &new).map_err(|e| format!("save failed: {e}"))?;
    }
    Ok(cfg)
}

/// Writes a single `key = value` entry in `dir/config.toml`.
pub fn save_key(dir: &Path, table: &str, key: &str, value: &str) -> Result<Config, String> {
    save_keys(dir, table, &[(key, value)])
}

/// Toggles a panel tab on or off in `dir/config.toml`.
pub fn save_panel_toggle(dir: &Path, name: &str, on: bool) -> Result<Config, String> {
    let cur = load_config(dir);
    let next = toggle_panel(&cur.panels, name, on);
    let arr = format!("[{}]", next.iter().map(|s| toml_string(s)).collect::<Vec<_>>().join(", "));
    save_keys(dir, "", &[("panels", &arr), ("panels_version", &crate::config::PANELS_VERSION.to_string())])
}

/// All available theme names (built-in + custom from `config.toml`).
pub fn theme_names(cfg: &Config) -> Vec<String> {
    cfg.theme_names().into_iter().map(String::from).collect()
}

/// Whether the panel `name` is currently enabled.
pub fn panel_enabled(cfg: &Config, name: &str) -> bool {
    cfg.panels.iter().any(|p| p == name)
}

/// Active theme name.
pub fn theme_name(cfg: &Config) -> &str {
    &cfg.theme
}

/// Active language code (`"system"` or a `Lang` code).
pub fn language_code(cfg: &Config) -> &'static str {
    chosen_language(&cfg.general.language)
}

/// Muted notification apps.
pub fn muted_apps(cfg: &Config) -> &[String] {
    &cfg.notifications.muted_apps
}

/// Apps skipped by clipboard history.
pub fn skipped_apps(cfg: &Config) -> &[String] {
    &cfg.clipboard.skip_apps
}
