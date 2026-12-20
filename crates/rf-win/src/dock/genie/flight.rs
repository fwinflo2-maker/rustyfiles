//! One flight: the stand-in, the screen copy, the renderer, the clock and the hand-over.
//!
//! Ported from MacDock `Genie.cs` (`GenieOverlay`: `Setup`, `Begin`, `BeginRestore`, `StartPlaying`, `Step`, `Watch`,
//! `PoseNow`, `Toggle`, `Cancel`, `RestoreReal`) on the experiment branch. The module owns the platform pieces the earlier
//! commits built and exposes the state machine to the dock:
//!
//! * [`Flight::begin_minimize`] puts the live thumbnail up, takes the screen copy on a worker, and only then minimizes the
//!   window (a dock click) or leaves it alone (the title-bar click; Windows already did it);
//! * [`Flight::begin_restore`] takes the copy kept for the minimized window and flies it out;
//! * [`Flight::tick`] is called for a display refresh, [`Flight::copied`] when the worker's picture arrives;
//! * [`Flight::toggle`] turns a compositor flight around where it is.
//!
//! The copy and the flight both report through channels owned by the caller (the engine thread in `genie::mod`), so nothing here
//! blocks the interface thread.

use std::thread;
use std::time::{Duration, Instant};

use crossbeam_channel::{unbounded, Receiver, Sender};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    GA_ROOT, GetAncestor, IsIconic, SW_MINIMIZE, SW_SHOWNOACTIVATE, SMTO_ABORTIFHUNG, SendMessageTimeoutW, ShowWindowAsync, SwitchToThisWindow, WindowFromPoint,
    WM_SYSCOMMAND,
};

use super::cache::Cache;
use super::calm;
use super::cpu::Cpu;
use super::gpu::Gpu;
use super::motion::{self, Canvas, Flight as MotionFlight, Pose, Speed, Style, HANDOVER_FRAMES, LEAD_MS, MIN_COPY, SETTLE_MS};
use super::snapshot::{self, Snapshot};
use super::standin::StandIn;
use super::turn::Turn;
use super::vsync::Vsync;
use crate::dock::anchor::Target;
use crate::dock::layout::Rect;

/// A finished screen copy, with the flight it was taken for.
#[derive(Clone, Debug)]
pub struct CopyResult {
    pub hwnd: isize,
    pub generation: u64,
    /// True for a title-bar pre-warm: the picture goes to the ready slot, not to a running flight.
    pub ready: bool,
    pub rect: Rect,
    pub snapshot: Option<Snapshot>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Idle,
    Preparing,
    Flying,
    Settle,
}

/// The flight engine's state. One instance lives on the engine thread.
pub struct Flight {
    screen: Rect,
    standin: StandIn,
    cpu: Cpu,
    /// The compositor renderer: built lazily on the first flight that draws with it (see [`Flight::start_playing`]).
    gpu: Option<Gpu>,
    /// Whether the compositor renderer is wanted: asked for at start and not yet failed. The copies taken before the first
    /// flight use it to decide whether the processor's half-size levels are needed.
    use_gpu: bool,
    cache: Cache,
    vsync: Vsync,
    copies: Sender<CopyResult>,

    phase: Phase,
    source: isize,
    minimizing: bool,
    on_gpu: bool,
    flying: bool,
    under: Option<isize>,
    rest: Rect,
    full: Rect,
    icon: (i32, i32),
    canvas: Canvas,
    motion: MotionFlight,
    style: Style,
    minimize_ms: f64,
    restore_ms: f64,
    snapshot: Option<Snapshot>,
    /// The identity of the copy the graphics card was given for this flight (MacDock's `Snap` object passed to `Keep`).
    keep: Option<u64>,
    ready: Option<Snapshot>,
    /// The identity of the ready copy's upload, when it was uploaded while the pointer rested on the title bar.
    ready_keep: Option<u64>,
    /// The next identity handed to a copy; unique for the life of the engine.
    next_keep: u64,
    ready_window: isize,
    ready_rect: Rect,
    /// The window rectangle (`seen`) the ready copy was taken for; a Prepare for the same one can stop before the
    /// visibility sampling.
    ready_seen: Rect,
    ready_at: Instant,
    copying: bool,
    hovered_for: isize,
    hovered_at: Instant,
    pending_minimize: bool,
    pending_restore: bool,
    snapshot_from_cache: bool,
    generation: u64,
    copy_started: Instant,
    since: Instant,
    clock: Instant,
    frame_t: f64,
    buffer: usize,
    handover: u32,
    settle_at: Instant,
    /// Whether the restored window has been seen no longer minimized; MacDock waits `SettleMs` from that step, not from the
    /// instant the picture landed (an app can keep its window minimized for a moment after `ShowWindow`).
    settle_seen: bool,
    pose: f64,
    pose_dir: f64,
    pose_at: f64,
    calm_source: bool,
}

impl Flight {
    /// Builds the three surfaces and starts the display clock. `None`: the primary monitor or a window could not be made.
    /// The returned receivers are the display ticks and the copy results; the engine thread selects on them.
    pub fn new(screen: Rect, use_gpu: bool) -> Option<(Flight, Receiver<()>, Receiver<CopyResult>)> {
        let standin = StandIn::new()?;
        let mut cpu = Cpu::new()?;
        cpu.prepare(screen);
        // The compositor side is not built here but on the first flight: this runs inside the Dock's process, and a
        // driver/DComp fault while building it would abort the Dock at every start while the renderer setting stays on.
        let (ticks_tx, ticks_rx) = unbounded();
        let (copies_tx, copies_rx) = unbounded();
        let vsync = Vsync::start(ticks_tx);
        let flight = Flight {
            screen,
            standin,
            cpu,
            gpu: None,
            use_gpu,
            cache: Cache::new(),
            vsync,
            copies: copies_tx,
            phase: Phase::Idle,
            source: 0,
            minimizing: false,
            on_gpu: false,
            flying: false,
            under: None,
            rest: Rect::default(),
            full: Rect::default(),
            icon: (0, 0),
            canvas: Canvas::of(Rect::default(), (0, 0)),
            motion: MotionFlight::new(Rect::default(), (0, 0), Turn::None),
            style: Style::Genie,
            minimize_ms: Speed::Normal.minimize_ms(),
            restore_ms: Speed::Normal.restore_ms(),
            snapshot: None,
            keep: None,
            ready: None,
            ready_keep: None,
            next_keep: 1,
            ready_window: 0,
            ready_rect: Rect::default(),
            ready_seen: Rect::default(),
            ready_at: Instant::now(),
            copying: false,
            hovered_for: 0,
            hovered_at: Instant::now(),
            pending_minimize: false,
            pending_restore: false,
            snapshot_from_cache: false,
            generation: 0,
            copy_started: Instant::now(),
            since: Instant::now(),
            clock: Instant::now(),
            frame_t: 0.0,
            buffer: 0,
            handover: 0,
            settle_at: Instant::now(),
            settle_seen: false,
            pose: 0.0,
            pose_dir: 1.0,
            pose_at: 0.0,
            calm_source: false,
        };
        Some((flight, ticks_rx, copies_rx))
    }

    pub fn busy(&self) -> bool {
        self.phase != Phase::Idle
    }

    pub fn source(&self) -> isize {
        self.source
    }

    /// Whether a minimize of this window is in flight (the watch uses it to keep the copy). MacDock's `Flying` covers the
    /// whole effect, the copy wait included, not only the frames: a second MINIMIZESTART for it must not cancel it.
    pub fn flying(&self, hwnd: isize) -> bool {
        self.phase != Phase::Idle && self.minimizing && self.source == hwnd
    }

    /// Whether a restore of this window is in flight (MacDock `Restoring`).
    pub fn restoring(&self, hwnd: isize) -> bool {
        self.phase != Phase::Idle && !self.minimizing && self.source == hwnd
    }

    /// The window was restored by someone else while its minimize was still flying: stop (MacDock `Restored`).
    pub fn restored(&mut self, hwnd: isize) {
        if self.phase != Phase::Idle && self.minimizing && self.pose_dir > 0.0 && self.source == hwnd {
            self.cancel();
        }
    }

    /// The window is gone (closed or hidden): an armed stand-in must not stay on a dead handle (MacDock `Gone`). A closed
    /// window's handle may be reused, so its kept picture goes at once; a hidden one only stops being the armed stand-in.
    pub fn gone(&mut self, hwnd: isize, destroyed: bool) {
        if destroyed {
            self.cache.forget(hwnd);
            if self.ready_window == hwnd {
                self.ready = None;
                self.ready_window = 0;
            }
        }
        if self.hovered_for == hwnd {
            self.hovered_for = 0;
        }
        if self.phase == Phase::Idle {
            self.standin.gone(hwnd); // MacDock's `Gone` is `!running && armed == hwnd`
        }
    }

    /// The window is gone or no longer minimized: its kept picture goes (MacDock `ForgetCached`).
    pub fn forget_cached(&mut self, hwnd: isize) {
        if !self.flying(hwnd) {
            self.cache.forget(hwnd);
        }
    }

    /// A minimize for which the shell hook already revealed the stand-in is not being animated (the effect is off for the
    /// window, it is busy, or its rectangle is gone): take the stand-in down rather than leave a live thumbnail over a
    /// window that is minimizing natively.
    pub fn abandon_standin(&mut self, hwnd: isize) {
        if self.phase == Phase::Idle && self.standin.is_armed(hwnd) {
            self.standin.drop_stand();
            self.standin.hide();
            if self.hovered_for == hwnd {
                self.hovered_for = 0;
            }
        }
    }

    /// The window came forward: arms its stand-in, without showing it or copying anything (MacDock `Ready`). The ready copy
    /// is deliberately **not** dropped here: it belongs to its own window, and `take_ready` checks the handle and the rect.
    pub fn arm(&mut self, hwnd: isize, seen: Rect) {
        if self.phase != Phase::Idle || hwnd == 0 {
            return;
        }
        // MacDock's `Arm` starts with `Disarm`, which drops the hover mark. The foreground's own `PointerMoved` puts it back
        // if the pointer is still on the title bar.
        self.hovered_for = 0;
        if self.standin.armed(hwnd).is_none() {
            self.standin.arm(hwnd, seen);
        } else {
            self.standin.moved(hwnd, seen, None);
        }
    }

    /// The window's area as it is on screen, if no other window lies over any part of it (MacDock `Uncovered`). The seven by
    /// five points are the ones the C# version samples; a copy is only taken from an area that really shows this window.
    fn uncovered(&self, hwnd: isize) -> Option<Rect> {
        if !super::watch::animatable(hwnd) {
            return None;
        }
        let seen = super::watch::visible_rect(hwnd)?;
        // The same rectangle the minimize will fly (`begin_minimize`): the visible frame can be a few pixels smaller than
        // the thumbnail's source, and a ready copy taken at the unadjusted rectangle then misses the flight's own check.
        let seen = adjust(seen, self.standin.source_size());
        let area = intersect(seen, self.screen);
        if area.width() < MIN_COPY || area.height() < MIN_COPY {
            return None;
        }
        for i in 0..7 {
            for j in 0..5 {
                let x = area.left + 12 + (area.width() - 25) * i / 6;
                let y = area.top + 12 + (area.height() - 25) * j / 4;
                let hit = unsafe { WindowFromPoint(POINT { x, y }) };
                let root = unsafe { GetAncestor(hit, GA_ROOT) };
                if root.0 as isize != hwnd {
                    return None;
                }
            }
        }
        Some(area)
    }

    /// The pointer is on the window's title bar (or Win / the system menu is held): copy the picture in the background
    /// (MacDock `Prepare`). Nothing is drawn over the window.
    pub fn prepare(&mut self, hwnd: isize, seen: Rect) -> bool {
        if hwnd == 0 || self.phase != Phase::Idle {
            return false;
        }
        // (the watch checked `animatable` before sending this; `uncovered` checks it again only when a copy is taken)
        let mut armed = self.standin.armed(hwnd);
        if armed.is_none() {
            if !self.standin.arm(hwnd, seen) {
                return false;
            }
            armed = self.standin.armed(hwnd);
        }
        if armed.is_none() {
            return false;
        }
        // MacDock sets this before `Copy`, so a window whose area is covered can still be armed and hovered; the minimize
        // then reveals the stand-in and copies from it, instead of flying a picture of the window that lies over it.
        self.hovered_for = hwnd;
        self.hovered_at = Instant::now();
        if self.copying {
            return true;
        }
        // The pointer travelling along the title bar must not take a new picture at every step. Checked before
        // `uncovered`: its seven-by-five visibility samples are only worth paying for when a copy is really taken.
        if self.ready.is_some() && self.ready_window == hwnd && self.ready_seen == seen && self.ready_at.elapsed() < Duration::from_millis(1200) {
            return true;
        }
        let Some(area) = self.uncovered(hwnd) else { return true };
        // The pointer travelling along the title bar must not take a new picture at every step.
        if self.ready.is_some() && self.ready_window == hwnd && self.ready_rect == area && self.ready_at.elapsed() < Duration::from_millis(1200) {
            return true;
        }
        let radius = self.corner_radius(hwnd, area);
        let smaller = !self.use_gpu;
        let copies = self.copies.clone();
        let generation = self.generation;
        self.copying = true;
        self.ready_seen = seen;
        let spawned = thread::Builder::new().name("rf-genie-copy".into()).spawn(move || {
            // Nothing of the effect is on screen for a pre-warm (the stand-in is still cloaked), so the screen is read at
            // once; only the minimize copy waits for the stand-in to be composed (MacDock `Copy` vs `Begin`).
            let snapshot = snapshot::grab(area, radius, smaller);
            let _ = copies.send(CopyResult { hwnd, generation, ready: true, rect: area, snapshot });
        });
        if let Err(e) = spawned {
            self.copying = false;
            log::warn!("genie: the pre-warm copy thread did not start: {e}");
        }
        true
    }

    /// The window moved: an armed stand-in goes with it.
    pub fn moved(&mut self, hwnd: isize, seen: Rect) {
        if self.phase == Phase::Idle {
            self.standin.moved(hwnd, seen, None);
        }
    }

    /// Whether the pointer was on this window's title bar recently enough to trust the prepared copy (MacDock `HoveredRecently`).
    pub fn hovered_recently(&self, hwnd: isize, ms: u64) -> bool {
        hwnd != 0 && self.hovered_for == hwnd && self.hovered_at.elapsed() <= Duration::from_millis(ms)
    }

    /// Where the armed stand-in of `hwnd` is, if its size still matches what the thumbnail reports (MacDock `Armed`).
    pub fn armed_rect(&self, hwnd: isize) -> Option<Rect> {
        self.standin.armed(hwnd)
    }

    fn take_ready(&mut self, hwnd: isize, rect: Rect) -> Option<(Snapshot, Option<u64>)> {
        if self.ready_window != hwnd || self.ready_rect != rect || self.ready_at.elapsed() > Duration::from_millis(2600) {
            self.ready = None;
            self.ready_keep = None;
            self.ready_window = 0;
            self.ready_rect = Rect::default();
            return None;
        }
        let snapshot = self.ready.take();
        let keep = self.ready_keep.take();
        // The copy belongs to the flight now; the hover throttle must not take it for one still waiting (MacDock
        // `TakeReady` clears `readyWindow` as well as `ready`).
        self.ready_window = 0;
        self.ready_rect = Rect::default();
        snapshot.map(|snapshot| (snapshot, keep))
    }

    /// A new identity for a copy that is about to be uploaded; `None` when this PC has no compositor path (the identity
    /// means nothing to the processor renderer). MacDock's `Keep` compares the `Snap` object itself.
    fn allocate_keep(&mut self) -> Option<u64> {
        if !self.use_gpu {
            return None;
        }
        let keep = self.next_keep;
        self.next_keep = self.next_keep.wrapping_add(1);
        Some(keep)
    }

    /// Starts a minimize. `minimize_now`: the click came to the dock, so the window is minimized once the first picture is up;
    /// false: Windows has already minimized it (the title-bar path).
    pub fn begin_minimize(&mut self, hwnd: isize, seen: Rect, target: Target, minimize_now: bool) -> bool {
        if self.phase != Phase::Idle || hwnd == 0 {
            return false;
        }
        if seen.width() < MIN_COPY || seen.height() < MIN_COPY {
            return false;
        }
        // Keep the thumbnail armed before the minimize when there is one (the title-bar path armed it on the hover); a
        // minimized window can still be registered, but the armed one is the window's own picture from before it went.
        match self.standin.armed(hwnd) {
            Some(armed) if armed != seen => self.standin.moved(hwnd, seen, None),
            Some(_) => {}
            None => {
                if !self.standin.arm(hwnd, seen) {
                    return false;
                }
                self.hovered_for = 0; // MacDock's DropStand, which a new registration goes through
            }
        }
        let rest = adjust(seen, self.standin.source_size());
        self.full = rest;
        self.rest = intersect(rest, self.screen);
        if self.rest.width() < MIN_COPY || self.rest.height() < MIN_COPY {
            self.standin.drop_stand();
            return false;
        }
        self.icon = target.center;
        self.under = (target.island != 0).then_some(target.island);
        let turn = Turn::of(target.edge);
        let plan = turn.plan_rect(self.rest);
        let plan_icon = turn.plan_point_i(self.icon);
        self.motion = MotionFlight::new(plan, plan_icon, turn);
        self.canvas = Canvas::of(plan, plan_icon);
        self.source = hwnd;
        self.minimizing = true;
        self.on_gpu = false;
        self.flying = false;
        self.pending_minimize = minimize_now;
        self.pending_restore = false;
        self.snapshot_from_cache = false;
        self.snapshot = None;
        self.keep = None;
        self.generation += 1;
        let generation = self.generation;
        self.copy_started = Instant::now();
        self.since = Instant::now();
        self.phase = Phase::Preparing;
        // Its native transition is off before the stand-in goes up (MacDock `Minimizing` / `TryMinimize`: CalmWindow, then
        // Begin): the window's own fade must not keep showing under the picture.
        calm::calm(hwnd);
        self.calm_source = true;
        // MacDock `Begin`: `Place` first (thumbnail, region, stacking), then uncloak. Uncloaking before the new region is set
        // would show the previous window's region for a frame.
        self.standin.place(self.full, hwnd, self.under);
        self.standin.show();
        self.vsync.wake();

        // A title-bar minimize keeps a copy taken on its mouse-up, while the window was still visible and the stand-in
        // already showed the same moment; that is preferred over the older hover copy, because the flight's first frame is
        // then exactly what is on screen (the difference showed as a first-frame afterimage). A dock click has no such copy
        // and uses the hover one, if any.
        let pending = super::take_pending_ready(hwnd, self.rest);
        let ready = if pending.is_some() { None } else { self.take_ready(hwnd, self.rest) };
        let made = match (ready, pending) {
            (Some(ready), _) => Some(ready),
            (None, Some(pixels)) => {
                let radius = self.corner_radius(hwnd, self.rest);
                snapshot::finish(pixels, self.rest.width() as usize, self.rest.height() as usize, self.rest, radius, !self.use_gpu)
                    .map(|snapshot| (snapshot, None))
            }
            (None, None) => None,
        };
        if let Some((mut snapshot, keep)) = made {
            snapshot.into = self.icon;
            self.cache.remember(hwnd, snapshot.clone(), keep);
            self.snapshot = Some(snapshot);
            if self.start_playing(keep) {
                return true;
            }
            self.cancel();
            return false;
        }

        let area = self.rest;
        let radius = self.corner_radius(hwnd, self.rest);
        let smaller = !self.use_gpu;
        let copies = self.copies.clone();
        self.copying = true;
        let copied = thread::Builder::new().name("rf-genie-copy".into()).spawn(move || {
            // The stand-in must be composed before the screen is read (MacDock `Compose`).
            for _ in 0..motion::COMPOSE_FRAMES {
                let _ = unsafe { DwmFlush() };
            }
            let snapshot = snapshot::grab(area, radius, smaller);
            let _ = copies.send(CopyResult { hwnd, generation, ready: false, rect: area, snapshot });
        });
        if let Err(e) = copied {
            log::warn!("genie: the screen-copy thread did not start: {e}");
            self.pending_minimize = false;
            self.cancel();
            return false;
        }
        true
    }

    /// Starts a restore from the picture kept when the window was minimized.
    pub fn begin_restore(&mut self, hwnd: isize, target: Target) -> bool {
        if self.phase != Phase::Idle || hwnd == 0 {
            return false;
        }
        let Some((mut at, into)) = self.cache.place(hwnd) else { return false };
        // MacDock's `Setup` registers a thumbnail of the minimized window even for a restore, only to learn its source size:
        // the cached picture is flown only when it is still the window's size. The stand-in is never shown here.
        if !self.standin.arm(hwnd, at) {
            return false;
        }
        if let Some((sw, sh)) = self.standin.source_size() {
            let dx = at.width() - sw;
            let dy = at.height() - sh;
            if sw > 0 && sh > 0 && dx >= 0 && dx <= 48 && dy >= 0 && dy <= 48 {
                at = Rect::from_xywh(at.left + dx / 2, at.top, sw, sh);
            }
        }
        self.standin.drop_stand();
        let Some((snapshot, keep)) = self.cache.take(hwnd, (at.width(), at.height())) else { return false };
        self.full = at;
        self.rest = intersect(at, self.screen);
        if self.rest.width() < MIN_COPY || self.rest.height() < MIN_COPY {
            self.cache.put_back(hwnd, snapshot, keep);
            return false;
        }
        self.icon = if target.center == (0, 0) { into } else { target.center };
        self.under = (target.island != 0).then_some(target.island);
        let turn = Turn::of(target.edge);
        let plan = turn.plan_rect(self.rest);
        let plan_icon = turn.plan_point_i(self.icon);
        self.motion = MotionFlight::new(plan, plan_icon, turn);
        self.canvas = Canvas::of(plan, plan_icon);
        self.source = hwnd;
        self.minimizing = false;
        self.on_gpu = false;
        self.flying = false;
        self.pending_minimize = false;
        self.pending_restore = false;
        self.snapshot_from_cache = true;
        self.snapshot = Some(snapshot);
        self.keep = keep;
        self.generation += 1;
        self.since = Instant::now();
        self.phase = Phase::Preparing;
        self.hovered_for = 0;
        // The real window is shown under the last picture (`restore_real`), and its own DWM transition must not play
        // there: DWM animates a restore from the minimized window's stored origin, which for a window at or past the
        // screen's left edge is the screen's corner — a second flight from the top-left, after the genie had landed. The
        // window stays calmed for the whole flight; `cancel` turns its transitions back on after the picture is gone.
        calm::calm(hwnd);
        self.calm_source = true;
        if !self.start_playing(keep) {
            self.cancel();
            return false;
        }
        // The flight owns the picture now (MacDock clears `keepSnap` once phase 3 is reached). A restore that ends normally
        // must not put the already-restored window's picture back into the cache.
        self.snapshot_from_cache = false;
        self.pending_restore = true;
        true
    }

    /// The copy worker's answer.
    pub fn copied(&mut self, result: CopyResult) {
        if result.ready {
            self.copying = false;
            if self.phase != Phase::Idle || result.generation != self.generation {
                return; // a flight happened meanwhile and makes its own copy
            }
            let Some(snapshot) = result.snapshot else { return };
            // MacDock checks the area again after the copy: a window that moved or was covered while the worker ran did
            // not produce a picture of itself, and must not be flown later.
            let Some(now) = self.uncovered(result.hwnd) else { return };
            if now != result.rect {
                return;
            }
            // MacDock's `Copy(hwnd, true)` hands the finished copy to the card now, so the minimize that follows does not pay
            // for the upload (with the window already hidden, that delay is a blank frame).
            let keep = self.allocate_keep();
            let uploaded = match (self.gpu.as_mut(), keep) {
                (Some(gpu), Some(id)) => gpu.keep_ready(&snapshot, id),
                _ => false,
            };
            self.ready = Some(snapshot);
            self.ready_keep = if uploaded { keep } else { None };
            self.ready_window = result.hwnd;
            self.ready_rect = now;
            self.ready_at = Instant::now();
            return;
        }
        self.copying = false;
        if self.phase != Phase::Preparing || result.generation != self.generation {
            return;
        }
        let Some(mut snapshot) = result.snapshot else {
            self.cancel();
            return;
        };
        let keep = self.allocate_keep();
        if self.minimizing {
            snapshot.into = self.icon;
            self.cache.remember(self.source, snapshot.clone(), keep);
        }
        self.snapshot = Some(snapshot);
        if !self.start_playing(keep) {
            self.cancel();
        }
    }

    /// One display refresh.
    pub fn tick(&mut self) {
        match self.phase {
            Phase::Preparing => {
                if self.copy_started.elapsed() >= Duration::from_millis(900) {
                    self.cancel();
                }
            }
            Phase::Settle => {
                // MacDock's settle only starts once the real window is no longer minimized (`Step`, phase 4): the first such
                // step starts the clock, and `SettleMs` is counted from there. A restore that did not take is left to the
                // watchdog.
                if self.source != 0 && unsafe { IsIconic(HWND(self.source as *mut _)) }.as_bool() {
                    if self.since.elapsed() >= Duration::from_secs(2) {
                        self.cancel();
                    }
                } else if !self.settle_seen {
                    self.settle_seen = true;
                    self.settle_at = Instant::now();
                } else if self.settle_at.elapsed() >= Duration::from_millis(SETTLE_MS as u64) {
                    let _ = unsafe { DwmFlush() };
                    self.cancel();
                }
            }
            Phase::Flying => {
                if self.since.elapsed() >= Duration::from_secs(2) {
                    self.cancel();
                } else if self.on_gpu {
                    self.tick_gpu();
                } else {
                    self.tick_cpu();
                }
            }
            Phase::Idle => {}
        }
    }

    /// Turns a compositor flight around where it is. Only the compositor can do that (the processor path redraws from a new
    /// start); false: the caller does its usual cancel-and-start.
    pub fn toggle(&mut self, hwnd: isize) -> bool {
        if self.phase != Phase::Flying || self.source != hwnd || !self.on_gpu || !self.flying {
            return false;
        }
        let p = self.pose_now();
        if p <= 0.02 || p >= 0.98 {
            return false;
        }
        let dir = -self.pose_dir;
        let total = if self.minimizing { self.minimize_ms } else { self.restore_ms };
        let remaining = (if dir > 0.0 { 1.0 - p } else { p }) * total;
        let Some(gpu) = self.gpu.as_mut() else { return false };
        if !gpu.retarget(p, dir as i32, remaining) {
            return false;
        }
        self.pose_dir = dir;
        self.pending_restore = dir < 0.0;
        true
    }

    /// Ends the flight (or does nothing when none is running): a pending minimize is still done, the surfaces go, and a window
    /// that was on its way out is put back.
    pub fn cancel(&mut self) {
        if self.phase == Phase::Idle {
            return;
        }
        self.run_pending_minimize();
        self.vsync.sleep();
        if let Some(gpu) = self.gpu.as_mut() {
            gpu.hide();
        }
        self.cpu.hide();
        self.standin.drop_stand();
        self.standin.hide();
        self.hovered_for = 0;
        if self.pending_restore {
            self.restore_real();
        }
        if self.calm_source {
            calm::uncalm(self.source);
            self.calm_source = false;
        }
        if self.snapshot_from_cache {
            if let Some(snapshot) = self.snapshot.take() {
                self.cache.put_back(self.source, snapshot, self.keep);
            }
        } else {
            self.snapshot = None;
        }
        self.phase = Phase::Idle;
        self.source = 0;
        self.on_gpu = false;
        self.flying = false;
        self.copying = false;
        self.pending_minimize = false;
        self.pending_restore = false;
        self.snapshot_from_cache = false;
        self.keep = None;
        self.handover = 0;
        self.settle_seen = false;
        // MacDock's `Cancel`: a late screen copy is thrown away (`generation`) and the pose starts again at the window.
        self.generation = self.generation.wrapping_add(1);
        self.pose_dir = 1.0;
        self.pose = 0.0;
    }

    fn start_playing(&mut self, keep: Option<u64>) -> bool {
        let Some(snapshot) = self.snapshot.as_ref() else { return false };
        let total = if self.minimizing { self.minimize_ms } else { self.restore_ms };
        let under = self.under;
        self.keep = keep;
        if self.use_gpu && self.gpu.is_none() {
            match Gpu::new(self.screen) {
                Some(gpu) => {
                    self.gpu = Some(gpu);
                    log::info!("genie: the compositor renderer is ready (built on the first flight)");
                }
                None => {
                    self.use_gpu = false;
                    log::warn!("genie: the compositor renderer could not be made; drawing on the processor from now on");
                }
            }
        }
        if let Some(gpu) = self.gpu.as_mut() {
            if gpu.fly(snapshot, &self.motion, motion::ICON_SIZE, self.minimizing, self.style, total, under, keep) {
                // The stand-in stays right under the strips until their first frame is certainly on screen (MacDock
                // `StartGpu`); `tick_gpu` drops it when the compositor says that frame is committed.
                self.standin.stack_under(gpu.hwnd());
                self.on_gpu = true;
                self.flying = false;
                // MacDock's `StartGpu` arms the hand-over. The stand-in is dropped one refresh after the compositor's commit
                // is known (see `tick_gpu`): a commit can be accepted one frame before its picture is presented, and
                // dropping the stand-in on acceptance alone left that frame showing the desktop.
                self.handover = if self.standin.armed(self.source).is_some() { 1 } else { 0 };
                self.phase = Phase::Flying;
                self.since = Instant::now();
                self.clock = Instant::now();
                self.vsync.wake();
                if self.minimizing {
                    // MacDock's `Step` flushes the first frame before `RunPendingMinimize`: the window may go only once
                    // something of it is on screen. A restore hides nothing here, so it does not wait.
                    let _ = unsafe { DwmFlush() };
                }
                self.run_pending_minimize();
                return true;
            }
            gpu.hide();
            // MacDock disposes the compositor path after a failure and draws on the processor from then on (no retry every
            // flight against a device that has already refused).
            self.gpu = None;
            self.use_gpu = false;
            log::warn!("genie: the compositor flight failed; drawing on the processor from then on");
        }
        // The layer is a screen picture: its buffers cover the canvas turned out of the plan, and its rows are read from the
        // plan but written where the turn puts them.
        let base = self.motion.turn.rect(self.canvas.base);
        if !self.cpu.ensure(base) {
            return false;
        }
        let p = if self.minimizing { 0.0 } else { 1.0 };
        let pose = Pose::at(self.style, p, &self.motion);
        let Some(frame) = self.cpu.render(snapshot, &pose, &self.motion, base, 0) else { return false };
        self.cpu.present(&frame);
        self.cpu.stack(under);
        self.standin.stack_under(self.cpu.hwnd());
        self.handover = if self.standin.armed(self.source).is_some() { HANDOVER_FRAMES } else { 0 };
        self.on_gpu = false;
        self.flying = true;
        self.phase = Phase::Flying;
        self.since = Instant::now();
        self.clock = Instant::now();
        self.frame_t = 0.0;
        self.buffer = 1;
        self.vsync.wake();
        if self.minimizing {
            // The first frame must be composed before the window goes (MacDock's `Step` flush before `RunPendingMinimize`).
            let _ = unsafe { DwmFlush() };
        }
        self.run_pending_minimize();
        true
    }

    fn run_pending_minimize(&mut self) {
        if self.pending_minimize {
            self.pending_minimize = false;
            if self.source != 0 {
                let hwnd = HWND(self.source as *mut _);
                let shown = unsafe { ShowWindowAsync(hwnd, SW_MINIMIZE) }.as_bool();
                if !shown {
                    // A program with more rights than this process refuses `ShowWindowAsync` (error 5). Its own system
                    // command still minimizes it (MacDock `MinimizeWindow`).
                    const SC_MINIMIZE: usize = 0xF020;
                    let _ = unsafe { SendMessageTimeoutW(hwnd, WM_SYSCOMMAND, WPARAM(SC_MINIMIZE), LPARAM(0), SMTO_ABORTIFHUNG, 500, None) };
                }
            }
        }
    }

    fn tick_gpu(&mut self) {
        if !self.flying {
            let committed = self.gpu.as_ref().is_some_and(|gpu| gpu.committed());
            if !committed && self.clock.elapsed() < Duration::from_millis(250) {
                return;
            }
            self.flying = true;
            // MacDock `Watch` restarts the clock when the compositor says the first frame is up, and starts the tracked
            // pose from the beginning: a click that retargets the flight later uses that same timeline.
            self.clock = Instant::now();
            self.pose = if self.minimizing { 0.0 } else { 1.0 };
            self.pose_dir = if self.minimizing { 1.0 } else { -1.0 };
            self.pose_at = 0.0;
            if self.handover == 0 {
                self.standin.hide();
                self.standin.drop_stand();
            }
            return;
        }
        if self.handover > 0 {
            self.handover -= 1;
            if self.handover == 0 {
                self.standin.hide();
                self.standin.drop_stand();
            }
        }
        let p = self.pose_now();
        if self.pose_dir < 0.0 {
            if p > 0.001 {
                return;
            }
            let _ = unsafe { DwmFlush() };
            self.restore_real();
            self.phase = Phase::Settle;
            self.settle_seen = false;
            self.settle_at = Instant::now();
            return;
        }
        if p < 0.999 {
            return;
        }
        if !self.minimizing && self.source != 0 {
            // A restore turned back at the icon: the window stays minimized, and the picture is kept for the next click.
            if let Some(snapshot) = self.snapshot.take() {
                self.cache.remember(self.source, snapshot, self.keep);
            }
            self.snapshot_from_cache = false;
        }
        self.cancel();
    }

    fn tick_cpu(&mut self) {
        let total = if self.minimizing { self.minimize_ms } else { self.restore_ms };
        let now = self.clock.elapsed().as_secs_f64() * 1000.0;
        let dt = (self.vsync.dt() * 1000.0).clamp(4.0, 34.0);
        let advance = now - self.frame_t;
        if advance > dt * 2.5 {
            self.frame_t = now;
        } else {
            self.frame_t += advance.clamp(dt * 0.75, dt * 1.35);
        }
        self.frame_t = self.frame_t.min(now + dt);
        let t = (self.frame_t / total).min(1.0);
        let p = if self.minimizing { t } else { 1.0 - t };
        let pose = Pose::at(self.style, p, &self.motion);
        let buffer = self.buffer;
        let base = self.motion.turn.rect(self.canvas.base);
        let frame = self.snapshot.as_ref().and_then(|snapshot| self.cpu.render(snapshot, &pose, &self.motion, base, buffer));
        let Some(frame) = frame else {
            self.cancel();
            return;
        };
        self.cpu.present(&frame);
        self.buffer = (buffer + 1) % super::cpu::BUFFERS;
        if self.handover > 0 {
            self.handover -= 1;
            if self.handover == 0 {
                self.standin.hide();
                self.standin.drop_stand();
            }
        }
        if self.frame_t >= total {
            if self.minimizing {
                self.cancel();
            } else {
                self.phase = Phase::Settle;
                self.settle_seen = false;
                self.settle_at = Instant::now();
                self.restore_real();
            }
        }
    }

    fn pose_now(&mut self) -> f64 {
        let total = if self.minimizing { self.minimize_ms } else { self.restore_ms };
        let now = self.clock.elapsed().as_secs_f64() * 1000.0;
        if now > LEAD_MS as f64 {
            self.pose = (self.pose + self.pose_dir * (now - self.pose_at.max(LEAD_MS as f64)) / total).clamp(0.0, 1.0);
        }
        self.pose_at = now;
        self.pose
    }

    fn restore_real(&mut self) {
        if !self.pending_restore {
            return;
        }
        self.pending_restore = false;
        // The window is still calmed here on purpose (`begin_restore` calmed it, or `begin_minimize` did for a flight that
        // was turned back): showing it with its transitions off is what keeps DWM from starting its own restore transition
        // under the last picture. `cancel` turns them back on afterwards — right after this show when a restore is
        // cancelled mid-flight, or after the settle time when it ends normally.
        if self.source != 0 {
            let hwnd = HWND(self.source as *mut _);
            // MacDock `Program.RestoreWindow`: show it without activating it; a window of a program with more rights refuses
            // this (error 5), and `SwitchToThisWindow` is how Alt+Tab still brings it back.
            let shown = unsafe { ShowWindowAsync(hwnd, SW_SHOWNOACTIVATE) }.as_bool();
            if shown {
                // The click came to this process, so this process takes the foreground; no other process has to ask for it
                // (the helper's activation handshake existed only because it was a process of its own). The show is
                // asynchronous, so the activation waits on its own thread until the window is no longer minimized (as the
                // helper's message round-trip did). It is deliberately NOT `launch::activate`: that asks for `SW_RESTORE`
                // while the window still reports iconic, and `SW_RESTORE` on a maximized window restores it to its *normal*
                // size — the window came back maximized and then jumped to a windowed one.
                let source = self.source;
                let _ = thread::Builder::new().name("rf-genie-activate".into()).spawn(move || {
                    let target = HWND(source as *mut _);
                    for _ in 0..20 {
                        if !unsafe { IsIconic(target) }.as_bool() {
                            break;
                        }
                        thread::sleep(Duration::from_millis(10));
                    }
                    crate::window::bring_to_front(source);
                });
            } else {
                unsafe { SwitchToThisWindow(hwnd, true) };
            }
        }
        self.snapshot_from_cache = false;
    }

    /// MacDock `CornerRadius`: a window that fills its monitor's work area (or the whole screen) is square; otherwise the
    /// radius is 8 logical px. The test is the rectangle, not `IsZoomed`: a maximised window with its own frame can report a
    /// larger rectangle, while a borderless window can fill the work area without being zoomed.
    fn corner_radius(&self, hwnd: isize, area: Rect) -> i32 {
        if area == self.screen || crate::dock::system::primary_monitor().is_some_and(|m| area == m.work) {
            return 0;
        }
        let dpi = unsafe { GetDpiForWindow(HWND(hwnd as *mut _)) };
        8 * (dpi.max(96) as i32) / 96
    }
}

fn intersect(a: Rect, b: Rect) -> Rect {
    Rect::new(a.left.max(b.left), a.top.max(b.top), a.right.min(b.right), a.bottom.min(b.bottom))
}

/// MacDock `Setup`: the visible frame can sit a few pixels inside the thumbnail's source size (the window's invisible
/// resize border). The thumbnail is placed and the picture copied at that whole rectangle, centred horizontally.
pub(super) fn adjust(seen: Rect, size: Option<(i32, i32)>) -> Rect {
    let Some((sw, sh)) = size else { return seen };
    let dx = seen.width() - sw;
    let dy = seen.height() - sh;
    if sw > 0 && sh > 0 && dx >= 0 && dx <= 48 && dy >= 0 && dy <= 48 {
        Rect::from_xywh(seen.left + dx / 2, seen.top, sw, sh)
    } else {
        seen
    }
}
