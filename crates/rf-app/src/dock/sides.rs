//! The side islands put away for an add-on that shows their row itself (a notch at the top of the screen): the user would see the same
//! buttons twice.
//!
//! * `sides away <process id> <left> <top> <right> <bottom>` hides the left and right islands of the monitor that rectangle is on. The
//!   rectangle (device px) is the add-on's own place: what those islands open (Start, the tray icons, also from the Windows key)
//!   opens under it, as an ordinary panel, since there is no island to grow out of. Every tray icon is in the tray panel meanwhile.
//! * `start away <process id>`: the add-on opens its own Start for the Windows key, so ours stays shut. `start back` ends that.
//! * `sides back` shows them again. So does the end of that process, however it ended: nobody is left without a Start button.

use std::time::{Duration, Instant};

use gpui::*;
use rf_win::dock::layout::Rect;
use rf_win::dock::panel::PanelId;

use super::host::{self, Kind, MonId};

/// What `sides <what>` says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Word {
    Away { pid: u32, under: Rect },
    Back,
}

impl Word {
    pub fn parse(what: &str) -> Option<Word> {
        let mut parts = what.split_whitespace();
        let word = match parts.next()? {
            "back" => Word::Back,
            "away" => {
                let pid = parts.next()?.parse().ok().filter(|p| *p != 0)?;
                let mut side = || parts.next()?.parse::<i32>().ok();
                let under = Rect::new(side()?, side()?, side()?, side()?);
                (under.width() > 0 && under.height() > 0).then_some(Word::Away { pid, under })?
            }
            _ => return None,
        };
        parts.next().is_none().then_some(word)
    }
}

/// What `start <what>` says: the process that shows Start itself, or `None` for ours again.
pub fn parse_start(what: &str) -> Option<Option<u32>> {
    match what.trim().split_once(' ') {
        None => (what.trim() == "back").then_some(None),
        Some(("away", pid)) => pid.trim().parse().ok().filter(|p| *p != 0).map(Some),
        Some(_) => None,
    }
}

#[derive(Clone, Copy)]
struct Away {
    pid: u32,
    mon: MonId,
    under: Rect,
}

#[derive(Default)]
struct Sides {
    away: Option<Away>,
    /// The process that opens its own Start for the Windows key.
    start: Option<u32>,
    /// The process whose end is waited for (one wait a process, however often it speaks).
    watched: Option<u32>,
    /// The panel a click outside it has just put away, and when.
    clicked_away: Option<(PanelId, Instant)>,
}

impl Global for Sides {}

/// The place the side islands' panels open under on this monitor; `None` while its islands are there.
pub(super) fn under(mon: MonId, cx: &App) -> Option<Rect> {
    cx.try_global::<Sides>()?.away.filter(|a| a.mon == mon).map(|a| a.under)
}

/// Whether an island of this kind is put away on this monitor.
pub(super) fn is_away(mon: MonId, kind: Kind, cx: &App) -> bool {
    kind != Kind::Middle && under(mon, cx).is_some()
}

/// Whether an add-on opens its own Start for the Windows key.
pub(super) fn start_is_away(cx: &App) -> bool {
    cx.try_global::<Sides>().is_some_and(|s| s.start.is_some())
}

pub fn start_away(pid: Option<u32>, cx: &mut App) {
    if std::mem::replace(&mut cx.default_global::<Sides>().start, pid) == pid {
        return;
    }
    log::info!("dock: the Windows key's Start is {}", if pid.is_some() { "an add-on's" } else { "ours again" });
    if let Some(pid) = pid {
        watch(pid, cx);
    }
}

pub fn say(word: Word, cx: &mut App) {
    match word {
        Word::Back => set(None, cx),
        Word::Away { pid, under } => {
            let Some(mon) = host::monitor_with(under, cx) else { return set(None, cx) };
            set(Some(Away { pid, mon, under }), cx);
            watch(pid, cx);
        }
    }
}

fn set(away: Option<Away>, cx: &mut App) {
    let sides = cx.default_global::<Sides>();
    let before = std::mem::replace(&mut sides.away, away);
    if before.map(|a| a.mon) == away.map(|a| a.mon) {
        return;
    }
    log::info!("dock: the side islands are {}", if away.is_some() { "put away for an add-on" } else { "back" });
    // (a panel standing above an island that goes, or under an add-on that has gone)
    super::panel::close(rf_win::dock::panel::CloseCause::LayoutChanged, cx);
    host::sides_changed(cx);
    super::tray_strip::layout_changed(cx);
}

/// The islands come back when that process ends.
fn watch(pid: u32, cx: &mut App) {
    if cx.default_global::<Sides>().watched.replace(pid) == Some(pid) {
        return;
    }
    let (tx, rx) = futures::channel::oneshot::channel();
    // (a thread that sleeps until then: the background executor's few threads are for work)
    let spawned = std::thread::Builder::new().name("dock-sides".into()).stack_size(64 * 1024).spawn(move || {
        rf_win::single_instance::wait_for_process(pid);
        let _ = tx.send(());
    });
    if let Err(e) = spawned {
        log::warn!("dock: nobody waits for the add-on's end: {e}");
        cx.default_global::<Sides>().start = None;
        return set(None, cx);
    }
    cx.spawn(async move |cx| {
        let _ = rx.await;
        cx.update(|cx| {
            let sides = cx.default_global::<Sides>();
            if sides.watched == Some(pid) {
                sides.watched = None;
            }
            if sides.start == Some(pid) {
                sides.start = None;
            }
            if sides.away.is_some_and(|a| a.pid == pid) {
                set(None, cx);
            }
        });
    })
    .detach();
}

/// Pressing the add-on's button of the open panel is a click outside that panel, which closes it; the button's own `open` that follows
/// on the release would open it again.
const SAME_CLICK: Duration = Duration::from_millis(500);

pub(super) fn closed_by_click(id: PanelId, cx: &mut App) {
    cx.default_global::<Sides>().clicked_away = Some((id, Instant::now()));
}

/// Whether the press that is asking for `id` has just closed it (asked once).
pub(super) fn just_closed(id: PanelId, cx: &mut App) -> bool {
    cx.default_global::<Sides>().clicked_away.take().is_some_and(|(was, at)| was == id && at.elapsed() < SAME_CLICK)
}

#[cfg(test)]
mod tests {
    use super::{Rect, Word, parse_start};

    #[test]
    fn only_a_process_can_take_start() {
        assert_eq!(parse_start("away 42\r"), Some(Some(42)));
        assert_eq!(parse_start("back"), Some(None));
        for no in ["", "away", "away 0", "away x", "back 42", "back now"] {
            assert_eq!(parse_start(no), None, "{no}");
        }
    }

    #[test]
    fn the_words_are_understood_and_anything_else_is_nothing() {
        assert_eq!(Word::parse("back"), Some(Word::Back));
        assert_eq!(Word::parse("away 42 500 0 780 45\r"), Some(Word::Away { pid: 42, under: Rect::new(500, 0, 780, 45) }));
        for no in ["", "away", "away 42", "away 0 0 0 10 10", "away 42 0 0 0 10", "away x 0 0 10 10", "away 42 0 0 10 10 5", "back now"] {
            assert_eq!(Word::parse(no), None, "{no}");
        }
    }
}
