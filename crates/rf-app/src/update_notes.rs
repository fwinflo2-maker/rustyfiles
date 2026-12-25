//! "What's new": the release notes between two versions in a window of the app's own, read from the notes on GitHub: the version
//! the copy is on, an arrow, the version it goes to, and under them what is new and what was fixed, the notes' highlights (the
//! points that open in bold) first. It comes before every install: Restart and update (the update card, the status center and its
//! notice, the title bar) and Download (with automatic downloads off) open it, and its own Restart and update applies the update,
//! downloading it first when it is not in yet. So the user sees what the update brings without leaving for GitHub's long page (a
//! user, 2026-12-20: "a clean What's new for the update, which version you come from, an arrow to the one you go to, the new
//! features and the fixes in order of priority").
//!
//! The notes are the ones `installer` already reads for an important update (one request for the latest fifteen releases); a copy
//! that skipped versions gets all of them together. What the notes keep for other readers (the thanks, the languages, the Mac and
//! Linux parts, the download links) is left out.

use rf_ui::IconName as L;
use rf_ui::{Icon, h_flex, v_flex};
use rf_ui::FluentBuilder as _;
use gpui::*;

use crate::t;
use crate::theme::{self, Palette};

/// What a group of the notes is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    New,
    Fixed,
    /// Any other part of the notes ("The drawing layer changed"), under its own heading.
    Other,
}

/// One point of the notes: its words in bold, when it has them (a highlight), the rest, and the points under it.
#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct Item {
    pub title: Option<String>,
    pub text: String,
    pub sub: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Group {
    pub kind: Kind,
    /// The notes' own heading; the two known ones are shown in the app's language instead.
    pub heading: String,
    pub items: Vec<Item>,
}

/// The notes between two versions.
#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct Notes {
    /// The newest release's opening lines (its one-line summary in bold, and what a user of the last version should know).
    pub summary: Vec<String>,
    pub groups: Vec<Group>,
    /// The releases they come from, newest first.
    pub versions: Vec<String>,
}

/// The parts of the notes that are not about this program on this system.
fn left_out(heading: &str) -> bool {
    let h = heading.to_lowercase();
    ["thanks", "languages", "mac", "linux"].iter().any(|w| h.starts_with(w))
}

fn kind_of(heading: &str) -> Kind {
    let h = heading.to_lowercase();
    if h.starts_with("new") {
        Kind::New
    } else if h.starts_with("fix") {
        Kind::Fixed
    } else {
        Kind::Other
    }
}

/// A parenthesis that only points at issues and people, "(#3698, #3746)" or "(@oakawol)": for GitHub's readers, noise in the app.
fn only_refs(inner: &str) -> bool {
    let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
    !parts.is_empty() && parts.iter().all(|p| (p.starts_with('#') || p.starts_with('@')) && p.len() > 1 && !p.contains(' '))
}

/// A line of Markdown as plain words: no bold or code marks, a link's text without its address, no parenthesis of references.
/// Pure.
pub(crate) fn plain(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(i) = rest.find(['[', '(']) {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        if tail.starts_with('[')
            && let Some(close) = tail.find("](")
            && let Some(end) = tail[close..].find(')')
        {
            out.push_str(&tail[1..close]);
            rest = &tail[close + end + 1..];
        } else if tail.starts_with('(')
            && let Some(end) = tail.find(')')
            && only_refs(&tail[1..end])
        {
            // (the space before it goes too)
            while out.ends_with(' ') {
                out.pop();
            }
            rest = &tail[end + 1..];
        } else {
            out.push_str(&tail[..1]);
            rest = &tail[1..];
        }
    }
    out.push_str(rest);
    let out = out.replace("**", "").replace('`', "");
    out.split_whitespace().collect::<Vec<_>>().join(" ").replace(" .", ".").replace(" ,", ",").replace(" ;", ";")
}

/// A point's words: what stands in bold at its start is its title.
fn item_of(text: &str) -> Item {
    let t = text.trim();
    if let Some(after) = t.strip_prefix("**")
        && let Some(end) = after.find("**")
    {
        let mut title = plain(&after[..end]);
        let mut rest = plain(&after[end + 2..]);
        // (what is left after a reference was taken out, "**Delete asks first** (#3806).", is the title's full stop)
        if rest.chars().all(|c| c.is_ascii_punctuation()) {
            title.push_str(&rest);
            rest.clear();
        } else if let Some(stop) = rest.chars().next().filter(|c| matches!(c, '.' | ',' | ';' | ':')) {
            title.push(stop);
            rest = rest[1..].trim_start().to_string();
        }
        if !title.is_empty() {
            return Item { title: Some(title), text: rest, sub: Vec::new() };
        }
    }
    Item { title: None, text: plain(t), sub: Vec::new() }
}

/// One release's notes: its opening lines and its groups, in their order. Pure.
pub(crate) fn parse(body: &str) -> (Vec<String>, Vec<Group>) {
    let mut summary: Vec<String> = Vec::new();
    let mut groups: Vec<Group> = Vec::new();
    // None before the first heading; Some(false) in a part that is left out
    let mut keep: Option<bool> = None;
    // a point goes on over lines until an empty line or the next point
    let mut open = false;
    for raw in body.lines() {
        let line = raw.trim_end();
        let bare = line.trim_start();
        if bare.starts_with("<!-- virustotal") || bare.starts_with("**VirusTotal") {
            break;
        }
        if bare.starts_with("<!--") || bare.starts_with("[![") {
            continue;
        }
        if let Some(h) = bare.strip_prefix("### ").or_else(|| bare.strip_prefix("## ")) {
            let heading = plain(h);
            let kept = !left_out(&heading);
            keep = Some(kept);
            open = false;
            if kept {
                groups.push(Group { kind: kind_of(&heading), heading, items: Vec::new() });
            }
            continue;
        }
        if bare.is_empty() {
            open = false;
            continue;
        }
        match keep {
            None => {
                let p = plain(bare);
                if !p.is_empty() {
                    summary.push(p);
                }
            }
            Some(false) => {}
            Some(true) => {
                let Some(group) = groups.last_mut() else { continue };
                let indent = line.len() - bare.len();
                if let Some(point) = bare.strip_prefix("- ").or_else(|| bare.strip_prefix("* ")) {
                    match group.items.last_mut() {
                        Some(parent) if indent >= 2 => parent.sub.push(plain(point)),
                        _ => group.items.push(item_of(point)),
                    }
                    open = true;
                } else if open && let Some(last) = group.items.last_mut() {
                    // a point written over more than one line
                    let more = plain(bare);
                    match last.sub.last_mut() {
                        Some(s) => {
                            s.push(' ');
                            s.push_str(&more);
                        }
                        None => {
                            if !last.text.is_empty() {
                                last.text.push(' ');
                            }
                            last.text.push_str(&more);
                        }
                    }
                } else {
                    // a paragraph of a part that has no list
                    group.items.push(Item { title: None, text: plain(bare), sub: Vec::new() });
                    open = true;
                }
            }
        }
    }
    groups.retain(|g| !g.items.is_empty());
    (summary, groups)
}

/// The releases (tag, notes) that an update from `from` to `to` brings: newer than `from`, not newer than `to`. A pre-release is
/// left out when its release is among them (its notes are in the release's). Newest first. Pure.
pub(crate) fn releases_between<'a>(releases: &'a [(String, String)], from: &str, to: &str) -> Vec<&'a (String, String)> {
    let newer = crate::installer::newer_than_waiting;
    let core = |v: &str| v.trim().trim_start_matches('v').split(['-', '+']).next().unwrap_or("").to_string();
    let mut chosen: Vec<&(String, String)> = releases.iter().filter(|(tag, _)| newer(tag, from) && !newer(tag, to)).collect();
    let finals: Vec<String> = chosen.iter().filter(|(t, _)| !crate::installer::is_beta(t.trim_start_matches('v'))).map(|(t, _)| core(t)).collect();
    chosen.retain(|(t, _)| !crate::installer::is_beta(t.trim_start_matches('v')) || !finals.contains(&core(t)));
    chosen.sort_by(|a, b| {
        if newer(&a.0, &b.0) {
            std::cmp::Ordering::Less
        } else if newer(&b.0, &a.0) {
            std::cmp::Ordering::Greater
        } else {
            std::cmp::Ordering::Equal
        }
    });
    chosen
}

/// The notes from `from` to `to`, the releases between them together: what is new first, then what was fixed, then the other
/// parts; in each, the highlights of every release (newest first) before the smaller points. Pure.
pub(crate) fn notes_between(releases: &[(String, String)], from: &str, to: &str) -> Notes {
    let chosen = releases_between(releases, from, to);
    let mut notes = Notes { versions: chosen.iter().map(|(t, _)| t.trim_start_matches('v').to_string()).collect(), ..Notes::default() };
    for (i, (_, body)) in chosen.iter().enumerate() {
        let (summary, groups) = parse(body);
        if i == 0 {
            notes.summary = summary;
        }
        for g in groups {
            let same = |h: &Group| if g.kind == Kind::Other { h.heading == g.heading } else { h.kind == g.kind };
            match notes.groups.iter_mut().find(|h| same(h)) {
                Some(h) => h.items.extend(g.items),
                None => notes.groups.push(g),
            }
        }
    }
    let rank = |k: Kind| match k {
        Kind::New => 0,
        Kind::Fixed => 1,
        Kind::Other => 2,
    };
    notes.groups.sort_by_key(|g| rank(g.kind));
    for g in &mut notes.groups {
        g.items.sort_by_key(|i| i.title.is_none());
    }
    notes
}

// ------------------------------------------------------------------ the window

const W: f32 = 640.;
const H: f32 = 760.;

enum Shown {
    Loading,
    Ready(Notes),
    Failed,
}

struct WhatsNew {
    from: String,
    to: String,
    /// When `to` came out ("2026-12-19"), from its release.
    date: Option<String>,
    shown: Shown,
    focus: FocusHandle,
    /// Restart and update was pressed on an update that was found and not downloaded: it downloads, and is applied as soon as it is
    /// in.
    install: bool,
}

/// How the window comes in: each part rises the last few pixels into its place while it fades in, a little after the part above
/// it, so that the window flows in from the top instead of standing there all at once (a user, 2026-12-20: "a flow, so that it
/// is not so stiff"). Later parts wait longer only up to [`RISE_STEPS`]: a long list does not keep anyone waiting. The notes arrive
/// after the window opened and flow in when they do. Nothing moves with Settings › Appearance › Animations off (or Windows' own).
const RISE_MS: f32 = 340.;
const RISE_STEP_MS: f32 = 45.;
const RISE_STEPS: usize = 12;
const RISE_PX: f32 = 12.;

/// How far the part that starts `order`th has come, `t` (0 to 1) into its own animation of [`rise_total`]: 0 before its turn, 1
/// when in place, easing out in between. Pure.
pub(crate) fn rise_at(order: usize, t: f32) -> f32 {
    let delay = RISE_STEP_MS * order.min(RISE_STEPS) as f32;
    let local = ((t * rise_total(order) - delay) / RISE_MS).clamp(0., 1.);
    1. - (1. - local).powi(3)
}

/// The length of the `order`th part's animation in milliseconds: its wait, then its rise.
fn rise_total(order: usize) -> f32 {
    RISE_STEP_MS * order.min(RISE_STEPS) as f32 + RISE_MS
}

fn rise(el: impl IntoElement, order: usize) -> AnyElement {
    let el = div().child(el);
    if !crate::settings::animations() {
        return el.into_any_element();
    }
    el.with_animation(("whats-new-rise", order), Animation::new(std::time::Duration::from_secs_f32(rise_total(order) / 1000.)), move |el, t| {
        let e = rise_at(order, t);
        el.relative().top(px(RISE_PX * (1. - e))).opacity(e)
    })
    .into_any_element()
}

/// The window while it is open: asked again, it comes forward instead of a second one.
struct Open(Option<WindowHandle<WhatsNew>>);
impl Global for Open {}

/// The window's three solid surfaces: (the window, a card on it, the bar at the bottom). Not the theme's window and content
/// colours: on the glass themes those are a light veil meant to lie over the backdrop (white at a few percent), and drawn solid
/// they made the whole window white. This window has no backdrop.
fn surfaces(p: &Palette) -> (Hsla, Hsla, Hsla) {
    if p.dark {
        (hsla(0., 0., 0.135, 1.), hsla(0., 0., 0.175, 1.), hsla(0., 0., 0.105, 1.))
    } else {
        (hsla(0., 0., 0.965, 1.), hsla(0., 0., 1., 1.), hsla(0., 0., 0.92, 1.))
    }
}

fn version_card(label: SharedString, version: &str, new: bool, p: &Palette) -> Div {
    let (_, card, _) = surfaces(p);
    v_flex()
        .flex_1()
        .px_4()
        .py_2()
        .rounded(theme::RADIUS_SM)
        .border_1()
        .bg(card)
        .border_color(if new { p.accent.opacity(0.55) } else { p.border })
        .child(div().text_xs().text_color(p.text_secondary).child(label))
        .child(div().text_base().font_weight(FontWeight::SEMIBOLD).text_color(if new { p.accent } else { p.text }).child(version.to_string()))
}

/// A part's colour: green for what is new, blue for the fixes, the quiet text colour for the others, so that the parts tell
/// apart at a glance.
fn tint(kind: Kind, p: &Palette) -> Hsla {
    let l = if p.dark { 0.66 } else { 0.38 };
    match kind {
        Kind::New => hsla(145. / 360., 0.55, l, 1.),
        Kind::Fixed => hsla(205. / 360., 0.75, l, 1.),
        Kind::Other => p.text_secondary,
    }
}

/// A part's label: a dot, its name and how many points it has, as a small pill.
fn chip(g: &Group, p: &Palette) -> Div {
    let c = tint(g.kind, p);
    let name: SharedString = match g.kind {
        Kind::New => t!("Yeni").into(),
        Kind::Fixed => t!("Düzeltmeler").into(),
        Kind::Other => g.heading.clone().into(),
    };
    h_flex().pt_5().pb_2().child(
        h_flex()
            .gap_2()
            .px_3()
            .py_1()
            .rounded_full()
            .bg(c.opacity(0.14))
            .child(div().size(px(6.)).rounded_full().bg(c))
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(c).child(name))
            .child(div().text_sm().text_color(p.text_secondary).child(g.items.len().to_string())),
    )
}

/// A point: its highlight in bold, followed on the same line by the rest, as Argus' list has it; the points under it below.
fn point_row(i: &Item, kind: Kind, p: &Palette) -> Div {
    let (text, bold) = match (&i.title, i.text.is_empty()) {
        (Some(t), true) => (t.clone(), t.len()),
        (Some(t), false) => (format!("{t} {}", i.text), t.len()),
        (None, _) => (i.text.clone(), 0),
    };
    let strong = HighlightStyle { font_weight: Some(FontWeight::BOLD), color: Some(p.text), ..Default::default() };
    h_flex()
        .items_start()
        .gap_3()
        .py(px(5.))
        .child(div().mt(px(8.)).size(px(6.)).flex_shrink_0().rounded_full().bg(tint(kind, p)))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(div().text_color(p.text_secondary).child(StyledText::new(text).with_highlights(if bold > 0 { vec![(0..bold, strong)] } else { Vec::new() })))
                .children(i.sub.iter().map(|s| h_flex().items_start().gap_2().text_color(p.text_secondary).child(div().child("–")).child(div().flex_1().min_w_0().child(s.clone())))),
        )
}

fn action(id: &'static str, label: SharedString, primary: bool, p: &Palette, run: impl Fn(&mut Window, &mut App) + 'static) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(34.))
        .px_5()
        .flex()
        .items_center()
        .justify_center()
        .rounded(theme::RADIUS_SM)
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .when(primary, |d| d.bg(p.accent).text_color(p.accent_text))
        .when(!primary, |d| d.bg(surfaces(p).1).border_1().border_color(p.border).text_color(p.text))
        .hover(|s| s.opacity(0.88))
        .child(label)
        .on_click(move |_, window, cx| run(window, cx))
}

impl Render for WhatsNew {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use crate::installer::State;
        let p = Palette::for_window(window);
        // (the theme's window colour is see-through, for a Mica backdrop this window does not have: drawn solid)
        let (bg, _, bar) = surfaces(&p);
        let state = crate::installer::state();
        let target = &self.to;
        let waiting = matches!(&state, State::Ready(v) if v == target);
        let found = matches!(&state, State::Available(v) if v == target);
        let fetching = match &state {
            State::Downloading(v, pct) if v == target => Some(format!("{} · {}", t!("İndiriliyor:"), crate::i18n::pct(*pct as f32))),
            State::Preparing(v) if v == target => Some(t!("Hazırlanıyor:").trim_end_matches(':').to_string()),
            _ => None,
        };
        let busy = fetching.is_some();
        let failed = match &state {
            State::Failed(e) if self.install => Some(e.clone()),
            _ => None,
        };
        let size = crate::installer::download_size(&self.to);
        let title = if waiting { t!("rustyfiles {v} hazır") } else { t!("rustyfiles {v} çıktı") }.replace("{v}", &self.to);
        let channel: &str = if crate::installer::is_beta(&self.to) { "Beta" } else { t!("Kararlı") };
        let sub = match &self.date {
            Some(d) => format!("{channel} · {}", t!("Yayımlandı: {date}").replace("{date}", d)),
            None => channel.to_string(),
        };
        let logo = crate::brand::small_logo_image(80).map(|i| img(i).size(px(40.)));
        let header = h_flex()
            .gap_4()
            .px_8()
            .pt_6()
            .pb_5()
            .window_control_area(WindowControlArea::Drag)
            .children(logo)
            .child(
                v_flex()
                    .gap_1()
                    .child(div().text_2xl().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(title))
                    .child(div().text_sm().text_color(p.text_secondary).child(sub)),
            );
        let versions = h_flex()
            .px_8()
            .gap_4()
            .items_center()
            .child(version_card(t!("Şu anki sürüm").into(), &self.from, false, &p))
            .child(Icon::new(L::ArrowRight).size(px(18.)).text_color(p.text_secondary))
            .child(version_card(t!("Yeni sürüm").into(), &self.to, true, &p));
        let releases = match &self.shown {
            Shown::Ready(n) => n.versions.len(),
            _ => 0,
        };
        let meta = h_flex()
            .px_8()
            .pt_4()
            .pb_4()
            .gap_5()
            .text_sm()
            .text_color(p.text_secondary)
            .children(size.map(|b| h_flex().gap_2().child(Icon::new(L::Download).size(px(15.))).child(rf_core::format::size(b))))
            .child(h_flex().gap_2().child(Icon::new(L::Globe).size(px(15.))).child(t!("GitHub'dan")))
            .when(releases > 1, |d| {
                d.child(h_flex().gap_2().child(Icon::new(L::Layers).size(px(15.))).child(t!("{n} sürüm birlikte").replace("{n}", &releases.to_string())))
            });
        let quiet = |s: SharedString| div().py_10().flex().justify_center().text_sm().text_color(p.text_secondary).child(s);
        let list: AnyElement = match &self.shown {
            Shown::Loading => quiet(t!("Yükleniyor…").into()).into_any_element(),
            Shown::Failed => quiet(t!("Sürüm notları okunamadı.").into()).into_any_element(),
            Shown::Ready(n) if n.groups.is_empty() => quiet(t!("Bu sürümler için not yok.").into()).into_any_element(),
            Shown::Ready(n) => {
                // (after the header, the cards and the line under them: orders 0 to 2)
                let mut order = 2;
                let mut next = || {
                    order += 1;
                    order
                };
                let summary = n.summary.first().map(|s| rise(div().pt_4().text_sm().text_color(p.text_secondary).child(s.clone()), next()));
                let mut parts = Vec::new();
                for g in &n.groups {
                    parts.push(rise(chip(g, &p), next()));
                    for i in &g.items {
                        parts.push(rise(point_row(i, g.kind, &p), next()));
                    }
                }
                v_flex().children(summary).children(parts).into_any_element()
            }
        };
        let body = div()
            .id("whats-new-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .mx_8()
            .border_t_1()
            .border_color(p.divider)
            .pb_4()
            .text_size(px(15.))
            .child(list)
            .when(waiting || found, |d| d.child(div().pt_4().text_xs().text_color(p.text_tertiary).child(t!("rustyfiles kısa bir süre kapanır, güncellemeden sonra açık sekmeleriyle yeniden açılır."))))
            .children(failed.map(|e| div().pt_2().text_xs().text_color(p.danger).child(t!("İndirilemedi: {e}").replace("{e}", &e))));
        let url = format!("{}/releases/tag/v{}", crate::installer::REPO, self.to);
        let github = h_flex()
            .id("whats-new-github")
            .gap_2()
            .px_2()
            .py_2()
            .rounded(theme::RADIUS_SM)
            .cursor_pointer()
            .text_sm()
            .text_color(p.text)
            .hover(|s| s.bg(p.hover))
            .child(Icon::new(L::SquareArrowOutUpRight).size(px(15.)))
            .child(t!("GitHub'da gör"))
            .on_click(move |_, _, _| {
                let url = url.clone();
                std::thread::spawn(move || {
                    let _ = rf_win::shell::open(std::path::Path::new(&url));
                });
            });
        let footer = h_flex()
            .gap_3()
            .px_6()
            .py_3()
            .bg(bar)
            .border_t_1()
            .border_color(p.divider)
            .child(github)
            .child(div().flex_1())
            .when(waiting, |d| d.child(action("whats-new-restart", t!("Yeniden başlat ve güncelle").into(), true, &p, |_, cx| crate::installer::restart_to_update_saving(cx))))
            // found and not downloaded: the same button downloads it and applies it as soon as it is in
            .when(found, |d| {
                let this = cx.entity().downgrade();
                d.child(action("whats-new-install", t!("Yeniden başlat ve güncelle").into(), true, &p, move |_, cx| {
                    let _ = this.update(cx, |me, cx| {
                        me.install = true;
                        cx.notify();
                    });
                    crate::settings_view::download_update_now(cx);
                }))
            })
            .children(fetching.map(|label| {
                let pct = match crate::installer::state() {
                    State::Downloading(_, pct) => pct as f32 / 100.,
                    _ => 1.,
                };
                div()
                    .relative()
                    .overflow_hidden()
                    .h(px(34.))
                    .px_5()
                    .flex()
                    .items_center()
                    .rounded(theme::RADIUS_SM)
                    .bg(p.accent.opacity(0.25))
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.text)
                    .child(div().absolute().top_0().bottom_0().left_0().w(relative(pct)).bg(p.accent.opacity(0.55)))
                    .child(div().relative().child(label))
            }))
            .child(action("whats-new-later", if waiting || found || busy { t!("Sonra").into() } else { t!("Kapat").into() }, false, &p, |window, _| window.remove_window()));
        v_flex()
            .size_full()
            .bg(bg)
            .text_color(p.text)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|_, ev: &KeyDownEvent, window, _| {
                if ev.keystroke.key == "escape" {
                    window.remove_window();
                }
            }))
            .child(rise(header, 0))
            .child(rise(versions, 1))
            .child(rise(meta, 2))
            .child(body)
            .child(footer)
    }
}

/// A press on "Restart and update" anywhere (the update card, the status center, its notice, the title bar): this window first,
/// with what the update brings and the button that applies it. Without a waiting update, the restart as before.
pub(crate) fn before_restart(window: &mut Window, cx: &mut App) {
    match crate::installer::state() {
        crate::installer::State::Ready(v) => show(crate::installer::version(), v, window, cx),
        _ => crate::installer::restart_to_update_saving(cx),
    }
}

/// Opens the window for an update from `from` to `to`, centred over `window`, or brings it forward when it is open. The notes are
/// read off this thread. It is a window of its own, on the taskbar, that is moved by its top and closed with Later or Escape: it
/// holds nothing else up.
pub(crate) fn show(from: String, to: String, window: &mut Window, cx: &mut App) {
    if let Some(open) = cx.try_global::<Open>().and_then(|o| o.0)
        && open.update(cx, |_, w, _| w.activate_window()).is_ok()
    {
        return;
    }
    let ob = window.bounds();
    let height = window.display(cx).map_or(H, |d| f32::from(d.visible_bounds().size.height).min(H + 80.) - 80.).max(420.);
    let origin = point(ob.origin.x + (ob.size.width - px(W)) / 2., ob.origin.y + ((ob.size.height - px(height)) / 2.).max(px(0.)));
    let dark = Palette::for_window(window).dark;
    let opts = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(origin, size(px(W), px(height))))),
        display_id: window.display(cx).map(|d| d.id()),
        titlebar: None,
        focus: true,
        show: true,
        kind: WindowKind::Normal,
        is_movable: true,
        is_resizable: false,
        is_minimizable: false,
        ..Default::default()
    };
    let opened = cx.open_window_sync(opts, move |w, cx| {
        let hwnd = crate::look::window::hwnd_of(w);
        rf_win::window::set_dark_mode(hwnd, dark);
        // (no owner: it can be opened from the status center's popup, which closes, and an owned window would close with it)
        let view = cx.new(|cx| WhatsNew { from, to, date: None, shown: Shown::Loading, focus: cx.focus_handle(), install: false });
        w.focus(&view.read(cx).focus.clone(), cx);
        let weak = view.downgrade();
        cx.spawn(async move |cx| {
            let read = cx.background_executor().spawn(async { crate::installer::release_notes() }).await;
            let _ = weak.update(cx, |me, cx| {
                match read {
                    Some(list) => {
                        me.date = list.iter().find(|r| r.tag.trim_start_matches('v') == me.to).map(|r| r.date.clone()).filter(|d| !d.is_empty());
                        let pairs: Vec<(String, String)> = list.into_iter().map(|r| (r.tag, r.notes)).collect();
                        me.shown = Shown::Ready(notes_between(&pairs, &me.from, &me.to));
                    }
                    None => me.shown = Shown::Failed,
                }
                cx.notify();
            });
            // the buttons follow the update (found, downloading, downloaded) while the window is open; one that was asked to install
            // is applied as soon as it is in
            let mut last = crate::installer::state();
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
                let now = crate::installer::state();
                if now != last {
                    last = now.clone();
                    let gone = weak
                        .update(cx, |me, cx| {
                            if matches!(&now, crate::installer::State::Ready(v) if me.install && *v == me.to) {
                                crate::installer::restart_to_update_saving(cx);
                            }
                            cx.notify();
                        })
                        .is_err();
                    if gone {
                        break;
                    }
                } else if weak.upgrade().is_none() {
                    break;
                }
            }
        })
        .detach();
        view
    });
    match opened {
        Ok(handle) => cx.set_global(Open(Some(handle))),
        Err(e) => log::warn!("what's new: the window did not open: {e:#}"),
    }
}

#[cfg(test)]
mod tests {
    use super::{Kind, RISE_STEPS, notes_between, parse, plain, rise_at};

    #[test]
    fn the_parts_rise_in_one_after_another_and_end_in_place() {
        for order in [0, 1, 5, RISE_STEPS, 40] {
            assert_eq!(rise_at(order, 0.), 0., "{order}: nothing at the first moment");
            assert_eq!(rise_at(order, 1.), 1., "{order}: in its place at the end");
        }
        // half way through its own wait, a later part has not started yet
        assert_eq!(rise_at(6, 0.2), 0.);
        assert!(rise_at(0, 0.5) > 0.5, "eases out: more than half there at half time");
        // a long list waits no longer than the twelfth part
        assert_eq!(super::rise_total(40), super::rise_total(RISE_STEPS));
    }

    const NOTES_131: &str = "<!-- rustyfiles: important -->
**A new install asks first, and many fixes: a delete that skipped the Recycle Bin.**

If you are on 1.3.0, this is the update to take: it fixes a delete (#3806).

### New
- **A new install asks first.** Its first window asks once (#3698, #3746, #2422).
- Start's size can be chosen in Settings (70 % to 145 %).
- **The Dock's left island holds launchers of its own.** Drop a shortcut
  on it, and it stays (@oakawol).

### Fixed
- A drive that goes away no longer ends rustyfiles.
- **Delete asks before deleting for good** (#3806).

### Linux (experimental)
The first files for Linux.

### Thanks
@oakawol, and everyone.

[![Download rustyfiles](https://a.fsdn.com/x)](https://sourceforge.net/x)

<!-- virustotal -->
**VirusTotal scans**
- [`rustyfiles-win-Setup.exe`](https://www.virustotal.com/x)
";

    #[test]
    fn markdown_reads_as_plain_words() {
        assert_eq!(plain("**Delete asks** first (#3806)."), "Delete asks first.");
        assert_eq!(plain("unpin (#4012, @oakawol) again"), "unpin again");
        assert_eq!(plain("a link [GitHub](https://github.com) and `code`"), "a link GitHub and code");
        // a parenthesis with words in it stays
        assert_eq!(plain("closes at once (thanks to @x for finding it)"), "closes at once (thanks to @x for finding it)");
        assert_eq!(plain("a size (70 % to 145 %)"), "a size (70 % to 145 %)");
    }

    #[test]
    fn a_releases_notes_split_into_their_parts() {
        let (summary, groups) = parse(NOTES_131);
        assert_eq!(summary[0], "A new install asks first, and many fixes: a delete that skipped the Recycle Bin.");
        assert_eq!(summary.len(), 2);
        // the parts for other readers are left out, the download links and the scans too
        assert_eq!(groups.iter().map(|g| g.kind).collect::<Vec<_>>(), [Kind::New, Kind::Fixed]);
        let new = &groups[0].items;
        assert_eq!(new.len(), 3);
        assert_eq!(new[0].title.as_deref(), Some("A new install asks first."));
        assert_eq!(new[0].text, "Its first window asks once.");
        assert_eq!(new[1].title, None);
        // a point over two lines is one point
        assert_eq!(new[2].text, "Drop a shortcut on it, and it stays.");
    }

    #[test]
    fn points_under_a_point_stay_with_it() {
        let (_, groups) = parse("### New\n- **Dock**\n  - Start can stand in the middle.\n  - An opacity slider.\n- Another point.\n");
        let items = &groups[0].items;
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].title.as_deref(), Some("Dock"));
        assert_eq!(items[0].sub, ["Start can stand in the middle.", "An opacity slider."]);
    }

    #[test]
    fn an_update_over_several_releases_brings_them_together_highlights_first() {
        let releases = vec![
            ("v1.3.1".to_string(), NOTES_131.to_string()),
            ("v1.3.1-beta.2".to_string(), "### New\n- **Only in the beta.**\n".to_string()),
            ("v1.3.0".to_string(), "**The older summary.**\n### New\n- An older small point.\n- **An older highlight.**\n### Fixed\n- An older fix.\n".to_string()),
            ("v1.2.2".to_string(), "### New\n- **Already had.**\n".to_string()),
        ];
        let n = notes_between(&releases, "1.2.2", "1.3.1");
        // the release's own notes hold its betas'
        assert_eq!(n.versions, ["1.3.1", "1.3.0"]);
        assert_eq!(n.summary[0], "A new install asks first, and many fixes: a delete that skipped the Recycle Bin.");
        let titles = |k: Kind| n.groups.iter().find(|g| g.kind == k).unwrap().items.iter().map(|i| i.title.clone().unwrap_or_else(|| i.text.clone())).collect::<Vec<_>>();
        assert_eq!(
            titles(Kind::New),
            ["A new install asks first.", "The Dock's left island holds launchers of its own.", "An older highlight.", "Start's size can be chosen in Settings (70 % to 145 %).", "An older small point."]
        );
        let (_, g) = parse("### Fixed\n- **A closing window leaves at once** (#3699); it could take a second.\n");
        assert_eq!((g[0].items[0].title.as_deref(), g[0].items[0].text.as_str()), (Some("A closing window leaves at once;"), "it could take a second."));
        assert_eq!(titles(Kind::Fixed), ["Delete asks before deleting for good.", "A drive that goes away no longer ends rustyfiles.", "An older fix."]);
        // what the copy already has is not shown again, and a beta copy going to its release gets only what came after
        assert!(notes_between(&releases, "1.3.1", "1.3.1").groups.is_empty());
        assert_eq!(notes_between(&releases, "1.3.1-beta.1", "1.3.1-beta.2").versions, ["1.3.1-beta.2"]);
    }
}
