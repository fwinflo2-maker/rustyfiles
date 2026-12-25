//! RustRack's page (`Location::RustRack`, the sidebar's row under "Cloud and Linux") and "Upload to server" in the context menu:
//! our side of the add-on that manages Linux servers. What the page shows is RustRack's own window, laid over the page's place
//! (`rf_win::rustrack` says how); the page itself draws only what is to be said while that window is not there.
//!
//! One RustRack runs per user, so its window can be in one place only: the page that shows it keeps it until it is left, and a
//! second one (another window, the other pane) offers to bring it over. Leaving the page hides the window, no more: its connections,
//! consoles and transfers go on.

use std::path::PathBuf;
use std::sync::atomic::Ordering;

use futures::StreamExt as _;
use gpui::prelude::*;
use gpui::*;
use rf_ui::{Icon, IconName as L, v_flex};
use rf_win::rustrack::{self as win, Event, Link, Place, Server, State};

use crate::t;
use crate::theme::Palette;

pub const ID: &str = "rustrack";

/// A page: its window, and the view in it.
type Page = (isize, EntityId);

#[derive(Default)]
struct Host {
    link: Option<Link>,
    /// Its last word; `None` until it has answered.
    state: Option<State>,
    /// It ended while a page showed it: it is started again on a click, not at every frame.
    ended: Option<String>,
    /// The page the window is on, and where.
    on: Option<(Page, [i32; 4])>,
    /// It was asked to dock since it was last let go.
    asked: bool,
    /// The next page drawn brings the window in even when it stands on the desktop.
    take: bool,
    /// Where the user asked for it: this window (this page of it) gets it, whichever is drawn first.
    wanted: Option<(isize, Option<EntityId>)>,
    /// Windows of ours whose page is under something else, or not in front.
    covered: Vec<isize>,
    servers: Vec<Server>,
    installed: bool,
    /// `addons::CHANGES` when `installed` and `servers` were looked at.
    seen: Option<u64>,
}

impl Global for Host {}

impl Host {
    /// Whether the page of the window `hwnd` that has the add-on's window, or gets it, is none of `views` any more: the same tab
    /// opened twice, or the other pane.
    fn left(&self, hwnd: isize, views: &[EntityId]) -> bool {
        let gone = |w: isize, v: EntityId| w == hwnd && !views.contains(&v);
        self.on.is_some_and(|((w, v), _)| gone(w, v)) || self.wanted.is_some_and(|(w, v)| v.is_some_and(|v| gone(w, v)))
    }

    /// Whether another page than `me` has the window, or gets it.
    fn elsewhere(&self, me: Page) -> bool {
        match (self.wanted, self.on) {
            (Some((w, v)), _) => w != me.0 || v.is_some_and(|v| v != me.1),
            (None, Some((at, _))) => at != me,
            (None, None) => false,
        }
    }

    fn release(&mut self, wait: bool) {
        self.asked = false;
        if let (Some(((owner, _), _)), Some(s)) = (self.on.take(), &self.state) {
            win::hide(s.window, owner, wait);
            if let Some(l) = &self.link {
                l.hide();
            }
        }
    }
}

/// Whether the add-on is installed. Looks again (one small file) when an add-on came or went.
pub fn installed(cx: &mut App) -> bool {
    let now = crate::addons::CHANGES.load(Ordering::Relaxed);
    let h = cx.default_global::<Host>();
    if h.seen != Some(now) {
        h.seen = Some(now);
        h.installed = crate::addons::installed(ID).is_some();
        if h.installed {
            read_servers(cx);
        }
    }
    cx.default_global::<Host>().installed
}

/// The servers for the menu, from a RustRack that does not run; a running one tells them itself.
fn read_servers(cx: &mut App) {
    let Some(exe) = crate::addons::program(ID) else { return };
    cx.spawn(async move |cx| {
        let list = cx.background_spawn(async move { win::servers(&exe) }).await;
        cx.update(|cx| {
            let h = cx.default_global::<Host>();
            if h.state.is_none() {
                h.servers = list;
            }
        });
    })
    .detach();
}

pub fn servers(cx: &mut App) -> Vec<Server> {
    if installed(cx) { cx.default_global::<Host>().servers.clone() } else { Vec::new() }
}

/// Reaches RustRack, or starts it.
fn link(cx: &mut App) -> Option<Link> {
    if let Some(l) = &cx.default_global::<Host>().link {
        return Some(l.clone());
    }
    let exe = crate::addons::program(ID)?;
    crate::addon_look::refresh(cx);
    let (tx, mut rx) = futures::channel::mpsc::unbounded();
    let l = win::connect(exe, move |e| drop(tx.unbounded_send(e)));
    let h = cx.default_global::<Host>();
    (h.link, h.ended) = (Some(l.clone()), None);
    cx.spawn(async move |cx| {
        while let Some(e) = rx.next().await {
            cx.update(|cx| {
                let h = cx.default_global::<Host>();
                match e {
                    Event::State(s) => {
                        // (it left for the desktop by its own button: nothing of it is ours any more)
                        if s.place == Place::Own {
                            (h.on, h.asked) = (None, false);
                        }
                        h.servers = s.servers.clone();
                        h.state = Some(s);
                    }
                    Event::Gone(why) => {
                        (h.link, h.state, h.on, h.asked) = (None, None, None, false);
                        h.ended = Some(why.unwrap_or_default());
                    }
                }
                cx.refresh_windows();
            });
        }
    })
    .detach();
    Some(l)
}

/// Hands `files` to RustRack for `server`. The caller brings the page of its window `hwnd` to the front: there the user picks the
/// folder and confirms.
pub fn upload(server: &str, files: &[PathBuf], hwnd: isize, cx: &mut App) {
    if let Some(l) = link(cx) {
        l.upload(server, files);
        let h = cx.default_global::<Host>();
        if h.on.is_some_and(|((w, _), _)| w != hwnd) {
            h.release(false);
        }
        (h.take, h.asked, h.wanted) = (true, false, Some((hwnd, None)));
        cx.refresh_windows();
    }
}

/// Told at every frame of a window: the pages (`views`) in its tab in front, and whether something of ours lies over them (a dialog,
/// a list: the add-on's window would lie on top of that).
pub fn shown(hwnd: isize, views: &[EntityId], covered: bool, cx: &mut App) {
    let Some(h) = cx.try_global::<Host>() else { return };
    let covered = covered || views.is_empty();
    if h.covered.contains(&hwnd) == covered && !h.left(hwnd, views) {
        return;
    }
    let h = cx.global_mut::<Host>();
    let left = h.left(hwnd, views);
    let was = h.covered.contains(&hwnd);
    h.covered.retain(|w| *w != hwnd);
    if covered {
        h.covered.push(hwnd);
    }
    if left || (covered && !was) {
        // (a window asked for by an upload, not by a page of it, still waits for its page)
        h.wanted.take_if(|w| w.0 == hwnd && (w.1.is_some() || !was));
        if h.on.is_some_and(|((w, _), _)| w == hwnd) {
            h.release(false);
        }
    }
}

/// The window `hwnd` closes (or goes to the tray): the add-on's window comes off it first. Windows ends a window with its owner, and
/// RustRack's connections would end with that.
pub fn window_goes(hwnd: isize, cx: &mut App) {
    if cx.try_global::<Host>().is_none() {
        return;
    }
    let h = cx.global_mut::<Host>();
    h.wanted.take_if(|w| w.0 == hwnd);
    if h.on.is_some_and(|((w, _), _)| w == hwnd) {
        h.release(true);
    }
}

/// The page's place was drawn at `rect`.
fn drawn(page: Page, rect: [i32; 4], cx: &mut App) {
    let h = cx.default_global::<Host>();
    let Some(State { place: Place::Docked, window, .. }) = h.state else { return };
    if h.covered.contains(&page.0) || h.elsewhere(page) || h.on.is_some_and(|(_, r)| r == rect) {
        return;
    }
    (h.on, h.wanted) = (Some((page, rect)), None);
    win::place(window, page.0, rect);
}

fn screen_rect(b: Bounds<Pixels>, window: &Window) -> [i32; 4] {
    let (k, o) = (window.scale_factor(), window.bounds().origin);
    let dev = |v: Pixels| (f32::from(v) * k).round() as i32;
    [dev(o.x + b.origin.x), dev(o.y + b.origin.y), dev(o.x + b.origin.x + b.size.width), dev(o.y + b.origin.y + b.size.height)]
}

/// What the page says while RustRack's window is not on it, with its button.
fn note(p: &Palette, text: String, button: Option<AnyElement>) -> AnyElement {
    v_flex()
        .size_full()
        .items_center()
        .justify_center()
        .gap_3()
        .child(Icon::new(L::Server).size(px(40.)).text_color(p.accent))
        .child(div().max_w(px(460.)).text_center().text_sm().text_color(p.text_secondary).child(text))
        .children(button)
        .into_any_element()
}

pub fn page(view: EntityId, p: &Palette, window: &mut Window, cx: &mut App) -> AnyElement {
    use crate::settings_view::button;
    if !installed(cx) {
        let store = button("rr-store", p, t!("Open the add-ons"), |_, cx| crate::settings_view::open_page(crate::settings_view::Page::Addons, cx));
        return note(p, t!("RustRack is not installed.").to_string(), Some(store));
    }
    let me = (crate::look::window::hwnd_of(window), view);
    if let Some(why) = cx.default_global::<Host>().ended.clone() {
        let again = button("rr-start", p, t!("Start RustRack"), |_, cx| {
            cx.default_global::<Host>().ended = None;
            cx.refresh_windows();
        });
        let text = if why.is_empty() { t!("RustRack was closed.").to_string() } else { why };
        return note(p, text, Some(again));
    }
    let Some(link) = link(cx) else { return note(p, t!("RustRack is not installed.").to_string(), None) };
    let h = cx.default_global::<Host>();
    let Some(state) = &h.state else { return note(p, t!("RustRack is starting…").to_string(), None) };
    let bring = |id: &'static str| {
        button(id, p, t!("Show it here"), move |_, cx| {
            let h = cx.default_global::<Host>();
            h.release(false);
            (h.take, h.wanted) = (true, Some((me.0, Some(me.1))));
            cx.refresh_windows();
        })
    };
    if h.elsewhere(me) {
        return note(p, t!("RustRack is shown in another place.").to_string(), Some(bring("rr-bring")));
    }
    if state.place == Place::Own && !h.take {
        return note(p, t!("RustRack is open in a window of its own.").to_string(), Some(bring("rr-take")));
    }
    if !h.covered.contains(&me.0) && !h.asked {
        h.asked = true;
        link.dock(crate::addon_look::path().as_deref(), std::mem::take(&mut h.take));
    }
    div()
        .size_full()
        .when(state.place != Place::Docked, |d| d.opacity(0.))
        .child(canvas(|_, _, _| (), move |b, _, window, cx| drawn(me, screen_rect(b, window), cx)).size_full())
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{EntityId, Host};

    #[test]
    fn the_window_goes_where_it_was_asked_for() {
        let (a, b) = ((1, EntityId::from(1)), (1, EntityId::from(2)));
        let c = (2, EntityId::from(3));
        let mut h = Host::default();
        assert!(![a, b, c].iter().any(|p| h.elsewhere(*p)), "nobody has it: the first page drawn gets it");
        h.on = Some((a, [0; 4]));
        assert_eq!([a, b, c].map(|p| h.elsewhere(p)), [false, true, true]);
        // "Show it here" on the other pane, then an upload from the other window
        h.wanted = Some((1, Some(b.1)));
        assert_eq!([a, b, c].map(|p| h.elsewhere(p)), [true, false, true]);
        h.wanted = Some((2, None));
        assert_eq!([a, b, c].map(|p| h.elsewhere(p)), [true, true, false]);

        // the tab in front changes to another page of the same window
        h = Host { on: Some((a, [0; 4])), ..Host::default() };
        assert_eq!([&[a.1][..], &[a.1, b.1], &[b.1], &[]].map(|v| h.left(1, v)), [false, false, true, true]);
        assert!(!h.left(2, &[c.1]));
        h = Host { wanted: Some((1, Some(b.1))), ..Host::default() };
        assert!(h.left(1, &[a.1]) && !h.left(1, &[a.1, b.1]));
    }
}
