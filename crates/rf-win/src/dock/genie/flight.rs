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
use super::vsync::Vsync;
use crate::dock::anchor::Target;
use crate::dock::layout::Rect;

/// A finished screen copy, with the flight it was taken for.
#[derive(Clone, Debug)]
pub struct CopyResult {
    pub generation: u64,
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
    gpu: Option<Gpu>,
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
    /// The next identity handed to a copy; unique for the life of the engine.
    next_keep: u64,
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
    pub fn new(screen: Rect) -> Option<(Flight, Receiver<()>, Receiver<CopyResult>)> {
        let standin = StandIn::new()?;
        let mut cpu = Cpu::new()?;
        cpu.prepare(screen);
        let use_gpu = std::env::var("RUSTYFILES_GENIE_GPU").map_or(true, |v| v != "0");
        let gpu = if use_gpu { Gpu::new(screen) } else { None };
        let (ticks_tx, ticks_rx) = unbounded();
        let (copies_tx, copies_rx) = unbounded();
        let vsync = Vsync::start(ticks_tx);
        let flight = Flight {
            screen,
            standin,
            cpu,
            gpu,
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
            motion: MotionFlight::new(Rect::default(), (0, 0)),
            style: Style::Genie,
            minimize_ms: Speed::Normal.minimize_ms(),
            restore_ms: Speed::Normal.restore_ms(),
            snapshot: None,
            keep: None,
            next_keep: 1,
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

    /// Whether a minimize of this window is in flight (the watch uses it to keep the copy).
    pub fn flying(&self, hwnd: isize) -> bool {
        self.phase == Phase::Flying && self.minimizing && self.source == hwnd
    }

    /// The window was restored by someone else while its minimize was still flying: stop (MacDock `Restored`).
    pub fn restored(&mut self, hwnd: isize) {
        if self.phase == Phase::Flying && self.minimizing && self.pose_dir > 0.0 && self.source == hwnd {
            self.cancel();
        }
    }

    /// The window is gone or no longer minimized: its kept picture goes (MacDock `ForgetCached`).
    pub fn forget_cached(&mut self, hwnd: isize) {
        if !self.flying(hwnd) {
            self.cache.forget(hwnd);
        }
    }

    /// Starts a minimize. `minimize_now`: the click came to the dock, so the window is minimized once the first picture is up;
    /// false: Windows has already minimized it (the title-bar path).
    /// A new identity for a copy that is about to be uploaded; `None` when this PC has no compositor path (the identity
    /// means nothing to the processor renderer). MacDock's `Keep` compares the `Snap` object itself.
    fn allocate_keep(&mut self) -> Option<u64> {
        if self.gpu.is_none() {
            return None;
        }
        let keep = self.next_keep;
        self.next_keep = self.next_keep.wrapping_add(1);
        Some(keep)
    }

    pub fn begin_minimize(&mut self, hwnd: isize, seen: Rect, target: Target, minimize_now: bool) -> bool {
        if self.phase != Phase::Idle || hwnd == 0 {
            return false;
        }
        self.read_style();
        if seen.width() < MIN_COPY || seen.height() < MIN_COPY {
            return false;
        }
        if !self.standin.arm(hwnd, seen) {
            return false;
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
        self.motion = MotionFlight::new(self.rest, self.icon);
        self.canvas = Canvas::of(self.rest, self.icon);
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

        let area = self.rest;
        let radius = self.corner_radius(hwnd, self.rest);
        let smaller = self.gpu.is_none();
        let copies = self.copies.clone();
        let copied = thread::Builder::new().name("rf-genie-copy".into()).spawn(move || {
            // The stand-in must be composed before the screen is read (MacDock `Compose`).
            for _ in 0..motion::COMPOSE_FRAMES {
                let _ = unsafe { DwmFlush() };
            }
            let snapshot = snapshot::grab(area, radius, smaller);
            let _ = copies.send(CopyResult { generation, snapshot });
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
        self.read_style();
        self.full = at;
        self.rest = intersect(at, self.screen);
        if self.rest.width() < MIN_COPY || self.rest.height() < MIN_COPY {
            self.cache.put_back(hwnd, snapshot, keep);
            return false;
        }
        self.icon = if target.center == (0, 0) { into } else { target.center };
        self.under = (target.island != 0).then_some(target.island);
        self.motion = MotionFlight::new(self.rest, self.icon);
        self.canvas = Canvas::of(self.rest, self.icon);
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
        self.pending_minimize = false;
        self.pending_restore = false;
        self.snapshot_from_cache = false;
    }

    fn read_style(&mut self) {
        self.style = Style::from_value(std::env::var("RUSTYFILES_GENIE_STYLE").ok().as_deref());
        let speed = Speed::from_value(std::env::var("RUSTYFILES_GENIE_SPEED").ok().as_deref());
        self.minimize_ms = speed.minimize_ms();
        self.restore_ms = speed.restore_ms();
    }

    fn start_playing(&mut self, keep: Option<u64>) -> bool {
        let Some(snapshot) = self.snapshot.as_ref() else { return false };
        let total = if self.minimizing { self.minimize_ms } else { self.restore_ms };
        let under = self.under;
        self.keep = keep;
        if let Some(gpu) = self.gpu.as_mut() {
            if gpu.fly(snapshot, self.rest, self.icon, motion::ICON_SIZE, self.minimizing, self.style, total, under, keep) {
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
        }
        if self.gpu.is_some() {
            // MacDock disposes the compositor path after a failure and draws on the processor from then on (no retry every
            // flight against a device that has already refused).
            self.gpu = None;
            log::warn!("genie: the compositor flight failed; drawing on the processor from then on");
        }
        if !self.cpu.ensure(self.canvas.base) {
            return false;
        }
        let p = if self.minimizing { 0.0 } else { 1.0 };
        let pose = Pose::at(self.style, p, &self.motion);
        let Some(frame) = self.cpu.render(snapshot, &pose, &self.motion, self.canvas.base, 0) else { return false };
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
        let frame = self.snapshot.as_ref().and_then(|snapshot| self.cpu.render(snapshot, &pose, &self.motion, self.canvas.base, buffer));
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
        self.keep = None;
        self.handover = 0;
        self.settle_seen = false;
        // MacDock's `Cancel`: a late screen copy is thrown away (`generation`) and the pose starts again at the window.
        self.generation = self.generation.wrapping_add(1);
        self.pose_dir = 1.0;
        self.pose = 0.0;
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
