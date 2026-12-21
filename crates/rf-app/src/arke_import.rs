//! Arke settings adaptation: Arke keeps plain JSON in `%APPDATA%\Arke\settings.json`. This reads only the
//! values rustyfiles has an equivalent for and turns those equivalents on; it is not a one-to-one copy,
//! and programs or command lines from the other file are never taken.

use std::path::PathBuf;

use crate::settings::{ClickPref, DefaultView, DeletePref, Lang, Settings, ThemePref};

pub fn settings_path() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("Arke").join("settings.json"))
}

pub fn found() -> bool {
    settings_path().is_some_and(|p| p.is_file())
}

fn text<'a>(v: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(serde_json::Value::as_str)
}

fn flag(v: &serde_json::Value, key: &str) -> Option<bool> {
    v.get(key).and_then(serde_json::Value::as_bool)
}

fn paths(v: &serde_json::Value, key: &str) -> Vec<PathBuf> {
    v.get(key)
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .collect()
}

fn language(code: &str) -> Option<Lang> {
    let code = match code {
        "system" => return Some(Lang::System),
        "zh_cn" => "zh-Hans".to_string(),
        "zh_tw" => "zh-Hant".to_string(),
        other => other.replace('_', "-"),
    };
    let lang = Lang::from_code(&code);
    if lang != Lang::System {
        return Some(lang);
    }
    // Arke stores a bare code ("ru"); rustyfiles locales carry the region ("ru-RU")
    Lang::all().into_iter().find(|l| l.code().split('-').next().is_some_and(|p| p.eq_ignore_ascii_case(&code)))
}

/// Applies the Arke values in `json` to `s`. Returns how many rustyfiles settings were adapted.
pub fn adapt(json: &str, s: &mut Settings) -> Result<usize, String> {
    let v: serde_json::Value = serde_json::from_str(json.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    if !v.is_object() {
        return Err("Arke settings are not a JSON object".into());
    }
    let mut changed = 0;
    let mut set = |same: bool| {
        if !same {
            changed += 1;
        }
    };

    // Favorites on the tiles first, then the pinned list under them; favorite files stay out,
    // rustyfiles pins folders there.
    let files = paths(&v, "favorite_files");
    let mut pinned = paths(&v, "favorites");
    pinned.extend(paths(&v, "pinned"));
    pinned.retain(|p| !files.contains(p));
    let mut seen = Vec::new();
    pinned.retain(|p| {
        let key = p.to_string_lossy().to_lowercase();
        if seen.contains(&key) {
            false
        } else {
            seen.push(key);
            true
        }
    });
    if !pinned.is_empty() {
        set(s.pinned.as_ref() == Some(&pinned));
        s.pinned = Some(pinned);
    }

    if let Some(theme) = text(&v, "theme") {
        let theme = match theme {
            "system" => Some(ThemePref::System),
            "light" => Some(ThemePref::Light),
            "dark" if text(&v, "dark_shade") == Some("black") => Some(ThemePref::Black),
            "dark" => Some(ThemePref::Dark),
            _ => None,
        };
        if let Some(theme) = theme {
            set(s.theme == theme);
            s.theme = theme;
        }
    }
    if let Some(accent) = text(&v, "accent") {
        let accent = if accent == "windows" {
            Some(String::new())
        } else if accent.len() == 7 && accent.starts_with('#') && accent[1..].chars().all(|c| c.is_ascii_hexdigit()) {
            Some(accent.to_uppercase())
        } else {
            None
        };
        if let Some(accent) = accent {
            set(s.accent_color == accent);
            s.accent_color = accent;
        }
    }
    if let Some(lang) = text(&v, "language").and_then(language) {
        set(s.language == lang);
        s.language = lang;
    }
    if let Some(view) = text(&v, "default_view") {
        let view = match view {
            "details" => Some(DefaultView::Details),
            "icons" | "photos" => Some(DefaultView::Grid),
            "columns" => Some(DefaultView::Columns),
            "list" => Some(DefaultView::List),
            _ => None,
        };
        if let Some(view) = view {
            set(s.default_view == view);
            s.default_view = view;
        }
    }
    if let Some(sort) = text(&v, "sort_by") {
        let sort = match sort {
            "name" => Some(rf_core::SortKey::Name),
            "modified" => Some(rf_core::SortKey::Modified),
            "created" => Some(rf_core::SortKey::Created),
            "size" => Some(rf_core::SortKey::Size),
            "type" | "extension" => Some(rf_core::SortKey::Type),
            _ => None,
        };
        if let Some(sort) = sort {
            set(s.default_sort == sort);
            s.default_sort = sort;
        }
    }
    if let Some(desc) = flag(&v, "sort_descending") {
        set(s.default_sort_desc == desc);
        s.default_sort_desc = desc;
    }
    if let Some(folders) = text(&v, "folders") {
        let (first, files_first) = match folders {
            "first" | "always_first" => (true, false),
            "mixed" => (false, false),
            _ => (s.folders_first, s.files_first),
        };
        set(s.folders_first == first && s.files_first == files_first);
        s.folders_first = first;
        s.files_first = files_first;
    }

    macro_rules! take {
        ($key:literal, $field:ident) => {
            if let Some(value) = flag(&v, $key) {
                set(s.$field == value);
                s.$field = value;
            }
        };
    }
    take!("show_hidden", show_hidden);
    take!("show_extensions", show_extensions);
    take!("show_thumbnails", show_thumbnails);
    take!("show_checkboxes", show_checkboxes);
    take!("double_click_up", double_click_up);
    take!("warn_extension_change", warn_extension_change);
    take!("preview_pane", preview_open);
    take!("keep_running", run_in_background);
    take!("one_tab_per_folder", reuse_existing_tab);
    take!("point_to_select", select_on_hover);
    take!("show_protected", show_system_files);
    if let Some(hide) = flag(&v, "hide_dotfiles") {
        set(s.show_dot_files == !hide);
        s.show_dot_files = !hide;
    }
    if let Some(single) = flag(&v, "single_click") {
        let click = if single { ClickPref::Always } else { ClickPref::Never };
        set(s.single_click == click);
        s.single_click = click;
    }
    if let Some(confirm) = flag(&v, "confirm_recycle") {
        let confirm = if confirm { DeletePref::Always } else { DeletePref::PermanentOnly };
        set(s.confirm_delete == confirm);
        s.confirm_delete = confirm;
    }
    if let Some(collapsed) = flag(&v, "sidebar_collapsed") {
        set(s.sidebar_rail == collapsed);
        s.sidebar_rail = collapsed;
        s.sidebar_open = true;
    }

    // Sections taken off in Arke stay off here where rustyfiles has the same section.
    let mut hide = |key: &str, changed: &mut usize| {
        if !s.sidebar_hidden.iter().any(|h| h == key) {
            s.sidebar_hidden.push(key.to_string());
            *changed += 1;
        }
    };
    if v.get("hidden_sections").and_then(serde_json::Value::as_array).is_some_and(|a| a.iter().any(|x| x.as_str() == Some("network"))) {
        hide("network", &mut changed);
    }
    if flag(&v, "recycle_pinned") == Some(false) {
        hide("recycle", &mut changed);
    }
    if let Some(parts) = v.get("home_hidden").and_then(serde_json::Value::as_array) {
        for part in parts.iter().filter_map(serde_json::Value::as_str) {
            if ["drives", "network", "recent"].contains(&part) && !s.home_hidden.iter().any(|h| h == part) {
                s.home_hidden.push(part.to_string());
                changed += 1;
            }
        }
    }
    Ok(changed)
}

/// Reads Arke's file and adapts it into the live settings. The read runs off the interface thread;
/// the settings change itself goes through the usual update path.
pub fn import(cx: &mut gpui_kit::App) {
    let Some(path) = settings_path() else { return };
    let (tx, rx) = futures::channel::oneshot::channel();
    std::thread::spawn(move || {
        let result = std::fs::read_to_string(&path).map_err(|e| e.to_string());
        let _ = tx.send(result);
    });
    cx.spawn(async move |cx| {
        let Ok(Ok(text)) = rx.await else {
            log::warn!("Arke import: settings.json could not be read");
            return;
        };
        let _ = cx.update(|cx| {
            let mut adapted = 0;
            crate::settings::update(cx, |s| match adapt(&text, s) {
                Ok(n) => {
                    adapted = n;
                    if !s.quick_setup_clicked.iter().any(|k| k == "arke-import") {
                        s.quick_setup_clicked.push("arke-import".into());
                    }
                }
                Err(e) => log::warn!("Arke import: {e}"),
            });
            log::info!("Arke import: {adapted} settings adapted");
            cx.refresh_windows();
        });
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arke_values_adapt_to_their_equivalents() {
        let mut s = Settings::default();
        let n = adapt(
            r##"{
                "favorites": ["C:\\Users\\Me\\Docs", "C:\\Users\\Me\\Docs"],
                "pinned": ["D:\\Work", "C:\\Users\\Me\\note.txt"],
                "favorite_files": ["C:\\Users\\Me\\note.txt"],
                "theme": "dark", "dark_shade": "black", "accent": "#12ab34",
                "language": "ru", "default_view": "icons", "sort_by": "modified",
                "sort_descending": true, "folders": "mixed",
                "show_hidden": true, "single_click": true, "hide_dotfiles": true,
                "confirm_recycle": true, "recycle_pinned": false,
                "external_copy": "evil.exe", "background_image": "\\\\host\\x.png"
            }"##,
            &mut s,
        )
        .unwrap();
        assert!(n >= 10, "{n}");
        assert_eq!(s.pinned.unwrap().len(), 2, "tiles and pinned folders, no favorite file, no duplicate");
        assert_eq!(s.theme, ThemePref::Black);
        assert_eq!(s.accent_color, "#12AB34");
        assert_eq!(s.language.code(), "ru-RU");
        assert_eq!(s.default_view, DefaultView::Grid);
        assert_eq!(s.default_sort, rf_core::SortKey::Modified);
        assert!(s.default_sort_desc && !s.folders_first);
        assert!(s.show_hidden && !s.show_dot_files);
        assert_eq!(s.single_click, ClickPref::Always);
        assert_eq!(s.confirm_delete, DeletePref::Always);
        assert!(s.sidebar_hidden.iter().any(|h| h == "recycle"));
    }

    #[test]
    fn unknown_values_leave_settings_alone() {
        let mut s = Settings::default();
        let before = (s.theme, s.language, s.default_view, s.accent_color.clone());
        adapt(r#"{"theme":"sepia","language":"xx","default_view":"wall","accent":"arke"}"#, &mut s).unwrap();
        assert_eq!((s.theme, s.language, s.default_view, s.accent_color.clone()), before);
        assert!(adapt("not json", &mut s).is_err());
        assert!(adapt("[1,2]", &mut s).is_err());
    }
}
