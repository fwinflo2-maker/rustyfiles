//! A full, standalone, resizable Notifications window (`--notifications`) so users with many notifications can review,
//! collapse, dismiss, and launch apps from them without re-opening the dock flyout (discussion 5109).
//!
//! LAYOUT. Groups are packed into responsive (or user-selected 1–4) columns using shortest-column packing so whole app
//! groups stay together while remaining groups roll into adjacent columns inside a scrollable viewport.
//!
//! PRIVACY. Like `NotifView`, this window starts `rf_win::toasts::listener::watch` only while open and drops the watcher
//! and `Snapshot` when the window closes. No notification text is logged or written to disk.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use futures::StreamExt;
use gpui_kit::assets::IconName as L;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_win::apps::App as AppEntry;
use rf_win::dock::{IconSource, clock, startapps};
use rf_win::toasts::listener::{self, Watch};
use rf_win::toasts::{self, Access, Group, Snapshot, Toast};

use super::cc_model::Words;
use super::icons::{self, IconCache};
use super::notif_model;
use super::panel_parts;
use crate::t;
use crate::theme::{self, Palette};

/// The launch argument (and IPC message to a running rustyfiles) that opens the Notifications window.
pub const LAUNCH_ARG: &str = "--notifications";

/// App icon size inside each group card heading, logical px.
const ICON: f32 = 20.0;
/// How often relative ages ("5 min") refresh while the window is open.
const AGE_EVERY: Duration = Duration::from_secs(20);
/// Minimum width/height and default opening bounds for the window, logical px.
const DEFAULT_W: f32 = 1120.0;
const DEFAULT_H: f32 = 740.0;
const MIN_W: f32 = 440.0;
const MIN_H: f32 = 360.0;

// ------------------------------------------------------------------ pure layout & ordering

/// How many columns the Notifications window uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColumnMode {
    Auto,
    Fixed(usize),
}

/// Automatic column count from the window width (logical px).
pub fn auto_columns(width_px: f32) -> usize {
    if width_px < 740.0 {
        1
    } else if width_px < 1100.0 {
        2
    } else if width_px < 1460.0 {
        3
    } else if width_px < 1820.0 {
        4
    } else {
        5
    }
}

/// Effective column count, clamped to at least 1 and at most `group_count` so no empty columns are wasted.
pub fn effective_columns(mode: ColumnMode, width_px: f32, group_count: usize) -> usize {
    let wanted = match mode {
        ColumnMode::Auto => auto_columns(width_px),
        ColumnMode::Fixed(n) => n.clamp(1, 5),
    };
    wanted.clamp(1, group_count.max(1))
}

/// Shortest-column masonry packing: assigns each group index (in newest-first order) to whichever column is currently
/// shortest. Whole groups stay together; one tall group may exceed the viewport height while remaining groups roll into
/// adjacent columns.
pub fn pack_columns(heights: &[f32], col_count: usize) -> Vec<Vec<usize>> {
    let cols = col_count.max(1);
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); cols];
    let mut totals: Vec<f32> = vec![0.0; cols];
    for (idx, &h) in heights.iter().enumerate() {
        let best = totals
            .iter()
            .enumerate()
            .min_by(|a, b| a.1.partial_cmp(b.1).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(i, _)| i)
            .unwrap_or(0);
        out[best].push(idx);
        totals[best] += h.max(0.0);
    }
    out
}

/// Keeps existing app group order steady when items are dismissed so columns do not reshuffle under the pointer:
/// groups with newly arrived toast IDs move to the top in `new_groups` (newest-first) order, while groups that only
/// stayed or shrank keep their previous relative order from `prev_keys`.
pub fn keep_group_order(prev_keys: &[String], prev_ids: &HashSet<u32>, toasts: &[Toast], new_groups: Vec<Group>) -> Vec<Group> {
    if prev_keys.is_empty() {
        return new_groups;
    }
    let key_of = |g: &Group| g.items.first().map(|&i| toasts::group_key(&toasts[i])).unwrap_or_default();
    let mut arrived = Vec::new();
    let mut stayed = Vec::new();
    for g in new_groups {
        if g.items.iter().any(|&i| !prev_ids.contains(&toasts[i].id)) {
            arrived.push(g);
        } else {
            stayed.push((key_of(&g), g));
        }
    }
    stayed.sort_by_key(|(k, _)| prev_keys.iter().position(|p| p == k).unwrap_or(usize::MAX));
    arrived.extend(stayed.into_iter().map(|(_, g)| g));
    arrived
}

fn estimate_group_height(item_count: usize, collapsed: bool) -> f32 {
    if collapsed {
        48.0
    } else {
        48.0 + item_count as f32 * 86.0
    }
}

// ------------------------------------------------------------------ single-instance window handle

struct OpenWindow(Option<WindowHandle<NotifWindow>>);
impl Global for OpenWindow {}

/// Whether the standalone Notifications window is currently open.
pub fn is_open(cx: &App) -> bool {
    cx.try_global::<OpenWindow>()
        .and_then(|w| w.0)
        .is_some_and(|h| cx.windows().iter().any(|w| w.window_id() == h.window_id()))
}

/// Opens the standalone Notifications window (one at a time; a second ask brings the existing one forward).
pub fn open_window(cx: &mut App) {
    if let Some(h) = cx.try_global::<OpenWindow>().and_then(|w| w.0)
        && h.update(cx, |w, window, _| {
            window.activate_window();
            w.glass.notify_shown();
        })
        .is_ok()
    {
        return;
    }
    let bounds = WindowBounds::centered(None, size(px(DEFAULT_W), px(DEFAULT_H)), cx);
    let options = WindowOptions {
        window_bounds: Some(bounds),
        window_min_size: Some(size(px(MIN_W), px(MIN_H))),
        window_background: crate::theme::cleartype_material(WindowBackgroundAppearance::MicaBackdrop),
        ..gpui_kit::component::TitleBar::window_options()
    };
    static OPENING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if OPENING.swap(true, std::sync::atomic::Ordering::AcqRel) {
        return;
    }
    let opened = cx.open_window(options, |window, cx| {
        window.set_window_title(t!("Bildirimler"));
        crate::glass::keep_out_of_capture(crate::look::window::hwnd_of(window));
        let view = cx.new(|cx| NotifWindowView::new(window, cx));
        cx.new(|_| NotifWindow { view, glass: Default::default() })
    });
    cx.spawn(async move |cx| {
        let result = opened.await;
        OPENING.store(false, std::sync::atomic::Ordering::Release);
        match result {
            Ok(h) => {
                let _ = cx.update(|cx| cx.set_global(OpenWindow(Some(h))));
            }
            Err(e) => log::warn!("notifications window: {e:#}"),
        }
    })
    .detach();
}

struct NotifWindow {
    view: Entity<NotifWindowView>,
    glass: crate::glass_watch::WindowGlass,
}

impl Render for NotifWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window);
        self.glass.sync(
            crate::theme::window_glass(),
            p.dark,
            crate::theme::cleartype_material(WindowBackgroundAppearance::MicaBackdrop),
            window,
            cx,
            |w: &mut NotifWindow| &mut w.glass,
        );
        v_flex()
            .relative()
            .size_full()
            .bg(p.content_bg)
            .child(
                gpui_kit::component::TitleBar::new()
                    .h(theme::TITLEBAR_H)
                    .bg(p.titlebar_bg)
                    .border_color(gpui_kit::transparent_black())
                    .child(h_flex().gap_2().items_center().text_xs().text_color(p.text_secondary).child(t!("Bildirimler"))),
            )
            .child(div().flex_1().min_h_0().child(self.view.clone()))
            .children(crate::prompt::current(window, cx))
    }
}

// ------------------------------------------------------------------ the interactive view

pub struct NotifWindowView {
    live: Option<Watch>,
    _tasks: Vec<Task<()>>,
    snapshot: Option<Snapshot>,
    groups: Vec<Group>,
    icons: IconCache,
    collapsed: HashSet<String>,
    col_mode: ColumnMode,
    muted: bool,
    mute_busy: bool,
    date_pattern: String,
    am: String,
    pm: String,
}

impl NotifWindowView {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let f = clock::system_formats();
        let (tx, mut rx) = futures::channel::mpsc::unbounded::<Snapshot>();
        let live = listener::watch(toasts::POLL_EVERY, move |s| {
            let _ = tx.unbounded_send(s.clone());
        });
        let events = cx.spawn(async move |this, cx| {
            while let Some(s) = rx.next().await {
                if this.update(cx, |me, cx| me.apply(s, cx)).is_err() {
                    break;
                }
            }
        });
        let ages = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(AGE_EVERY).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        });
        cx.spawn(async move |this, cx| {
            let muted = cx.background_executor().spawn(async { !rf_win::toasts::mute::banners_enabled() }).await;
            let _ = this.update(cx, |me, cx| {
                if !me.mute_busy {
                    me.muted = muted;
                    cx.notify();
                }
            });
        })
        .detach();
        Self {
            live: Some(live),
            _tasks: vec![events, ages],
            snapshot: None,
            groups: Vec::new(),
            icons: IconCache::default(),
            collapsed: HashSet::new(),
            col_mode: ColumnMode::Auto,
            muted: false,
            mute_busy: false,
            date_pattern: f.date,
            am: f.am,
            pm: f.pm,
        }
    }

    fn apply(&mut self, snap: Snapshot, cx: &mut Context<Self>) {
        let same = self.snapshot.as_ref().is_some_and(|old| {
            old.access == snap.access
                && old.remove_refused == snap.remove_refused
                && toasts::diff(&old.toasts, &snap.toasts).is_empty()
        });
        if same {
            return;
        }
        let prev_keys: Vec<String> = self
            .snapshot
            .as_ref()
            .map(|old| self.groups.iter().filter_map(|g| g.items.first().map(|&i| toasts::group_key(&old.toasts[i]))).collect())
            .unwrap_or_default();
        let prev_ids: HashSet<u32> = self.snapshot.as_ref().map(|old| old.toasts.iter().map(|t| t.id).collect()).unwrap_or_default();
        let groups = keep_group_order(&prev_keys, &prev_ids, &snap.toasts, toasts::group(&snap.toasts));
        self.groups = groups;
        self.snapshot = Some(snap);
        cx.notify();
    }

    fn refresh(&self) {
        if let Some(l) = &self.live {
            l.refresh();
        }
    }

    fn remove_one(&self, id: u32) {
        if let Some(l) = &self.live {
            l.remove(id);
        }
    }

    fn remove_group(&self, ids: Vec<u32>) {
        if let Some(l) = &self.live {
            l.remove_many(ids);
        }
    }

    fn clear_all(&self) {
        if let Some(l) = &self.live {
            l.clear();
        }
    }

    fn toggle_mute(&mut self, cx: &mut Context<Self>) {
        if self.mute_busy {
            return;
        }
        self.mute_busy = true;
        let banners_on = self.muted;
        cx.spawn(async move |this, cx| {
            let muted = cx
                .background_executor()
                .spawn(async move {
                    if !rf_win::toasts::mute::set_banners_enabled(banners_on) {
                        log::warn!("notifications window: the \"do not disturb\" value could not be changed");
                    }
                    !rf_win::toasts::mute::banners_enabled()
                })
                .await;
            let _ = this.update(cx, |me, cx| {
                me.mute_busy = false;
                me.muted = muted;
                cx.notify();
            });
        })
        .detach();
    }

    fn toggle_collapse(&mut self, key: String, cx: &mut Context<Self>) {
        if !self.collapsed.remove(&key) {
            self.collapsed.insert(key);
        }
        cx.notify();
    }

    /// Brings the app's running window forward or launches it — intentionally keeping the Notifications window open.
    fn open_app(&self, id: u32, cx: &mut Context<Self>) {
        let Some(t) = self.snapshot.as_ref().and_then(|s| s.toasts.iter().find(|t| t.id == id)) else { return };
        if t.app_id.trim().is_empty() {
            return;
        }
        let app = AppEntry { name: t.app.clone(), id: t.app_id.clone() };
        cx.background_executor()
            .spawn(async move {
                let groups = rf_win::dock::identity::running_groups();
                if let Some(hwnd) = super::notif_view::window_of(&groups, &app.id) {
                    rf_win::dock::launch::activate(hwnd);
                } else if let Err(e) = startapps::launch(&app) {
                    log::debug!("notifications window: a program could not be started: {e:#}");
                }
            })
            .detach();
    }

    fn picture(&mut self, app_id: &str, name: &str, scale: f32, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let px_size = (ICON * scale.max(1.0)).ceil() as u32;
        let key = format!("nw:{app_id}@{px_size}");
        if !app_id.is_empty() {
            if let Some(img) = self.icons.get(&key) {
                return gpui_kit::img(img).size(px(ICON)).flex_shrink_0().into_any_element();
            }
            if self.icons.start_loading(&key, Instant::now()) {
                let (k, src) = (key.clone(), IconSource::Packaged(app_id.to_string()));
                cx.spawn(async move |this, cx| {
                    let srcs = vec![src];
                    let bgra = cx.background_executor().spawn(async move { icons::load_bgra(&srcs, px_size) }).await;
                    let retry = this.update(cx, |me, cx| {
                        let retry = me.icons.finish(&k, bgra.and_then(icons::to_image), Instant::now());
                        cx.notify();
                        retry
                    });
                    if matches!(retry, Ok(true)) {
                        cx.background_executor().timer(icons::RETRY_AFTER).await;
                        let _ = this.update(cx, |_, cx| cx.notify());
                    }
                })
                .detach();
            }
        }
        div()
            .size(px(ICON))
            .flex_shrink_0()
            .rounded(px(ICON * 0.24))
            .bg(p.hover)
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(ICON * 0.5))
            .text_color(p.text_secondary)
            .child(super::plan::initial(name))
            .into_any_element()
    }

    fn date_text(&self, created: i64) -> String {
        toasts::local_clock(created).map(|t| clock::format_pattern(&self.date_pattern, &t, &self.am, &self.pm)).unwrap_or_default()
    }

    fn render_toolbar(&self, p: &Palette, count: usize, removable: bool, cx: &mut Context<Self>) -> AnyElement {
        let mode_btn = |id: &'static str, label: &'static str, mode: ColumnMode, active: bool, cx: &mut Context<Self>| {
            div()
                .id(id)
                .h(px(28.))
                .px_2()
                .flex()
                .items_center()
                .justify_center()
                .rounded(theme::RADIUS_SM)
                .text_xs()
                .cursor_pointer()
                .tooltip(|w, cx| gpui_kit::component::tooltip::Tooltip::new(t!("Sütun sayısı")).build(w, cx))
                .when(active, |d| d.bg(p.accent).text_color(p.accent_text))
                .when(!active, |d| d.text_color(p.text_secondary).hover(|s| s.bg(p.hover).text_color(p.text)))
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.col_mode = mode;
                    cx.notify();
                }))
        };
        let icon_btn = |id: &'static str, icon: L, tip: &'static str| {
            div()
                .id(id)
                .size(px(30.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(theme::RADIUS_SM)
                .cursor_pointer()
                .text_color(p.text)
                .hover(|s| s.bg(p.hover))
                .active(|s| s.bg(p.pressed))
                .tooltip(move |w, cx| gpui_kit::component::tooltip::Tooltip::new(tip).build(w, cx))
                .child(Icon::new(icon).size(px(16.)))
        };
        h_flex()
            .flex_shrink_0()
            .px_4()
            .py_2()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(p.divider)
            .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(t!("Bildirimler")))
            .when(count > 0, |d| {
                d.child(
                    div()
                        .px_2()
                        .py_0p5()
                        .rounded_full()
                        .bg(p.hover)
                        .text_xs()
                        .text_color(p.text_secondary)
                        .child(count.to_string()),
                )
            })
            .child(div().flex_1())
            .child(
                h_flex()
                    .p_0p5()
                    .gap_0p5()
                    .rounded(theme::RADIUS_SM)
                    .border_1()
                    .border_color(p.border)
                    .child(mode_btn("nw-col-auto", t!("Otomatik"), ColumnMode::Auto, self.col_mode == ColumnMode::Auto, cx))
                    .child(mode_btn("nw-col-1", "1", ColumnMode::Fixed(1), self.col_mode == ColumnMode::Fixed(1), cx))
                    .child(mode_btn("nw-col-2", "2", ColumnMode::Fixed(2), self.col_mode == ColumnMode::Fixed(2), cx))
                    .child(mode_btn("nw-col-3", "3", ColumnMode::Fixed(3), self.col_mode == ColumnMode::Fixed(3), cx))
                    .child(mode_btn("nw-col-4", "4", ColumnMode::Fixed(4), self.col_mode == ColumnMode::Fixed(4), cx)),
            )
            .child(icon_btn("nw-refresh", L::RefreshCw, t!("Yenile")).on_click(cx.listener(|this, _, _, _| this.refresh())))
            .child(
                icon_btn("nw-mute", if self.muted { L::BellOff } else { L::Bell }, t!("Rahatsız etmeyin"))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_mute(cx))),
            )
            .when(removable, |d| {
                d.child(
                    div()
                        .id("nw-clear")
                        .h(px(30.))
                        .px_3()
                        .flex()
                        .items_center()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(p.border)
                        .bg(p.hover)
                        .text_sm()
                        .text_color(p.text)
                        .cursor_pointer()
                        .hover(|s| s.bg(p.pressed))
                        .child(t!("Tümünü temizle"))
                        .on_click(cx.listener(|this, _, _, _| this.clear_all())),
                )
            })
            .into_any_element()
    }

    fn render_item(&self, t: &Toast, removable: bool, (now, today): (i64, i64), p: &Palette, words: Words, cx: &mut Context<Self>) -> AnyElement {
        let id = t.id;
        let when = toasts::age_of(t.created, now, today, || toasts::local_day(t.created))
            .map(|age| notif_model::time_text(age, &self.date_text(t.created), words))
            .unwrap_or_default();
        let body = toasts::body_lines(&t.body);
        let x = div()
            .id(("nw-x", id as usize))
            .size(px(24.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .text_color(p.text_secondary)
            .hover(|s| s.bg(p.pressed).text_color(p.text))
            .tooltip(|w, cx| gpui_kit::component::tooltip::Tooltip::new(t!("Bu bildirimi kaldır")).build(w, cx))
            .child(Icon::new(L::X).size(px(13.)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.remove_one(id);
            }));
        h_flex()
            .id(("nw-item", id as usize))
            .group("nw-row")
            .w_full()
            .px_3()
            .py_2()
            .gap_2()
            .items_start()
            .rounded(theme::RADIUS_SM)
            .cursor_pointer()
            .hover(|s| s.bg(p.hover))
            .active(|s| s.bg(p.pressed))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_baseline()
                            .child(div().flex_1().min_w_0().truncate().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(t.title.clone()))
                            .child(div().flex_shrink_0().text_xs().text_color(p.text_secondary).child(when)),
                    )
                    .when(!body.is_empty(), |d| d.child(div().w_full().line_clamp(3).text_ellipsis().text_xs().text_color(p.text_secondary).child(body))),
            )
            .when(removable, |d| d.child(div().flex_shrink_0().opacity(0.0).group_hover("nw-row", |s| s.opacity(1.0)).child(x)))
            .on_click(cx.listener(move |this, _, _, cx| this.open_app(id, cx)))
            .into_any_element()
    }

    fn render_columns(&mut self, snap: &Snapshot, removable: bool, width: f32, scale: f32, p: &Palette, words: Words, cx: &mut Context<Self>) -> AnyElement {
        let now = toasts::now_unix();
        let today = toasts::local_day(now);
        let groups = self.groups.clone();
        let heights: Vec<f32> = groups
            .iter()
            .map(|g| {
                let key = g.items.first().map(|&i| toasts::group_key(&snap.toasts[i])).unwrap_or_default();
                estimate_group_height(g.items.len(), self.collapsed.contains(&key))
            })
            .collect();
        let col_count = effective_columns(self.col_mode, width, groups.len());
        let packed = pack_columns(&heights, col_count);
        let mut row = h_flex().w_full().items_start().gap_4();
        for col in packed {
            let mut column = v_flex().flex_1().min_w_0().gap_4();
            for gi in col {
                let g = &groups[gi];
                let key = g.items.first().map(|&i| toasts::group_key(&snap.toasts[i])).unwrap_or_default();
                let collapsed = self.collapsed.contains(&key);
                let name = if g.app.trim().is_empty() { notif_model::unknown_app(words).to_string() } else { g.app.clone() };
                let picture = self.picture(&g.app_id, &name, scale, p, cx);
                let group_ids: Vec<u32> = g.items.iter().map(|&i| snap.toasts[i].id).collect();
                let key_for_click = key.clone();
                let group_x = div()
                    .id(("nw-group-x", gi))
                    .size(px(24.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .cursor_pointer()
                    .text_color(p.text_secondary)
                    .hover(|s| s.bg(p.pressed).text_color(p.text))
                    .tooltip(|w, cx| gpui_kit::component::tooltip::Tooltip::new(t!("Bu uygulamanın bildirimlerini temizle")).build(w, cx))
                    .child(Icon::new(L::X).size(px(13.)))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.remove_group(group_ids.clone());
                    }));
                let mut card = v_flex()
                    .w_full()
                    .rounded(theme::RADIUS)
                    .bg(p.card_bg)
                    .border_1()
                    .border_color(p.border)
                    .overflow_hidden()
                    .child(
                        h_flex()
                            .id(("nw-group", gi))
                            .group("nw-group-head")
                            .px_3()
                            .py_2()
                            .gap_2()
                            .items_center()
                            .cursor_pointer()
                            .when(!collapsed, |d| d.border_b_1().border_color(p.divider))
                            .hover(|s| s.bg(p.hover))
                            .child(Icon::new(if collapsed { L::ChevronRight } else { L::ChevronDown }).size(px(14.)).text_color(p.text_secondary))
                            .child(picture)
                            .child(div().flex_1().min_w_0().truncate().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(name))
                            .child(
                                div()
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded_full()
                                    .bg(p.hover)
                                    .text_xs()
                                    .text_color(p.text_secondary)
                                    .child(g.items.len().to_string()),
                            )
                            .when(removable, |d| d.child(div().flex_shrink_0().opacity(0.0).group_hover("nw-group-head", |s| s.opacity(1.0)).child(group_x)))
                            .on_click(cx.listener(move |this, _, _, cx| this.toggle_collapse(key_for_click.clone(), cx))),
                    );
                if !collapsed {
                    let mut items = v_flex().p_1p5().gap_1();
                    for &i in &g.items {
                        items = items.child(self.render_item(&snap.toasts[i], removable, (now, today), p, words, cx));
                    }
                    card = card.child(items);
                }
                column = column.child(card);
            }
            row = row.child(column);
        }
        div().id("nw-scroll").flex_1().min_h_0().overflow_y_scroll().p_4().child(row).into_any_element()
    }

    fn render_message(&self, p: &Palette, words: Words, access: Option<Access>) -> AnyElement {
        let Some(a) = access else {
            return v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap_2()
                .child(Icon::new(L::Bell).size(px(32.)).text_color(p.text_secondary))
                .child(div().text_sm().text_color(p.text_secondary).child(t!("Bildirim yok")))
                .into_any_element();
        };
        v_flex()
            .flex_1()
            .items_center()
            .justify_center()
            .gap_3()
            .p_6()
            .child(div().text_sm().text_center().text_color(p.text_secondary).child(notif_model::access_line(a, words)))
            .child(
                div()
                    .id("nw-privacy")
                    .h(px(34.))
                    .px_4()
                    .flex()
                    .items_center()
                    .rounded(theme::RADIUS_SM)
                    .bg(p.hover)
                    .border_1()
                    .border_color(p.border)
                    .text_sm()
                    .text_color(p.text)
                    .cursor_pointer()
                    .hover(|s| s.bg(p.pressed))
                    .child(t!("Bildirim ayarlarını aç"))
                    .on_click(|_, _, _| panel_parts::open_uri(toasts::PRIVACY_PAGE)),
            )
            .into_any_element()
    }
}

impl Render for NotifWindowView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window);
        let words = Words::current();
        let width = f32::from(window.viewport_size().width);
        let scale = window.scale_factor();
        let snap = self.snapshot.take();
        let count = snap.as_ref().map_or(0, |s| s.toasts.len());
        let removable = snap.as_ref().is_some_and(Snapshot::removal_offered);
        let toolbar = self.render_toolbar(&p, count, removable, cx);
        let body = match &snap {
            None => v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap_2()
                .child(Icon::new(L::Bell).size(px(32.)).text_color(p.text_secondary))
                .child(div().text_sm().text_color(p.text_secondary).child(t!("Yükleniyor…")))
                .into_any_element(),
            Some(s) if !s.access.may_read() => self.render_message(&p, words, Some(s.access)),
            Some(s) if s.toasts.is_empty() => self.render_message(&p, words, None),
            Some(s) => self.render_columns(s, removable, width, scale, &p, words, cx),
        };
        self.snapshot = snap;
        v_flex().size_full().child(toolbar).child(body)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::{ColumnMode, auto_columns, effective_columns, keep_group_order, pack_columns};
    use rf_win::toasts::{Toast, group};

    fn toast(id: u32, app_id: &str, created: i64) -> Toast {
        Toast { id, app_id: app_id.into(), app: app_id.into(), title: format!("t{id}"), body: String::new(), created }
    }

    #[test]
    fn column_count_adapts_and_clamps_to_groups() {
        assert_eq!(auto_columns(600.0), 1);
        assert_eq!(auto_columns(900.0), 2);
        assert_eq!(auto_columns(1200.0), 3);
        assert_eq!(auto_columns(1600.0), 4);
        assert_eq!(auto_columns(2000.0), 5);
        assert_eq!(effective_columns(ColumnMode::Auto, 1600.0, 2), 2);
        assert_eq!(effective_columns(ColumnMode::Fixed(4), 600.0, 10), 4);
        assert_eq!(effective_columns(ColumnMode::Fixed(4), 1600.0, 1), 1);
        assert_eq!(effective_columns(ColumnMode::Fixed(0), 1600.0, 3), 1);
    }

    #[test]
    fn pack_columns_keeps_tall_group_whole_and_rolls_others_over() {
        // Group 0 is very tall (500); groups 1, 2, 3 should roll into column 1.
        let cols = pack_columns(&[500.0, 120.0, 120.0, 120.0], 2);
        assert_eq!(cols, vec![vec![0], vec![1, 2, 3]]);
        // Single column keeps original order.
        assert_eq!(pack_columns(&[50.0, 20.0, 10.0], 1), vec![vec![0, 1, 2]]);
        assert_eq!(pack_columns(&[], 3), vec![Vec::<usize>::new(); 3]);
    }

    #[test]
    fn groups_keep_order_on_removal_and_move_up_on_arrival() {
        let prev = vec![toast(1, "discord", 300), toast(2, "grok", 250), toast(3, "grok", 100), toast(4, "outlook", 200)];
        let prev_groups = group(&prev);
        let prev_keys: Vec<String> = prev_groups.iter().map(|g| rf_win::toasts::group_key(&prev[g.items[0]])).collect();
        let prev_ids: HashSet<u32> = prev.iter().map(|t| t.id).collect();

        let after_remove = vec![toast(1, "discord", 300), toast(3, "grok", 100), toast(4, "outlook", 200)];
        let kept = keep_group_order(&prev_keys, &prev_ids, &after_remove, group(&after_remove));
        assert_eq!(kept.iter().map(|g| g.app_id.as_str()).collect::<Vec<_>>(), ["discord", "grok", "outlook"]);

        let after_arrive = vec![toast(1, "discord", 300), toast(3, "grok", 100), toast(4, "outlook", 200), toast(5, "outlook", 400)];
        let moved = keep_group_order(&prev_keys, &prev_ids, &after_arrive, group(&after_arrive));
        assert_eq!(moved.iter().map(|g| g.app_id.as_str()).collect::<Vec<_>>(), ["outlook", "discord", "grok"]);
    }
}
