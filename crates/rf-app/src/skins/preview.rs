use gpui::*;
use rf_ui::input::InputState;
use rf_ui::scrollbar::{Scrollbar, ScrollbarMode};
use rf_ui::title_bar;
use rf_ui::tokens::{caption, icon};
use rf_ui::{FluentBuilder as _, Icon, IconName as L, h_flex, v_flex};

use crate::select_box::{Choice, select_box};
use crate::settings_view::{button, switch};
use crate::t;
use crate::theme::{self, Palette};

struct Open(AnyWindowHandle);
impl Global for Open {}

pub fn open(parent: &mut Window, cx: &mut App) {
    if let Some(handle) = cx.try_global::<Open>().map(|open| open.0)
        && handle.update(cx, |_, window, _| window.activate_window()).is_ok()
    {
        return;
    }

    let display = parent.display(cx).map(|d| d.id());
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::centered(display, size(px(620.), px(510.)), cx)),
        window_min_size: Some(size(px(420.), px(340.))),
        display_id: display,
        ..title_bar::window_options()
    };
    match rf_ui::root::open(options, cx, |window, cx| {
        window.set_window_title(t!("Görünümü önizle"));
        cx.new(|cx| Preview {
            input: cx.new(|cx| InputState::new(window, cx).placeholder(t!("Örnek metin"))),
            scroll: ScrollHandle::new(),
            checked: true,
            switched: false,
            compact: false,
            progress: 40,
            selected: 0,
            tab: 0,
        })
    }) {
        Ok((handle, _)) => cx.set_global(Open(handle)),
        Err(e) => log::warn!("appearance preview: {e:#}"),
    }
}

struct Preview {
    input: Entity<InputState>,
    scroll: ScrollHandle,
    checked: bool,
    switched: bool,
    compact: bool,
    progress: u8,
    selected: usize,
    tab: usize,
}

impl Render for Preview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window);
        let watercolor = super::style() == Some(super::Style::Watercolor);
        let clearlooks = super::style() == Some(super::Style::Clearlooks);
        let candy = super::style().is_some_and(super::Style::chromed);
        let sample_radius = if watercolor { super::Style::Watercolor.radius() } else { theme::RADIUS_SM };
        let settings = cx.global::<crate::settings::Settings>();
        let skin = super::label(&settings.skin);
        let theme = if settings.theme_folder.is_empty() { t!("Yok") } else { crate::themes::label(&settings.theme_folder) }.to_owned();
        let preview = cx.entity().downgrade();
        let compact = self.compact;
        let dropdown = select_box("preview-density", &p, if compact { t!("Kompakt") } else { t!("Normal") }, move |_| {
            [false, true].into_iter().map(|value| {
                let preview = preview.clone();
                Choice::new(if value { t!("Kompakt") } else { t!("Normal") }, compact == value, move |_, cx| {
                    let _ = preview.update(cx, |view, cx| {
                        view.compact = value;
                        cx.notify();
                    });
                })
            }).collect()
        });
        let preview = cx.entity().downgrade();
        let switched = self.switched;
        let toggle = switch("preview-switch", &p, switched, move |_, cx| {
            let _ = preview.update(cx, |view, cx| {
                view.switched = !switched;
                cx.notify();
            });
        });
        let preview = cx.entity().downgrade();
        let advance = button("preview-advance", &p, t!("İlerlet"), move |_, cx| {
            let _ = preview.update(cx, |view, cx| {
                view.progress = if view.progress == 100 { 0 } else { view.progress + 10 };
                cx.notify();
            });
        });
        let disabled = div().id("preview-disabled").role(Role::Button).aria_label(t!("Devre dışı")).aria_disabled(true).h(px(32.)).px_4().flex().items_center()
            .rounded(theme::RADIUS_SM).border_1().border_color(p.border).text_sm().text_color(p.text_tertiary);
        let progress = if super::style() == Some(super::Style::Bluecurve) {
            div().id("preview-progress")
                .w_full().h(px(15.)).relative().rounded(super::BLUECURVE_RADIUS).overflow_hidden()
                .border_1().border_color(theme::wash(p.card_bg, p.text, 0.48))
                .bg(theme::wash(p.card_bg, p.text, 0.18))
                .children((self.progress > 0).then(|| div()
                    .h_full().w(relative(f32::from(self.progress) / 100.)).rounded(super::BLUECURVE_RADIUS)
                    .border_1().border_color(p.accent).bg(super::bluecurve_fill(p.accent))))
                .into_any_element()
        } else if let Some(style) = super::style().filter(|s| s.has_progress_fill()) {
            let trough = super::progress_trough(style, &p);
            style.well(div().id("preview-progress")
                .w_full().h(px(18.)).relative().overflow_hidden(), trough)
                .children((self.progress > 0).then(|| super::progress_fill(div()
                    .h_full().w(relative(f32::from(self.progress) / 100.)), style, p.accent, p.text, trough)))
                .into_any_element()
        } else if watercolor || candy {
            let style = super::style().filter(|_| candy).unwrap_or(super::Style::Watercolor);
            style.well(div().id("preview-progress")
                .w_full().h(px(18.)).relative().overflow_hidden().p(px(2.)), p.content_bg)
                .children((self.progress > 0).then(|| style.surface(div()
                    .h_full().w(relative(f32::from(self.progress) / 100.)).rounded(style.radius()), p.accent, false)))
                .into_any_element()
        } else {
            div().id("preview-progress")
                .w_full().h(px(6.)).rounded_full().bg(p.border).overflow_hidden()
                .children((self.progress > 0).then(|| div()
                    .h_full().w(relative(f32::from(self.progress) / 100.)).rounded_full().bg(p.accent)))
                .into_any_element()
        };
        let checkbox = {
            let checked = self.checked;
            let box_el = div().size(px(16.)).flex().items_center().justify_center()
                .rounded(super::style().map_or(px(4.), super::Style::radius))
                .border_1().border_color(if checked { p.accent } else { p.border })
                .bg(if checked { p.accent } else { p.card_bg })
                .when(checked, |d| d.child(Icon::new(L::Check).size(icon::XS).text_color(p.accent_text)));
            h_flex().id("preview-check").role(Role::CheckBox).tab_index(0)
                .aria_toggled(if checked { Toggled::True } else { Toggled::False })
                .gap_2().items_center().text_sm().cursor_pointer()
                .on_click(cx.listener(|view, _, _, cx| {
                    view.checked = !view.checked;
                    cx.notify();
                }))
                .child(box_el)
                .child(t!("Onay kutusu"))
        };

        v_flex().size_full().bg(p.window_bg).text_color(p.text)
            .child(super::title_bar(&p, caption::HEIGHT, window,
                div().when_some(super::title_text(&p, window.is_window_active()), |d, color| d.text_color(color))
                    .child(t!("Görünümü önizle"))))
            .child(div().relative().flex_1().min_h_0().bg(p.content_bg)
                .child(div().id("preview-scroll").size_full().overflow_y_scroll().track_scroll(&self.scroll)
                    .child(v_flex().w_full().p_4().pr_6().gap_4()
                        .child(h_flex().gap_4().flex_wrap().text_sm()
                            .child(format!("{} · {skin}", t!("Görsel stil")))
                            .child(format!("{} · {theme}", t!("Tema klasörü"))))
                        .child(h_flex().gap_3().flex_wrap()
                            .children([
                                (t!("Arka plan"), p.window_bg),
                                (t!("Metin"), p.text),
                                (t!("Vurgu rengi"), p.accent),
                                (t!("Seçim rengi"), p.selection),
                            ].into_iter().map(|(name, color)| {
                                h_flex().gap_2().items_center().text_sm()
                                    .child(div().size(px(20.)).rounded(sample_radius).border_1().border_color(p.border).bg(color))
                                    .child(name)
                            })))
                        .child(div().when(watercolor, |d|
                            super::Style::Watercolor.well(d, p.card_bg))
                            .when(clearlooks, |d| super::Style::Clearlooks.well(d, p.content_bg))
                            .when_some(super::style().filter(|_| candy), |d, style| style.well(d, p.content_bg))
                            .child(crate::text_menu::input(&self.input).w_full()
                                .when(watercolor || clearlooks || candy, |d| d.appearance(false))))
                        .child(h_flex().gap_3().items_center().flex_wrap()
                            .child(checkbox)
                            .child(toggle)
                            .child(dropdown))
                        .child(h_flex().gap_3().items_center().flex_wrap()
                            .child(advance)
                            .child(super::button(disabled, &p, false, |d| d).child(t!("Devre dışı"))))
                        .child(h_flex().gap_3().items_center().text_sm()
                            .child(div().flex_1()
                                .when_some(super::style().filter(|style| !(matches!(style, super::Style::Bluecurve | super::Style::Watercolor | super::Style::Clearlooks) || style.chromed())), |d, style| style.well(d.p_1(), p.card_bg))
                                .child(progress))
                            .child(format!("{}%", self.progress)))
                        .child(h_flex().border_b_1().border_color(p.border)
                            .children((0..3).map(|index| {
                                div().id(("preview-tab", index)).role(Role::Tab).tab_index(0)
                                    .aria_selected(self.tab == index)
                                    .h(px(28.)).px_3().flex().items_center().text_sm()
                                    .when(self.tab == index && !clearlooks && !candy, |d| super::skin_tab(d, &p))
                                    .when(clearlooks, |d| super::clearlooks_tab(d, &p, p.window_bg, self.tab == index))
                                    .when(candy, |d| super::murrina_candy_tab(d, &p, self.tab == index))
                                    .when(!clearlooks && !candy, |d| d.hover(|s| s.bg(p.hover)))
                                    .when(clearlooks && self.tab != index, |d| super::clearlooks_tab_hover(d, &p, p.window_bg))
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        view.tab = index;
                                        cx.notify();
                                    }))
                                    .child(format!("{} {}", t!("Sekme"), index + 1))
                            })))
                        .child(v_flex().border_1().border_color(p.border).rounded(sample_radius).when(watercolor, |d| d.overflow_hidden()).bg(p.card_bg)
                            .children((0..14).map(|index| {
                                div().id(("preview-item", index))
                                    .role(Role::Button).tab_index(0).aria_selected(index == self.selected)
                                    .h(px(if compact { 25. } else { 33. })).px_3().flex().items_center().text_sm()
                                    .when(index == self.selected, |d| d.bg(p.selection))
                                    .hover(|s| s.bg(p.hover))
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        view.selected = index;
                                        cx.notify();
                                    }))
                                    .child(format!("{} {}", t!("Örnek öğe"), index + 1))
                            })))))
                .child(super::scrollbar(Scrollbar::vertical("preview-scrollbar", &self.scroll, ScrollbarMode::Always), &p)))
    }
}
