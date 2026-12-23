//! Tab on a result ("Tab opens details and actions", off by default, issue 5290): what the result is and what can be done with it,
//! side by side in the place of the list. The actions are the result menu's own rows (`result_menu.rs`); the search text stays
//! above them, so typing goes on with the search and brings the list back.

use super::*;
use crate::fluent_menu::{Item as Row, MenuIcon};
use rf_core::{Entry, EntryKind, format};

/// The picture's column.
const SIDE_W: f32 = 230.;
const PICTURE: f32 = 96.;
const ACTION_H: f32 = 34.;

pub(super) struct Details {
    item: Item,
    /// The actions, without the menu's separators.
    rows: Vec<Row>,
    selected: usize,
    facts: Facts,
    scroll: ScrollHandle,
}

/// What is read from the disk or asked of the shell, off the interface thread.
#[derive(Default)]
struct Facts {
    entry: Option<Entry>,
    lines: Vec<(&'static str, String)>,
}

fn read_facts(target: &Target) -> Facts {
    match target {
        Target::App { id, name } => {
            let app = rf_win::apps::App { id: id.clone(), name: name.clone() };
            // (a Store app has no program to name)
            let at = rf_win::dock::startapps::location(&app);
            Facts { entry: None, lines: at.map(|p| (t!("Konum"), p.display().to_string())).into_iter().collect() }
        }
        Target::Path { path, dir } => {
            let entry = path.parent().and_then(|d| rf_win::listing::stat_entry(d, &file_name(path)).ok().flatten());
            let kind = if *dir { Some(t!("Dosya klasörü").to_string()) } else { rf_win::fileinfo::type_name(path) };
            let mut lines = vec![(t!("Yol"), path.display().to_string())];
            lines.extend(kind.map(|k| (t!("Tür"), k)));
            if let Some(e) = &entry {
                if e.kind == EntryKind::File {
                    lines.push((t!("Boyut"), format::size(e.size)));
                }
                if e.modified_ms != 0 {
                    lines.push((t!("Değiştirme tarihi"), format::datetime(e.modified_ms)));
                }
            }
            Facts { entry, lines }
        }
        Target::Url { url } => Facts { entry: None, lines: vec![(t!("Yol"), url.clone())] },
        Target::Web { .. } | Target::Setting { .. } | Target::Calc { .. } | Target::RecycleBin => Facts::default(),
    }
}

fn enabled(row: &Row) -> bool {
    matches!(row, Row::Action { enabled: true, .. })
}

/// The next row that can be chosen from `at` on, going round; `at` itself when there is no other.
fn step(on: &[bool], at: usize, back: bool) -> usize {
    let n = on.len();
    (1..n).map(|i| (at + if back { n - i } else { i }) % n).find(|&i| on[i]).unwrap_or(at)
}

/// Where the selection goes when the loading row (the second one) gives its place to `extra` rows: it stays on the same action.
fn after_loading(selected: usize, extra: usize) -> usize {
    if selected > 1 { selected + extra - 1 } else { selected }
}

/// A word and its key on the selected row: "Open [Enter]".
pub(super) fn key_hint(label: &'static str, key: &'static str, p: &Palette) -> Div {
    h_flex()
        .flex_shrink_0()
        .gap_1p5()
        .items_center()
        .text_xs()
        .text_color(p.text_secondary)
        .child(label)
        .child(div().px_1p5().py_0p5().rounded(theme::RADIUS_SM).border_1().border_color(p.border).bg(p.card_bg).text_color(p.text).child(key))
}

impl QuickSearch {
    pub(super) fn open_details(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ix = self.selected;
        let Some(item) = self.items.get(ix).cloned() else { return };
        // where "Show more options" opens Windows' own menu
        let screen = result_menu::screen_point(self.scroll.bounds().top_right(), window);
        let (rows, app) = self.action_rows(ix, &item, screen, cx);
        if let Some(app) = app {
            let (me, target) = (cx.entity().downgrade(), item.target.clone());
            result_menu::load_app_actions(app, screen, cx, move |extra, cx| {
                let _ = me.update(cx, |this, cx| {
                    let Some(d) = this.details.as_mut().filter(|d| d.item.target == target) else { return };
                    // (closed and opened again before the first answer came: the second one finds no loading row)
                    if d.rows.get(1).is_some_and(|r| !enabled(r)) {
                        d.selected = after_loading(d.selected, extra.len());
                        d.rows.splice(1..=1, extra);
                        cx.notify();
                    }
                });
            });
        }
        let target = item.target.clone();
        let facts = cx.background_spawn({
            let target = target.clone();
            async move { read_facts(&target) }
        });
        cx.spawn(async move |this, cx| {
            let facts = facts.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(d) = this.details.as_mut().filter(|d| d.item.target == target) {
                    d.facts = facts;
                    cx.notify();
                }
            });
        })
        .detach();
        let rows = rows.into_iter().filter(|r| !matches!(r, Row::Separator)).collect();
        self.details = Some(Details { item, rows, selected: 0, facts: Facts::default(), scroll: ScrollHandle::new() });
    }

    /// A key while the details are open; `false` leaves it to the search (Ctrl+Enter, Shift+Enter and Shift+Delete do there what
    /// the rows say, and letters go on with the search).
    pub(super) fn details_key(&mut self, key: &str, m: &Modifiers, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(d) = self.details.as_mut() else { return false };
        // Right and the Menu key open the same actions as a menu: here they are open already
        if result_menu::menu_key(key, m) {
            return true;
        }
        let other = m.control || m.alt || m.platform;
        match key {
            "up" | "down" => {
                let on: Vec<bool> = d.rows.iter().map(enabled).collect();
                d.selected = step(&on, d.selected, key == "up");
                d.scroll.scroll_to_item(d.selected);
            }
            "enter" if !other && !m.shift => self.run_action(self.details.as_ref().map_or(0, |d| d.selected), window, cx),
            "tab" if !other => self.details = None,
            "escape" => self.details = None,
            _ => return false,
        }
        cx.notify();
        true
    }

    fn run_action(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Row::Action { enabled: true, run, .. }) = self.details.as_ref().and_then(|d| d.rows.get(ix)) {
            // (deferred: the row updates this view itself)
            let run = run.clone();
            window.defer(cx, move |window, cx| run(window, cx));
        }
    }

    fn picture(&self, d: &Details, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let img = match &d.item.target {
            Target::App { id, name } => {
                let parsing = rf_win::apps::App { id: id.clone(), name: name.clone() }.parsing();
                self.images.update(cx, |c, cx| c.shell_icon_ui(&parsing, PICTURE as u32, cx))
            }
            Target::Path { path, .. } => {
                let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
                d.facts.entry.as_ref().and_then(|e| self.images.update(cx, |c, cx| c.thumbnail(&dir, e, 256, cx)))
            }
            _ => None,
        };
        match img {
            Some(i) => gpui::img(i).size(px(PICTURE)).object_fit(ObjectFit::Contain).into_any_element(),
            None => self.icon(&d.item, p, cx),
        }
    }

    pub(super) fn details_view(&self, d: &Details, max_h: f32, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let bar = self.bar;
        let side = v_flex()
            .id("qs-facts")
            .w(px(SIDE_W))
            .flex_shrink_0()
            .max_h(px(max_h))
            .overflow_y_scroll()
            .p_4()
            .gap_3()
            .border_r_1()
            .border_color(p.divider)
            .child(div().h(px(PICTURE)).flex_shrink_0().flex().items_center().justify_center().child(self.picture(d, p, cx)))
            .child(div().flex_shrink_0().text_sm().text_center().child(d.item.title.clone()))
            .children(d.facts.lines.iter().map(|(label, value)| {
                v_flex().flex_shrink_0().text_xs().child(div().text_color(p.text_tertiary).child(*label)).child(div().text_color(p.text_secondary).child(value.clone()))
            }));
        let mut actions = v_flex().id("qs-details").flex_1().min_w_0().max_h(px(max_h)).overflow_y_scroll().track_scroll(&d.scroll).p_2();
        for (ix, row) in d.rows.iter().enumerate() {
            let Row::Action { label, icon, hint, enabled, .. } = row else { continue };
            let (sel, enabled) = (ix == d.selected, *enabled);
            actions = actions.child(
                h_flex()
                    .id(("qs-action", ix))
                    .relative()
                    .h(px(ACTION_H))
                    .flex_shrink_0()
                    .px_3()
                    .gap_3()
                    .items_center()
                    .text_sm()
                    .rounded(if bar { px(bar_look::ROW_RADIUS) } else { theme::RADIUS_SM })
                    .when(sel && !bar, |r| r.bg(p.selection).child(theme::selection_pill(p)))
                    .when(sel && bar, |r| r.bg(p.accent.opacity(0.14)))
                    .when(!enabled, |r| r.text_color(p.text_tertiary))
                    .when(enabled && !sel, |r| r.hover(|s| s.bg(p.hover)))
                    .child(div().size(px(16.)).flex_shrink_0().when_some(
                        match icon {
                            MenuIcon::Lucide(l) => Some(*l),
                            _ => None,
                        },
                        |r, l| r.child(Icon::new(l).size(px(16.)).text_color(p.text_secondary)),
                    ))
                    .child(div().flex_1().min_w_0().truncate().child(label.clone()))
                    .when_some(hint.clone(), |r, h| r.child(div().flex_shrink_0().text_xs().text_color(p.text_tertiary).child(h)))
                    .on_click(cx.listener(move |this, _, window, cx| this.run_action(ix, window, cx))),
            );
        }
        h_flex().w_full().items_start().child(side).child(actions).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{after_loading, step};

    #[test]
    fn the_arrows_go_round_and_pass_over_what_cannot_be_chosen() {
        let on = [true, false, true, true];
        assert_eq!(step(&on, 0, false), 2);
        assert_eq!(step(&on, 2, true), 0);
        assert_eq!(step(&on, 3, false), 0);
        assert_eq!(step(&on, 0, true), 3);
        assert_eq!(step(&[true, false], 0, false), 0, "nothing else to go to");
        assert_eq!(step(&[], 0, true), 0);
    }

    #[test]
    fn the_selection_stays_on_its_action_when_the_app_actions_arrive() {
        assert_eq!(after_loading(0, 4), 0, "Open");
        assert_eq!(after_loading(2, 4), 5, "Remove from list, after four new rows");
        assert_eq!(after_loading(2, 0), 1, "Windows had none: the loading row only goes");
    }
}
