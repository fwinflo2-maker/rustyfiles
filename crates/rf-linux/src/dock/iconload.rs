//! Loads a dock icon on Linux from the freedesktop desktop entries and icon themes: a `.desktop` entry's `Icon=`
//! (an absolute picture path or a theme name) and the icon themes under the XDG data folders, PNG or SVG decoded to a
//! straight-alpha BGRA picture. Blocking (disk): a worker thread only.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use anyhow::Context as _;

use super::model::IconSource;
use crate::thumbs::Bgra;

/// What a picture came from; the dock does not care, the probe counts them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Used {
    /// A logo file of the app's package.
    PackageAsset,
    /// One frame of the icon group of a program or library, chosen by us.
    ProgramFrame,
    /// A picture file (an `.ico` or, on Linux, a PNG/SVG icon).
    IconFile,
    /// The shell's own answer (on Linux, the desktop entry or icon theme).
    Shell,
    /// `PrivateExtractIconsW` (a shortcut's icon location, up to 48 px).
    ResourceApi,
    /// What a running window has set itself.
    WindowIcon,
}

/// The pictures of one icon, smallest first (the sizes asked for), and where they came from.
pub struct Loaded {
    pub levels: Vec<Bgra>,
    pub used: Used,
    /// The side, in px, of the picture they were made from.
    pub native_px: u32,
    /// Which of the chain's sources gave it (an index into the slice given to [`load_levels`]).
    pub source: usize,
}

/// The order a chain is tried in: a package's logo first, then the item's own icon in the order given, the windows' icons last.
pub fn rank(srcs: &[IconSource]) -> Vec<usize> {
    let class = |s: &IconSource| match s {
        IconSource::Packaged(_) => 0,
        IconSource::Window(_) => 2,
        _ => 1,
    };
    let mut order: Vec<usize> = (0..srcs.len()).collect();
    order.sort_by_key(|&i| class(&srcs[i]));
    order
}

fn visible(raw: &Bgra) -> bool {
    raw.data.chunks_exact(4).any(|pixel| pixel[3] != 0)
}

/// The folders icon lookup reads: the user's data folder, the system data folders (`XDG_DATA_DIRS`), `~/.icons`
/// and the folder holding the desktop's GTK/KDE settings. Tests pass their own instead of changing the environment.
#[derive(Clone, Debug)]
pub(crate) struct IconEnv {
    data_home: Option<PathBuf>,
    data_dirs: Vec<PathBuf>,
    home_icons: Option<PathBuf>,
    /// Folders that can hold `gtk-3.0/settings.ini` or `kdeglobals` (the user's config folder, `/etc`, `$XDG_CONFIG_DIRS`).
    config_dirs: Vec<PathBuf>,
}

impl IconEnv {
    fn system() -> Self {
        let data_home = dirs::data_dir();
        let data_dirs = std::env::var("XDG_DATA_DIRS")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.split(':').filter(|d| !d.is_empty()).map(PathBuf::from).collect())
            .unwrap_or_else(|| vec![PathBuf::from("/usr/local/share"), PathBuf::from("/usr/share")]);
        let home_icons = dirs::home_dir().map(|h| h.join(".icons"));
        let mut config_dirs = Vec::new();
        if let Some(c) = dirs::config_dir() {
            config_dirs.push(c);
        }
        config_dirs.push(PathBuf::from("/etc"));
        let xdg = std::env::var("XDG_CONFIG_DIRS").unwrap_or_else(|_| "/etc/xdg".into());
        for dir in xdg.split(':').filter(|d| !d.is_empty()) {
            let path = PathBuf::from(dir);
            if !config_dirs.contains(&path) {
                config_dirs.push(path);
            }
        }
        Self { data_home, data_dirs, home_icons, config_dirs }
    }

    fn icon_roots(&self) -> Vec<PathBuf> {
        let mut roots = Vec::new();
        if let Some(home) = &self.data_home {
            roots.push(home.join("icons"));
        }
        for dir in &self.data_dirs {
            roots.push(dir.join("icons"));
        }
        if let Some(home) = &self.home_icons {
            roots.push(home.clone());
        }
        roots
    }

    fn application_dirs(&self) -> Vec<PathBuf> {
        let mut dirs = Vec::new();
        if let Some(home) = &self.data_home {
            dirs.push(home.join("applications"));
        }
        for dir in &self.data_dirs {
            dirs.push(dir.join("applications"));
        }
        dirs
    }
}

const MAX_ICON_BYTES: u64 = 32 * 1024 * 1024;
const MAX_ICON_SIDE: u32 = 8192;

fn desktop_lang() -> String {
    std::env::var("LC_ALL").or_else(|_| std::env::var("LC_MESSAGES")).or_else(|_| std::env::var("LANG")).unwrap_or_default()
}

/// The last `key=value` of an INI section's key (sections are compared by name when one is named).
fn ini_value(text: &str, section: Option<&str>, key: &str) -> Option<String> {
    let mut current = String::new();
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') && line.ends_with(']') {
            current = line[1..line.len() - 1].trim().to_string();
            continue;
        }
        if line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=')
            && k.trim() == key
            && section.is_none_or(|s| s == current)
        {
            return Some(v.trim().to_string());
        }
    }
    None
}

/// The `Icon=` of a `.desktop` file (the user's language variant first, then the plain key).
fn icon_from_desktop_text(text: &str) -> Option<String> {
    let lang = desktop_lang();
    let code = lang.split(['.', '@']).next().unwrap_or("");
    let short = code.split('_').next().unwrap_or("");
    let mut section = false;
    let mut plain = None;
    let mut localized: Vec<(String, String)> = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            section = line == "[Desktop Entry]";
            continue;
        }
        if !section || line.starts_with('#') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        let (k, v) = (k.trim(), v.trim());
        if v.is_empty() {
            continue;
        }
        if k == "Icon" {
            plain = Some(v.to_string());
        } else if k.starts_with("Icon[") && k.ends_with(']') {
            localized.push((k[5..k.len() - 1].to_string(), v.to_string()));
        }
    }
    for want in [code.to_string(), short.to_string()] {
        if want.is_empty() {
            continue;
        }
        if let Some((_, v)) = localized.iter().find(|(k, _)| k == &want) {
            return Some(v.clone());
        }
    }
    plain
}

fn desktop_icon_name(id: &str, env: &IconEnv) -> Option<String> {
    let path = if id.contains('/') || id.contains('\\') {
        let p = PathBuf::from(id);
        p.is_file().then_some(p)?
    } else {
        env.application_dirs().into_iter().map(|d| d.join(id)).find(|p| p.is_file())?
    };
    let text = std::fs::read_to_string(path).ok()?;
    icon_from_desktop_text(&text)
}

fn current_icon_theme(env: &IconEnv) -> Option<String> {
    let clean = |name: String| {
        let name = name.trim().trim_matches(|c| c == '"' || c == '\'').trim().to_string();
        (!name.is_empty()).then_some(name)
    };
    for dir in &env.config_dirs {
        for rel in ["gtk-3.0/settings.ini", "gtk-4.0/settings.ini"] {
            if let Ok(text) = std::fs::read_to_string(dir.join(rel))
                && let Some(name) = ini_value(&text, None, "gtk-icon-theme-name").and_then(clean)
            {
                return Some(name);
            }
        }
    }
    for dir in &env.config_dirs {
        if let Ok(text) = std::fs::read_to_string(dir.join("kdeglobals"))
            && let Some(name) = ini_value(&text, Some("Icons"), "Theme").and_then(clean)
        {
            return Some(name);
        }
    }
    None
}

fn theme_inherits(theme_dir: &Path) -> Option<Vec<String>> {
    let text = std::fs::read_to_string(theme_dir.join("index.theme")).ok()?;
    let line = ini_value(&text, Some("Icon Theme"), "Inherits")?;
    Some(line.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect())
}

/// The themes to ask, in order: the desktop's theme and its `Inherits` parents, then `hicolor` (the spec's fallback).
fn theme_names(env: &IconEnv) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let current = current_icon_theme(env);
    if let Some(current) = &current {
        let mut queue: Vec<String> = vec![current.clone()];
        while let Some(name) = queue.pop() {
            if name.is_empty() || names.iter().any(|n| n == &name) {
                continue;
            }
            names.push(name.clone());
            for root in env.icon_roots() {
                if let Some(parents) = theme_inherits(&root.join(&name)) {
                    for parent in parents.into_iter().rev() {
                        if !names.contains(&parent) {
                            queue.push(parent);
                        }
                    }
                    break;
                }
            }
            if names.len() > 16 {
                break;
            }
        }
    }
    if !names.iter().any(|n| n == "hicolor") {
        names.push("hicolor".into());
    }
    if current.is_none() && !names.iter().any(|n| n == "Adwaita") {
        // A bare X session often has no GTK settings file; GNOME systems still carry Adwaita's theme icons.
        names.push("Adwaita".into());
    }
    names
}

/// The freedesktop contexts a dock icon can come from.
const CONTEXTS: [&str; 9] = ["apps", "places", "status", "devices", "actions", "mimetypes", "categories", "emblems", "panel"];

/// The directories inside an icon theme that hold pictures, from its `index.theme` or the usual freedesktop layout.
fn theme_dirs(theme_dir: &Path) -> Vec<String> {
    if let Ok(text) = std::fs::read_to_string(theme_dir.join("index.theme"))
        && let Some(dirs) = ini_value(&text, Some("Icon Theme"), "Directories")
    {
        let list: Vec<String> = dirs
            .split(|c: char| c == ',' || c.is_whitespace())
            .map(str::trim)
            .filter(|d| !d.is_empty())
            .map(str::to_string)
            .collect();
        if !list.is_empty() {
            return list;
        }
    }
    const SIZES: [&str; 13] = ["16x16", "22x22", "24x24", "32x32", "36x36", "48x48", "64x64", "72x72", "96x96", "128x128", "256x256", "512x512", "scalable"];
    let mut out = Vec::new();
    for size in SIZES {
        for context in CONTEXTS {
            out.push(format!("{size}/{context}"));
        }
    }
    out
}

#[derive(Clone, Debug)]
enum CandidateKind {
    Png(Option<u32>),
    Svg,
}

#[derive(Clone, Debug)]
struct Candidate {
    path: PathBuf,
    kind: CandidateKind,
}

fn push_candidates(dir: &Path, name: &str, out: &mut Vec<Candidate>) {
    let png = dir.join(format!("{name}.png"));
    if png.is_file() {
        let size = image::image_dimensions(&png).ok().map(|(w, h)| w.max(h));
        out.push(Candidate { path: png, kind: CandidateKind::Png(size) });
    }
    let svg = dir.join(format!("{name}.svg"));
    if svg.is_file() {
        out.push(Candidate { path: svg, kind: CandidateKind::Svg });
    }
}

fn theme_candidates(name: &str, env: &IconEnv) -> Vec<Candidate> {
    let mut out = Vec::new();
    for theme in theme_names(env) {
        for root in env.icon_roots() {
            let theme_dir = root.join(&theme);
            if !theme_dir.is_dir() {
                continue;
            }
            for rel in theme_dirs(&theme_dir) {
                if rel.starts_with('/') || rel.split(['/', '\\']).any(|c| c == "..") {
                    continue;
                }
                // Icon themes also carry animations, emotes and stock pictures; dock icons live in the contexts below.
                let context = rel.rsplit('/').next().unwrap_or("");
                if !CONTEXTS.contains(&context) {
                    continue;
                }
                push_candidates(&theme_dir.join(rel), name, &mut out);
            }
        }
        // A theme that has the icon (even one size) decides; icons it does not have fell through to its parents.
        if !out.is_empty() {
            break;
        }
    }
    let mut seen = HashSet::new();
    out.retain(|c| seen.insert(c.path.clone()));
    out
}

fn candidate_order(c: &Candidate, need: u32) -> (u8, u32) {
    match c.kind {
        CandidateKind::Png(Some(size)) if size >= need => (0, size - need),
        CandidateKind::Svg => (1, 0),
        CandidateKind::Png(Some(size)) => (2, u32::MAX - size),
        CandidateKind::Png(None) => (3, 0),
    }
}

fn looks_like_svg(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(2048)];
    let text = String::from_utf8_lossy(head);
    let trimmed = text.trim_start_matches('\u{feff}').trim_start();
    trimmed.starts_with("<svg") || (trimmed.starts_with("<?xml") && text.contains("<svg"))
}

fn rgba_to_bgra(img: image::RgbaImage) -> Bgra {
    let (width, height) = img.dimensions();
    let mut data = img.into_raw();
    for px in data.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    Bgra { width, height, data }
}

fn decode_svg(bytes: &[u8], need: u32) -> anyhow::Result<Bgra> {
    use resvg::{tiny_skia, usvg};
    anyhow::ensure!((1..=MAX_ICON_SIDE).contains(&need), "icon size {need} out of range");
    let mut opt = usvg::Options::default();
    // An icon file from the theme or a desktop entry must not make the decoder open local files through <image href>.
    opt.image_href_resolver = usvg::ImageHrefResolver {
        resolve_data: usvg::ImageHrefResolver::default_data_resolver(),
        resolve_string: Box::new(|_, _| None),
    };
    if bytes.windows(5).any(|w| w == b"<text") {
        static FONTS: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
        opt.fontdb = FONTS
            .get_or_init(|| {
                let mut db = usvg::fontdb::Database::new();
                db.load_system_fonts();
                Arc::new(db)
            })
            .clone();
    }
    let tree = usvg::Tree::from_data(bytes, &opt).map_err(|e| anyhow::anyhow!("bad SVG: {e}"))?;
    let size = tree.size();
    let (w, h) = (size.width().max(1.0), size.height().max(1.0));
    let scale = need as f32 / w.max(h);
    let side = |v: f32| ((v * scale).round() as u32).clamp(1, need);
    let (pw, ph) = (side(w), side(h));
    let mut pix = tiny_skia::Pixmap::new(pw, ph).ok_or_else(|| anyhow::anyhow!("cannot make a {pw}x{ph} SVG picture"))?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pix.as_mut());
    // tiny-skia's pixmap is premultiplied RGBA; the dock's Bgra is straight-alpha BGRA.
    let mut data = pix.take();
    for px in data.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a == 0 {
            px[0] = 0;
            px[1] = 0;
            px[2] = 0;
        } else if a < 255 {
            for c in &mut px[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
        px.swap(0, 2);
    }
    Ok(Bgra { width: pw, height: ph, data })
}

fn decode_file(path: &Path, need: u32) -> anyhow::Result<Bgra> {
    let meta = std::fs::metadata(path).with_context(|| format!("{}: cannot read the icon", path.display()))?;
    anyhow::ensure!(meta.is_file(), "{}: not an icon file", path.display());
    anyhow::ensure!(meta.len() <= MAX_ICON_BYTES, "{}: icon file too large", path.display());
    let bytes = std::fs::read(path).with_context(|| format!("{}: cannot read the icon", path.display()))?;
    let is_svg = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg")) || looks_like_svg(&bytes);
    if is_svg {
        return decode_svg(&bytes, need);
    }
    let img = image::load_from_memory(&bytes).with_context(|| format!("{}: cannot decode the icon", path.display()))?;
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    anyhow::ensure!(w > 0 && h > 0 && w <= MAX_ICON_SIDE && h <= MAX_ICON_SIDE, "{}: unsupported icon size {w}x{h}", path.display());
    Ok(rgba_to_bgra(rgba))
}

fn icon_by_name(name: &str, need: u32, env: &IconEnv) -> anyhow::Result<Bgra> {
    let name = name.trim();
    anyhow::ensure!(!name.is_empty(), "empty icon name");
    if name.contains('/') || name.contains('\\') {
        let path = Path::new(name);
        anyhow::ensure!(path.is_absolute(), "{name}: not an absolute icon path or a theme name");
        return decode_file(path, need);
    }
    let mut cands = theme_candidates(name, env);
    anyhow::ensure!(!cands.is_empty(), "icon {name} not found in the icon theme");
    cands.sort_by_key(|c| candidate_order(c, need));
    let mut first_error = None;
    for c in cands {
        match decode_file(&c.path, need) {
            Ok(b) => return Ok(b),
            Err(e) => {
                log::debug!("dock icon: {} failed: {e:#}", c.path.display());
                first_error.get_or_insert(e);
            }
        }
    }
    Err(first_error.unwrap_or_else(|| anyhow::anyhow!("icon {name} could not be decoded")))
}

fn icon_from_file(path: &Path, need: u32, env: &IconEnv) -> anyhow::Result<Bgra> {
    if path.is_dir() {
        // A folder can name its own icon in `.directory`; otherwise the theme's folder icon (Downloads has its own).
        if let Ok(text) = std::fs::read_to_string(path.join(".directory"))
            && let Some(name) = icon_from_desktop_text(&text)
            && let Ok(b) = icon_by_name(&name, need, env)
        {
            return Ok(b);
        }
        let name = if dirs::download_dir().is_some_and(|d| d == path) { "folder-download" } else { "folder" };
        return icon_by_name(name, need, env);
    }
    anyhow::ensure!(path.is_file(), "{}: no such icon file", path.display());
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("desktop")) {
        let text = std::fs::read_to_string(path).with_context(|| format!("{}: cannot read the desktop entry", path.display()))?;
        if let Some(name) = icon_from_desktop_text(&text) {
            return icon_by_name(&name, need, env);
        }
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        anyhow::ensure!(!stem.is_empty(), "{}: desktop entry has no Icon=", path.display());
        return icon_by_name(stem, need, env);
    }
    decode_file(path, need)
}

fn fetch_in_env(src: &IconSource, need: u32, env: &IconEnv) -> anyhow::Result<(Bgra, Used)> {
    match src {
        IconSource::Packaged(id) => {
            let mut first_error = None;
            if let Some(name) = desktop_icon_name(id, env) {
                match icon_by_name(&name, need, env) {
                    Ok(b) => return Ok((b, Used::Shell)),
                    Err(e) => first_error = Some(e),
                }
            }
            // A desktop id whose entry is not installed (or has no Icon=) often still names its theme icon.
            let stem = id.strip_suffix(".desktop").unwrap_or(id);
            if !stem.is_empty() && !stem.contains(['/', '\\'])
                && let Ok(b) = icon_by_name(stem, need, env)
            {
                return Ok((b, Used::Shell));
            }
            Err(first_error.unwrap_or_else(|| anyhow::anyhow!("{id}: no desktop entry icon")))
        }
        IconSource::Shell(name) => icon_by_name(name, need, env).map(|b| (b, Used::Shell)),
        IconSource::File(path) => icon_from_file(path, need, env).map(|b| (b, Used::IconFile)),
        IconSource::Resource { .. } => anyhow::bail!("an icon resource is not readable on Linux"),
        IconSource::Window(_) => anyhow::bail!("a window's icon is not readable on Linux"),
    }
}

/// The best picture one source has for an icon that needs `need` px, as it is stored (not resampled).
pub fn fetch(src: &IconSource, need: u32) -> anyhow::Result<(Bgra, Used)> {
    fetch_in_env(src, need, &IconEnv::system())
}

fn load_levels_in(srcs: &[IconSource], sizes: &[u32], env: &IconEnv) -> anyhow::Result<Loaded> {
    anyhow::ensure!(sizes.iter().all(|&s| (1..=4096).contains(&s)), "icon size out of range");
    let need = sizes.iter().copied().max().ok_or_else(|| anyhow::anyhow!("no size asked for"))?;
    let mut first_error = None;
    for i in rank(srcs) {
        match fetch_in_env(&srcs[i], need, env) {
            Ok((raw, _)) if !visible(&raw) => {
                first_error.get_or_insert_with(|| anyhow::anyhow!("transparent dock icon"));
            }
            Ok((raw, used)) => {
                let native_px = raw.width.max(raw.height);
                return Ok(Loaded { levels: super::resample::levels(&raw, sizes), used, native_px, source: i });
            }
            Err(e) => {
                log::debug!("dock icon: {:?} failed: {e:#}", srcs[i]);
                first_error.get_or_insert(e);
            }
        }
    }
    Err(first_error.unwrap_or_else(|| anyhow::anyhow!("no icon source")))
}

/// Loads the icon of the first source of `srcs` (in [`rank`] order) that gives a picture, for the biggest of `sizes`
/// (ascending), and returns one picture per size.
pub fn load_levels(srcs: &[IconSource], sizes: &[u32]) -> anyhow::Result<Loaded> {
    load_levels_in(srcs, sizes, &IconEnv::system())
}

/// One picture at exactly `px`, from the best source.
pub fn load_one(srcs: &[IconSource], px: u32) -> anyhow::Result<Bgra> {
    Ok(load_levels(srcs, &[px])?.levels.remove(0))
}

#[cfg(test)]
fn load_one_in(srcs: &[IconSource], px: u32, env: &IconEnv) -> anyhow::Result<Bgra> {
    Ok(load_levels_in(srcs, &[px], env)?.levels.remove(0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    static NEXT: AtomicU32 = AtomicU32::new(0);

    fn scratch(name: &str) -> PathBuf {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let d = std::env::temp_dir().join(format!("rf-iconload-{name}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn env_in(root: &Path) -> IconEnv {
        IconEnv {
            data_home: Some(root.to_path_buf()),
            data_dirs: Vec::new(),
            home_icons: None,
            config_dirs: Vec::new(),
        }
    }

    fn solid_png(path: &Path, size: u32, rgba: [u8; 4]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let img = image::RgbaImage::from_pixel(size, size, image::Rgba(rgba));
        img.save(path).unwrap();
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn center(b: &Bgra) -> [u8; 4] {
        let i = (((b.height / 2) * b.width + b.width / 2) * 4) as usize;
        [b.data[i], b.data[i + 1], b.data[i + 2], b.data[i + 3]]
    }

    #[test]
    fn a_png_from_the_hicolor_theme_is_read_for_a_desktop_app() {
        let root = scratch("png");
        let env = env_in(&root);
        solid_png(&root.join("icons/hicolor/48x48/apps/rf-dock-test.png"), 48, [230, 20, 20, 255]);
        let bgra = load_one_in(&[IconSource::Packaged("rf-dock-test.desktop".into())], 32, &env).unwrap();
        assert_eq!((bgra.width, bgra.height), (32, 32));
        assert_eq!(bgra.data.len(), (32 * 32 * 4) as usize);
        let px = center(&bgra);
        assert_eq!(px[3], 255);
        assert!(px[2] > 200 && px[0] < 50, "red is in the third BGRA byte: {px:?}");
        assert!(load_one_in(&[IconSource::Packaged("missing.desktop".into())], 32, &env).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_desktop_entrys_icon_name_and_absolute_path_are_used() {
        let root = scratch("desktop");
        let env = env_in(&root);
        solid_png(&root.join("icons/hicolor/48x48/apps/rf-dock-test.png"), 48, [20, 200, 30, 255]);
        write(
            &root.join("applications/rf-dock-alias.desktop"),
            "[Desktop Entry]\nType=Application\nName=Alias\nExec=/bin/true\nIcon=rf-dock-test\n",
        );
        let aliased = load_one_in(&[IconSource::Packaged("rf-dock-alias.desktop".into())], 32, &env).unwrap();
        assert_eq!((aliased.width, aliased.height), (32, 32));

        let own = root.join("own icon.png");
        solid_png(&own, 64, [20, 20, 220, 255]);
        write(
            &root.join("applications/rf-dock-own.desktop"),
            &format!("[Desktop Entry]\nType=Application\nName=Own\nExec=/bin/true\nIcon={}\n", own.display()),
        );
        let from_path = load_one_in(&[IconSource::Packaged("rf-dock-own.desktop".into())], 32, &env).unwrap();
        assert_eq!(center(&from_path)[0] > 180, true, "blue is in the first BGRA byte");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_svg_icon_is_drawn_at_the_asked_size() {
        let root = scratch("svg");
        let env = env_in(&root);
        write(
            &root.join("icons/hicolor/scalable/apps/rf-dock-svg.svg"),
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><rect fill="#ff0000" width="16" height="16"/></svg>"##,
        );
        let bgra = load_one_in(&[IconSource::Packaged("rf-dock-svg.desktop".into())], 48, &env).unwrap();
        assert_eq!((bgra.width, bgra.height), (48, 48));
        assert_eq!(bgra.data.len(), (48 * 48 * 4) as usize);
        let px = center(&bgra);
        assert!(px[0] <= 10 && px[1] <= 10 && px[2] >= 240 && px[3] >= 240, "solid red BGRA: {px:?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_chain_uses_the_first_source_that_gives_a_picture() {
        let root = scratch("chain");
        let env = env_in(&root);
        write(
            &root.join("icons/hicolor/scalable/apps/rf-dock-svg.svg"),
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><rect fill="#ff0000" width="16" height="16"/></svg>"##,
        );
        let loaded = load_levels_in(
            &[IconSource::Packaged("missing.desktop".into()), IconSource::Packaged("rf-dock-svg.desktop".into())],
            &[24, 48],
            &env,
        )
        .unwrap();
        assert_eq!(loaded.levels.len(), 2);
        assert_eq!((loaded.levels[0].width, loaded.levels[0].height), (24, 24));
        assert_eq!((loaded.levels[1].width, loaded.levels[1].height), (48, 48));
        assert_eq!(loaded.source, 1);
        assert_eq!(loaded.used, Used::Shell);
        assert_eq!(loaded.native_px, 48);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn file_and_unsupported_sources_are_safe_errors() {
        let root = scratch("file");
        let env = env_in(&root);
        let png = root.join("own.png");
        solid_png(&png, 16, [10, 20, 30, 255]);
        let got = load_one_in(&[IconSource::File(png.clone())], 32, &env).unwrap();
        assert_eq!((got.width, got.height), (32, 32));
        assert!(load_one_in(&[IconSource::File(root.join("missing.png"))], 32, &env).is_err());
        assert!(load_one_in(&[IconSource::Window(7)], 32, &env).is_err());
        assert!(load_one_in(&[IconSource::Resource { file: png, index: 0 }], 32, &env).is_err());
        assert!(load_one_in(&[], 32, &env).is_err());
        let broken = root.join("broken.png");
        std::fs::write(&broken, b"not a picture").unwrap();
        assert!(load_one_in(&[IconSource::File(broken)], 32, &env).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_transparent_picture_is_not_used() {
        let root = scratch("transparent");
        let env = env_in(&root);
        let empty = root.join("empty.png");
        solid_png(&empty, 32, [0, 0, 0, 0]);
        assert!(load_one_in(&[IconSource::File(empty)], 32, &env).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_shell_theme_name_and_a_system_data_folder_are_searched() {
        let root = scratch("shell");
        let user = root.join("home");
        let system = root.join("system");
        solid_png(&system.join("icons/hicolor/48x48/places/user-trash.png"), 48, [40, 40, 220, 255]);
        solid_png(&user.join("icons/hicolor/48x48/apps/rf-dock-png.png"), 48, [220, 40, 40, 255]);
        let env = IconEnv {
            data_home: Some(user),
            data_dirs: vec![system],
            home_icons: None,
            config_dirs: Vec::new(),
        };
        let loaded = load_levels_in(&[IconSource::Shell("user-trash".into())], &[32], &env).unwrap();
        assert_eq!(loaded.used, Used::Shell);
        assert_eq!(loaded.source, 0);
        assert!(center(&loaded.levels[0])[0] > 180, "blue trash icon");
        let png = load_one_in(&[IconSource::Packaged("rf-dock-png.desktop".into())], 32, &env).unwrap();
        assert!(center(&png)[2] > 180, "red icon from the user's hicolor folder");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_index_theme_directory_list_is_comma_separated() {
        let root = scratch("index");
        solid_png(&root.join("icons/Adwaita/48x48/apps/rf-index-test.png"), 48, [200, 120, 30, 255]);
        write(
            &root.join("icons/Adwaita/index.theme"),
            "[Icon Theme]\nName=Adwaita\nDirectories=16x16/apps,48x48/apps,scalable/apps,16x16/stock/chart\n",
        );
        write(&root.join("config/gtk-3.0/settings.ini"), "[Settings]\ngtk-icon-theme-name=Adwaita\n");
        let env = IconEnv {
            data_home: Some(root.clone()),
            data_dirs: Vec::new(),
            home_icons: None,
            config_dirs: vec![root.join("config")],
        };
        let got = load_one_in(&[IconSource::Packaged("rf-index-test.desktop".into())], 32, &env).unwrap();
        assert_eq!((got.width, got.height), (32, 32));
        assert_eq!(center(&got)[3], 255);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_desktop_icon_with_a_different_aspect_ratio_is_centred_unsquashed() {
        let root = scratch("aspect");
        let env = env_in(&root);
        let p = root.join("wide.png");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        let img = image::RgbaImage::from_pixel(64, 32, image::Rgba([0, 255, 0, 255]));
        img.save(&p).unwrap();
        let got = load_one_in(&[IconSource::File(p)], 32, &env).unwrap();
        assert_eq!((got.width, got.height), (32, 32));
        let top = &got.data[0..4];
        assert_eq!(top[3], 0, "the top band stays transparent");
        let mid = center(&got);
        assert_eq!(mid[3], 255);
        assert!(mid[1] > 200, "green is in the second BGRA byte: {mid:?}");
        let _ = std::fs::remove_dir_all(&root);
    }
}
