//! The folder icon picker (issue 349). A draft belongs to this flyout until Apply.

use std::cell::OnceCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Instant;

use gpui::*;
use rf_ui::input::{InputEvent, InputState, NextField, PreviousField};
use rf_ui::scrollbar::{Scrollbar, ScrollbarMode};
use rf_ui::{FluentBuilder as _, Icon, IconName as L, h_flex, v_flex, tokens::{icon, motion}};

use crate::fluent_menu::{Item, MenuIcon};
use crate::folder_icons::{self, Choice};
use crate::settings_view::TAG_COLORS;
use crate::theme::{self, Palette};
use crate::{flyout, t};

const WIDTH: f32 = 368.;
const COLS: usize = 8;
const ROWS: usize = 5;
const CELL: f32 = 40.;

fn eligible(path: &Path) -> bool {
    path.is_absolute() && path.parent().is_some() && !rf_win::ftp::is_remote(path) && !rf_core::hyperdrive::is_cloud(path)
}

pub const CLASSIC_ID: u32 = 30;

pub fn classic_item(path: &Path) -> Option<rf_win::ctxmenu::ExtraItem> {
    eligible(path).then(|| rf_win::ctxmenu::ExtraItem { id: CLASSIC_ID, label: t!("Klasörü özelleştir").into(), enabled: true })
}

pub fn menu_item(path: &Path) -> Option<Item> {
    if !eligible(path) { return None }
    let path = path.to_path_buf();
    Some(Item::action(t!("Klasörü özelleştir"), MenuIcon::Lucide(L::Palette), move |window, cx| {
        open(path.clone(), window, cx)
    }))
}

pub fn open(path: PathBuf, window: &mut Window, cx: &mut App) {
    let picker = OnceCell::new();
    // The text field needs the popup's own window and focus tree.
    let body = Rc::new(move |_: &Palette, w: &mut Window, cx: &mut App| {
        picker.get_or_init(|| cx.new(|cx| Picker::new(path.clone(), w, cx))).clone().into_any_element()
    });
    let mut pos = window.mouse_position();
    if let Some(display) = window.display(cx) {
        let origin = window.bounds().origin.y;
        let bounds = display.bounds();
        pos.y = pos.y.min(bounds.bottom() - origin - px(440.)).max(bounds.top() - origin + px(8.));
    }
    let explorer = cx.global::<crate::settings::Settings>().windows_file_explorer_theme;
    flyout::toggle("folder-icon", pos, WIDTH, body, explorer, window, cx);
}

fn matches(query: &str) -> Vec<L> {
    if query.is_empty() { return L::all().to_vec() }
    let query = query.trim().to_ascii_lowercase().replace([' ', '_'], "-");
    let mut icons: Vec<_> = L::all().iter().copied().filter(|icon| icon.stem().contains(&query)).collect();
    // Enter on "folder" should choose Folder even though FolderInput comes before it in asset order.
    if let Some(i) = icons.iter().position(|icon| icon.stem() == query) {
        icons[..=i].rotate_right(1);
    }
    icons
}

fn step(index: usize, len: usize, key: &str) -> Option<usize> {
    let last = len.checked_sub(1)?;
    Some(match key {
        "left" => index.saturating_sub(1),
        "right" => (index + 1).min(last),
        "up" => index.saturating_sub(COLS),
        "down" => (index + COLS).min(last),
        "pageup" => index.saturating_sub(ROWS * COLS),
        "pagedown" => (index + ROWS * COLS).min(last),
        "home" => 0,
        "end" => last,
        _ => return None,
    })
}

struct Picker {
    path: PathBuf,
    title: SharedString,
    input: Entity<InputState>,
    icons: Vec<L>,
    index: usize,
    color: Option<u32>,
    custom: bool,
    grid: FocusHandle,
    colors: FocusHandle,
    reset: FocusHandle,
    apply: FocusHandle,
    scroll: UniformListScrollHandle,
    started: Instant,
    _sub: Subscription,
}

impl Picker {
    fn new(path: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let current = folder_icons::get(&path);
        let icons = matches("");
        let selected = current.map_or(L::Folder, |c| c.icon);
        let index = icons.iter().position(|&i| i == selected).unwrap_or(0);
        let scroll = UniformListScrollHandle::new();
        scroll.scroll_to_item(index / COLS, ScrollStrategy::Center);
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Simge ara…")));
        let sub = cx.subscribe_in(&input, window, |this, input, event: &InputEvent, _, cx| match event {
            InputEvent::Change => {
                let query = input.read(cx).value();
                let keep = this.choice().filter(|_| query.is_empty());
                this.icons = matches(&query);
                this.index = keep.and_then(|c| this.icons.iter().position(|&i| i == c.icon)).unwrap_or(0);
                this.scroll.scroll_to_item(this.index / COLS, ScrollStrategy::Top);
                cx.notify();
            }
            InputEvent::PressEnter { .. } => this.finish(false, cx),
            _ => {}
        });
        input.update(cx, |s, cx| s.focus(window, cx));
        let stop = || cx.focus_handle().tab_stop(true);
        Self {
            title: rf_core::history::display_name(&path).into(),
            path, input, icons, index, scroll,
            color: current.and_then(|c| c.color),
            custom: current.is_some(),
            grid: stop(), colors: stop(), reset: stop(), apply: stop(),
            started: Instant::now(), _sub: sub,
        }
    }

    fn choice(&self) -> Option<Choice> {
        Some(Choice { icon: *self.icons.get(self.index)?, color: self.color })
    }

    fn finish(&self, reset: bool, cx: &mut Context<Self>) {
        let choice = self.choice();
        if !reset && choice.is_none() { return }
        folder_icons::set(&self.path, if reset { None } else { choice }, cx);
        cx.defer(flyout::close);
    }

    fn key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = match (gpui::layout_rtl(), ev.keystroke.key.as_str()) {
            (true, "left") => "right",
            (true, "right") => "left",
            (_, key) => key,
        };
        let grid = self.grid.is_focused(window);
        let colors = self.colors.is_focused(window);
        match key {
            "enter" if grid || colors => self.finish(false, cx),
            "left" | "right" if colors => {
                let i = TAG_COLORS.iter().position(|&(_, c)| Some(c) == self.color).map_or(0, |i| i + 1);
                let n = TAG_COLORS.len() + 1;
                let next = if key == "left" { (i + n - 1) % n } else { (i + 1) % n };
                self.color = next.checked_sub(1).map(|i| TAG_COLORS[i].1);
            }
            "down" | "up" if self.input.read(cx).focus_handle(cx).is_focused(window) && !self.icons.is_empty() => {
                self.grid.focus(window, cx);
                self.scroll.scroll_to_item(self.index / COLS, ScrollStrategy::Nearest);
            }
            _ if grid => {
                let Some(i) = step(self.index, self.icons.len(), key) else { return };
                self.index = i;
                self.scroll.scroll_to_item(i / COLS, ScrollStrategy::Nearest);
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn rows(&self, range: std::ops::Range<usize>, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = Palette::for_window(window);
        let toggles = p.toggle_colors(p.text);
        range.map(|row| {
            let mut line = h_flex().h(px(CELL)).items_center();
            for i in row * COLS..((row + 1) * COLS).min(self.icons.len()) {
                let icon = self.icons[i];
                let selected = i == self.index;
                let name = icon.stem();
                let glyph = Icon::new(icon).size(px(20.)).text_color(if selected { p.accent } else { p.text });
                let click = cx.listener(move |this, _, w, cx| {
                    this.index = i;
                    this.grid.focus(w, cx);
                    cx.notify();
                });
                line = line.child(toggles.button(name, name, selected, true, Some(glyph.into_any_element()), click)
                    .size(px(CELL)).items_center().cursor_pointer()
                    .tooltip(move |_, cx| rf_ui::tooltip::label(name, cx)));
            }
            line.into_any_element()
        }).collect()
    }

    fn swatches(&self, p: &Palette, cx: &Context<Self>) -> impl IntoElement + use<> {
        let mut row = h_flex().id("colors").track_focus(&self.colors).items_center().justify_between()
            .rounded(theme::RADIUS_SM).border_1().border_color(transparent_black())
            .focus_visible(|s| s.border_color(p.accent)).p_1();
        let colors = std::iter::once((t!("Vurgu rengi"), None))
            .chain(TAG_COLORS.into_iter().map(|(name, c)| (crate::i18n::t(name), Some(c))));
        for (i, (name, color)) in colors.enumerate() {
            let selected = self.color == color;
            row = row.child(
                h_flex().id(("tint", i)).size(px(28.)).justify_center().items_center()
                    .role(Role::Button).aria_label(name).aria_toggled(if selected { Toggled::True } else { Toggled::False })
                    .rounded_full().border_2().border_color(if selected { p.text } else { transparent_black() })
                    .cursor_pointer().hover(|s| s.bg(p.hover))
                    .child(h_flex().size(px(20.)).rounded_full().justify_center().items_center()
                        .bg(color.map_or(p.accent, crate::tags::color))
                        .when(color.is_none(), |d| d.child(Icon::new(L::Palette).size(icon::SM).text_color(p.accent_text))))
                    .tooltip(move |_, cx| rf_ui::tooltip::label(name, cx))
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.color = color;
                        this.colors.focus(w, cx);
                        cx.notify();
                    })),
            );
        }
        row
    }

    fn button(&self, reset: bool, p: &Palette, cx: &Context<Self>) -> impl IntoElement + use<> {
        let colors = p.dialog_colors();
        let (id, label, focus, fills, ink) = if reset {
            ("restore", t!("Varsayılan simgeyi geri yükle"), &self.reset, colors.normal, p.text)
        } else {
            ("apply", t!("Uygula"), &self.apply, colors.accent, p.accent_text)
        };
        let [rest, hover, pressed] = fills;
        let enabled = reset || !self.icons.is_empty();
        h_flex().id(id).role(Role::Button).aria_label(label).aria_disabled(!enabled)
            .min_h(px(32.)).py_1().px_3().justify_center().rounded(theme::RADIUS_SM)
            .when(!reset, |d| d.flex_shrink_0())
            .border_1().border_color(if reset { p.border } else { rest }).focus_visible(|s| s.border_color(p.text))
            .bg(rest).text_color(ink).text_sm().text_center().child(label)
            .when(!enabled, |d| d.opacity(0.5))
            .when(enabled, |d| d.track_focus(focus).cursor_pointer().hover(|s| s.bg(hover)).active(|s| s.bg(pressed))
                .on_click(cx.listener(move |this, _, _, cx| this.finish(reset, cx))))
    }
}

impl Render for Picker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window);
        let rows = self.icons.len().div_ceil(COLS);
        let choice = self.choice();
        let animate = !cx.reduce_motion() && (cx.global::<rf_ui::Theme>().animations)();
        let opacity = rf_ui::motion::fade(0., 1., self.started.elapsed(), motion::QUICK, animate);
        if opacity < 1. { window.request_animation_frame(); }
        v_flex().id("folder-icon-picker").p_3().gap_2().opacity(opacity)
            .role(Role::Dialog).aria_label(t!("Klasörü özelleştir")).tab_group().key_context("RfDialog")
            .on_action(|_: &NextField, w, cx| w.focus_next(cx))
            .on_action(|_: &PreviousField, w, cx| w.focus_prev(cx))
            .on_key_down(cx.listener(Self::key))
            .child(h_flex().gap_3().items_center()
                .child(h_flex().size(px(48.)).rounded(theme::RADIUS).bg(p.hover).items_center().justify_center()
                    .when_some(choice, |d, c| d.child(c.render(px(30.), p.accent))))
                .child(v_flex().flex_1().min_w_0()
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(t!("Klasörü özelleştir")))
                    .child(div().text_xs().text_color(p.text_secondary).truncate().child(self.title.clone()))))
            .child(crate::text_menu::search(&self.input, &p))
            .child(v_flex().id("symbols").role(Role::List).aria_label(t!("Simge")).track_focus(&self.grid)
                .relative().h(px(CELL * ROWS as f32 + 4.)).p(px(1.)).rounded(theme::RADIUS_SM)
                .border_1().border_color(p.border).focus_visible(|s| s.border_color(p.accent))
                .when(rows == 0, |d| d.items_center().justify_center().text_sm().text_color(p.text_secondary).child(t!("Eşleşen simge yok")))
                .when(rows > 0, |d| d.child(uniform_list("icon-rows", rows, cx.processor(|this, range, w, cx| this.rows(range, w, cx)))
                    .track_scroll(&self.scroll).flex_1()))
                .when(rows > ROWS, |d| d.child(Scrollbar::list("icon-scroll", &self.scroll, ScrollbarMode::Always))))
            .child(self.swatches(&p, cx))
            .child(h_flex().items_center().gap_2()
                .when(self.custom, |d| d.child(self.button(true, &p, cx)))
                .child(div().flex_1())
                .child(self.button(false, &p, cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::{L, matches, step};

    #[test]
    fn search_accepts_words_and_empty_results() {
        assert_eq!(matches(" Folder Input "), vec![L::FolderInput]);
        assert_eq!(matches("folder")[0], L::Folder);
        assert_eq!(matches("folder_input"), matches("folder-input"));
        assert_eq!(matches(""), L::all());
        assert!(matches("does not exist").is_empty());
    }

    #[test]
    fn navigation_stays_in_a_partial_last_row() {
        assert_eq!(step(7, 10, "down"), Some(9));
        assert_eq!(step(9, 10, "right"), Some(9));
        assert_eq!(step(9, 10, "up"), Some(1));
        assert_eq!(step(1, 10, "pageup"), Some(0));
        assert_eq!(step(0, 0, "end"), None);
    }
}
