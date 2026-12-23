//! Theme folders: colours and icons of the user's own (issues 93 and 94: "a theme folder that loads colors and icons" as the first
//! step towards themes and icon packs).
//!
//! A theme is a folder in `<settings folder>\themes\` (Settings > Appearance > Theme folder picks one):
//! * `theme.toml`: optional font family and text size at the top level, and colours over the built-in palette, in a `[dark]` and a `[light]` table (one is enough), each key a colour of the
//!   palette (`accent`, `text`, `window_bg` ...: [`COLOR_KEYS`]) and each value `#RRGGBB` or `#RRGGBBAA`. The optional
//!   `[dark.heatmap]` and `[light.heatmap]` tables give colours by file age.
//! * `fonts/`: optional TrueType or OpenType faces of the selected family.
//! * `icons\`: pictures (`.png`, `.svg` or `.ico`) for folders (`folder`), for file types by extension (`pdf`, `zip` ...) and for
//!   every other file (`file`). A program's own icon (an .exe's, a shortcut's) stays unless the theme has a picture for exactly
//!   its extension.
//!
//! Read when the setting changes; a theme that cannot be read is no theme (and says why in the log). `docs/themes.md` has an
//! example.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use gpui_kit::{Hsla, Rgba};

use crate::theme::Palette;

mod fonts;
pub use fonts::{personal_fonts, prepare_font};

/// The palette's colours a theme may set, by their names in `theme.toml`.
pub const COLOR_KEYS: &[&str] = &[
    "window_bg", "titlebar_bg", "sidebar_bg", "content_bg", "address_bar_bg", "card_bg", "bar_bg", "tile_bg", "tile_hover", "border", "divider", "text",
    "text_secondary", "text_tertiary", "accent", "accent_text", "hover", "pressed", "selection", "selection_border", "tab_active",
    "danger",
];

const ICON_EXTS: &[&str] = &["png", "svg", "ico"];

#[derive(Default, Debug)]
pub struct Theme {
    pub name: String,
    dark: Vec<(String, Hsla)>,
    light: Vec<(String, Hsla)>,
    dark_heatmap: Option<Heatmap>,
    light_heatmap: Option<Heatmap>,
    font: Option<String>,
    text_percent: Option<u16>,
    font_started: std::sync::OnceLock<()>,
    resolved_font: std::sync::OnceLock<Option<String>>,
    /// "folder", "file" or an extension (lower case) -> its picture.
    icons: HashMap<String, PathBuf>,
}

/// Issue 352: a theme may choose both the ages and their colours. Keep the stops in
/// log(1 + minutes), the built-in scale, so only the file's age needs converting at draw time.
#[derive(Clone, Debug)]
pub(crate) struct Heatmap(Arc<[(f64, Rgba)]>);

impl Heatmap {
    fn parse(value: &toml::Value, mode: &str) -> Option<Self> {
        let Some(table) = value.as_table() else {
            log::warn!("theme: {mode}.heatmap should be a table of ages and colours");
            return None;
        };
        let mut stops = Vec::new();
        for (age, value) in table {
            let Some(minutes) = age_minutes(age) else {
                log::warn!("theme: {mode}.heatmap.{age} is not an age like 30m, 1h or 7d");
                continue;
            };
            let Some(color) = value.as_str().and_then(parse_rgba) else {
                log::warn!("theme: {mode}.heatmap.{age} is no #RRGGBB or #RRGGBBAA colour");
                continue;
            };
            stops.push((f64::from(minutes).ln_1p(), color));
        }
        stops.sort_by(|a, b| a.0.total_cmp(&b.0));
        // Equivalent ages (e.g. 24h and 1d) must not create a zero-length interval.
        stops.dedup_by_key(|stop| stop.0);
        if stops.len() < 2 {
            log::warn!("theme: {mode}.heatmap needs at least two distinct ages, using the built-in colours");
            return None;
        }
        Some(Self(stops.into()))
    }

    /// Interpolate the supplied channels directly, so a grey stop never introduces a hue.
    pub(crate) fn color(&self, minutes: f32) -> Rgba {
        let x = f64::from(minutes.max(0.)).ln_1p();
        let i = self.0.partition_point(|&(age, _)| age < x);
        if i == self.0.len() {
            return self.0[i - 1].1;
        }
        if i == 0 || self.0[i].0 == x {
            return self.0[i].1;
        }
        let ((start, a), (end, b)) = (self.0[i - 1], self.0[i]);
        let t = ((x - start) / (end - start)) as f32;
        let mix = |a: f32, b: f32| a + (b - a) * t;
        Rgba { r: mix(a.r, b.r), g: mix(a.g, b.g), b: mix(a.b, b.b), a: mix(a.a, b.a) }
    }
}

fn age_minutes(age: &str) -> Option<u32> {
    let unit = age.chars().next_back()?;
    let scale = match unit {
        'm' => 1,
        'h' => 60,
        'd' => 1440,
        'w' => 7 * 1440,
        'y' => 365 * 1440,
        _ => return None,
    };
    let number = age.strip_suffix(unit)?;
    if !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    number.parse::<u32>().ok()?.checked_mul(scale)
}

static CURRENT: RwLock<Option<Arc<Theme>>> = RwLock::new(None);

/// `<settings folder>\themes`.
pub fn dir() -> Option<PathBuf> {
    crate::settings::app_dir().map(|d| d.join("themes"))
}

/// The theme folders there, by name.
pub fn list() -> Vec<String> {
    let Some(d) = dir() else { return Vec::new() };
    let mut v: Vec<String> = std::fs::read_dir(d)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        // (a store install unpacks into `.<id>.<pid>.install` first: one left by a crash is not a theme)
        .filter(|n| !n.starts_with('.'))
        .collect();
    v.sort_by_key(|s| s.to_lowercase());
    v
}

/// The theme in use (`""`: none). Called when the settings change.
pub fn set(name: &str) {
    let now = CURRENT.read().ok().and_then(|c| c.as_ref().map(|t| t.name.clone())).unwrap_or_default();
    if now == name && !name.is_empty() {
        return;
    }
    // a theme is a folder IN the themes folder: one name, no way out of it or onto another drive or server (a private security report:
    // an imported settings file named "\\host\share" and the theme was read from there)
    let one_name = !name.is_empty() && !name.contains(['/', '\\', ':']) && name != "." && name != "..";
    let theme = one_name.then(|| dir().map(|d| load(&d.join(name), name))).flatten().map(Arc::new);
    if let Ok(mut c) = CURRENT.write() {
        *c = theme;
    }
}

fn current() -> Option<Arc<Theme>> {
    CURRENT.read().ok()?.clone()
}

/// Resolve once per loaded theme, not on every settings change.
pub fn font() -> Option<String> {
    current()?.resolved_font.get()?.clone()
}

fn match_family(family: &str, names: Vec<String>) -> Option<String> {
    names.into_iter().find(|name| name.eq_ignore_ascii_case(family))
}

pub fn text_percent() -> Option<u16> {
    current()?.text_percent
}

/// Take one snapshot for a batch of rows or tiles, without locking for each file.
pub(crate) fn heatmap(dark: bool) -> Option<Heatmap> {
    current()?.heatmap(dark)
}

/// Reads a theme folder. Colours that cannot be read are left out and logged.
pub fn load(folder: &Path, name: &str) -> Theme {
    let mut t = Theme { name: name.to_string(), ..Default::default() };
    let file = folder.join("theme.toml");
    match std::fs::read(&file) {
        Ok(bytes) => match toml_text(&bytes) {
            Some(text) => match parse(&text) {
                Ok(parsed) => t = Theme { name: t.name, ..parsed },
                Err(e) => log::warn!("theme {name}: theme.toml: {e}"),
            },
            None => log::warn!("theme {name}: theme.toml is not UTF-8 or UTF-16 text; its colours are not used"),
        },
        // (a theme of icons only has no theme.toml)
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => log::warn!("theme {name}: theme.toml: {e}"),
    }
    for e in std::fs::read_dir(folder.join("icons")).into_iter().flatten().flatten() {
        let p = e.path();
        let ext = p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
        let Some(stem) = p.file_stem().map(|s| s.to_string_lossy().to_lowercase()) else { continue };
        if ICON_EXTS.contains(&ext.as_str()) {
            // (one picture per name: an .svg is preferred, then a .png)
            let better = |old: &PathBuf| rank(&ext) < rank(&old.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default());
            if t.icons.get(&stem).is_none_or(better) {
                t.icons.insert(stem, p);
            }
        }
    }
    // what was found, in the log, so that a theme that "does nothing" says why (issue 997: "Nothing is written to rustyfiles.log")
    log::info!(target: "rustyfiles::start", "theme {name}: {} dark and {} light colours, {} icons, heatmap dark={} light={}",
        t.dark.len(), t.light.len(), t.icons.len(), t.dark_heatmap.is_some(), t.light_heatmap.is_some());
    t
}

/// The text of a theme file: UTF-8, or UTF-16 with its byte order mark, which Windows PowerShell's `>` writes. A byte order mark
/// is dropped. Issue 997: a theme.toml written that way was read as no file at all, without a word in the log. Pure.
pub(crate) fn toml_text(bytes: &[u8]) -> Option<String> {
    let units = |be: bool| bytes[2..].chunks_exact(2).map(|c| if be { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) }).collect::<Vec<u16>>();
    match bytes {
        [0xFF, 0xFE, ..] => String::from_utf16(&units(false)).ok(),
        [0xFE, 0xFF, ..] => String::from_utf16(&units(true)).ok(),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8(rest.to_vec()).ok(),
        _ => String::from_utf8(bytes.to_vec()).ok(),
    }
}

fn rank(ext: &str) -> usize {
    ICON_EXTS.iter().position(|e| *e == ext).map_or(usize::MAX, |i| [1, 0, 2][i])
}

impl Theme {
    pub(crate) fn heatmap(&self, dark: bool) -> Option<Heatmap> {
        if dark { self.dark_heatmap.clone() } else { self.light_heatmap.clone() }
    }

    #[cfg(test)]
    pub fn has_both_palettes(&self) -> bool {
        !self.dark.is_empty() && !self.light.is_empty()
    }

    pub fn has_overrides(&self) -> bool {
        !self.dark.is_empty() || !self.light.is_empty() || self.font.is_some() || self.text_percent.is_some()
            || self.dark_heatmap.is_some() || self.light_heatmap.is_some()
    }
}

/// Invalid overrides are independent: keep the rest of the theme.
pub fn parse(text: &str) -> Result<Theme, String> {
    let table: toml::Table = text.parse().map_err(|e: toml::de::Error| e.to_string())?;
    let heatmap = |key: &str| Heatmap::parse(table.get(key)?.get("heatmap")?, key);
    let part = |key: &str| -> Vec<(String, Hsla)> {
        let Some(toml::Value::Table(t)) = table.get(key) else { return Vec::new() };
        t.iter()
            .filter(|(k, _)| {
                if k.as_str() == "heatmap" {
                    return false;
                }
                let known = COLOR_KEYS.contains(&k.as_str());
                if !known {
                    log::warn!("theme: {key}.{k} is no colour key of the palette (docs/themes.md lists them)");
                }
                known
            })
            .filter_map(|(k, v)| match v.as_str().and_then(parse_hex) {
                Some(c) => Some((k.clone(), c)),
                None => {
                    log::warn!("theme: {key}.{k} is no #RRGGBB colour");
                    None
                }
            })
            .collect()
    };
    let font = table.get("font").and_then(|v| {
        let name = v.as_str().map(str::trim).filter(|s| !s.is_empty() && !s.contains(char::is_control));
        if name.is_none() {
            log::warn!("theme: font must be a non-empty family name");
        }
        name.map(str::to_owned)
    });
    let text_percent = table.get("text_percent").and_then(|v| {
        let size = v.as_integer().filter(|n| (75..=125).contains(n));
        if size.is_none() {
            log::warn!("theme: text_percent must be an integer from 75 to 125");
        }
        size.map(|n| n as u16)
    });
    Ok(Theme {
        dark: part("dark"), light: part("light"), font, text_percent,
        dark_heatmap: heatmap("dark"), light_heatmap: heatmap("light"),
        ..Default::default()
    })
}

/// `#RRGGBB` or `#RRGGBBAA`. Pure.
pub fn parse_hex(s: &str) -> Option<Hsla> {
    parse_rgba(s).map(Into::into)
}

fn parse_rgba(s: &str) -> Option<Rgba> {
    let h = s.trim().strip_prefix('#')?;
    if !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    match h.len() {
        6 => Some(gpui_kit::rgb(v)),
        8 => Some(gpui_kit::rgba(v)),
        _ => None,
    }
}

/// Puts the theme's colours over a palette (its dark or light set, as the palette is).
pub fn apply(p: &mut Palette) {
    let Some(t) = current() else { return };
    let set = if p.dark { &t.dark } else { &t.light };
    for (k, c) in set {
        if k == "address_bar_bg" {
            p.address_bar_bg = Some(*c);
        } else if let Some(slot) = field(p, k) {
            *slot = *c;
        }
    }
}

fn field<'a>(p: &'a mut Palette, key: &str) -> Option<&'a mut Hsla> {
    Some(match key {
        "window_bg" => &mut p.window_bg,
        "titlebar_bg" => &mut p.titlebar_bg,
        "sidebar_bg" => &mut p.sidebar_bg,
        "content_bg" => &mut p.content_bg,
        "card_bg" => &mut p.card_bg,
        "bar_bg" => &mut p.bar_bg,
        "tile_bg" => &mut p.tile_bg,
        "tile_hover" => &mut p.tile_hover,
        "border" => &mut p.border,
        "divider" => &mut p.divider,
        "text" => &mut p.text,
        "text_secondary" => &mut p.text_secondary,
        "text_tertiary" => &mut p.text_tertiary,
        "accent" => &mut p.accent,
        "accent_text" => &mut p.accent_text,
        "hover" => &mut p.hover,
        "pressed" => &mut p.pressed,
        "selection" => &mut p.selection,
        "selection_border" => &mut p.selection_border,
        "tab_active" => &mut p.tab_active,
        "danger" => &mut p.danger,
        _ => return None,
    })
}

/// The theme's picture for an item: a folder's, its extension's, or (for a file without a picture of its own, such as a
/// program's) the theme's picture for every file.
pub fn icon_file(is_dir: bool, ext: &str, own_picture: bool) -> Option<PathBuf> {
    let t = current()?;
    pick_icon(&t.icons, is_dir, ext, own_picture)
}

/// [`icon_file`] for a given set of pictures. Pure.
fn pick_icon(icons: &HashMap<String, PathBuf>, is_dir: bool, ext: &str, own_picture: bool) -> Option<PathBuf> {
    if is_dir {
        return icons.get("folder").cloned();
    }
    let ext = ext.to_lowercase();
    if let Some(p) = icons.get(&ext).filter(|_| !ext.is_empty()) {
        return Some(p.clone());
    }
    (!own_picture).then(|| icons.get("file").cloned()).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_and_size_are_independent_of_the_palette() {
        let t = parse("font = '  Inal Sans  '\ntext_percent = 112\n[dark]\ntext = '#FFFFFF'").unwrap();
        assert_eq!(t.font.as_deref(), Some("Inal Sans"));
        assert_eq!(t.text_percent, Some(112));
        assert_eq!(t.dark.len(), 1);
        assert!(parse("font = 'Segoe UI'").unwrap().has_overrides());
        for size in [75, 100, 125] {
            let t = parse(&format!("text_percent = {size}")).unwrap();
            assert_eq!(t.text_percent, Some(size));
            assert!(t.font.is_none() && t.has_overrides());
        }
    }

    #[test]
    fn invalid_type_settings_do_not_discard_valid_overrides() {
        for size in ["74", "126", "-1", "65536", "100.5", "'112'"] {
            let t = parse(&format!("font = 'Arial'\ntext_percent = {size}")).unwrap();
            assert_eq!(t.font.as_deref(), Some("Arial"));
            assert_eq!(t.text_percent, None);
        }
        for font in ["'  '", "false", "42", r#""a\nb""#] {
            let t = parse(&format!("font = {font}\ntext_percent = 93\n[light]\ntext = '#101010'")).unwrap();
            assert!(t.font.is_none());
            assert_eq!(t.text_percent, Some(93));
            assert_eq!(t.light.len(), 1);
        }
        assert!(!parse("font = ''\ntext_percent = 0").unwrap().has_overrides());
        let plain = parse("[dark]\ntext = '#FFFFFF'").unwrap();
        assert!(plain.font.is_none() && plain.text_percent.is_none());
    }

    #[test]
    fn a_missing_theme_font_leaves_the_personal_font_in_use() {
        let names = vec![String::from("Segoe UI")];
        assert_eq!(match_family("segoe ui", names.clone()).as_deref(), Some("Segoe UI"));
        assert_eq!(match_family("Missing", names), None);
    }

    /// Issue 997: a theme.toml saved as UTF-16 (Windows PowerShell's `>`) or with a UTF-8 byte order mark is read like a plain one.
    #[test]
    fn a_theme_file_in_utf16_or_with_a_byte_order_mark_is_read() {
        let text = "[dark]
accent = \"#4CC3FF\"
";
        let mut le = vec![0xFF, 0xFE];
        le.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        let mut be = vec![0xFE, 0xFF];
        be.extend(text.encode_utf16().flat_map(u16::to_be_bytes));
        let mut bom = vec![0xEF, 0xBB, 0xBF];
        bom.extend(text.as_bytes());
        for bytes in [le, be, bom, text.as_bytes().to_vec()] {
            let read = toml_text(&bytes).expect("read");
            assert_eq!(read, text);
            let dark = parse(&read).unwrap().dark;
            assert_eq!(dark.len(), 1);
        }
        assert!(toml_text(&[0xC3, 0x28]).is_none(), "bytes that are no text are refused, not read as an empty file");
    }

    #[test]
    fn colours_are_read_by_the_palettes_names() {
        let Theme { dark, light, .. } = parse("[dark]\naccent = \"#88C0D0\"\nwindow_bg = \"#2E3440CC\"\nnot_a_colour = \"#FFFFFF\"\ntext = \"blue\"\n[light]\naccent = \"#5E81AC\"\n").unwrap();
        let keys: Vec<&str> = dark.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, ["accent", "window_bg"], "unknown keys and colours that are no #RRGGBB are left out");
        assert_eq!(light.len(), 1);
        assert!((dark[1].1.a - 0.8).abs() < 0.01, "#RRGGBBAA keeps its alpha");
        assert!(parse("[dark\n").is_err());
    }

    #[test]
    fn heatmap_stops_are_ordered_by_age_and_interpolate_in_log_time() {
        let theme = parse(r##"
            font = "Inal Sans"
            text_percent = 112
            [dark]
            accent = "#ABCDEF"
            [dark.heatmap]
            1y = "#112233"
            15m = "#FFFFFF"
            0m = "#00000000"
            2h = "#FF0000"
            [light.heatmap]
            2d = "#00FF00"
            1w = "#0000FF"
        "##).unwrap();
        assert_eq!(theme.dark.len(), 1);
        assert_eq!(theme.font.as_deref(), Some("Inal Sans"));
        assert_eq!(theme.text_percent, Some(112));
        assert!(!theme.has_both_palettes(), "a heatmap does not supply a missing palette");
        let dark = theme.heatmap(true).unwrap();
        assert_eq!(dark.color(0.), gpui_kit::rgba(0));
        // log(1 + 3) is halfway between log(1 + 0) and log(1 + 15).
        assert_eq!(dark.color(3.), Rgba { r: 0.5, g: 0.5, b: 0.5, a: 0.5 });
        assert_eq!(dark.color(120.), gpui_kit::rgb(0xff0000));
        assert_eq!(dark.color(365. * 1440.), gpui_kit::rgb(0x112233));
        let light = theme.heatmap(false).unwrap();
        assert_eq!(light.color(0.), gpui_kit::rgb(0x00ff00));
        assert_eq!(light.color(2. * 1440.), gpui_kit::rgb(0x00ff00));
        assert_eq!(light.color(7. * 1440.), gpui_kit::rgb(0x0000ff));
        assert_eq!(light.color(30. * 1440.), gpui_kit::rgb(0x0000ff));
    }

    #[test]
    fn a_heatmap_alone_is_an_override_only_in_its_own_mode() {
        let theme = parse("[light.heatmap]\n0m = '#ABCDEF'\n1h = 'bad'\n2h = '#12345600'").unwrap();
        assert!(theme.has_overrides());
        assert!(theme.heatmap(true).is_none());
        let light = theme.heatmap(false).unwrap();
        assert_eq!(light.color(0.), gpui_kit::rgb(0xabcdef));
        assert_eq!(light.color(120.), gpui_kit::rgba(0x12345600));
    }

    #[test]
    fn invalid_heatmap_stops_do_not_break_the_palette_or_replace_the_default() {
        let theme = parse(r##"
            [dark]
            accent = "#ABCDEF"
            [dark.heatmap]
            1d = "#FF0000"
            24h = "#0000FF"
            2y = "blue"
            4294967295w = "#111111"
            yesterday = "#FFFFFF"
            3h = 3
            "+5m" = "#123456"
            6h = "#+12345"
        "##).unwrap();
        assert_eq!(theme.dark.len(), 1);
        assert!(theme.heatmap(true).is_none(), "only one distinct age remains");
        assert!(!parse("[dark]\nheatmap = 42\n[light.heatmap]\n").unwrap().has_overrides());
    }

    #[test]
    fn a_program_keeps_its_own_icon_unless_its_extension_has_a_picture() {
        let icons: HashMap<String, PathBuf> =
            [("folder", "f.svg"), ("file", "x.svg"), ("pdf", "pdf.png"), ("lnk", "lnk.svg")].into_iter().map(|(k, v)| (k.to_string(), PathBuf::from(v))).collect();
        assert_eq!(pick_icon(&icons, true, "", true), Some(PathBuf::from("f.svg")));
        assert_eq!(pick_icon(&icons, false, "PDF", false), Some(PathBuf::from("pdf.png")));
        assert_eq!(pick_icon(&icons, false, "txt", false), Some(PathBuf::from("x.svg")), "any other file");
        assert_eq!(pick_icon(&icons, false, "exe", true), None, "a program's own icon stays");
        assert_eq!(pick_icon(&icons, false, "lnk", true), Some(PathBuf::from("lnk.svg")), "unless its extension has a picture");
    }

    #[test]
    fn address_bar_bg_parses_and_falls_back_to_content_bg() {
        let Theme { dark, .. } = parse("[dark]\ncontent_bg = \"#140C1BB3\"\naddress_bar_bg = \"#0C0910\"\n").unwrap();
        assert!(dark.iter().any(|(k, _)| k == "address_bar_bg"));
        let mut p = Palette::dark();
        assert_eq!(p.address_bar_fill(), p.content_bg);
        let custom = parse_hex("#0C0910").unwrap();
        p.address_bar_bg = Some(custom);
        assert_eq!(p.address_bar_fill(), custom);
    }
}
