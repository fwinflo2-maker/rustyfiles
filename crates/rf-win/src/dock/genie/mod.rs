//! The genie minimize/restore animation, native to the dock.
//!
//! MacDock's effect, ported from the C# helper of the `experiment/dock-genie` branch: `Genie.cs` (the motion, the screen copy,
//! the stand-in and the CPU renderer), `GenieGpu.cs` (the compositor renderer) and `Vsync.cs` (the display clock). The module is
//! a part of the dock rather than a process of its own: the dock calls it directly and no window-message protocol stands between
//! them.
//!
//! The ported modules say where they came from in their own comments. Everything the dock adds around them (the anchor table, the
//! lifecycle, the click paths) is in the dock's own modules.

pub mod cache;
pub mod calm;
pub mod cpu;
pub mod flight;
pub mod gpu;
pub mod interop;
pub mod motion;
pub mod snapshot;
pub mod standin;
pub mod vsync;
pub mod watch;

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, bounded, unbounded, select};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromWindow};
use windows::Win32::UI::WindowsAndMessaging::IsIconic;

use self::flight::Flight;
use self::watch::{Watch, WatchEvent};
use crate::dock::anchor;
use crate::dock::layout::DockEdge;
use crate::dock::system::primary_monitor;

/// The dock's request to the engine thread.
enum Command {
    Minimize { hwnd: isize, reply: Sender<bool> },
    Restore { hwnd: isize, reply: Sender<bool> },
    Toggle { hwnd: isize, reply: Sender<bool> },
    Stop { done: Sender<()> },
}

static STARTED: AtomicBool = AtomicBool::new(false);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static COMMANDS: Mutex<Option<Sender<Command>>> = Mutex::new(None);
/// Windows whose minimize the effect is ready for, and when the effect last had a picture for them. The shell hook asks
/// [`owns_minimize`] from its own thread; the entry expires so a stale preparation cannot hide Windows' flight for ever.
static PREPARED: Mutex<Vec<(isize, Instant)>> = Mutex::new(Vec::new());

/// Starts the in-process effect with the dock (beside Explorer or as the shell at sign-in). Nothing happens when
/// `RUSTYFILES_GENIE=0`. Safe to call once; later calls do nothing.
pub fn start() {
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    if std::env::var("RUSTYFILES_GENIE").is_ok_and(|v| v.trim() == "0") {
        log::info!("genie: RUSTYFILES_GENIE=0: the effect stays off");
        return;
    }
    let (commands, receiver) = unbounded();
    *COMMANDS.lock().unwrap_or_else(|p| p.into_inner()) = Some(commands);
    if let Err(e) = thread::Builder::new().name("rf-genie-engine".into()).spawn(move || engine(receiver)) {
        log::warn!("genie: the engine thread did not start: {e}");
        *COMMANDS.lock().unwrap_or_else(|p| p.into_inner()) = None;
    }
}

/// Stops the engine and its hooks (the dock is ending). A pending minimize is still done; the surfaces go; a window whose
/// restore was under way is put back.
pub fn stop() {
    if !STARTED.swap(false, Ordering::SeqCst) {
        return;
    }
    ACTIVE.store(false, Ordering::SeqCst);
    let Some(commands) = COMMANDS.lock().unwrap_or_else(|p| p.into_inner()).take() else { return };
    let (done, wait) = bounded(1);
    if commands.send(Command::Stop { done }).is_ok() {
        let _ = wait.recv_timeout(Duration::from_secs(2));
    }
    log::info!("genie: stopped");
}

/// Whether the effect can fly this window at all: its dock icon is known, the dock is at the bottom, and the window is on the
/// primary monitor. Off primary or on the right edge, the native flight (already aimed at the dock icon by the shell hook)
/// stays.
pub fn eligible(hwnd: isize) -> bool {
    if hwnd == 0 {
        return false;
    }
    let Some(target) = anchor::target(hwnd) else { return false };
    if target.edge != DockEdge::Bottom {
        return false;
    }
    let Some(primary) = primary_monitor() else { return false };
    let monitor = unsafe { MonitorFromWindow(HWND(hwnd as *mut _), MONITOR_DEFAULTTONEAREST) };
    monitor.0 as isize == primary.handle
}

/// Whether Windows should drop its own minimize flight for this window: the effect has a picture prepared and will play the
/// minimize itself (MacDock's `HSHELL_GETMINRECT` TRUE). False: Windows' own flight to the dock icon stays.
pub fn owns_minimize(hwnd: isize) -> bool {
    if !ACTIVE.load(Ordering::Relaxed) || !eligible(hwnd) {
        return false;
    }
    let mut prepared = PREPARED.lock().unwrap_or_else(|p| p.into_inner());
    match prepared.iter().find(|(h, _)| *h == hwnd).copied() {
        Some((_, at)) if at.elapsed() <= Duration::from_millis(1500) => {
            // The shell hook is asking for the rectangle Windows is about to animate: this runs *before* the window is
            // hidden. The stand-in is already armed and placed (the hover did that); show its live thumbnail now, so the
            // window never disappears into a bare desktop while the effect's thread catches up.
            standin::pre_show(hwnd);
            true
        }
        Some(_) => {
            prepared.retain(|(h, _)| *h != hwnd);
            false
        }
        None => false,
    }
}

/// The dock clicked a window's icon to minimize it. True: the effect took it (and minimizes the window once its first picture
/// is up); false: the caller minimizes it now.
pub fn try_minimize(hwnd: isize) -> bool {
    if hwnd == 0 || !ACTIVE.load(Ordering::Relaxed) || !eligible(hwnd) {
        return false;
    }
    mark_prepared(hwnd);
    let ok = ask(|reply| Command::Minimize { hwnd, reply });
    if !ok {
        clear_prepared(hwnd);
    }
    ok
}

/// The dock clicked a minimized window's icon. True: the effect flies it out and shows it at the end; false: the caller
/// restores it now.
pub fn try_restore(hwnd: isize) -> bool {
    if hwnd == 0 || !ACTIVE.load(Ordering::Relaxed) {
        return false;
    }
    ask(|reply| Command::Restore { hwnd, reply })
}

/// A click that lands while a compositor flight is running turns it around where it is. True: taken.
pub fn toggle(hwnd: isize) -> bool {
    if hwnd == 0 || !ACTIVE.load(Ordering::Relaxed) {
        return false;
    }
    ask(|reply| Command::Toggle { hwnd, reply })
}

fn ask(make: impl FnOnce(Sender<bool>) -> Command) -> bool {
    let Some(commands) = COMMANDS.lock().unwrap_or_else(|p| p.into_inner()).clone() else { return false };
    let (reply, answer) = bounded(1);
    if commands.send(make(reply)).is_err() {
        return false;
    }
    answer.recv_timeout(Duration::from_millis(750)).unwrap_or(false)
}

fn mark_prepared(hwnd: isize) {
    let mut prepared = PREPARED.lock().unwrap_or_else(|p| p.into_inner());
    prepared.retain(|(h, _)| *h != hwnd);
    prepared.push((hwnd, Instant::now()));
}

fn clear_prepared(hwnd: isize) {
    PREPARED.lock().unwrap_or_else(|p| p.into_inner()).retain(|(h, _)| *h != hwnd);
}

fn engine(commands: Receiver<Command>) {
    calm::restore_session_animation();
    let Some(screen) = primary_monitor().map(|m| m.rect) else {
        log::error!("genie: no primary monitor");
        *COMMANDS.lock().unwrap_or_else(|p| p.into_inner()) = None;
        return;
    };
    let Some((mut flight, ticks, copies)) = Flight::new(screen) else {
        log::warn!("genie: the flight surfaces could not be made; the native animation stays");
        *COMMANDS.lock().unwrap_or_else(|p| p.into_inner()) = None;
        return;
    };
    let (watch_tx, watch_rx) = unbounded::<WatchEvent>();
    let keep_watch_open = watch_tx.clone();
    let watch = Watch::start(watch_tx);
    if watch.is_none() {
        log::warn!("genie: the WinEvent watch did not start; only dock clicks prepare the effect");
    }
    ACTIVE.store(true, Ordering::SeqCst);
    log::info!("genie: engine running");
    let mut last_source = 0isize;
    loop {
        select! {
            recv(commands) -> command => {
                match command {
                    Ok(Command::Stop { done }) => {
                        flight.cancel();
                        let _ = done.send(());
                        break;
                    }
                    Ok(command) => handle_command(&mut flight, command, &mut last_source),
                    Err(_) => break,
                }
            }
            recv(ticks) -> _ => {
                flight.tick();
            }
            recv(copies) -> result => {
                if let Ok(result) = result {
                    flight.copied(result);
                }
            }
            recv(watch_rx) -> event => {
                if let Ok(event) = event {
                    handle_watch(&mut flight, event, &mut last_source);
                }
            }
        }
        if flight.busy() {
            last_source = flight.source();
        } else if last_source != 0 {
            clear_prepared(last_source);
            last_source = 0;
        }
    }
    ACTIVE.store(false, Ordering::SeqCst);
    calm::uncalm_all();
    drop(watch);
    drop(keep_watch_open);
    log::info!("genie: engine stopped");
}

fn handle_command(flight: &mut Flight, command: Command, last_source: &mut isize) {
    match command {
        Command::Minimize { hwnd, reply } => {
            let seen = watch::visible_rect(hwnd);
            let target = anchor::target(hwnd);
            let ok = match (seen, target) {
                (Some(seen), Some(target)) => {
                    let ok = flight.begin_minimize(hwnd, seen, target, true);
                    if ok {
                        mark_prepared(hwnd);
                        *last_source = hwnd;
                    } else {
                        clear_prepared(hwnd);
                    }
                    ok
                }
                _ => {
                    clear_prepared(hwnd);
                    false
                }
            };
            let _ = reply.send(ok);
        }
        Command::Restore { hwnd, reply } => {
            let ok = anchor::target(hwnd).is_some_and(|target| flight.begin_restore(hwnd, target));
            let _ = reply.send(ok);
        }
        Command::Toggle { hwnd, reply } => {
            let _ = reply.send(flight.toggle(hwnd));
        }
        Command::Stop { .. } => {}
    }
}

fn handle_watch(flight: &mut Flight, event: WatchEvent, last_source: &mut isize) {
    match event {
        WatchEvent::Arm { hwnd, seen } => flight.arm(hwnd, seen),
        WatchEvent::Prepare { hwnd, seen } => {
            if flight.prepare(hwnd, seen) {
                mark_prepared(hwnd);
            }
        }
        WatchEvent::Moved { hwnd, seen } => flight.moved(hwnd, seen),
        WatchEvent::Minimize { hwnd, seen, target } => {
            // Only a window whose picture is ready (the pointer was on its title bar, Win was held, or the dock started it)
            // gets the effect; anything else keeps Windows' own flight to the dock icon.
            if flight.can_take_minimize(hwnd) && flight.begin_minimize(hwnd, seen, target, false) {
                mark_prepared(hwnd);
                *last_source = hwnd;
            }
        }
        WatchEvent::Restored { hwnd } => {
            flight.restored(hwnd);
            flight.forget_cached(hwnd);
            clear_prepared(hwnd);
        }
        WatchEvent::Gone { hwnd, destroyed } => {
            flight.gone(hwnd, destroyed);
            clear_prepared(hwnd);
        }
    }
}
