//! Show Desktop as on a Mac: a left click in the room between the islands, or between the Dock and the edge it stands at, slides
//! the windows of THAT monitor to its borders, and the next click brings them back (setting "Adalar arasındaki boşluğa tıklayınca
//! masaüstünü göster", `dock_gap_desktop`, off by default).
//!
//! What is done to the windows is `rf_win::dock::reveal`. Here is the thread it is done on and what speaks to it: the click arrives
//! from a gap's window procedure (`gaps.rs` hands [`toggle`] over), and nothing of it runs on the UI thread, which only ever sends a
//! word. The thread is started by the first click and ended when the setting goes off or the dock stops. Each monitor is shown and
//! brought back on its own; while one is shown the thread looks many times a second whether its windows are to come back by
//! themselves (`reveal::why_back`: a click on the frame or on the empty desktop, a program the user went on to).

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::time::Duration;

use gpui_kit::App;
use rf_win::dock::layout::DockEdge;
use rf_win::dock::reveal::{Back, SLIDE_MS, Shown};

enum Ask {
    /// The click, at this screen point: its monitor's windows go aside, or come back.
    Toggle(i32, i32),
    /// The setting went off or the dock stops: the windows come back at once and the thread ends.
    Stop,
}

/// The way to the thread, while there is one.
static THREAD: Mutex<Option<Sender<Ask>>> = Mutex::new(None);

/// The dock stands at the right edge (read by the thread; kept up to date from the settings).
static AT_RIGHT: AtomicBool = AtomicBool::new(false);

/// How often the thread looks, while a desktop is shown, whether its windows are to come back. This often, because a click on the
/// empty desktop is seen by looking at the mouse button (`reveal.rs`, THE CLICK ON THE DESKTOP), and a click is short. Nothing
/// looks while no desktop is shown.
const LOOK_EVERY: Duration = Duration::from_millis(15);

fn slide_ms() -> u64 {
    if crate::settings::animations() { SLIDE_MS } else { 0 }
}

/// The setting was read: the gaps' left click is ours, or nobody's again.
pub(super) fn on_settings(want: bool, cx: &App) {
    AT_RIGHT.store(super::host::dock_edge(cx) == DockEdge::Right, Ordering::Relaxed);
    if want {
        rf_win::dock::reveal::on_hold_changed(super::thin::task_changed);
        rf_win::dock::gaps::on_left_click(|_dock, x, y| toggle(x, y));
    } else {
        stop();
    }
}

/// The click. Called from a window procedure: it only sends the word, and starts the thread when there is none.
fn toggle(x: i32, y: i32) {
    let mut way = THREAD.lock().unwrap_or_else(|p| p.into_inner());
    if way.as_ref().is_some_and(|tx| tx.send(Ask::Toggle(x, y)).is_ok()) {
        return;
    }
    let (tx, asks) = channel();
    match std::thread::Builder::new().name("rf-dock-reveal".into()).spawn(move || run(asks)) {
        Ok(_) => {
            let _ = tx.send(Ask::Toggle(x, y));
            *way = Some(tx);
        }
        Err(e) => {
            log::warn!("dock reveal: the thread did not start: {e}");
            *way = None;
        }
    }
}

/// Nobody listens for the left click any more, and windows that are aside come back. Does not wait for them.
pub(super) fn stop() {
    rf_win::dock::gaps::clear_left_click();
    if let Some(tx) = THREAD.lock().unwrap_or_else(|p| p.into_inner()).take() {
        let _ = tx.send(Ask::Stop);
    }
}

/// Takes what was asked while a slide was under way: clicks are dropped (a double click is one click), a stop is told.
fn stop_asked(asks: &Receiver<Ask>) -> bool {
    loop {
        match asks.try_recv() {
            Ok(Ask::Toggle(..)) => {}
            Ok(Ask::Stop) | Err(TryRecvError::Disconnected) => return true,
            Err(TryRecvError::Empty) => return false,
        }
    }
}

fn run(asks: Receiver<Ask>) {
    // the monitors whose desktop is shown now
    let mut shown: Vec<Shown> = Vec::new();
    loop {
        // (with nothing shown there is nothing to look at: the thread sleeps until a click)
        let ask = if shown.is_empty() { asks.recv().map_err(|_| RecvTimeoutError::Disconnected) } else { asks.recv_timeout(LOOK_EVERY) };
        let mut stop = false;
        match ask {
            Ok(Ask::Toggle(x, y)) => {
                match shown.iter().position(|s| s.monitor().contains(x, y)) {
                    Some(i) => shown.remove(i).back(Back::Asked, slide_ms()),
                    None => {
                        let edge = if AT_RIGHT.load(Ordering::Relaxed) { DockEdge::Right } else { DockEdge::Bottom };
                        shown.extend(Shown::show(edge, slide_ms(), (x, y)));
                    }
                }
                stop = stop_asked(&asks);
            }
            Ok(Ask::Stop) | Err(RecvTimeoutError::Disconnected) => stop = true,
            Err(RecvTimeoutError::Timeout) => {
                let mut i = 0;
                while i < shown.len() {
                    match shown[i].poll() {
                        Some(why) => {
                            shown.remove(i).back(why, slide_ms());
                            stop |= stop_asked(&asks);
                        }
                        None => i += 1,
                    }
                }
            }
        }
        if stop {
            for one in shown.drain(..) {
                one.back(Back::Asked, 0);
            }
            return;
        }
    }
}
