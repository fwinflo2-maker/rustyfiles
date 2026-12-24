//! File manager skins, independent of theme folders (issue 93).

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use gpui::{AnyElement, App, AppContext, Background, Bounds, BoxShadow, Div, FontWeight, Global, Hsla,
    InteractiveElement, IntoElement, ParentElement, Pixels, Role, SharedString, Stateful,
    StatefulInteractiveElement, Styled, Window, WindowControlArea, canvas, div, fill,
    linear_color_stop, linear_gradient, pattern_slash, point, px, rgb, size, transparent_black};
use rf_ui::FluentBuilder;
use rf_ui::scrollbar::{Scrollbar, Skin as ScrollbarSkin};
use rf_ui::{Icon, IconName, tokens::{caption, scroll}};

use crate::theme::{Palette, wash};
use crate::themes::{local, toml_text};

mod preview;
pub use preview::open as open_preview;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Style {
    Bluecurve,
    Clearlooks,
    /// Windows XP Luna.
    Luna,
    /// Windows Vista's glossy look.
    Aero,
    /// Solaris 9 (CDE): square, with 1 px bevels.
    Solaris,
    /// Windows 98 and Me: square, with 2 px bevels and the navy gradient title bar.
    Win98,
    Greylooks { light: f32, shade: f32 },
    Murrine(Murrine),
    Plastiq { radius: f32, glazed: bool },
    Watercolor,
}

/// What the Murrine engine options of a `gtkrc` change in the drawing (the colours come from the palette).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Murrine {
    /// Corner radius in px, from `roundness` (0 is 1 px, 1 is 3 px, then 1 px more each).
    pub radius: f32,
    /// `glazestyle`: 0 flat highlight, 1 curved, 2 concave.
    pub glaze: u8,
    /// `menubarstyle = 3`: the title bar is striped.
    pub stripes: bool,
    /// `contrast`: how dark the edges are (1.0 is the engine's default).
    pub contrast: f32,
    /// How strong the face gradient is (1.0 is MurrinaCandy's); from `gradient_shades`.
    pub depth: f32,
    /// The scrollbar thumb is the title bar's hatch on a see-through track (MurrinaCandy), not a plain bar.
    pub hatch: bool,
}

/// Murrine skins that are built in: key, name, options. Popularity is from memory, not measured.
pub const MURRINES: [(&str, &str, Murrine); 6] = [
    (MURRINA_CANDY, "MurrinaCandy", Murrine { radius: 3., glaze: 0, stripes: true, contrast: 1.0, depth: 1.0, hatch: true }),
    (MURRINA_CANDIDO, "MurrinaCandido", Murrine { radius: 4., glaze: 0, stripes: false, contrast: 0.65, depth: 0.5, hatch: false }),
    (MURRINA_GILOUCHE, "MurrinaGilouche", Murrine { radius: 3., glaze: 1, stripes: false, contrast: 1.0, depth: 1.0, hatch: false }),
    (MURRINA_AQUAISH, "MurrinaAquaIsh", Murrine { radius: 3., glaze: 1, stripes: false, contrast: 1.0, depth: 1.0, hatch: false }),
    (MURRINA_CAPPUCCINO, "MurrinaCappuccino", Murrine { radius: 3., glaze: 0, stripes: false, contrast: 1.5, depth: 1.0, hatch: false }),
    (MURRINE_NOX, "MurrineNOX", Murrine { radius: 4., glaze: 0, stripes: true, contrast: 1.0, depth: 1.3, hatch: false }),
];

impl Style {
    pub fn radius(self) -> Pixels {
        match self {
            Self::Greylooks { .. } => px(2.),
            Self::Plastiq { radius, .. } => px(radius),
            // roundness = 1 in MurrinaCandy's gtkrc looked square next to the rounded panes of the window.
            Self::Murrine(m) => px(m.radius),
            Self::Bluecurve => BLUECURVE_RADIUS,
            Self::Clearlooks => px(4.),
            Self::Luna | Self::Aero => px(3.),
            Self::Solaris | Self::Win98 => px(0.),
            // The reference bitmaps are square (only the selected tab is chamfered); 2 px softens the flat look.
            Self::Watercolor => px(2.),
        }
    }

    pub fn chrome(self, face: Hsla, pressed: bool) -> Background {
        let (light, shade) = match self {
            Self::Clearlooks => {
                // The reference's pressed button is darkest at the bottom (0.85 down to 0.80).
                // A dark face keeps a faint top light, 58% white made a glaring edge on it.
                let white = if face.l < 0.5 { 0.18 } else { 0.58 };
                let (top, bottom) = if pressed {
                    (wash(face, rgb(0).into(), 0.15), wash(face, rgb(0).into(), 0.20))
                } else {
                    (wash(face, rgb(0xffffff).into(), white), wash(face, rgb(0).into(), 0.07))
                };
                return linear_gradient(180., linear_color_stop(top, 0.), linear_color_stop(bottom, 1.));
            }
            Self::Murrine(m) => {
                let top = wash(face, rgb(0xffffff).into(), if pressed { 0.12 } else { 0.48 * m.depth });
                let bottom = wash(face, rgb(0).into(), if pressed { 0.15 } else { 0.06 * m.depth });
                return match m.glaze {
                    // a flat highlight over the top half
                    0 => linear_gradient(180., linear_color_stop(top, 0.37), linear_color_stop(bottom, 0.67)),
                    // curved: the light fades over the whole face
                    1 => linear_gradient(180., linear_color_stop(top, 0.), linear_color_stop(bottom, 1.)),
                    // concave: light at the bottom
                    _ => linear_gradient(180., linear_color_stop(bottom, 0.), linear_color_stop(top, 1.)),
                };
            }
            Self::Greylooks { light, shade } => (light, shade),
            Self::Plastiq { glazed: true, .. } => (0.32, 0.18),
            Self::Plastiq { .. } => (0.10, 0.14),
            Self::Bluecurve => (0.20, 0.13),
            Self::Watercolor => (0.04, 0.05),
            Self::Luna => {
                // XP's button is light and flat, and only its last rows darken; a gradient over the whole
                // face left a grey patch under the label.
                return if pressed {
                    linear_gradient(180., linear_color_stop(wash(face, rgb(0).into(), 0.10), 0.),
                        linear_color_stop(wash(face, rgb(0xffffff).into(), 0.30), 0.4))
                } else {
                    linear_gradient(180., linear_color_stop(wash(face, rgb(0xffffff).into(), 0.35), 0.6),
                        linear_color_stop(wash(face, rgb(0).into(), 0.08), 1.))
                };
            }
            Self::Solaris | Self::Win98 => (0., 0.),
            Self::Aero => {
                // Aero's glossy split: a light upper half over a darker lower half, with a hard step.
                let (top, bottom) = if pressed {
                    (wash(face, rgb(0).into(), 0.10), wash(face, rgb(0xffffff).into(), 0.10))
                } else {
                    (wash(face, rgb(0xffffff).into(), 0.50), wash(face, rgb(0).into(), 0.07))
                };
                return linear_gradient(180., linear_color_stop(top, 0.49), linear_color_stop(bottom, 0.51));
            }
        };
        let light = wash(face, rgb(0xffffff).into(), light);
        let dark = wash(face, rgb(0).into(), shade);
        let (top, bottom) = if pressed { (dark, face) } else { (light, dark) };
        linear_gradient(180., linear_color_stop(top, 0.), linear_color_stop(bottom, 1.))
    }

    pub fn surface<T: Styled>(self, control: T, face: Hsla, pressed: bool) -> T {
        match self {
            Self::Watercolor => bevel(control.rounded(self.radius()), face, pressed).bg(self.chrome(face, pressed)),
            Self::Greylooks { .. } => control.bg(self.chrome(face, pressed)),
            Self::Bluecurve => bevel(control, face, pressed).bg(self.chrome(face, pressed)),
            // CDE: one flat face with a 1 px light and dark edge, swapped when pressed.
            Self::Solaris => bevel(control, face, pressed),
            Self::Win98 => win98_bevel(control, face, pressed, false),
            Self::Clearlooks | Self::Luna | Self::Aero | Self::Murrine(_) | Self::Plastiq { .. } => {
                let mut control = control.bg(self.chrome(face, pressed));
                let rim = if pressed { rgb(0) } else { rgb(0xffffff) };
                let depth = if matches!(self, Self::Plastiq { glazed: true, .. }) { 2. } else { 1. };
                control.style().box_shadow = Some(vec![
                    BoxShadow::new(px(0.), px(depth), wash(face, rim.into(), 0.45)).inset(),
                ]);
                control
            }
        }
    }

    pub fn well<T: Styled>(self, control: T, face: Hsla) -> T {
        let control = control.rounded(self.radius());
        match self {
            Self::Bluecurve => bevel(control, face, true),
            Self::Watercolor => bevel(control, face, true).border_1().border_color(wash(face, rgb(0).into(), 0.28)),
            Self::Greylooks { .. } => control.bg(face),
            Self::Solaris => bevel(control, face, true),
            Self::Win98 => win98_field(control, face),
            Self::Luna => control.bg(face).border_1().border_color(rgb(0x7b9ebd)),
            Self::Clearlooks | Self::Aero | Self::Murrine(_) => {
                let mut control = control.bg(face).border_1().border_color(wash(face, rgb(0).into(), 0.35));
                // Clearlooks entries have a 1 px inner border.
                let depth = if self == Self::Clearlooks { 1. } else { 2. };
                control.style().box_shadow = Some(vec![
                    BoxShadow::new(px(0.), px(depth), wash(face, rgb(0).into(), 0.19)).inset(),
                ]);
                control
            }
            Self::Plastiq { .. } => {
                let mut control = control.bg(face);
                control.style().box_shadow = Some(vec![
                    BoxShadow::new(px(0.), px(2.), wash(face, rgb(0).into(), 0.20)).inset(),
                ]);
                control
            }
        }
    }
}

impl Style {
    /// Skins that draw buttons, tabs and fields from `surface` and `well` (Clearlooks has its own tabs).
    pub fn chromed(self) -> bool {
        matches!(self, Self::Murrine(_) | Self::Luna | Self::Aero | Self::Solaris | Self::Win98)
    }

    /// Skins whose progress bars use `progress_fill`.
    /// Skins that draw the window's caption buttons themselves (on Windows).
    pub fn draws_caption_buttons(self) -> bool {
        cfg!(target_os = "windows") && matches!(self, Self::Luna | Self::Aero | Self::Solaris | Self::Win98)
    }

    pub fn has_progress_fill(self) -> bool {
        matches!(self, Self::Clearlooks | Self::Luna | Self::Aero | Self::Solaris | Self::Win98)
    }
}

/// Built-in skins that are not Murrine: key, name and style.
pub const ERAS: [(&str, &str, Style); 4] = [
    (XP_LUNA, "Windows XP Luna", Style::Luna),
    (AERO, "Aero", Style::Aero),
    (SOLARIS_9, "Solaris 9", Style::Solaris),
    (WIN98, "Windows 98 / Me", Style::Win98),
];

pub const XP_LUNA: &str = ":xp-luna";
pub const AERO: &str = ":aero";
pub const SOLARIS_9: &str = ":solaris-9";
pub const WIN98: &str = ":win98";
/// The second palette of the Windows 98 skin: Windows Me's colours.
pub const WIN_ME: &str = ":win-me";
pub const WATERCOLOR: &str = ":watercolor";
pub const BLUECURVE: &str = ":bluecurve";
pub const CLEARLOOKS: &str = ":clearlooks";
pub const MURRINA_CANDY: &str = ":murrina-candy";
pub const MURRINA_CANDIDO: &str = ":murrina-candido";
pub const MURRINA_GILOUCHE: &str = ":murrina-gilouche";
pub const MURRINA_AQUAISH: &str = ":murrina-aquaish";
pub const MURRINA_CAPPUCCINO: &str = ":murrina-cappuccino";
pub const MURRINE_NOX: &str = ":murrine-nox";
pub const BLUECURVE_RADIUS: Pixels = px(4.);

pub fn selection(name: &str) -> &str {
    match name {
        "Greylooks" | "Greylooks GTK2" => BLUECURVE,
        ":plastiq" | "MurrinaBlue" => CLEARLOOKS,
        "MurrinaCandy" => MURRINA_CANDY,
        _ => name,
    }
}

#[derive(Default)]
struct Active {
    name: Option<Arc<str>>,
    style: Option<Style>,
}

static ACTIVE: parking_lot::RwLock<Active> = parking_lot::const_rwlock(Active { name: None, style: None });
/// Lock-free fast path for `style()` when no skin is active (the default).
static HAS_SKIN: AtomicBool = AtomicBool::new(false);

fn set_active(active: Active) {
    let has = active.style.is_some();
    let mut slot = ACTIVE.write();
    *slot = active;
    HAS_SKIN.store(has, Ordering::Release);
}

#[derive(Default)]
struct Folders {
    scanned: Option<Instant>,
    scanning: bool,
    names: Vec<String>,
}

impl Global for Folders {}

/// The palette that goes with a built-in skin, chosen when the skin is.
pub fn preferred_palette(skin: &str) -> Option<&'static str> {
    match skin {
        BLUECURVE => Some(BLUECURVE),
        CLEARLOOKS => Some(CLEARLOOKS),
        WATERCOLOR => Some(WATERCOLOR),
        _ => MURRINES.iter().map(|(key, ..)| *key).chain(ERAS.iter().map(|(key, ..)| *key)).find(|key| *key == skin),
    }
}

pub fn dir() -> Option<PathBuf> {
    crate::settings::app_dir().map(|dir| dir.join("skins"))
}

pub fn choices(cx: &mut App) -> Vec<String> {
    let folders = cx.default_global::<Folders>();
    let names = folders.names.clone();
    if !folders.scanning && folders.scanned.is_none_or(|at| at.elapsed() >= Duration::from_secs(5)) {
        folders.scanning = true;
        let job = cx.background_spawn(async {
            let Some(dir) = dir().filter(|dir| local(dir, true)) else { return Vec::new() };
            let mut names: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten()
                .filter(|entry| local(&entry.path(), true))
                .filter_map(|entry| entry.file_name().into_string().ok())
                .filter(|name| folder_name(name) && selection(name) == name)
                .collect();
            names.sort_by_key(|name| name.to_lowercase());
            names
        });
        cx.spawn(async move |cx| {
            let names = job.await;
            cx.update(|cx| {
                let folders = cx.default_global::<Folders>();
                folders.scanning = false;
                folders.scanned = Some(Instant::now());
                if folders.names != names {
                    folders.names = names;
                    cx.refresh_windows();
                }
            });
        }).detach();
    }
    names
}

fn folder_name(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('.') && !name.ends_with(['.', ' '])
        && !name.contains(['/', '\\', ':']) && !name.contains(char::is_control)
}

pub fn style() -> Option<Style> {
    if !HAS_SKIN.load(Ordering::Acquire) {
        return None;
    }
    ACTIVE.read().style
}

pub fn label(name: &str) -> String {
    match selection(name) {
        "" => crate::t!("Yok").into(),
        BLUECURVE => "Bluecurve".into(),
        CLEARLOOKS => "Clearlooks".into(),
        key if ERAS.iter().any(|(k, ..)| *k == key) => ERAS.iter().find(|(k, ..)| *k == key).map_or_else(String::new, |(_, label, _)| (*label).to_owned()),
        key if MURRINES.iter().any(|(k, ..)| *k == key) => MURRINES.iter().find(|(k, ..)| *k == key).map_or_else(String::new, |(_, label, _)| (*label).to_owned()),
        WATERCOLOR => "Watercolor".into(),
        name => name.into(),
    }
}

pub fn skin_tab<T: Styled>(tab: T, p: &Palette) -> T {
    let Some(style) = style() else { return tab.bg(p.tab_active) };
    if style == Style::Bluecurve {
        let face = wash(p.tab_active, p.accent, 0.15);
        return style.surface(tab.rounded_t(style.radius()).border_1().border_color(p.accent), face, false)
            .border_b_0();
    }
    if style == Style::Watercolor {
        return watercolor_tab(tab, p, p.content_bg);
    }
    if style == Style::Clearlooks {
        return clearlooks_tab(tab, p, p.window_bg, true);
    }
    if style.chromed() {
        return murrina_candy_tab(tab, p, true);
    }
    style.surface(tab.rounded(style.radius()).border_1().border_color(p.border), p.tab_active, false)
}

pub fn watercolor_tab<T: Styled>(tab: T, p: &Palette, panel: Hsla) -> T {
    tab.rounded_b(px(0.)).rounded_t(Style::Watercolor.radius()).border_1().border_b_0().border_color(p.border).bg(panel)
}

pub fn clearlooks_tab<T: Styled>(tab: T, p: &Palette, panel: Hsla, selected: bool) -> T {
    let tab = tab.rounded_b(px(0.)).rounded_t(Style::Clearlooks.radius()).border_1();
    if selected {
        // The reference's active tab has a dark-blue border, an accent strip on top and a body lighter
        // than the panel; the strip alone vanished on the accent title bar.
        let top = wash(panel, rgb(0xffffff).into(), if p.dark { 0.10 } else { 0.65 });
        let mut tab = tab.border_b_0().border_color(wash(p.accent, rgb(0).into(), 0.42))
            .bg(linear_gradient(180., linear_color_stop(top, 0.), linear_color_stop(panel, 1.)));
        tab.style().box_shadow = Some(vec![BoxShadow::new(px(0.), px(3.), p.accent).inset()]);
        tab
    } else {
        // Idle tabs stay quiet, so the active one stands out. The shaded look is the hover (clearlooks_tab_hover).
        tab.border_color(wash(panel, p.text, 0.16)).bg(p.hover.opacity(0.55))
    }
}

pub fn clearlooks_tab_hover<T: StatefulInteractiveElement>(tab: T, p: &Palette, panel: Hsla) -> T {
    let shaded = Style::Clearlooks.chrome(wash(panel, p.text, 0.05), false);
    tab.hover(move |s| s.bg(shaded))
}

pub fn murrina_candy_tab<T: Styled>(tab: T, p: &Palette, selected: bool) -> T {
    let style = self::style().filter(|s| s.chromed()).unwrap_or(Style::Murrine(MURRINES[0].2));
    let face = solid(if selected { p.tab_active } else { p.card_bg }, p.window_bg);
    let tab = tab.rounded_b(px(0.)).rounded_t(style.radius()).border_1().border_color(p.border);
    match style {
        // XP: the open tab has the orange strip on top, the others are a paler shade.
        Style::Luna if selected => {
            let mut tab = tab.border_b_0().border_color(rgb(0xeb972e)).bg(p.tab_active);
            tab.style().box_shadow = Some(vec![BoxShadow::new(px(0.), px(3.), rgb(0xffc73c).into()).inset()]);
            tab
        }
        Style::Solaris if !selected => style.surface(tab, wash(p.window_bg, rgb(0).into(), 0.08), false),
        // Windows 98: the open tab is white with a dark outline and open at the bottom, the others are a
        // darker grey, lower and framed lighter, with a 2 px cut at the top corners.
        Style::Win98 => {
            let tab = tab.rounded_t(px(2.));
            if selected {
                tab.border_b_0().border_color(wash(p.window_bg, rgb(0).into(), 0.55)).bg(Hsla { a: 1., ..p.content_bg })
            } else {
                tab.border_color(wash(p.window_bg, rgb(0).into(), 0.35)).bg(wash(p.window_bg, rgb(0).into(), 0.12))
            }
        }
        _ => style.surface(if selected { tab.border_b_0() } else { tab }, face, false),
    }
}

fn watercolor_caption(p: &Palette) -> Hsla {
    let lightness = if p.titlebar_bg.a > 0. {
        p.titlebar_bg.l
    } else if p.dark {
        0.32
    } else {
        0.64
    };
    Hsla { a: 1., l: lightness, ..p.accent }
}

/// Windows 11 rounds the corners of a window that is not maximized or full screen, and cuts a square
/// bar's frame at them. Windows 10 windows stay square.
fn window_rounded(window: &Window) -> bool {
    #[cfg(windows)]
    {
        rf_win::osver::build() >= 22000 && !window.is_maximized() && !window.is_fullscreen()
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        false
    }
}

/// The 8 px of the window's corner (theme::RADIUS), less the 1 px frame for what sits inside it.
const WINDOW_CORNER: Pixels = px(8.);

fn title_frame_with<T: Styled>(bar: T, p: &Palette, active: bool, rounded: bool) -> T {
    match style() {
        Some(Style::Watercolor) => {
            let bar = bar.border_1().border_color(wash(watercolor_caption(p), p.text, 0.48));
            if rounded { bar.rounded_t(WINDOW_CORNER) } else { bar }
        }
        Some(Style::Solaris) => {
            let face = folder_bar(p).map_or_else(|| Hsla::from(rgb(if active { 0xb24d7a } else { 0xaeb2c3 })),
                |bar| if active { bar } else { wash(bar, p.window_bg, 0.40) });
            bevel(bar, face, false)
        }
        Some(Style::Clearlooks) => bar.text_color(title_text(p, active).unwrap_or(p.text)),
        _ => bar,
    }
}

pub fn title_bar(p: &Palette, height: Pixels, window: &Window, content: impl IntoElement) -> rf_ui::title_bar::TitleBar {
    let mut bar = p.title_bar(height, content);
    let Some(active_style) = style() else { return bar };
    let active = window.is_window_active();
    let palette = *p;
    let rounded = window_rounded(window);
    bar = bar
        .window_controls(!own_caption_buttons())
        .background(skin_titlebar(p, active))
        .border_bottom(active_style != Style::Bluecurve)
        .frame(move |bar| title_frame_with(bar, &palette, active, rounded));
    if let Some(underlay) = title_underlay(p, window, height) {
        bar = bar.underlay(underlay);
    }
    if let Some(controls) = title_caption_controls(p, window, height, active, true) {
        bar = bar.overlay_controls(controls);
    }
    bar
}

/// Corner radius for a row or a small button: none in the square skins (Windows 98, Solaris 9), else `default`.
pub fn corner(default: Pixels) -> Pixels {
    if style().is_some_and(|s| s.radius() == px(0.)) { px(0.) } else { default }
}

/// The colour of a sidebar icon. Windows 98 draws its places in the colours of its own Explorer icons (folders
/// yellow, the Desktop teal, drives grey); the kit's line icons take the darker shade of each, which reads on
/// the grey. Tag colours and the other skins keep `color`.
pub fn icon_tint(icon: &IconName, color: Hsla) -> Hsla {
    use IconName as I;
    if style() != Some(Style::Win98) {
        return color;
    }
    let tint = match icon {
        I::Folder | I::FileText | I::Library | I::Star | I::Pin => 0x9a7b00,
        I::Monitor | I::Image | I::Camera | I::Network | I::Server => 0x008080,
        I::Download | I::ArrowDownToLine => 0x007f00,
        I::Music => 0x800080,
        I::Video => 0x000080,
        I::House | I::Cloud => 0x0050b0,
        I::HardDrive | I::Usb | I::Disc3 | I::Trash | I::Settings | I::SquareTerminal | I::Code => 0x404040,
        _ => return color,
    };
    rgb(tint).into()
}

/// Windows 2000 and Me's folder "web view" (issue 93), drawn here (no bitmap of theirs): a pale sky with soft
/// clouds in the pane's top left corner, cut off by a smooth concave curve, the 32 px icon, the title in bold
/// and the rule of four colours under it. `icon` is the item's own Windows icon where there is one. The sky
/// bleeds into the pane's 12 px padding and reaches below the header.
pub fn web_view_header(p: &Palette, icon: AnyElement, title: SharedString) -> Div {
    div().relative().flex().flex_col().flex_shrink_0()
        .child(web_view_sky(p).absolute().left(px(-12.)).top(px(-12.)))
        .child(div().relative().pt(px(4.)).child(icon))
        .child(div().relative().pt(px(8.)).font_family("Tahoma").text_size(px(20.)).font_weight(FontWeight::BOLD)
            .text_color(p.text).truncate().child(title))
        .child(web_view_rule().relative().mt(px(4.)))
}

/// The sky: a 135 degree wash, saturated only in the very corner, white clouds made of blurred circles, then a
/// large circle in the pane's colour with a blurred edge, centred off the bottom right, whose rim is the concave
/// curve from the left side (below the middle) to near the top right corner. Its edge covers the box's own
/// right and bottom sides, so no hard edge shows.
fn web_view_sky(p: &Palette) -> Div {
    let ground = Hsla { a: 1., ..p.content_bg };
    let blob = |x: f32, y: f32, d: f32, color: Hsla, blur: f32| {
        let mut b = div().absolute().left(px(x)).top(px(y)).size(px(d)).rounded_full().bg(color);
        b.style().box_shadow = Some(vec![BoxShadow { color, offset: point(px(0.), px(0.)), blur_radius: px(blur), spread_radius: px(blur / 3.), inset: false }]);
        b
    };
    let (corner, baby) = if p.dark { (rgb(0x3a5f86), rgb(0x2c4258)) } else { (rgb(0x8ec4f0), rgb(0xd3e9fa)) };
    let (corner, baby): (Hsla, Hsla) = (corner.into(), baby.into());
    let cloud = if p.dark { Hsla::from(rgb(0x5c7590)).opacity(0.55) } else { Hsla::from(rgb(0xffffff)).opacity(0.85) };
    div().w(px(210.)).h(px(170.)).overflow_hidden()
        .child(div().absolute().inset_0().bg(linear_gradient(135., linear_color_stop(corner, 0.), linear_color_stop(baby, 0.32))))
        .child(blob(-30., -24., 70., corner, 22.))
        // (overlapping, heavily blurred: one soft bank rather than separate puffs)
        .child(blob(26., 10., 30., cloud.opacity(cloud.a * 0.7), 18.))
        .child(blob(48., 20., 24., cloud.opacity(cloud.a * 0.7), 16.))
        .child(blob(72., 6., 20., cloud.opacity(cloud.a * 0.6), 14.))
        .child(blob(4., 52., 26., cloud.opacity(cloud.a * 0.6), 18.))
        // centre (205, 245), radius 246: the rim passes the left side at about 100 px and the top near 185 px
        .child(blob(-41., -1., 492., ground, 28.))
}

/// The web view's rule: 3 px in four equal parts, red-orange, yellow, green and light blue, each blending into the
/// next over its last few percent.
pub fn web_view_rule() -> Div {
    const COLORS: [u32; 4] = [0xff3300, 0xffcc00, 0x66cc33, 0x0099ff];
    div().w_full().h(px(3.)).flex().children(COLORS.iter().enumerate().map(|(i, &c)| {
        let next = COLORS.get(i + 1).copied().unwrap_or(c);
        div().flex_1().h_full().bg(linear_gradient(90., linear_color_stop(Hsla::from(rgb(c)), 0.94), linear_color_stop(Hsla::from(rgb(next)), 1.)))
    }))
}

/// The web view's "See also" link: blue, underlined under the pointer.
pub fn web_view_link(p: &Palette, id: &'static str, label: SharedString) -> Stateful<Div> {
    let blue: Hsla = if p.dark { p.accent } else { rgb(0x0000ff).into() };
    div().id(id).font_family("Tahoma").text_size(px(11.)).text_color(blue).cursor_pointer()
        .hover(|s| s.underline()).child(label)
}

/// A Windows 98 folder in 32 px, for the web view's header where there is no Windows icon to show.
pub fn web_view_folder() -> AnyElement {
    let edge = Hsla::from(rgb(0x7f6000));
    div().relative().size(px(32.))
        .child(div().absolute().left(px(2.)).top(px(5.)).w(px(12.)).h(px(5.)).border_1().border_color(edge).bg(rgb(0xf3d36b)))
        .child(div().absolute().left(px(2.)).top(px(9.)).w(px(28.)).h(px(19.)).border_1().border_color(edge)
            .bg(linear_gradient(180., linear_color_stop(Hsla::from(rgb(0xfff2a8)), 0.), linear_color_stop(Hsla::from(rgb(0xe8bd45)), 1.))))
        .into_any_element()
}

/// The face of a text field: solid, since the frame is drawn over it, even when the palette's `content_bg`
/// is translucent over a glass backdrop. Other skins keep it.
pub fn field_face(face: Hsla) -> Hsla {
    if style() == Some(Style::Win98) { Hsla { a: 1., ..face } } else { face }
}

/// A white text field with Windows 98's sunken frame, which is its only border.
pub fn win98_field<T: Styled>(control: T, face: Hsla) -> T {
    win98_bevel(control, Hsla { a: 1., ..face }, true, true)
}

/// A raised grey button (a combo's chevron button), pressed or not.
pub fn win98_button<T: Styled>(control: T, face: Hsla, pressed: bool) -> T {
    win98_bevel(control, Hsla { a: 1., ..face }, pressed, false)
}

/// The border drawn around a text field, outside any skin bevel. Windows 98's bevel is its frame.
pub fn field_edge(p: &Palette, focused: bool) -> Hsla {
    if style() == Some(Style::Win98) { transparent_black() } else if focused { focus_border(p) } else { p.border }
}

/// Border of a focused text field: Clearlooks uses a dark blue (#4b6e99 in the reference).
pub fn focus_border(p: &Palette) -> Hsla {
    if style() == Some(Style::Clearlooks) { wash(p.accent, rgb(0).into(), 0.30) } else { p.accent }
}

/// Colour of the title bar's text and icons, for the skins that change it. Clearlooks' metacity theme draws
/// the active title white with a dark halo (the kit cannot draw the halo) and the unfocused one muted grey.
/// `color` laid over `base`: theme folders from the add-ons give translucent hovers, borders and selections,
/// and a skin's faces, which are drawn in layers, need solid ones.
fn solid(color: Hsla, base: Hsla) -> Hsla {
    wash(Hsla { a: 1., ..base }, Hsla { a: 1., ..color }, color.a)
}

/// Black or white text, whichever reads on `bg`.
fn ink_on(bg: Hsla) -> Hsla {
    if bg.l > 0.55 { rgb(0).into() } else { rgb(0xffffff).into() }
}

/// The title bar colour of a theme folder, for the skins that otherwise use their own: XP, Aero, CDE and 98.
/// Their bars are the coloured part of the look, so it is the theme's accent, not its (usually plain) bar colour.
fn folder_bar(p: &Palette) -> Option<Hsla> {
    crate::themes::folder_colors(p.dark).then(|| solid(p.accent, p.window_bg))
}

pub fn title_text(p: &Palette, active: bool) -> Option<Hsla> {
    if matches!(style()?, Style::Luna | Style::Aero | Style::Solaris | Style::Win98)
        && let Some(bar) = folder_bar(p)
    {
        let text = ink_on(bar);
        return Some(if active { text } else { solid(text.opacity(0.6), bar) });
    }
    match style()? {
        Style::Clearlooks => Some(if active { rgb(0xffffff).into() } else { wash(p.window_bg, p.text, 0.55) }),
        // These three draw their own title bar colours (see `skin_titlebar_for`), so the text is fixed too.
        Style::Luna => Some(rgb(if active { 0xffffff } else { 0xd8e4f8 }).into()),
        Style::Aero => Some(rgb(if active { 0x000000 } else { 0x4c4c4c }).into()),
        Style::Solaris => Some(if active { rgb(0xffffff).into() } else { rgb(0).into() }),
        Style::Win98 => Some(rgb(if active { 0xffffff } else { 0xd4d0c8 }).into()),
        _ => None,
    }
}

pub fn skin_titlebar(p: &Palette, active: bool) -> Background {
    style().map_or_else(|| p.titlebar_bg.into(), |style| skin_titlebar_for(style, p, active))
}

fn skin_titlebar_for(style: Style, p: &Palette, active: bool) -> Background {
    if matches!(style, Style::Luna | Style::Aero | Style::Solaris | Style::Win98)
        && let Some(base) = folder_bar(p)
    {
        // A theme folder gives the colour; the skin keeps its shape.
        let base = if active { base } else { wash(base, p.window_bg, 0.40) };
        let white: Hsla = rgb(0xffffff).into();
        return match style {
            Style::Luna => linear_gradient(180., linear_color_stop(wash(base, white, 0.25), 0.), linear_color_stop(base, 0.45)),
            Style::Aero => linear_gradient(180., linear_color_stop(wash(base, white, 0.18), 0.49), linear_color_stop(base, 0.51)),
            Style::Win98 => linear_gradient(90., linear_color_stop(wash(base, rgb(0).into(), 0.40), 0.), linear_color_stop(base, 1.)),
            _ => base.into(),
        };
    }
    if style == Style::Watercolor {
        let face = watercolor_caption(p);
        // The reference's inactive caption is darker than the active one.
        return if active { face } else { wash(face, rgb(0).into(), 0.30) }.into();
    }
    if style == Style::Clearlooks {
        // Unfocused Clearlooks windows get a grey bar, not the accent.
        return if active { clearlooks_accent_fill(p.accent) } else { style.chrome(p.window_bg, false) };
    }
    match style {
        // XP: bright top over the blue; the inactive bar washes toward the window colour.
        // The colours of each system's own title bar, whatever the palette: XP's blue with a bright top
        // (the darker lower band and the highlight are drawn by `era_title_art`), Aero's pale glass
        // blue, CDE's magenta.
        Style::Luna => {
            let (top, mid) = if active { (0x3f97ff, 0x0055e5) } else { (0x9db9eb, 0x7b97e0) };
            return linear_gradient(180., linear_color_stop(Hsla::from(rgb(top)), 0.),
                linear_color_stop(Hsla::from(rgb(mid)), 0.45)).into();
        }
        Style::Aero => {
            // Glass: a lighter upper half over the blue, with a hard step like the buttons.
            let (top, bottom) = if active { (0x9fc3e8, 0x7da8d8) } else { (0xc9d9ea, 0xb4c8de) };
            return linear_gradient(180., linear_color_stop(Hsla::from(rgb(top)), 0.49),
                linear_color_stop(Hsla::from(rgb(bottom)), 0.51)).into();
        }
        Style::Solaris => return Hsla::from(rgb(if active { 0xb24d7a } else { 0xaeb2c3 })).into(),
        // navy to light blue, left to right; grey to light grey when inactive
        Style::Win98 => {
            let (left, right) = if active { (p.accent, p.titlebar_bg) } else { (Hsla::from(rgb(0x808080)), Hsla::from(rgb(0xb5b5b5))) };
            return linear_gradient(90., linear_color_stop(left, 0.), linear_color_stop(right, 1.)).into();
        }
        _ => {}
    }
    let face = match style {
        Style::Bluecurve if active => wash(p.titlebar_bg, p.accent, 0.56),
        Style::Bluecurve => wash(p.titlebar_bg, p.window_bg, 0.50),
        _ => p.titlebar_bg,
    };
    style.chrome(face, false)
}

pub fn bluecurve_top_tab<T: Styled>(tab: T, p: &Palette, toolbar_face: Hsla) -> T {
    let top = wash(p.tab_active, p.accent, 0.18);
    tab.rounded_t(BLUECURVE_RADIUS).rounded_b(px(0.))
        .border_1().border_b_0().border_color(p.accent)
        .bg(linear_gradient(180., linear_color_stop(top, 0.), linear_color_stop(toolbar_face, 1.)))
}

// shortcut: the last window's scale factor, set while its title bar is drawn; the kit gives the
// scrollbar styles no window, so a second monitor with another scale can show a slightly off hatch.
static SCALE: AtomicU32 = AtomicU32::new(0x3f80_0000);

/// Diagonal lines `line` device pixels thick with `gap` between them, both measured across a row. Whole
/// device pixels keep the lines from beating against the pixel grid (moire), which fractional pitches like
/// 4.5 px did at 150% scale. Bluecurve's own pitch is 3 px: the 2 px line every 9 px used before read as
/// separate stripes, not as the fine texture of the original.
fn hatch(color: Hsla, line: f32, gap: f32) -> Background {
    let scale = f32::from_bits(SCALE.load(Ordering::Relaxed)).max(0.5);
    pattern_slash(color, line / scale, gap / scale)
}

/// The fine, faint lines over a title bar: 1 px every 3.
fn title_hatch(color: Hsla) -> Background {
    hatch(color, 1., 2.)
}

/// A hatched scrollbar thumb: 2 px lines with a 1 px gap, so it reads as the accent with a fine texture. The kit
/// paints the thumb as one fill, so the original's small grip in the middle cannot be drawn.
fn thumb_hatch(color: Hsla) -> Background {
    hatch(color, 2., 1.)
}

fn title_underlay(p: &Palette, window: &Window, height: Pixels) -> Option<Div> {
    match style()? {
        Style::Bluecurve => {
            SCALE.store(window.scale_factor().to_bits(), Ordering::Relaxed);
            Some(div().absolute().inset_0().bg(title_hatch(p.text.opacity(0.20))))
        }
        Style::Murrine(m) if m.stripes => {
            SCALE.store(window.scale_factor().to_bits(), Ordering::Relaxed);
            Some(div().absolute().inset_0().bg(title_hatch(p.text.opacity(0.10))))
        }
        Style::Watercolor if window.is_window_active() => {
            let face = watercolor_caption(p);
            let shade = wash(face, rgb(0).into(), 0.18);
            let light = wash(face, rgb(0xffffff).into(), 0.20);
            // CaptionBG.bmp keeps its right 141 px unstretched: a 5 px grid of 4 px squares (1 px gaps)
            // where the bar darkens, 16 squares in 4 tones over a 20 px ramp. Sizes round to whole device
            // pixels so the squares stay crisp at 125% and 150%.
            let scale = window.scale_factor().max(0.5);
            let device = |n: f32| (n * scale).round().max(1.) / scale;
            let (square, gap) = (device(4.), device(1.));
            let pitch = square + gap;
            let top = ((f32::from(height) - 2. - (4. * pitch - gap)) * scale / 2.).round() / scale;
            // (row, column, how far toward the dark end; negative is the light square)
            const CELLS: [(f32, f32, f32); 16] = [
                (0., 0., -1.), (0., 1., 0.), (0., 2., 0.6), (0., 3., 0.4),
                (1., 0., 0.), (1., 1., -1.), (1., 2., 0.), (1., 4., 0.95),
                (2., 0., 0.), (2., 1., 0.), (2., 2., 0.6), (2., 3., 0.),
                (3., 0., 0.), (3., 1., -1.), (3., 2., 0.), (3., 4., 0.),
            ];
            Some(div().absolute().inset_0().child(
                div().absolute().right(px(1.)).top(px(1.)).bottom(px(1.)).w(px(28. * pitch))
                    .when(window_rounded(window), |d| d.rounded_tr(WINDOW_CORNER - px(1.)))
                    .bg(linear_gradient(90., linear_color_stop(face, 0.6 / 28.),
                        linear_color_stop(shade, 4.6 / 28.)))
                    .children(CELLS.map(|(row, col, tone)| {
                        let color = if tone < 0. { light } else { wash(face, shade, tone) };
                        div().absolute().left(px(gap + col * pitch)).top(px(top + row * pitch))
                            .w(px(square)).h(px(square)).bg(color)
                    }))))
        }
        Style::Luna if folder_bar(p).is_none() => {
            // The darker band and the lighter lower band of XP's blue, below its bright top.
            let active = window.is_window_active();
            let (mid, low) = if active { (0x0055e5, 0x1f7bff) } else { (0x7b97e0, 0x82a9e9) };
            Some(div().absolute().left_0().right_0().top(px(f32::from(height) * 0.50)).bottom_0()
                .bg(linear_gradient(180., linear_color_stop(Hsla::from(rgb(mid)), 0.), linear_color_stop(Hsla::from(rgb(low)), 0.7))))
        }
        Style::Aero => {
            // Glass: a soft diagonal sheen from the left, a bright top edge and a dark foot.
            let active = window.is_window_active();
            let white: Hsla = rgb(0xffffff).into();
            Some(div().absolute().inset_0()
                .child(div().absolute().inset_0()
                    .bg(linear_gradient(100., linear_color_stop(white.opacity(if active { 0.42 } else { 0.25 }), 0.),
                        linear_color_stop(white.opacity(0.), 0.65))))
                .child(div().absolute().left_0().right_0().top_0().h(px(1.)).bg(white.opacity(0.6)))
                .child(div().absolute().left_0().right_0().bottom_0().h(px(1.)).bg(Hsla::from(rgb(0x4e5761)).opacity(0.7))))
        }
        _ => None,
    }
}

/// Custom window caption buttons on Windows for the skins that draw their own (`own_caption_buttons`).
fn title_caption_controls(p: &Palette, window: &Window, height: Pixels, active: bool, live: bool) -> Option<Div> {
    if !cfg!(target_os = "windows") {
        return None;
    }
    let h = f32::from(height);
    let themed = folder_bar(p);
    match style()? {
        Style::Win98 => Some(win98_caption_buttons(p, window, h, live)),
        style @ (Style::Luna | Style::Aero) => Some(era_caption_buttons(style, p, window, h, active, live, themed)),
        Style::Solaris => Some(solaris_caption_buttons(p, window, h, active, live, themed)),
        _ => None,
    }
}

/// Solaris 9 (CDE) caption buttons, drawn and hit-tested like Windows 98 / XP / Aero.
fn solaris_caption_buttons(p: &Palette, window: &Window, h: f32, active: bool, live: bool, themed: Option<Hsla>) -> Div {
    use IconName as I;
    use WindowControlArea as Area;
    let cell = f32::from(caption::BUTTON);
    let white: Hsla = rgb(0xffffff).into();
    let controls = window.window_controls();
    let maximized = window.is_maximized();
    let kinds: Vec<u8> = [Some(2u8), controls.maximize.then_some(1), controls.minimize.then_some(0)].into_iter().flatten().collect();
    // Keep custom caption buttons as a flex sibling after the drag strip so `WindowControlArea::Drag`
    // never overlaps their hitboxes (GPUI checks `window_control_hitboxes` in insertion order).
    let mut row = div().relative().h_full().w(px(kinds.len() as f32 * cell)).flex_shrink_0();
    for (i, kind) in kinds.into_iter().enumerate() {
        let k = usize::from(kind);
        let glyph = match kind {
            0 => I::WindowMinimize,
            1 if maximized => I::WindowRestore,
            1 => I::WindowMaximize,
            _ => I::WindowClose,
        };
        let label = match kind {
            0 => crate::t!("Simge durumuna küçült"),
            1 if maximized => crate::t!("Önceki boyut"),
            1 => crate::t!("Ekranı kapla"),
            _ => crate::t!("Kapat"),
        };
        let group: &'static str = ["caption-min", "caption-max", "caption-close"][k];
        let button_id: &'static str = ["caption-min-art", "caption-max-art", "caption-close-art"][k];
        let slot = div().id(group).group(group).absolute().right(px(i as f32 * cell)).top_0().w(px(cell)).h(px(h))
            .flex().items_center().justify_center();
        let slot = if live {
            slot.role(Role::Button).aria_label(label).window_control_area([Area::Min, Area::Max, Area::Close][k])
        } else {
            slot
        };
        let btn_size = (h - 12.).clamp(16., 22.);
        let face = themed.map_or_else(|| Hsla::from(rgb(if active { 0xb24d7a } else { 0xaeb2c3 })), |b| if active { b } else { wash(b, p.window_bg, 0.40) });
        let glyph_color = if themed.is_some() { ink_on(face) } else if active { white } else { Hsla::from(rgb(0)) };
        let button = bevel(div().id(button_id).size(px(btn_size)), face, false)
            .group_hover(group, move |s| Style::Solaris.surface(s, wash(face, white, 0.15), false))
            .group_active(group, move |s| Style::Solaris.surface(s, wash(face, rgb(0).into(), 0.12), true))
            .flex().items_center().justify_center()
            .child(glyph_layers(glyph, btn_size * 0.6, &[(0., 0., glyph_color)]));
        row = row.child(slot.child(button));
    }
    row
}

/// The colours of a caption button: top and bottom, for rest (0), hover (1) and pressed (2).
fn caption_colors(style: Style, close: bool, active: bool, state: u8) -> (u32, u32) {
    match (style, close, active, state) {
        (Style::Luna, false, true, 0) => (0x5f8cf7, 0x1045be),
        // hovered, XP's buttons light up: a paler top left over a brighter blue
        (Style::Luna, false, true, 1) => (0x9dbcff, 0x2f6ee6),
        (Style::Luna, false, true, _) => (0x2f58c8, 0x0c2f8f),
        (Style::Luna, false, false, _) => (0x9db4ef, 0x5f7bd0),
        (Style::Luna, true, true, 0) => (0xe8795f, 0xae3110),
        (Style::Luna, true, true, 1) => (0xf9b39a, 0xd9542a),
        (Style::Luna, true, true, _) => (0xc9482a, 0x8b2308),
        (Style::Luna, true, false, _) => (0xd9a090, 0xb26a58),
        // Aero's buttons are dark glass with a white glyph; the close one is dark red.
        (_, false, true, 0) => (0x86a2c3, 0x40597a),
        (_, false, true, 1) => (0xa6c6e4, 0x5593c6),
        (_, false, true, _) => (0x4f6c90, 0x233a54),
        (_, false, false, _) => (0xb5c3d3, 0x8497ad),
        (_, true, true, 0) => (0xe3806a, 0xa32c14),
        (_, true, true, 1) => (0xf59a80, 0xd0401c),
        (_, true, true, _) => (0xb85540, 0x6e1a08),
        (_, true, false, _) => (0xd3a79c, 0xa56a5d),
    }
}

/// A glyph drawn once per layer, each with an offset in px and a colour; the last layer is on top.
fn glyph_layers(glyph: IconName, size: f32, layers: &[(f32, f32, Hsla)]) -> Div {
    let pad = 2.;
    div().relative().size(px(size + pad * 2.)).children(layers.iter().map(|&(dx, dy, color)| {
        div().absolute().left(px(pad + dx)).top(px(pad + dy))
            .child(Icon::new(glyph).size(px(size)).text_color(color))
    }))
}

pub fn clearlooks_accent_fill(accent: Hsla) -> Background {
    linear_gradient(180.,
        linear_color_stop(wash(accent, rgb(0xffffff).into(), 0.24), 0.),
        linear_color_stop(wash(accent, rgb(0).into(), 0.13), 1.))
}

/// The progress fill of the reference: accent gradient, dark-blue border and diagonal stripes.
pub fn clearlooks_progress<T: Styled + ParentElement>(fill: T, accent: Hsla, text: Hsla) -> T {
    fill.relative().rounded(Style::Clearlooks.radius()).overflow_hidden()
        .border_1().border_color(wash(accent, text, 0.35))
        .bg(clearlooks_accent_fill(accent))
        .child(div().absolute().inset_0().bg(pattern_slash(accent.opacity(0.34), 9., 18.)))
}

/// Face of the trough that goes with `progress_fill`.
pub fn progress_trough(style: Style, p: &Palette) -> Hsla {
    match style {
        Style::Clearlooks => wash(p.card_bg, p.text, 0.12),
        Style::Solaris => wash(p.window_bg, rgb(0).into(), 0.15),
        Style::Win98 => p.window_bg,
        _ => p.content_bg,
    }
}

/// The filled part of a progress bar for the skins in `has_progress_fill`.
pub fn progress_fill<T: Styled + ParentElement>(fill: T, style: Style, accent: Hsla, text: Hsla, trough: Hsla) -> T {
    match style {
        Style::Luna => {
            // XP's green, light at the edges and saturated in the middle, drawn continuous.
            let light: Hsla = rgb(0xb8f0b0).into();
            let green: Hsla = rgb(0x2fd22a).into();
            fill.relative().overflow_hidden().rounded(px(2.))
                .bg(linear_gradient(180., linear_color_stop(light, 0.), linear_color_stop(green, 0.5)))
                .child(div().absolute().left_0().right_0().bottom_0().h_1_2()
                    .bg(linear_gradient(180., linear_color_stop(green, 0.), linear_color_stop(light, 1.))))
        }
        Style::Aero => {
            // Aero's gloss: a pale green upper half over a saturated lower half.
            fill.rounded(px(2.)).border_1().border_color(rgb(0x09ba23))
                .bg(linear_gradient(180., linear_color_stop(Hsla::from(rgb(0xa6efb3)), 0.45), linear_color_stop(Hsla::from(rgb(0x00d020)), 0.56)))
        }
        Style::Solaris => fill.bg(wash(trough, rgb(0).into(), 0.30)),
        // navy blocks: 8 px with a 2 px gap in the trough's colour, painted in one canvas instead of 100 divs
        Style::Win98 => fill.relative().overflow_hidden().bg(accent)
            .child(canvas(|_, _, _| {}, move |bounds, _, window, _| {
                let width = f32::from(bounds.size.width);
                let mut x = 8.;
                while x < width {
                    let gap = (width - x).min(2.);
                    window.paint_quad(gpui::fill(
                        Bounds::new(point(bounds.origin.x + px(x), bounds.origin.y), size(px(gap), bounds.size.height)),
                        trough,
                    ));
                    x += 10.;
                }
            }).absolute().inset_0()),
        _ => clearlooks_progress(fill, accent, text),
    }
}

pub fn bluecurve_fill(accent: Hsla) -> Background {
    linear_gradient(180.,
        linear_color_stop(wash(accent, rgb(0).into(), 0.23), 0.),
        linear_color_stop(wash(accent, rgb(0xffffff).into(), 0.29), 1.))
}

pub fn scrollbar(bar: Scrollbar, p: &Palette) -> AnyElement {
    let Some(style) = style() else { return bar.into_any_element() };
    inset_at_corners(skin_scrollbar(bar, p, style, 90.), style, true)
}

pub fn horizontal_scrollbar(bar: Scrollbar, p: &Palette) -> AnyElement {
    let Some(style) = style() else { return bar.into_any_element() };
    inset_at_corners(skin_scrollbar(bar, p, style, 180.), style, false)
}

/// The kit paints a scrollbar's track as a square. Where the pane it sits in has rounded corners, the
/// ends of a visible track would stick out of them, so those skins keep the bar clear of the corners.
fn inset_at_corners(bar: Scrollbar, style: Style, vertical: bool) -> AnyElement {
    let visible_track = !matches!(style, Style::Bluecurve | Style::Watercolor) && !matches!(style, Style::Murrine(m) if m.hatch);
    if !visible_track {
        return bar.into_any_element();
    }
    let corner = f32::from(theme_radius());
    let holder = div().absolute();
    if vertical { holder.top(px(corner)).bottom(px(corner)).left_0().right_0() } else { holder.left(px(corner)).right(px(corner)).top_0().bottom_0() }
        .child(bar).into_any_element()
}

fn theme_radius() -> Pixels {
    crate::theme::RADIUS
}

fn skin_scrollbar(bar: Scrollbar, p: &Palette, style: Style, angle: f32) -> Scrollbar {
    let width = match style {
        Style::Bluecurve => 14.,
        // The reference slider is 13 px and fills the trough.
        Style::Clearlooks => 13.,
        Style::Luna => 17.,
        Style::Aero => 16.,
        Style::Solaris => 13.,
        Style::Win98 => 16.,
        // slider_width 15 with trough_border 0 in its gtkrc: the slider fills the trough.
        // The thumb of the other Murrine skins is a plain bar, thinner than the 15 px track.
        Style::Murrine(m) => if m.hatch { 13. } else { 9. },
        Style::Watercolor => 12.,
        Style::Greylooks { .. } | Style::Plastiq { .. } => 10.,
    };
    let track_width = match style { Style::Murrine(_) => 15., Style::Clearlooks | Style::Solaris => 13., Style::Luna => 17., _ => 16. };
    // Bluecurve's track is see-through: the thumb alone carries the look.
    let clear = style == Style::Bluecurve || matches!(style, Style::Murrine(m) if m.hatch);
    let track_bg = |opacity: f32| match style {
        Style::Clearlooks => wash(p.window_bg, rgb(0).into(), 0.09 + opacity),
        Style::Luna => wash(p.window_bg, rgb(0xffffff).into(), 0.55 - opacity),
        Style::Aero => wash(p.window_bg, rgb(0xffffff).into(), 0.5 - opacity),
        Style::Solaris => wash(p.window_bg, rgb(0).into(), 0.12 + opacity),
        // the dithered trough of Windows 98, averaged: lighter than the thumb
        Style::Win98 => wash(p.window_bg, rgb(0xffffff).into(), 0.55 - opacity),
        _ => p.text.opacity(if clear { 0. } else { opacity }),
    };
    bar.skin(ScrollbarSkin {
        track_width: px(track_width),
        track_bg: [track_bg(0.035), track_bg(0.06), track_bg(0.08)],
        thumb_width: px(width),
        thumb_inset: px((track_width - width) / 2.),
        thumb_radius: if matches!(style, Style::Clearlooks | Style::Solaris) { px(0.) } else { style.radius() },
        min_length: if matches!(style, Style::Murrine(_)) { px(30.) } else { scroll::MIN_LENGTH },
        thumb_bg: [
            scrollbar_thumb(style, p, angle, 0.),
            scrollbar_thumb(style, p, angle, 0.13),
            scrollbar_thumb(style, p, angle, 0.25),
        ],
    })
}

fn scrollbar_thumb(style: Style, p: &Palette, angle: f32, emphasis: f32) -> Background {
    if let Style::Murrine(m) = style {
        // MurrinaCandy: the hatch of its title bar, like Bluecurve's. The others: one solid colour.
        return if m.hatch {
            thumb_hatch(wash(p.accent, rgb(0).into(), 0.10 + emphasis * 0.9))
        } else {
            wash(wash(p.window_bg, p.accent, 0.55), rgb(0).into(), emphasis * 0.9).into()
        };
    }
    if style == Style::Bluecurve {
        // The kit paints the thumb as one quad with one fill, so a gradient and a hatch cannot be
        // combined. The hatch is the fill itself: the title bar's diagonal lines in the accent,
        // darker while hovered or dragged. The see-through track shows between the lines.
        return thumb_hatch(wash(p.accent, rgb(0).into(), 0.10 + emphasis * 0.9));
    }
    let (face, shoulder, blend, light, shade) = match style {
        Style::Bluecurve => (wash(p.card_bg, p.accent, 0.68), 0.25, 0.06, 0.35, 0.23),
        // core_color_a of the reference is a lighter blue than the accent; the gradient only runs 1.0 to 0.88.
        Style::Clearlooks => (wash(p.accent, rgb(0xffffff).into(), 0.25), 0.5, 0.2, 0.04, 0.12),
        // The reference slider is bg[SELECTED] #c0d3e5, the palette's hover colour.
        // returned above
        Style::Murrine(_) => (p.hover, 0.5, 0., 0., 0.),
        Style::Luna => (wash(p.accent, rgb(0xffffff).into(), 0.78), 0.5, 0.25, 0.30, 0.06),
        Style::Aero => (p.window_bg, 0.45, 0.03, 0.40, 0.13),
        // CDE: one flat face; the kit has no room for the bevel.
        Style::Solaris | Style::Win98 => (p.window_bg, 0.5, 0., 0., 0.),
        Style::Watercolor => (wash(p.control_bg.unwrap_or(p.card_bg), p.text, 0.29), 0.16, 0.03, 0.52, 0.12),
        Style::Greylooks { light, shade } => (wash(p.card_bg, p.text, 0.40), 0.30, 0.14, 0.24 + light, 0.10 + shade),
        Style::Plastiq { glazed, .. } => (wash(p.card_bg, p.accent, 0.60), 0.38, 0.10, if glazed { 0.56 } else { 0.30 }, 0.24),
    };
    // Clearlooks and MurrinaCandy lighten the slider on hover; the others darken it.
    let lighten = matches!(style, Style::Clearlooks | Style::Murrine(_) | Style::Luna | Style::Solaris | Style::Win98);
    let hover_tint = if lighten { rgb(0xffffff).into() } else { p.selection_border };
    let face = wash(Hsla { a: 1., ..face }, hover_tint, emphasis);
    let highlight = wash(face, rgb(0xffffff).into(), light);
    let body = wash(face, rgb(0).into(), if lighten { shade } else { shade + emphasis * 0.35 });
    // Keep broad flat faces on either side of the highlight so it reads across
    // the thumb even when the scroll range makes the thumb very long.
    linear_gradient(angle,
        linear_color_stop(highlight, shoulder - blend),
        linear_color_stop(body, shoulder + blend))
}

pub fn button(
    button: Stateful<Div>,
    p: &Palette,
    enabled: bool,
    default_states: impl FnOnce(Stateful<Div>) -> Stateful<Div>,
) -> Stateful<Div> {
    let Some(style) = style() else {
        return if enabled { default_states(button) } else { button };
    };
    let face = button_face(style, p);
    let (hover, pressed) = button_states(style, face, p);
    let border = button_edge(style, face, p, enabled);
    let button = button.rounded(style.radius()).border_1().border_color(border);
    if enabled {
        let accent = p.accent;
        // XP's orange hover ring and Aero's blue frame.
        let hover_edge = match style {
            Style::Aero => Some(Hsla::from(rgb(0x3c7fb1))),
            _ => None,
        };
        style.surface(button, face, false)
            .focus_visible(move |s| s.border_color(accent))
            .hover(move |s| {
                let mut s = style.surface(s, hover, false);
                if style == Style::Luna {
                    // XP's orange ring: 2 px wide, inside the dark frame.
                    let orange: Hsla = rgb(0xfbc761).into();
                    s.box_shadow = Some([(2., 0.), (-2., 0.), (0., 2.), (0., -2.)].into_iter()
                        .map(|(x, y)| BoxShadow::new(px(x), px(y), orange).inset()).collect());
                    return s;
                }
                match hover_edge {
                    Some(edge) => s.border_color(edge),
                    None => s,
                }
            })
            .active(move |s| style.surface(s, pressed, true))
    } else {
        // Disabled controls are flat in every reference.
        button.bg(face)
    }
}

fn button_face(style: Style, p: &Palette) -> Hsla {
    solid(p.control_bg.filter(|_| matches!(style, Style::Watercolor | Style::Clearlooks | Style::Murrine(_) | Style::Luna | Style::Aero | Style::Solaris | Style::Win98)).unwrap_or(p.card_bg), p.window_bg)
}

fn button_edge(style: Style, face: Hsla, p: &Palette, enabled: bool) -> Hsla {
    // Windows 98's frame is its bevel, so the border is the face.
    if style == Style::Win98 {
        return face;
    }
    // XP's buttons have a dark blue frame.
    if style == Style::Luna && enabled {
        return wash(p.accent, rgb(0).into(), 0.65);
    }
    wash(face, p.text, match (style, enabled) {
        (Style::Bluecurve | Style::Watercolor, true) => 0.59,
        (Style::Clearlooks | Style::Aero, true) => 0.38,
        (Style::Solaris, true) => 0.55,
        (Style::Murrine(m), true) => (0.38 * m.contrast).clamp(0.2, 0.6),
        (_, true) => 0.35,
        (_, false) => 0.19,
    })
}

/// Hover and pressed faces. Bluecurve and Clearlooks are neutral in the references; Watercolor goes blue.
fn button_states(style: Style, face: Hsla, p: &Palette) -> (Hsla, Hsla) {
    let white = rgb(0xffffff).into();
    let black = rgb(0).into();
    match style {
        Style::Murrine(_) => (solid(p.hover, face), solid(p.pressed, face)),
        // Aero's blue glass hover is a fixed colour; the palette's hover is a soft grey for rows and cards.
        Style::Aero => (rgb(0xcfeafc).into(), rgb(0x98d1ef).into()),
        // the hover only adds the orange frame; the fill stays as it was
        Style::Luna => (face, wash(face, black, 0.08)),
        Style::Solaris => (wash(face, white, 0.15), wash(face, black, 0.12)),
        // no hover look in Windows 98
        Style::Win98 => (face, face),
        Style::Clearlooks => (wash(face, white, 0.40), face),
        Style::Bluecurve => (wash(face, white, 0.35), wash(face, black, 0.08)),
        Style::Watercolor => (wash(face, p.accent, 0.30), wash(face, p.accent, 0.45)),
        _ => (wash(face, p.accent, 0.13), wash(face, p.accent, 0.24)),
    }
}

pub fn toolbar_button(
    button: Stateful<Div>,
    p: &Palette,
    enabled: bool,
) -> Stateful<Div> {
    let Some(style) = self::style() else {
        return self::button(button, p, enabled, |d| d.hover(|s| s.bg(p.hover)).active(|s| s.bg(p.pressed)));
    };
    // Toolbar buttons are flat until hovered in every reference skin.
    let button = button.rounded(style.radius()).border_1().border_color(transparent_black());
    if !enabled {
        return button;
    }
    let face = button_face(style, p);
    let border = button_edge(style, face, p, true);
    let accent = p.accent;
    button.hover(move |s| style.surface(s.border_color(border), face, false))
        .active(move |s| style.surface(s.border_color(border), face, true))
        .focus_visible(move |s| style.surface(s.border_color(accent), face, false))
}

/// Whether the skin puts its own window buttons in the title bar instead of `rf_ui`'s standard buttons.
pub fn own_caption_buttons() -> bool {
    style().is_some_and(Style::draws_caption_buttons)
}

/// Windows 98's minimize, maximize and close buttons, drawn and hit-tested here (`window_control_area`, the same
/// caption hit test the standard buttons use, so Snap Layouts still open on maximize). Minimize and maximize touch,
/// close stands 3 px off, and the group sits near the window's edge, clear of Windows 11's rounded corner.
fn win98_caption_buttons(p: &Palette, window: &Window, h: f32, live: bool) -> Div {
    use WindowControlArea as Area;
    let controls = window.window_controls();
    let restore = window.is_maximized();
    let side = (h * 0.55).clamp(16., 24.) - 2.;
    let width = (side * 16. / 14.).round();
    let top = ((h - side) / 2.).round();
    let face = button_face(Style::Win98, p);
    let mut right = if window_rounded(window) { 6. } else { 3. };
    let mut row = div().relative().h_full().flex_shrink_0();
    for kind in [2u8, 1, 0] {
        if (kind == 1 && !controls.maximize) || (kind == 0 && !controls.minimize) {
            continue;
        }
        let i = usize::from(kind);
        let group = ["caption-min", "caption-max", "caption-close"][i];
        let label = match kind {
            0 => crate::t!("Simge durumuna küçült"),
            1 if restore => crate::t!("Önceki boyut"),
            1 => crate::t!("Ekranı kapla"),
            _ => crate::t!("Kapat"),
        };
        let button = win98_button(div().id(group).group(group).absolute().right(px(right)).top(px(top)).w(px(width)).h(px(side)), face, false)
            .active(move |s| win98_button(s, face, true))
            // Windows 98 moves the glyph a pixel down and right while the button is held
            .child(div().id(["caption-min-glyph", "caption-max-glyph", "caption-close-glyph"][i]).absolute().top_0().left_0()
                .group_active(group, |s| s.top(px(1.)).left(px(1.)))
                .child(win98_glyph(kind, restore, width, side)));
        let button = if live {
            button.role(Role::Button).aria_label(label).window_control_area([Area::Min, Area::Max, Area::Close][i])
        } else {
            button
        };
        row = row.child(button);
        right += width + if kind == 2 { 3. } else { 0. };
    }
    row.w(px(right))
}

/// XP's and Aero's window buttons, drawn and hit-tested here like Windows 98's (`win98_caption_buttons`).
/// XP: 26 px rounded squares with a white frame, 2 px apart, centred in the bar near its edge. Aero: one joined
/// group hanging from the top edge, minimize and maximize 26 x 20 and close 47 x 20, the glass with a hard step
/// in the middle, a light inner edge, a glow at its foot and dark lines between the buttons.
fn era_caption_buttons(style: Style, p: &Palette, window: &Window, h: f32, active: bool, live: bool, themed: Option<Hsla>) -> Div {
    use WindowControlArea as Area;
    let white: Hsla = rgb(0xffffff).into();
    let black: Hsla = rgb(0).into();
    let xp = style == Style::Luna;
    let controls = window.window_controls();
    let restore = window.is_maximized();
    let (side, gap) = if xp { ((h * 0.65).round().clamp(21., 28.), 2.) } else { ((h * 0.5).round().clamp(18., 24.), 0.) };
    let mut right = if window_rounded(window) { 6. } else { 4. };
    let top = if xp { ((h - side) / 2.).round() } else { 0. };
    let edge: Hsla = Hsla::from(rgb(0x1f2d3f)).opacity(0.85);
    // the colours of a state (0 rest, 1 hover, 2 pressed): a theme folder's bar gives lighter and darker shades of
    // itself, the skins' own buttons keep their system's colours
    let colors = move |close: bool, state: u8| -> (Hsla, Hsla) {
        match themed {
            Some(base) if !close => {
                let base = if active { base } else { wash(base, p.window_bg, 0.40) };
                match state {
                    0 => (wash(base, white, 0.28), wash(base, black, 0.22)),
                    1 => (wash(base, white, 0.45), wash(base, black, 0.05)),
                    _ => (wash(base, black, 0.20), wash(base, black, 0.40)),
                }
            }
            _ => {
                let (top, bottom) = caption_colors(style, close, active, state);
                (rgb(top).into(), rgb(bottom).into())
            }
        }
    };
    let face = move |close: bool, state: u8| -> Background {
        let (a, b) = colors(close, state);
        // XP's light comes from the top left; Aero's glass steps in the middle
        if xp { linear_gradient(135., linear_color_stop(a, 0.), linear_color_stop(b, 1.)) } else { linear_gradient(180., linear_color_stop(a, 0.5), linear_color_stop(b, 0.5)) }
    };
    let kinds: Vec<u8> = [Some(2u8), controls.maximize.then_some(1), controls.minimize.then_some(0)].into_iter().flatten().collect();
    let last = kinds.len() - 1;
    let mut row = div().relative().h_full().flex_shrink_0();
    for (i, kind) in kinds.into_iter().enumerate() {
        let close = kind == 2;
        let k = usize::from(kind);
        let width = if xp { side } else if close { (side * 2.35).round() } else { (side * 1.3).round() };
        let group = ["caption-min", "caption-max", "caption-close"][k];
        let label = match kind {
            0 => crate::t!("Simge durumuna küçült"),
            1 if restore => crate::t!("Önceki boyut"),
            1 => crate::t!("Ekranı kapla"),
            _ => crate::t!("Kapat"),
        };
        let ink = match themed { Some(base) if !close => ink_on(base), _ => white };
        let halo = (!xp).then(|| if close { Hsla::from(rgb(0x4a0c00)).opacity(0.7) } else { Hsla::from(rgb(0x0d1a2a)).opacity(0.7) });
        let (col, glyph_row, rows) = era_bitmap(style, kind, restore);
        // Aero's glyphs sit in the middle, the minimize bar lower; XP's have their places on the 21 px grid
        let (grid, at) = if xp {
            ((26., 26.), (col, glyph_row))
        } else {
            let (gw, gh) = (rows.iter().map(|r| r.len()).max().unwrap_or(0) as f32, rows.len() as f32);
            ((width, side), (((width - gw) / 2.).floor(), ((side - gh) / 2.).floor() + if kind == 0 { 3. } else { 0. }))
        };
        let mut button = div().id(group).group(group).absolute().right(px(right)).top(px(top)).w(px(width)).h(px(side))
            .bg(face(close, 0))
            .hover(move |s| s.bg(face(close, 1)))
            .active(move |s| s.bg(face(close, 2)));
        if xp {
            button = button.rounded(px(3.)).border_1().border_color(white.opacity(if active { 0.95 } else { 0.7 }));
            button.style().box_shadow = Some(vec![
                BoxShadow::new(px(1.), px(1.), white.opacity(0.35)).inset(),
                BoxShadow::new(px(-1.), px(-1.), black.opacity(0.25)).inset(),
            ]);
        } else {
            // the group's dark frame on its sides and foot, and a dark line between buttons
            button = button.border_b_1().border_l_1().border_color(edge).when(i == 0, |b| b.border_r_1().rounded_br(px(4.)))
                .when(i == last, |b| b.rounded_bl(px(4.)));
            button.style().box_shadow = Some(vec![BoxShadow::new(px(1.), px(1.), white.opacity(0.30)).inset(), BoxShadow::new(px(-1.), px(-1.), white.opacity(0.18)).inset()]);
            // the glow at the foot of the glass, stronger under the pointer
            let glow = if close { Hsla::from(rgb(0xff9a70)) } else { Hsla::from(rgb(0x9fdcff)) };
            button = button.child(div().absolute().left(px(1.)).right(px(1.)).bottom(px(1.)).h(px((side * 0.45).round()))
                .when(i == 0, |d| d.rounded_br(px(3.))).when(i == last, |d| d.rounded_bl(px(3.)))
                .bg(linear_gradient(180., linear_color_stop(glow.opacity(0.), 0.), linear_color_stop(glow.opacity(if active { 0.45 } else { 0.2 }), 1.)))
                .group_hover(group, move |s| s.bg(linear_gradient(180., linear_color_stop(glow.opacity(0.), 0.), linear_color_stop(glow.opacity(0.85), 1.)))));
        }
        let button = button.child(div().absolute().inset_0().child(bitmap_glyph(rows, grid, at, ink, halo, width, side)));
        let button = if live {
            button.role(Role::Button).aria_label(label).window_control_area([Area::Min, Area::Max, Area::Close][k])
        } else {
            button
        };
        row = row.child(button);
        right += width + gap;
    }
    row.w(px(right))
}

/// Windows 98's caption glyphs as its 1-bit bitmaps (Marlett at the 16 x 14 button): column, row and the
/// rows of pixels. The kit's icons are thin and smoothed, which read grey and soft on the grey face.
/// Bolder than the original by a pixel here and there: at the larger size the 1 px strokes read faint.
fn win98_bitmap(kind: u8, restore: bool) -> (f32, f32, &'static [&'static str]) {
    match kind {
        0 => (4., 9., &["#######", "#######"]),
        1 if restore => (4., 2., &["..######", "..######", "..##..##", "######.#", "######.#", "##..####", "##..##", "##..##", "######"]),
        1 => (3., 2., &["#########", "#########", "##.....##", "##.....##", "##.....##", "##.....##", "##.....##", "#########", "#########"]),
        _ => (4., 3., &["##....##", "###..###", ".######.", "..####..", ".######.", "###..###", "##....##"]),
    }
}

/// The glyph for a caption button `width` x `height` px: the bitmap at a whole number of device pixels per
/// pixel, placed on a 16 x 14 grid centred in the button, so it stays crisp at every scale.
fn win98_glyph(kind: u8, restore: bool, width: f32, height: f32) -> impl IntoElement {
    let (col, row, rows) = win98_bitmap(kind, restore);
    bitmap_glyph(rows, (16., 14.), (col, row), rgb(0).into(), None, width, height)
}

/// A 1-bit glyph: the `#` of `rows` in `ink`, at `at` on a `grid` centred in the `width` x `height` element, a
/// whole number of device pixels to each bitmap pixel so it stays crisp at every scale. `halo` paints the
/// pixels around the strokes first, like the dark edge of Aero's white glyphs on the glass.
fn bitmap_glyph(rows: &'static [&'static str], grid: (f32, f32), at: (f32, f32), ink: Hsla, halo: Option<Hsla>, width: f32, height: f32) -> impl IntoElement {
    canvas(|_, _, _| {}, move |bounds, _, window, _| {
        let scale = window.scale_factor().max(0.5);
        let unit = (width * scale / grid.0).min(height * scale / grid.1).round().max(1.);
        let left = (f32::from(bounds.origin.x + bounds.size.width / 2.) * scale - grid.0 / 2. * unit).round() + at.0 * unit;
        let top = (f32::from(bounds.origin.y + bounds.size.height / 2.) * scale - grid.1 / 2. * unit).round() + at.1 * unit;
        let lit = |x: i32, y: i32| usize::try_from(y).ok().and_then(|y| rows.get(y)).and_then(|r| usize::try_from(x).ok().and_then(|x| r.as_bytes().get(x))) == Some(&b'#');
        let mut paint = |x: i32, y: i32, color: Hsla| {
            let at = point(px((left + x as f32 * unit) / scale), px((top + y as f32 * unit) / scale));
            window.paint_quad(fill(Bounds::new(at, size(px(unit / scale), px(unit / scale))), color));
        };
        let wide = rows.iter().map(|r| r.len()).max().unwrap_or(0) as i32;
        if let Some(halo) = halo {
            for y in -1..=rows.len() as i32 {
                for x in -1..=wide {
                    if !lit(x, y) && (-1..=1).any(|dy| (-1..=1).any(|dx| lit(x + dx, y + dy))) {
                        paint(x, y, halo);
                    }
                }
            }
        }
        for (y, line) in rows.iter().enumerate() {
            for (x, _) in line.bytes().enumerate().filter(|(_, b)| *b == b'#') {
                paint(x as i32, y as i32, ink);
            }
        }
    }).w(px(width)).h(px(height))
}

/// XP's and Aero's caption glyphs: column and row on the grid, and the rows of pixels. XP's are thick white
/// bitmaps (a 3 px top on maximize, a bold X); Aero's are the same shapes a size smaller, under a dark halo.
fn era_bitmap(style: Style, kind: u8, restore: bool) -> (f32, f32, &'static [&'static str]) {
    const XP_RESTORE: &[&str] = &["....########", "....########", "....##....##", "....##....##", "########..##", "########..##",
        "########..##", "##....######", "##....##....", "##....##....", "########....", "########...."];
    const XP_CLOSE: &[&str] = &["###......###", "####....####", ".####..####.", "..########..", "...######...", "....####....",
        "....####....", "...######...", "..########..", ".####..####.", "####....####", "###......###"];
    const AERO_CLOSE: &[&str] = &["##........##", "###......###", ".###....###.", "..###..###..", "...######...", "....####....",
        "...######...", "..###..###..", ".###....###.", "###......###", "##........##"];
    match (style == Style::Luna, kind) {
        // XP, on a 26 px grid: the minimize bar low on the left, a 3 px top on maximize, a bold X
        (true, 0) => (6., 16., &["########", "########", "########"]),
        (true, 1) if restore => (7., 7., XP_RESTORE),
        (true, 1) => (7., 7., &["############", "############", "############", "##........##", "##........##", "##........##",
            "##........##", "##........##", "##........##", "##........##", "############", "############"]),
        (true, _) => (7., 7., XP_CLOSE),
        // Aero: centred in the button by the caller
        (false, 0) => (0., 0., &["##########", "##########", "##########"]),
        (false, 1) if restore => (0., 0., &["...#######", "...#######", "...#.....#", "#######..#", "#######..#", "##...#####",
            "##...##...", "##...##...", "#######...", "#######..."]),
        (false, 1) => (0., 0., &["###########", "###########", "##.......##", "##.......##", "##.......##", "##.......##",
            "##.......##", "###########", "###########"]),
        (false, _) => (0., 0., AERO_CLOSE),
    }
}

/// Windows 98's 2 px bevel: white and black outside, two greys inside; swapped when pressed. A field
/// (`sunken`) has the fixed greys of a text box.
fn win98_bevel<T: Styled>(control: T, face: Hsla, pressed: bool, sunken: bool) -> T {
    let white: Hsla = rgb(0xffffff).into();
    let black: Hsla = rgb(0).into();
    let (light, dark) = (wash(face, white, 0.5), wash(face, black, 0.33));
    let (outer_tl, outer_br, inner_tl, inner_br) = if sunken {
        (Hsla::from(rgb(0x808080)), white, black, Hsla::from(rgb(0xdfdfdf)))
    } else if pressed {
        (black, white, dark, light)
    } else {
        (white, black, light, dark)
    };
    let mut control = control.bg(face);
    // the 2 px bands first, so the 1 px outer edge paints over them
    control.style().box_shadow = Some(vec![
        BoxShadow::new(px(2.), px(2.), inner_tl).inset(),
        BoxShadow::new(px(-2.), px(-2.), inner_br).inset(),
        BoxShadow::new(px(1.), px(1.), outer_tl).inset(),
        BoxShadow::new(px(-1.), px(-1.), outer_br).inset(),
    ]);
    control
}

pub fn bevel<T: Styled>(button: T, face: Hsla, pressed: bool) -> T {
    let light = wash(face, rgb(0xffffff).into(), 0.65);
    let dark = wash(face, rgb(0).into(), 0.38);
    let (top, bottom) = if pressed { (dark, light) } else { (light, dark) };
    let mut button = button.bg(face);
    button.style().box_shadow = Some(vec![
        BoxShadow::new(px(1.), px(1.), top).inset(),
        BoxShadow::new(px(-1.), px(-1.), bottom).inset(),
    ]);
    button
}

pub fn prepare(cx: &mut App) {
    let name = selection(&cx.global::<crate::settings::Settings>().skin);
    if ACTIVE.read().name.as_deref() == Some(name) {
        return;
    }
    let name: Arc<str> = name.into();
    let builtin = builtin(&name);
    set_active(Active { name: Some(name.clone()), style: builtin });
    if !folder_name(&name) {
        return;
    }
    let job = cx.background_spawn({
        let name = name.clone();
        async move {
            let root = dir().filter(|dir| local(dir, true))?;
            load(&root.join(&*name))
        }
    });
    cx.spawn(async move |cx| {
        let skin = job.await;
        cx.update(|cx| {
            let mut active = ACTIVE.write();
            if !active.name.as_ref().is_some_and(|now| Arc::ptr_eq(now, &name)) {
                return;
            }
            let Some(skin) = skin else {
                log::warn!("skin {name}: no supported GTK control style");
                return;
            };
            log::info!(target: "rustyfiles::start", "skin {name}: loaded {skin:?}");
            active.style = Some(skin);
            HAS_SKIN.store(true, Ordering::Release);
            drop(active);
            crate::settings::apply_window_theme(cx);
            cx.refresh_windows();
        });
    }).detach();
}

fn builtin(key: &str) -> Option<Style> {
    match key {
        BLUECURVE => Some(Style::Bluecurve),
        CLEARLOOKS => Some(Style::Clearlooks),
        WATERCOLOR => Some(Style::Watercolor),
        _ => MURRINES.iter().find(|(k, ..)| *k == key).map(|(_, _, m)| Style::Murrine(*m))
            .or_else(|| ERAS.iter().find(|(k, ..)| *k == key).map(|(_, _, s)| *s)),
    }
}

fn load(folder: &Path) -> Option<Style> {
    if !local(folder, true) {
        return None;
    }
    // Clearlooks-Phenix has the same @button_gradient_* colours as Greylooks, so name it first.
    if read(&folder.join("index.theme")).is_some_and(|index| is_clearlooks(&index)) {
        return Some(Style::Clearlooks);
    }
    let gtk3 = folder.join("gtk-3.0");
    if local(&gtk3, true)
        && let Some(css) = read(&gtk3.join("gtk.css"))
        && let Some(style) = greylooks(&css)
    {
        return Some(style);
    }
    let gtk2 = folder.join("gtk-2.0");
    if !local(&gtk2, true) {
        return None;
    }
    gtk2_style(&read(&gtk2.join("gtkrc"))?)
}

fn is_clearlooks(index: &str) -> bool {
    index.lines().any(|line| line.strip_prefix("Name=").is_some_and(|name| name.trim_start().starts_with("Clearlooks")))
}

fn greylooks(css: &str) -> Option<Style> {
    // Greylooks uses relative shades of the control face. The Rustyfiles theme supplies that face.
    let shade = |key| -> Option<f32> {
        let (_, definition) = css.split_once(key)?;
        let expression = definition.trim_start().strip_prefix("shade(")?.split_once(')')?.0;
        expression.rsplit_once(',')?.1.trim().parse::<f32>().ok().filter(|n| n.is_finite())
    };
    Some(Style::Greylooks {
        light: (shade("@define-color button_gradient_a")? - 1.).clamp(0., 0.5),
        shade: (1. - shade("@define-color button_gradient_d")?).clamp(0., 0.5),
    })
}

fn gtk2_style(rc: &str) -> Option<Style> {
    let mut murrine = false;
    let mut clearlooks = false;
    let mut radius = 3.;
    let mut glazed = true;
    for line in rc.lines() {
        let line = line.split('#').next()?.trim();
        if let Some(engine) = line.strip_prefix("engine").and_then(|line| line.trim_start().strip_prefix('"')) {
            if murrine {
                break;
            }
            murrine = engine.starts_with("murrine\"");
            clearlooks |= engine.starts_with("clearlooks\"");
        }
        if !murrine {
            continue;
        }
        if let Some((name, value)) = line.split_once('=')
            && let Ok(value) = value.trim().parse::<u8>()
        {
            match name.trim() {
                "roundness" => radius = f32::from(value.min(10)),
                "glazestyle" => glazed = value != 0,
                _ => {}
            }
        }
    }
    if murrine {
        Some(Style::Plastiq { radius, glazed })
    } else {
        clearlooks.then_some(Style::Clearlooks)
    }
}

fn read(path: &Path) -> Option<String> {
    const LIMIT: u64 = 512 * 1024;
    if !local(path, false) {
        return None;
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path).ok()?.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > LIMIT {
        return None;
    }
    toml_text(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrollbar_thumb_varies_by_skin_axis_and_drag_state() {
        let p = Palette::light();
        let clearlooks = scrollbar_thumb(Style::Clearlooks, &p, 90., 0.);
        assert_ne!(clearlooks, scrollbar_thumb(Style::Bluecurve, &p, 90., 0.));
        assert_ne!(clearlooks, scrollbar_thumb(Style::Watercolor, &p, 90., 0.));
        assert_ne!(clearlooks, scrollbar_thumb(Style::Clearlooks, &p, 180., 0.));
        assert_ne!(clearlooks, scrollbar_thumb(Style::Clearlooks, &p, 90., 0.25));
    }

    #[test]
    fn watercolor_caption_follows_the_theme_accent() {
        let mut p = Palette::light();
        p.titlebar_bg = rgb(0x7899c3).into();
        for accent in [0x456995, 0x4e8d63, 0xa05588, 0x777777] {
            p.accent = rgb(accent).into();
            let caption = watercolor_caption(&p);
            assert_eq!(caption.h, p.accent.h);
            assert_eq!(caption.s, p.accent.s);
            assert_eq!(caption.l, p.titlebar_bg.l);
        }
    }

    #[test]
    fn watercolor_bevel_reverses_the_light_and_shadow_on_press() {
        let face = rgb(0xc3d3de).into();
        let mut raised = Style::Watercolor.surface(div(), face, false);
        let mut pressed = Style::Watercolor.surface(div(), face, true);
        let raised = raised.style().box_shadow.as_ref().unwrap();
        let pressed = pressed.style().box_shadow.as_ref().unwrap();
        assert!(raised.iter().chain(pressed).all(|edge| edge.inset));
        assert!(raised[0].color.l > raised[1].color.l);
        assert_eq!(raised[0].color, pressed[1].color);
        assert_eq!(raised[1].color, pressed[0].color);
    }

    #[test]
    fn skin_names_are_local_folders_or_reserved_builtin_keys() {
        assert!(folder_name("Greylooks Green"));
        for name in ["", ".", "..", "a/../b", r"a\..\b", r"\\host\share", "C:foo", "a. ", WATERCOLOR] {
            assert!(!folder_name(name), "{name:?}");
        }
    }

    #[test]
    fn previous_skin_selections_resolve_to_their_new_names() {
        assert_eq!(selection("Greylooks"), BLUECURVE);
        assert_eq!(selection("Greylooks GTK2"), BLUECURVE);
        assert_eq!(selection("MurrinaBlue"), CLEARLOOKS);
        assert_eq!(selection(":plastiq"), CLEARLOOKS);
        assert_eq!(selection("MurrinaCandy"), MURRINA_CANDY);
        assert_eq!(Style::Murrine(MURRINES[0].2).radius(), px(3.));
        assert_eq!(selection("Greylooks Green"), "Greylooks Green");
    }

    #[test]
    fn clearlooks_folders_are_named_before_the_greylooks_reader_sees_them() {
        assert!(is_clearlooks("[Desktop Entry]\nName=Clearlooks-Phénix\nName[fr]=Clearlooks-Phénix\n"));
        assert!(!is_clearlooks("[Desktop Entry]\nName=Greylooks\nComment=Port of Clearlooks\n"));
    }

    #[test]
    fn watercolor_corners_are_soft_and_toolbar_edges_follow_the_button() {
        assert_eq!(Style::Watercolor.radius(), px(2.));
        let p = Palette::light();
        let face = button_face(Style::Bluecurve, &p);
        assert_ne!(button_edge(Style::Bluecurve, face, &p, true), button_edge(Style::Bluecurve, face, &p, false));
    }

    #[test]
    fn disabled_and_inactive_states_are_flat_or_dimmer() {
        let p = Palette::light();
        let (hover, pressed) = button_states(Style::Bluecurve, p.card_bg, &p);
        assert!(hover.l > p.card_bg.l && pressed.l < p.card_bg.l);
        assert_ne!(skin_titlebar_for(Style::Clearlooks, &p, true), skin_titlebar_for(Style::Clearlooks, &p, false));
    }

    #[test]
    fn clearlooks_title_text_is_white_when_active_and_muted_otherwise() {
        let p = Palette::light();
        set_active(Active { name: None, style: Some(Style::Clearlooks) });
        assert!(HAS_SKIN.load(Ordering::Acquire));
        assert_eq!(title_text(&p, true), Some(Hsla::from(rgb(0xffffff))));
        assert!(title_text(&p, false).unwrap().l < 0.8);
        set_active(Active { name: None, style: None });
        assert!(!HAS_SKIN.load(Ordering::Acquire));
        assert!(focus_border(&p).l <= p.accent.l);
    }

    #[test]
    fn every_built_in_skin_resolves_and_has_a_name_and_a_palette() {
        let keys = [BLUECURVE, CLEARLOOKS, WATERCOLOR].into_iter()
            .chain(MURRINES.iter().map(|(key, ..)| *key)).chain(ERAS.iter().map(|(key, ..)| *key));
        let mut seen = Vec::new();
        for key in keys {
            assert!(builtin(key).is_some(), "{key}");
            assert!(!label(key).is_empty() && label(key) != key, "{key}");
            assert!(!seen.contains(&key), "{key} twice");
            let palette = preferred_palette(key).expect(key);
            assert_ne!(crate::themes::label(palette), palette, "{key} has no palette");
            seen.push(key);
        }
        assert!(builtin("").is_none() && builtin(":nothing").is_none());
        // Square CDE, soft XP and Aero, rounder Murrine variants.
        assert_eq!(Style::Solaris.radius(), px(0.));
        assert!(Style::Luna.radius() > px(0.) && Style::Aero.radius() > px(0.));
        assert!(Style::Murrine(MURRINES[0].2).chromed() && Style::Solaris.chromed() && !Style::Clearlooks.chromed());
    }

    #[test]
    fn translucent_theme_colours_become_solid_faces() {
        let faded = Hsla { a: 0.08, ..Hsla::from(rgb(0x24292f)) };
        let solid = solid(faded, rgb(0xfafafc).into());
        assert_eq!(solid.a, 1.);
        // 8% of a dark grey over a pale face: still nearly the face, not see-through
        assert!(solid.l > 0.85);
    }

    #[test]
    fn reads_geometry_and_relative_shading_without_importing_colors() {
        let rc = r##"
            gtk-color-scheme = "bg_color:#f0f"
            engine "murrine" {
                roundness = 5
                glazestyle = 0
            }
        "##;
        assert_eq!(gtk2_style(rc), Some(Style::Plastiq { radius: 5., glazed: false }));
        assert!(gtk2_style(r##"gtk-color-scheme = "bg_color:#f0f""##).is_none());
        assert_eq!(gtk2_style(r#"engine "clearlooks" {}"#), Some(Style::Clearlooks));
        let css = "@define-color theme_bg_color #f0f; @define-color button_gradient_a shade(@base, 1.07); @define-color button_gradient_d shade(@base, 0.98);";
        let Some(Style::Greylooks { light, shade }) = greylooks(css) else { panic!("expected Greylooks") };
        assert!((light - 0.07).abs() < 0.001);
        assert!((shade - 0.02).abs() < 0.001);
    }
}
