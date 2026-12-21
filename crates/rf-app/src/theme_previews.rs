//! Settings › Appearance › Theme folder, opened: a small rustyfiles window in the colours of every theme folder. A click uses the theme.
//!
//! The theme files are read on a background thread each time the card is opened and whenever the list of folders changes. Until the
//! first reading is done the card shows "Loading…", and the page itself never waits for the disk.
//!
//! Only the previews on screen are laid out and drawn ([`while_seen`]). With a hundred themes, building all of them for every step of the
//! wheel made the page scroll in jerks.

use std::sync::Arc;

use gpui_kit::assets::IconName as L;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::settings::{self, ThemePref};
use crate::t;
use crate::theme::{self, Palette};
use crate::themes::{self, Theme};

/// The width of one preview, in logical px: four in a row at the page's full width.
const CARD_W: f32 = 206.0;
const WINDOW_H: f32 = 118.0;

/// The size a theme's folder picture is drawn at before it is scaled into the preview, enough for a 300% display.
const FOLDER_PX: u32 = 32;

/// A theme as it was read for its preview.
pub struct Shown {
    theme: Theme,
    /// The theme's own picture for folders.
    folder: Option<Arc<RenderImage>>,
}

/// Reads a theme folder and its folder picture. Slow (disk and drawing): for a background thread.
///
/// The picture goes through rustyfiles' own decoder, as in the file list. GPUI's `img(path)` would let an SVG open the files and the
/// shares its pictures name, and here that would happen for every theme in the folder without one being chosen.
fn read_one(folder: &std::path::Path, name: &str) -> Shown {
    let theme = themes::load(folder, name);
    let picture = theme.folder_icon().and_then(|f| rf_win::look::decode::decode_full(f, FOLDER_PX).ok());
    let folder = picture.and_then(|d| d.frames.into_iter().next()).and_then(|(b, _)| crate::image_cache::to_render_image(&b));
    Shown { theme, folder }
}

#[derive(Default)]
struct State {
    themes: Option<Arc<Vec<Shown>>>,
    /// The folder names `themes` was read for.
    names: Vec<String>,
    loading: bool,
    /// The card was open at its last draw.
    was_open: bool,
}

impl Global for State {}

/// Whether the theme files have to be read now: the card has just been opened, or a folder came or went while it was open.
fn needs_reading(open: bool, was_open: bool, loading: bool, read: &[String], now: &[String]) -> bool {
    open && !loading && (!was_open || read != now)
}

/// The themes as last read, and a new reading in the background when one is due. `names` are the theme folders there are now.
pub fn read(names: Vec<String>, open: bool, cx: &mut App) -> Option<Arc<Vec<Shown>>> {
    if !cx.has_global::<State>() {
        cx.set_global(State::default());
    }
    let st = cx.global_mut::<State>();
    let due = needs_reading(open, st.was_open, st.loading, &st.names, &names);
    st.was_open = open;
    if due {
        st.loading = true;
        cx.spawn(async move |cx| {
            let wanted = names.clone();
            let got = cx
                .background_spawn(async move {
                    let dir = themes::dir();
                    dir.map(|d| wanted.iter().map(|n| read_one(&d.join(n), n)).collect::<Vec<_>>()).unwrap_or_default()
                })
                .await;
            cx.update(|cx| {
                let st = cx.global_mut::<State>();
                st.loading = false;
                st.themes = Some(Arc::new(got));
                st.names = names;
                cx.refresh_windows();
            });
        })
        .detach();
    }
    cx.global::<State>().themes.clone()
}

/// rustyfiles' own colours for the dark or the light side, on an opaque ground: a preview has no desktop behind it to show through.
fn own_colours(dark: bool, chosen: ThemePref) -> Palette {
    // (the Black theme is opaque already, and its ground stays pure black)
    if dark && chosen == ThemePref::Black {
        return Palette::black();
    }
    let mut p = if dark { Palette::dark() } else { Palette::light() };
    p.window_bg = if dark { rgb(0x202020) } else { rgb(0xF3F3F3) }.into();
    p
}

/// The palette a theme is previewed in: the side rustyfiles shows now, or the only side the theme has.
fn colours_of(t: Option<&Theme>, dark_now: bool) -> Palette {
    let dark = t.and_then(Theme::only_side).unwrap_or(dark_now);
    let mut c = own_colours(dark, settings::theme_override());
    if let Some(t) = t {
        t.paint(&mut c);
    }
    c
}

/// The previews: "None" first, then every theme by name. `in_use` is the folder name in the settings.
pub fn cards(p: &Palette, themes: Option<&Arc<Vec<Shown>>>, in_use: &str) -> AnyElement {
    let Some(themes) = themes else {
        return div().px_4().py_3().text_sm().text_color(p.text_secondary).child(t!("Yükleniyor…")).into_any_element();
    };
    div()
        .px_4()
        .py_3()
        .flex()
        .flex_wrap()
        .gap_2()
        .child(card(p, None, in_use.is_empty()))
        .children(themes.iter().enumerate().map(|(i, t)| card(p, Some((themes, i)), t.theme.name == in_use)))
        .into_any_element()
}

/// One theme's card. `at` is the theme's place in the list, or nothing for rustyfiles' own colours.
fn card(p: &Palette, at: Option<(&Arc<Vec<Shown>>, usize)>, selected: bool) -> AnyElement {
    let t = at.map(|(themes, i)| &themes[i].theme);
    let name = t.map(|t| t.name.clone()).unwrap_or_default();
    let label: SharedString = if name.is_empty() { t!("Yok").into() } else { name.clone().into() };
    // a theme for the other side changes nothing now, so the card says when it does
    let side = t.and_then(Theme::only_side).filter(|dark| *dark != p.dark).map(|dark| if dark { t!("Yalnızca koyu temada") } else { t!("Yalnızca açık temada") });
    let (pp, themes) = (*p, at.map(|(themes, i)| (themes.clone(), i)));
    v_flex()
        .id(("theme-preview", at.map_or(0, |(_, i)| i + 1)))
        .w(px(CARD_W))
        .gap_1()
        .p_1()
        .rounded(theme::RADIUS_SM)
        .border_1()
        .border_color(if selected { p.accent } else { transparent_black() })
        .cursor_pointer()
        .hover(|s| s.bg(p.pressed))
        .child(
            while_seen(move || {
                let t = themes.as_ref().map(|(themes, i)| &themes[*i]);
                window_in(&colours_of(t.map(|t| &t.theme), pp.dark), t.and_then(|t| t.folder.clone()))
            })
            .w_full()
            .h(px(WINDOW_H)),
        )
        .child(while_seen(move || words(&pp, label, side, selected)).w_full().h(rems(if side.is_some() { 2.25 } else { 1.125 })))
        .on_click(move |_, _, cx| {
            let name = name.clone();
            settings::update(cx, |s| s.theme_folder = name)
        })
        .into_any_element()
}

/// The words under a preview: the theme's name, a check mark on the one in use, and the side it is for when that is not the one shown.
fn words(p: &Palette, label: SharedString, side: Option<&'static str>, selected: bool) -> AnyElement {
    v_flex()
        .size_full()
        .px_1()
        .text_xs()
        .line_height(rems(1.125))
        .child(
            h_flex()
                .gap_1()
                .items_center()
                .child(div().flex_1().min_w_0().whitespace_nowrap().overflow_hidden().text_ellipsis().text_color(p.text).child(label))
                .when(selected, |d| d.child(Icon::new(L::Check).size(px(12.)).flex_shrink_0().text_color(p.accent))),
        )
        .children(side.map(|s| div().whitespace_nowrap().overflow_hidden().text_ellipsis().text_color(p.text_secondary).child(s)))
        .into_any_element()
}

/// A place that keeps its size and is filled by `build` only while a part of it is on screen.
fn while_seen(build: impl FnOnce() -> AnyElement + 'static) -> Canvas<Option<AnyElement>> {
    canvas(
        move |bounds, window, cx| {
            if !window.content_mask().bounds.intersects(&bounds) {
                return None;
            }
            let mut drawn = build();
            drawn.prepaint_as_root(bounds.origin, bounds.size.into(), window, cx);
            Some(drawn)
        },
        |_, drawn, window, cx| {
            if let Some(mut drawn) = drawn {
                drawn.paint(window, cx);
            }
        },
    )
}

/// A small rustyfiles window in the colours `c`: a tab, the sidebar with a drive, and three folders with one selected.
fn window_in(c: &Palette, folder: Option<Arc<RenderImage>>) -> AnyElement {
    // (clipping is square: what touches a corner of the window is rounded itself)
    let corner = theme::RADIUS_SM - px(1.);
    let bar = |w: f32, colour: Hsla| div().h(px(3.)).w(px(w)).rounded(px(1.5)).bg(colour);
    let place = |w: f32| h_flex().gap_1().items_center().child(div().size(px(5.)).rounded(px(1.)).bg(c.accent)).child(bar(w, c.text_secondary));
    let row = |name: &'static str, selected: bool| {
        h_flex()
            .relative()
            .h(px(20.))
            .px_1p5()
            .gap_1()
            .items_center()
            .rounded(px(3.))
            .when(selected, |d| d.bg(c.selection).child(div().absolute().left_0().top(px(5.)).h(px(10.)).w(px(2.)).rounded(px(1.)).bg(c.accent)))
            .child(match folder.clone() {
                Some(f) => img(f).size(px(11.)).flex_shrink_0().into_any_element(),
                None => Icon::new(L::Folder).size(px(11.)).flex_shrink_0().text_color(theme::kind_color(crate::icons::Category::Folder, c.dark)).into_any_element(),
            })
            .child(div().flex_1().min_w_0().whitespace_nowrap().overflow_hidden().text_ellipsis().text_color(c.text).child(name))
            .child(bar(18., c.text_tertiary))
    };
    v_flex()
        .size_full()
        .overflow_hidden()
        .rounded(theme::RADIUS_SM)
        .border_1()
        .border_color(c.border)
        .bg(c.window_bg)
        .text_size(px(10.))
        .child(div().h(px(18.)).px_1p5().pt(px(4.)).rounded_t(corner).bg(c.titlebar_bg).child(h_flex().h_full().w(px(56.)).px_1p5().items_center().rounded_t(px(3.)).bg(c.tab_active).child(bar(28., c.text))))
        .child(
            h_flex()
                .flex_1()
                .min_h_0()
                .items_stretch()
                .child(
                    v_flex()
                        .w(px(50.))
                        .p_1p5()
                        .gap_2()
                        .rounded_bl(corner)
                        .bg(c.sidebar_bg)
                        .child(place(22.))
                        .child(place(28.))
                        .child(place(18.))
                        .child(v_flex().gap_1().child(bar(24., c.text_secondary)).child(div().w_full().h(px(2.)).bg(c.divider).child(div().h_full().w(px(24.)).bg(c.accent)))),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .p_1p5()
                        .gap_0p5()
                        .rounded_tl(px(4.))
                        .rounded_br(corner)
                        .border_l_1()
                        .border_t_1()
                        .border_color(c.divider)
                        .bg(c.content_bg)
                        .child(row(t!("Belgeler"), false))
                        .child(row(t!("Resimler"), true))
                        .child(row(t!("Müzik"), false)),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{colours_of, needs_reading, own_colours, read_one};
    use crate::settings::ThemePref;

    #[test]
    fn the_files_are_read_when_the_card_opens_or_a_folder_changes() {
        let (one, two) = (vec!["Amber".to_string()], vec!["Amber".to_string(), "Nord".to_string()]);
        assert!(!needs_reading(false, false, false, &[], &two), "a closed card reads nothing");
        assert!(needs_reading(true, false, false, &two, &two), "opened again: a theme.toml may have been edited meanwhile");
        assert!(!needs_reading(true, true, false, &two, &two), "not on every draw");
        assert!(needs_reading(true, true, false, &one, &two), "a folder was added");
        assert!(!needs_reading(true, true, true, &one, &two), "one reading at a time");
    }

    #[test]
    fn a_preview_without_a_theme_is_opaque() {
        for dark in [true, false] {
            for chosen in [ThemePref::System, ThemePref::Light, ThemePref::Dark, ThemePref::Black] {
                assert_eq!(own_colours(dark, chosen).window_bg.a, 1.0);
            }
            assert_eq!(colours_of(None, dark).dark, dark);
        }
        assert_eq!(own_colours(true, ThemePref::Black).window_bg.l, 0.0, "the Black theme's ground is pure black");
    }

    /// A theme's folder picture may be an SVG from anywhere: it is drawn, but a file it names is not opened.
    #[test]
    fn a_themes_folder_picture_does_not_open_a_file_it_names() {
        let dir = std::env::temp_dir().join(format!("rf-theme-preview-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("icons")).unwrap();
        let png = dir.join("red.png");
        image::RgbaImage::from_pixel(8, 8, image::Rgba([255, 0, 0, 255])).save(&png).unwrap();
        let drawn = |inside: &str| {
            let svg = format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8">{inside}</svg>"##);
            std::fs::write(dir.join("icons").join("folder.svg"), svg).unwrap();
            let picture = read_one(&dir, "Test").folder.expect("the SVG is drawn");
            picture.as_bytes(0).unwrap().chunks_exact(4).any(|p| p[3] != 0)
        };
        assert!(drawn(r##"<rect width="8" height="8" fill="#00FF00"/>"##));
        let href = png.display().to_string().replace('&', "&amp;");
        let opened = drawn(&format!(r#"<image width="8" height="8" href="{href}"/>"#));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!opened, "the file's pixels were drawn");
    }
}
