// The genie minimize/restore effect is a port of MacDock, https://github.com/gadgetcue/MacDock, © 2026 gadgetcue, used
// under the MIT License. The compositor renderer's strip layout and expressions also follow Muelle,
// https://github.com/crafter-station/Muelle, MIT, © 2026 Muelle contributors (`apps/dock/src/flight.rs`), through MacDock's
// port of it; the permission notice below covers both.
//
// Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation
// files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy,
// modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the
// Software is furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all copies or substantial portions of the
// Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE
// WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
// COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE,
// ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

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
mod hooks;
pub mod interop;
pub mod motion;
pub mod snapshot;
pub mod standin;
pub mod turn;
pub mod vsync;
pub mod watch;

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, bounded, unbounded, select};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromWindow};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    GA_ROOT, GetAncestor, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsZoomed, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_NCHITTEST, WindowFromPoint,
};

use self::flight::Flight;
use self::hooks::HookEvent;
use self::motion::MIN_COPY;
use self::watch::{Watch, WatchEvent};
use crate::dock::anchor;
use crate::dock::layout::Rect;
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
/// The engine thread, kept so [`stop`] can wait for it to finish before a new engine starts. The shared statics below
/// (the stand-in's handle, `ACTIVE`, the calmed windows) belong to whichever engine is current; an old thread still
/// finishing after the next one started would otherwise clear the new engine's state.
static ENGINE: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);
/// Windows whose minimize the effect is ready for, and when the effect last had a picture for them. The shell hook asks
/// [`owns_minimize`] from its own thread; the entry expires so a stale preparation cannot hide Windows' flight for ever.
static PREPARED: Mutex<Vec<(isize, Instant)>> = Mutex::new(Vec::new());
/// The window whose minimize button is being pressed, and when the button came up (the stand-in may be taken down again if
/// the click turned out not to minimize it). Both are touched on the effect thread only: the mouse hook runs there.
static PRE_COVER: Mutex<Option<(isize, Instant)>> = Mutex::new(None);
static COVER_HWND: AtomicIsize = AtomicIsize::new(0);
/// A raw screen copy taken on the minimize button's mouse-up, while the window was still visible and the stand-in already
/// showed the same moment. The flight finishes it on the effect thread and uses it as its first picture.
static PENDING_READY: Mutex<Option<(isize, Rect, Vec<u32>, Instant)>> = Mutex::new(None);

/// Starts the in-process effect with the dock (beside Explorer or as the shell at sign-in), when the Dock page's switch and the
/// app's animation setting allow it. `gpu`: draw with the compositor instead of on the processor (the renderer chosen in Settings).
/// Safe to call while running (it does nothing) and again after [`stop`] (it builds a new engine).
pub fn start(gpu: bool) {
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    // The compositor side is built on the first flight, not here. If the previous start died while building it (the
    // release build aborts on a panic), draw on the processor this run instead of taking the Dock down at every start.
    let gpu = gpu && !gpu::starting_crashed();
    let (commands, receiver) = unbounded();
    *COMMANDS.lock().unwrap_or_else(|p| p.into_inner()) = Some(commands);
    match thread::Builder::new().name("rf-genie-engine".into()).spawn(move || engine(receiver, gpu)) {
        Ok(handle) => *ENGINE.lock().unwrap_or_else(|p| p.into_inner()) = Some(handle),
        Err(e) => {
            log::warn!("genie: the engine thread did not start: {e}");
            *COMMANDS.lock().unwrap_or_else(|p| p.into_inner()) = None;
            STARTED.store(false, Ordering::SeqCst);
        }
    }
}

/// Stops the engine and its hooks (the dock is ending, or the effect's switch went off). A pending minimize is still done; the
/// surfaces and the kept pictures go; a window whose restore was under way is put back.
pub fn stop() {
    if !STARTED.swap(false, Ordering::SeqCst) {
        return;
    }
    ACTIVE.store(false, Ordering::SeqCst);
    if let Some(commands) = COMMANDS.lock().unwrap_or_else(|p| p.into_inner()).take() {
        let (done, wait) = bounded(1);
        if commands.send(Command::Stop { done }).is_ok() {
            let _ = wait.recv_timeout(Duration::from_secs(2));
        }
    }
    // `done` is sent before the engine's cleanup drops the stand-in and the flight, so wait for the thread itself: the next
    // `start` (switching the renderer, or the switch going off and on) must not race a thread that is still clearing the
    // shared state.
    wait_engine(Duration::from_secs(2));
    log::info!("genie: stopped");
}

/// Joins the engine thread if it finishes within `timeout`. When it does not, the handle is dropped (the thread detaches);
/// the guarded clears in `StandIn` keep a late old thread from taking a newer engine's stand-in down.
fn wait_engine(timeout: Duration) {
    let Some(handle) = ENGINE.lock().unwrap_or_else(|p| p.into_inner()).take() else { return };
    let deadline = Instant::now() + timeout;
    while !handle.is_finished() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(2));
    }
    if handle.is_finished() {
        let _ = handle.join();
    } else {
        log::warn!("genie: the engine thread did not finish in time");
    }
}

/// Whether the effect can fly this window at all: its dock icon is known and the window is on the primary monitor. Off primary,
/// the native flight (already aimed at the dock icon by the shell hook) stays. Both dock edges are allowed: the flight is the
/// bottom-edge effect turned onto the dock's edge (`turn.rs`), so the funnel is aimed wherever the middle island is.
pub fn eligible(hwnd: isize) -> bool {
    if hwnd == 0 {
        return false;
    }
    if anchor::target(hwnd).is_none() {
        return false;
    }
    let Some(primary) = primary_monitor() else { return false };
    let monitor = unsafe { MonitorFromWindow(HWND(hwnd as *mut _), MONITOR_DEFAULTTONEAREST) };
    monitor.0 as isize == primary.handle
}

/// Whether the effect has a fresh picture prepared for this window. The shell hook asks from its own thread; the entry
/// expires so a stale preparation cannot hide Windows' flight for ever.
fn prepared(hwnd: isize) -> bool {
    let mut prepared = PREPARED.lock().unwrap_or_else(|p| p.into_inner());
    match prepared.iter().find(|(h, _)| *h == hwnd).copied() {
        Some((_, at)) if at.elapsed() <= Duration::from_millis(1500) => true,
        Some(_) => {
            prepared.retain(|(h, _)| *h != hwnd);
            false
        }
        None => false,
    }
}

/// Whether Windows should drop its own minimize flight for this window: the effect has a picture prepared and will play the
/// minimize itself (MacDock's `HSHELL_GETMINRECT` TRUE). False: Windows' own flight to the dock icon stays.
pub fn owns_minimize(hwnd: isize) -> bool {
    let active = ACTIVE.load(Ordering::Relaxed);
    let eligible = active && eligible(hwnd);
    // A minimize button held down is a fact, not a stale guess: the pre-cover and the mouse-up copy were made for this
    // window, however long ago the pointer last moved.
    let is_prepared = eligible && (pre_covered(hwnd) || prepared(hwnd));
    if !is_prepared {
        return false;
    }
    // No DWM work here: the shell hook runs while Explorer is waiting for the answer, and the thumbnail belongs to the
    // effect thread (a call from here waits for that thread to pump and can stall the minimize). The stand-in is put up on
    // the mouse press by the effect thread instead.
    true
}

/// Reaches a minimize from the thread that heard it, in its `MINIMIZESTART` callback: the window is calmed and its stand-in
/// shown right there, as MacDock's `Minimizing` did (`CalmWindow`, then `Begin`'s `Place`/`Cloak(false)`) before anything
/// crosses to the effect thread. That callback is the earliest the effect can know; letting the event hop to another thread
/// first left the window's own fade, or a bare desktop, on screen for a frame.
pub(super) fn reveal_minimize(hwnd: isize) -> bool {
    let active = ACTIVE.load(Ordering::Relaxed);
    let eligible = active && eligible(hwnd);
    let is_prepared = eligible && (pre_covered(hwnd) || prepared(hwnd));
    if !is_prepared {
        return false;
    }
    // The stand-in is already up: the effect thread showed it when the minimize button went down. Only the window's own
    // transition is left to stop here, and that is a cheap call on the source window.
    calm::calm(hwnd);
    true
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

/// Services the engine thread's Win32/COM messages (the composition dispatcher queue is created on it).
fn pump_thread_messages() {
    use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, MSG, PM_REMOVE, PeekMessageW};
    let mut message = MSG::default();
    while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
        let _ = unsafe { DispatchMessageW(&message) };
    }
}

fn engine(commands: Receiver<Command>, gpu: bool) {
    calm::restore_session_animation();
    let Some(screen) = primary_monitor().map(|m| m.rect) else {
        log::error!("genie: no primary monitor");
        STARTED.store(false, Ordering::SeqCst);
        *COMMANDS.lock().unwrap_or_else(|p| p.into_inner()) = None;
        return;
    };
    let Some((mut flight, ticks, copies)) = Flight::new(screen, gpu) else {
        log::warn!("genie: the flight surfaces could not be made; the native animation stays");
        STARTED.store(false, Ordering::SeqCst);
        *COMMANDS.lock().unwrap_or_else(|p| p.into_inner()) = None;
        return;
    };
    let (watch_tx, watch_rx) = unbounded::<WatchEvent>();
    let keep_watch_open = watch_tx.clone();
    let watch = Watch::start(watch_tx);
    if watch.is_none() {
        log::warn!("genie: the WinEvent watch did not start; only dock clicks prepare the effect");
    }
    // The low-level hooks run on a thread of their own (see `hooks`): they must never wait behind a frame or a screen copy.
    // The copy worker takes the minimize button's mouse-up grab straight from the hook thread's channel.
    let mut hooks = hooks::Hooks::start();
    let grab_worker = hooks.take_grabs().and_then(|grabs| match thread::Builder::new().name("rf-genie-grab".into()).spawn(move || grab_worker(grabs)) {
        Ok(worker) => Some(worker),
        Err(e) => {
            log::warn!("genie: the copy worker did not start: {e}");
            None
        }
    });
    ACTIVE.store(true, Ordering::SeqCst);
    log::info!("genie: engine running");
    let mut last_source = 0isize;
    let mut was_busy = false;
    loop {
        end_pre_cover(&mut flight);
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
            recv(hooks.events()) -> event => {
                if let Ok(event) = event {
                    handle_hook(event);
                }
            }
            // The composition dispatcher queue lives on this thread: keep its thread messages moving while no channel has
            // anything to say (the compositor's own work is on its clock; this is only the queue).
            default(Duration::from_millis(4)) => pump_thread_messages(),
        }
        let busy = flight.busy();
        if busy {
            last_source = flight.source();
        } else if last_source != 0 {
            clear_prepared(last_source);
            last_source = 0;
        }
        if was_busy && !busy {
            // The pointer may still be resting on the window whose flight just ended; no move event will come, so the
            // next click would otherwise have no prepared picture (MacDock `ReadyFront` after a flight).
            if let Some(watch) = watch.as_ref() {
                watch.ready_front();
            }
        }
        was_busy = busy;
    }
    ACTIVE.store(false, Ordering::SeqCst);
    hooks.stop();
    drop(hooks);
    if let Some(worker) = grab_worker {
        // The grab channel closes when the hooks' senders are dropped; the worker finishes its current copy and ends.
        let deadline = Instant::now() + Duration::from_secs(1);
        while !worker.is_finished() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(2));
        }
        if worker.is_finished() {
            let _ = worker.join();
        } else {
            log::warn!("genie: the copy worker did not finish in time");
        }
    }
    calm::uncalm_calmed();
    drop(watch);
    drop(keep_watch_open);
    log::info!("genie: engine stopped");
}

/// Handles what a hook callback saw, here on the engine thread: the minimize-button lookup, the armed stand-in and the
/// window's transition. The callback itself only sent the event (see `hooks`), so none of this holds input.
fn handle_hook(event: HookEvent) {
    match event {
        HookEvent::ButtonDown { x, y } => {
            if let Some(hwnd) = minimize_button_at(POINT { x, y }) {
                if eligible(hwnd) && standin::pre_show(hwnd) {
                    // The window's own DWM minimize transition starts when the button comes up. Disabling it now, while
                    // the button is still held, is the title-bar path's equivalent of the dock path's `CalmWindow` before
                    // `ShowWindow`: `MINIMIZESTART` arrives after Windows has already begun the fade, and calming there
                    // does not stop the transition that is already on screen under the genie.
                    calm::calm(hwnd);
                    COVER_HWND.store(hwnd, Ordering::SeqCst);
                    *PRE_COVER.lock().unwrap_or_else(|p| p.into_inner()) = None;
                }
            }
        }
        HookEvent::ButtonUp { hwnd } => {
            if hwnd != 0 && COVER_HWND.load(Ordering::SeqCst) == hwnd {
                // The press became a click: the stand-in it showed stays up until the minimize takes it over, or this timer
                // takes it down again (see `end_pre_cover`).
                *PRE_COVER.lock().unwrap_or_else(|p| p.into_inner()) = Some((hwnd, Instant::now()));
            }
        }
        HookEvent::WinDown { hwnd } => {
            // Win+Down minimizes the foreground window, and Windows starts the window's own transition while it handles the
            // key. A maximized window is left alone: Win+Down restores it first, it does not minimize it.
            if hwnd != 0
                && COVER_HWND.load(Ordering::SeqCst) != hwnd
                && !unsafe { IsZoomed(HWND(hwnd as *mut _)) }.as_bool()
                && eligible(hwnd)
                && standin::pre_show(hwnd)
            {
                // Same order as the mouse press: show the live stand-in first, then stop the window's own transition.
                calm::calm(hwnd);
                COVER_HWND.store(hwnd, Ordering::SeqCst);
                *PRE_COVER.lock().unwrap_or_else(|p| p.into_inner()) = Some((hwnd, Instant::now()));
            }
        }
    }
}

/// The copy worker: takes the minimize moment's picture on the minimize button's mouse-up, while the window is still
/// visible and the stand-in already shows the same moment. It runs on its own thread so the hook callback and the engine
/// never wait for the screen copy.
fn grab_worker(grabs: Receiver<isize>) {
    for hwnd in grabs {
        button_up_copy(hwnd);
    }
}

/// The top-level window whose caption's right-hand button strip contains `at` (the minimize button is there for every
/// ordinary window, including the apps that draw their own title bar).
fn minimize_button_at(at: POINT) -> Option<isize> {
    let under = unsafe { WindowFromPoint(at) };
    if under.is_invalid() {
        return None;
    }
    let root = unsafe { GetAncestor(under, GA_ROOT) };
    if root.is_invalid() {
        return None;
    }
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(root, Some(&mut pid)) };
    if pid == std::process::id() {
        return None;
    }
    let mut rect = RECT::default();
    if unsafe { GetWindowRect(root, &mut rect) }.is_err() {
        return None;
    }
    let dpi = unsafe { GetDpiForWindow(root) }.max(96) as i32;
    let strip = 48 * dpi / 96;
    let zone = 200 * dpi / 96;
    if !(at.x >= rect.right - zone && at.x < rect.right && at.y >= rect.top && at.y < rect.top + strip) {
        return None;
    }
    // The right-hand strip holds all three caption buttons. A standard caption answers `HTMINBUTTON` only on the minimize
    // button, so that is required; a window drawing its own title bar answers `HTCLIENT` there, and only for those is the
    // strip the signal. A caption drag (`HTCAPTION`) or any other part of the strip must not arm the stand-in and the grab.
    const HTCLIENT: usize = 1;
    const HTMINBUTTON: usize = 8;
    let mut hit = 0usize;
    let lp = ((at.y as isize) << 16) | (at.x as isize & 0xFFFF);
    let _ = unsafe { SendMessageTimeoutW(root, WM_NCHITTEST, WPARAM(0), LPARAM(lp), SMTO_ABORTIFHUNG, 50, Some(&mut hit)) };
    if hit != HTMINBUTTON && hit != HTCLIENT {
        return None; // nowhere/hung, caption, maximize, close, borders: not the minimize button
    }
    Some(root.0 as isize)
}

/// Takes the stand-in down when the press on the minimize button did not become a minimize (the pointer was dragged off,
/// the app refused, or the effect did not take the window). A flight that did start owns it and drops it itself.
fn end_pre_cover(flight: &mut Flight) {
    let due = {
        let mut pending = PRE_COVER.lock().unwrap_or_else(|p| p.into_inner());
        match *pending {
            Some((hwnd, at)) if at.elapsed() >= Duration::from_millis(250) => {
                *pending = None;
                Some(hwnd)
            }
            _ => None,
        }
    };
    if let Some(hwnd) = due {
        COVER_HWND.store(0, Ordering::SeqCst);
        // A press that did not become this window's minimize must not leave its transitions off (the flight, when it did
        // start, uncalms it itself). A restore of the same window may still be flying; its own calm must survive until the
        // real window has been shown (`Flight::restore_real`), so that DWM plays no second restore transition there.
        if !flight.flying(hwnd) && !flight.restoring(hwnd) {
            calm::uncalm(hwnd);
        }
        flight.abandon_standin(hwnd);
    }
}

/// Whether the minimize button of this window was pressed and its mouse-up copy is the one to fly (the stand-in is
/// already on screen for it). This does not expire with the pointer's last move: a held button still belongs to this
/// minimize.
pub(super) fn pre_covered(hwnd: isize) -> bool {
    COVER_HWND.load(Ordering::SeqCst) == hwnd && hwnd != 0
}

/// Keeps the minimize moment's picture: the button is coming up, so the application has not minimized the window yet and
/// the pre-cover stand-in is on screen at the window's place. The raw copy is finished on the effect thread.
fn button_up_copy(hwnd: isize) {
    let Some((_, seen)) = standin::placed() else { return };
    let Some(screen) = primary_monitor().map(|m| m.rect) else { return };
    let at = flight::adjust(seen, standin::placed_source_size());
    let area = clip(at, screen);
    if area.width() < MIN_COPY || area.height() < MIN_COPY {
        return;
    }
    let Some((pixels, _, _)) = snapshot::grab_raw(area) else { return };
    *PENDING_READY.lock().unwrap_or_else(|p| p.into_inner()) = Some((hwnd, area, pixels, Instant::now()));
}

/// The copy the mouse-up hook kept for this window and rectangle, if it is recent enough to be this minimize's.
pub(super) fn take_pending_ready(hwnd: isize, area: Rect) -> Option<Vec<u32>> {
    let taken = PENDING_READY.lock().unwrap_or_else(|p| p.into_inner()).take();
    match taken {
        Some((h, at, pixels, when)) if h == hwnd && at == area && when.elapsed() <= Duration::from_secs(2) => Some(pixels),
        _ => None,
    }
}

fn clip(a: Rect, b: Rect) -> Rect {
    Rect::new(a.left.max(b.left), a.top.max(b.top), a.right.min(b.right), a.bottom.min(b.bottom))
}

fn handle_command(flight: &mut Flight, command: Command, last_source: &mut isize) {
    match command {
        Command::Minimize { hwnd, reply } => {
            // MacDock's `TryMinimize`: a click while another effect runs cancels that effect and starts this one. A click
            // that should turn the same flight around is taken by `toggle` before this command is sent.
            if flight.busy() {
                flight.cancel();
            }
            if !watch::animatable(hwnd) {
                clear_prepared(hwnd);
                flight.abandon_standin(hwnd);
                let _ = reply.send(false);
                return;
            }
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
                        flight.abandon_standin(hwnd);
                    }
                    ok
                }
                _ => {
                    clear_prepared(hwnd);
                    flight.abandon_standin(hwnd);
                    false
                }
            };
            let _ = reply.send(ok);
        }
        Command::Restore { hwnd, reply } => {
            // A second click while the picture flies out is the same flight, not a new one (MacDock `TryRestore`).
            if flight.restoring(hwnd) {
                let _ = reply.send(true);
                return;
            }
            // MacDock checks `Restoring` before `IsIconic`; a second click during the flight is the same flight.
            if !eligible(hwnd) || !unsafe { IsIconic(HWND(hwnd as *mut _)) }.as_bool() {
                let _ = reply.send(false);
                return;
            }
            if flight.busy() {
                flight.cancel();
            }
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
            let flying = flight.flying(hwnd);
            // One thumbnail query answers both questions: whether the stand-in is armed at the window's current size, and
            // where it is. MacDock's readiness is `Armed` + `HoveredRecently`; a pressed minimize button is ready
            // regardless of the hover age (its stand-in is already on screen and its mouse-up copy is the minimize moment).
            let armed = flight.armed_rect(hwnd);
            let ready = armed.is_some() && (flight.hovered_recently(hwnd, 1500) || pre_covered(hwnd));
            if flying {
                return; // the dock started this minimize; its pending action is already the one
            }
            let seen = armed.unwrap_or(seen);
            // MacDock only cancels another effect inside `Minimizing`, which runs when this window is ready; a minimize
            // without a prepared picture must not interrupt a restore that is still flying.
            if ready && flight.busy() {
                flight.cancel();
            }
            // Only a window whose picture is ready (the pointer was on its title bar, Win was held, the dock started it,
            // or its minimize button was pressed) gets the effect; anything else keeps Windows' own flight to the dock
            // icon.
            if eligible(hwnd) && ready && flight.begin_minimize(hwnd, seen, target, false) {
                mark_prepared(hwnd);
                *last_source = hwnd;
            } else {
                clear_prepared(hwnd);
                // The watch calmed the window in its `MINIMIZESTART` callback; this minimize is not being flown, so put its
                // own transition back (MacDock `Minimizing`'s `UncalmWindow` when `Begin` does not take it). A restore of
                // the same window that is still flying keeps the window calmed: it is calmed for the show at its end, and
                // its `cancel` turns the transitions back on.
                if !flight.restoring(hwnd) {
                    calm::uncalm(hwnd);
                }
                flight.abandon_standin(hwnd);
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
