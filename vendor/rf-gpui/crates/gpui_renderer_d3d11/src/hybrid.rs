//! Moving the interface between the graphics card and the CPU (WARP, Microsoft's software
//! rasterizer) while the program runs.
//!
//! This module holds what the application chooses (`set_mode`, `set_auto_policy`,
//! `set_fast_start`), what it can ask about (`mode`, `switch_count`, `current_backend_label`) and
//! the automatic policy of `RendererMode::Auto`. It does not move anything itself: the frame thread
//! compares [`wanted_software`] with the devices in use at every look it takes for a lost device
//! (`D3D11Session::device_monitor`), makes the other devices on a helper thread and hands them to
//! the windows through the same path a recovery from a lost device takes, except that each window
//! keeps showing its last frame until the first frame of the new device is complete
//! (`D3D11Renderer::switch_devices`).
//!
//! The load monitor (a thread that reads the GPU's 3D engines and the CPU every half second) is for
//! trouble only: while the mode is `Auto` and the application asked for the policy with
//! `set_auto_policy`, the renderers only time their frames (a few atomic operations), and the thread
//! starts when frames turn slow (or the interface has been on WARP for a while). Opening the
//! counters costs about 300 ms of CPU, which a healthy program must not pay at its start. The
//! thread ends, and lets its counters go, when the interface is back on the card and has been calm
//! for a minute or has been idle for a few seconds.

use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering},
};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use windows::{
    Win32::{
        Foundation::FILETIME,
        System::{
            Performance::{
                PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY,
                PDH_MORE_DATA, PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData,
                PdhGetFormattedCounterArrayW, PdhOpenQueryW,
            },
            Threading::GetSystemTimes,
        },
    },
    core::{PCWSTR, w},
};

use crate::directx_devices::devices_in_use;
pub use crate::directx_devices::gpu_device_ms;

/// Which device the interface is drawn with.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(crate) enum RendererBackend {
    /// A hardware Direct3D 11 device.
    Gpu,
    /// WARP, the software rasterizer on the CPU.
    Cpu,
}

impl RendererBackend {
    fn label(self) -> &'static str {
        match self {
            Self::Gpu => "GPU",
            Self::Cpu => "CPU",
        }
    }
}

/// What the application wants the interface drawn with.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum RendererMode {
    /// The application's `set_software_rendering` and, when it asked for the policy
    /// (`set_auto_policy`), the load decide.
    Auto = 0,
    /// Always the graphics card.
    Gpu = 1,
    /// Always WARP.
    Cpu = 2,
}

impl RendererMode {
    fn from_u8(value: u8) -> Self {
        match value {
            1 => Self::Gpu,
            2 => Self::Cpu,
            _ => Self::Auto,
        }
    }
}

static MODE: AtomicU8 = AtomicU8::new(RendererMode::Auto as u8);
/// What `Auto` wants right now: set by `set_software_rendering` and by the policy.
static AUTO_SOFTWARE: AtomicBool = AtomicBool::new(false);
static AUTO_POLICY: AtomicBool = AtomicBool::new(false);
static MONITOR_RUNNING: AtomicBool = AtomicBool::new(false);
/// The word of the application on the fast start: 0 none, 1 on, 2 off.
static FAST_START_HINT: AtomicU8 = AtomicU8::new(0);
/// No hardware device could be made on this machine: nothing is asked of the card any more.
static HARDWARE_UNAVAILABLE: AtomicBool = AtomicBool::new(false);
static SWITCHES: AtomicU32 = AtomicU32::new(0);

/// What wakes the frame thread (set by the platform): a request that comes while the thread is
/// parked is looked at at once, not at its next look around.
static WAKER: Mutex<Option<Arc<dyn Fn() + Send + Sync>>> = Mutex::new(None);

/// Tells the platform what wakes its frame thread.
pub fn set_waker(waker: Arc<dyn Fn() + Send + Sync>) {
    *WAKER.lock() = Some(waker);
}

/// Wakes the frame thread so it looks at what is wanted.
pub(crate) fn notify() {
    let waker = WAKER.lock().clone();
    if let Some(waker) = waker {
        waker();
    }
}

/// The renderer mode the application asked for.
pub fn mode() -> RendererMode {
    RendererMode::from_u8(MODE.load(Ordering::Relaxed))
}

/// Chooses what draws the interface. `Gpu` or `Cpu` moves it there within about half a second (a
/// device is made on a helper thread and the windows move to it without a flicker); `Auto` hands the
/// choice back to the application's `set_software_rendering` and to the policy.
pub fn set_mode(mode: RendererMode) {
    if MODE.swap(mode as u8, Ordering::Relaxed) != mode as u8 {
        log::info!("renderer mode set to {mode:?}");
    }
    poke_monitor();
    notify();
}

/// Asks for the software rasterizer (WARP) in place of the graphics card in `Auto` mode: from the
/// start when called before the platform is created, as a move while the program runs when called
/// later.
pub fn set_software_rendering(on: bool) {
    if AUTO_SOFTWARE.swap(on, Ordering::Relaxed) != on {
        notify();
    }
}

/// Whether the devices to be made are WARP's: what the mode and the application want, and always
/// when no hardware device can be made.
pub(crate) fn wanted_software() -> bool {
    HARDWARE_UNAVAILABLE.load(Ordering::Relaxed)
        || match mode() {
            RendererMode::Cpu => true,
            RendererMode::Gpu => false,
            RendererMode::Auto => AUTO_SOFTWARE.load(Ordering::Relaxed),
        }
}

pub(crate) fn note_hardware_unavailable() {
    if !HARDWARE_UNAVAILABLE.swap(true, Ordering::Relaxed) {
        log::warn!("no hardware device can be made: the interface stays on WARP");
    }
}

pub(crate) fn note_switch() {
    SWITCHES.fetch_add(1, Ordering::Relaxed);
}

static COMMITS: AtomicU32 = AtomicU32::new(0);

/// A window's first frame on the new devices was shown (for the live test of the move).
pub(crate) fn note_commit() {
    COMMITS.fetch_add(1, Ordering::Relaxed);
}

/// How many windows have shown their first frame on new devices since the start. For tests.
#[doc(hidden)]
pub fn windows_moved() -> u32 {
    COMMITS.load(Ordering::Relaxed)
}

/// How many times the interface has moved between the card and the CPU while the program ran.
pub fn switch_count() -> u32 {
    SWITCHES.load(Ordering::Relaxed)
}

/// `"GPU"`, `"CPU"` or `"?"` (no devices yet), for a status bar.
pub fn current_backend_label() -> &'static str {
    match devices_in_use() {
        1 => "GPU",
        2 => "CPU",
        _ => "?",
    }
}

/// Asks for the fast start, before the platform is created: the first frames are drawn by WARP while
/// the card's device is made on a helper thread, and the interface moves to the card as soon as it
/// exists. For a program that knows its machine: it pays where the card's device is slow to make
/// (`gpu_device_ms`), and costs CPU time where it is not. `GPUI_FAST_START=1|0` overrides.
pub fn set_fast_start(on: bool) {
    FAST_START_HINT.store(if on { 1 } else { 2 }, Ordering::Relaxed);
}

/// Whether the first devices are WARP's with the card's made beside them.
pub(crate) fn fast_start_wanted() -> bool {
    let asked = match std::env::var("GPUI_FAST_START")
        .ok()
        .as_deref()
        .map(str::trim)
    {
        Some("1") => true,
        Some("0") => false,
        _ => FAST_START_HINT.load(Ordering::Relaxed) == 1,
    };
    asked && mode() == RendererMode::Auto && !wanted_software()
}

/// When the fast start's devices began to be made, and whether a window has presented its first frame since.
static FAST_START_AT_MS: AtomicU64 = AtomicU64::new(0);
static FIRST_FRAME_PRESENTED: AtomicBool = AtomicBool::new(false);

/// The longest the card's devices are kept from taking over for the first frame to be drawn by WARP.
const FIRST_FRAME_WAIT: Duration = Duration::from_secs(2);

/// The fast start's devices are being made now.
pub(crate) fn note_fast_start_begins() {
    FIRST_FRAME_PRESENTED.store(false, Ordering::Release);
    FAST_START_AT_MS.store(now_ms() + 1, Ordering::Release);
}

/// A window presented a frame: if it was the first, the card's devices may take over.
pub(crate) fn note_first_frame() {
    if !FIRST_FRAME_PRESENTED.load(Ordering::Acquire)
        && !FIRST_FRAME_PRESENTED.swap(true, Ordering::Release)
        && FAST_START_AT_MS.load(Ordering::Acquire) != 0
    {
        // (the frame thread may be parked, with the card's devices made long ago)
        notify();
    }
}

/// With the fast start: no window has presented its first frame yet, so the card's devices, made
/// or not, wait. WHY: the card's device takes 70 to 170 ms to make, about as long as the program
/// needs to reach its first frame, so it was ready before that frame in some starts and after it in
/// others; when it came first the window was moved to the card before it had drawn anything (a
/// swap chain and pipelines made twice before the first frame), and the start looked like one
/// without the fast start, 50 ms later. The wait ends at the first frame, or after two seconds when
/// no window draws.
pub(crate) fn first_frame_pending() -> bool {
    let began = FAST_START_AT_MS.load(Ordering::Acquire);
    began != 0
        && now_ms().saturating_sub(began - 1) < FIRST_FRAME_WAIT.as_millis() as u64
        && !FIRST_FRAME_PRESENTED.load(Ordering::Acquire)
}

/// How long, at most, the frames after the first are left undrawn while WARP shows the first one
/// and the card's devices are being made (the fast start). The card's device takes 70 to 170 ms.
pub(crate) const UPGRADE_WAIT: Duration = Duration::from_millis(300);

/// Asks for the automatic policy of `Auto` mode (off until asked): the interface moves to WARP while
/// the card is busy with something else and back when it calms down. Nothing runs for it until
/// trouble shows (see the module's text); the load monitor thread exists only while the mode is
/// `Auto` and this is on.
pub fn set_auto_policy(on: bool) {
    AUTO_POLICY.store(on, Ordering::Relaxed);
    poke_monitor();
}

/// Whether the load monitor is running.
pub(crate) fn monitor_running() -> bool {
    MONITOR_RUNNING.load(Ordering::Relaxed)
}

/// Whether the renderers are to time their frames: the policy is on and the mode is `Auto`.
pub(crate) fn watching_frames() -> bool {
    monitor_wanted()
}

/// A debug aid: every so many seconds the mode flips between `Gpu` and `Cpu`
/// (`GPUI_FLIP_SECS`), to see the switch many times.
pub(crate) fn flip_every() -> Option<Duration> {
    std::env::var("GPUI_FLIP_SECS")
        .ok()
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|s| *s > 0.0)
        .map(Duration::from_secs_f64)
}

/// Moves to the other device, for `flip_every`.
pub(crate) fn flip_now() {
    let to_software = devices_in_use() != 2;
    set_mode(if to_software {
        RendererMode::Cpu
    } else {
        RendererMode::Gpu
    });
}

// ---------------------------------------------------------------------------------------------
// Frame times, a signal of the policy: a frame (draw and present) that took long
// ---------------------------------------------------------------------------------------------

static SLOW_FRAMES: AtomicU32 = AtomicU32::new(0);
static LAST_SLOW_AT_MS: AtomicU64 = AtomicU64::new(0);
/// When the policy last had something to do: a slow frame or a move (`now_ms`).
static LAST_TROUBLE_MS: AtomicU64 = AtomicU64::new(0);
/// Since when the interface has been drawn by WARP, without a break (`now_ms`, 0: it is not).
static ON_CPU_SINCE_MS: AtomicU64 = AtomicU64::new(0);

/// Slow frames are only a streak when they come within this of each other.
const SLOW_STREAK_WINDOW_MS: u64 = 2000;
/// On WARP for this long, the monitor is wanted to say when the card is free again. (The fast start
/// draws its first frames on WARP for about 100 ms: that is no trouble.)
const ON_CPU_FOR_MS: u64 = 1500;
/// The interface must be on the card and calm for this long before the monitor ends.
const CALM_FOR_MS: u64 = 60_000;

fn now_ms() -> u64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

/// The length of the streak of slow frames after one more slow frame at `now`.
fn next_slow_count(count: u32, last_slow_ms: u64, now: u64) -> u32 {
    if count == 0 || now.saturating_sub(last_slow_ms) > SLOW_STREAK_WINDOW_MS {
        1
    } else {
        count + 1
    }
}

/// Whether the load monitor is needed now: frames are slow in a streak, or the interface has been
/// on WARP for a while (somebody has to notice when the card is free again). With no card to go
/// back to the monitor has nothing to do.
fn monitor_needed(
    slow_count: u32,
    on_cpu_since_ms: u64,
    now: u64,
    hardware_unavailable: bool,
) -> bool {
    if hardware_unavailable {
        return false;
    }
    slow_count >= PolicyConfig::default().slow_frames
        || (on_cpu_since_ms != 0 && now.saturating_sub(on_cpu_since_ms) >= ON_CPU_FOR_MS)
}

/// Whether a running monitor has no reason left to exist: the interface is on the card and nothing
/// has gone wrong for a minute.
fn monitor_may_end(on_card: bool, last_trouble_ms: u64, now: u64) -> bool {
    on_card && now.saturating_sub(last_trouble_ms) >= CALM_FOR_MS
}

/// Called by a renderer after a frame was drawn and presented, while the policy is on: counts slow
/// frames and starts the monitor when there is trouble. A few atomic operations per frame.
pub(crate) fn record_frame(elapsed: Duration) {
    let now = now_ms();
    if elapsed > Policy::SLOW_FRAME {
        let count = next_slow_count(
            SLOW_FRAMES.load(Ordering::Relaxed),
            LAST_SLOW_AT_MS.load(Ordering::Relaxed),
            now,
        );
        SLOW_FRAMES.store(count, Ordering::Relaxed);
        LAST_SLOW_AT_MS.store(now, Ordering::Relaxed);
        LAST_TROUBLE_MS.store(now, Ordering::Relaxed);
    } else {
        SLOW_FRAMES.store(0, Ordering::Relaxed);
    }
    if devices_in_use() == 2 {
        if ON_CPU_SINCE_MS.load(Ordering::Relaxed) == 0 {
            ON_CPU_SINCE_MS.store(now, Ordering::Relaxed);
        }
    } else {
        ON_CPU_SINCE_MS.store(0, Ordering::Relaxed);
    }
    if !MONITOR_RUNNING.load(Ordering::Relaxed)
        && monitor_needed(
            SLOW_FRAMES.load(Ordering::Relaxed),
            ON_CPU_SINCE_MS.load(Ordering::Relaxed),
            now,
            HARDWARE_UNAVAILABLE.load(Ordering::Relaxed),
        )
    {
        start_monitor();
    }
}

/// A switch just finished: the frames before it say nothing about the new device.
pub(crate) fn forget_frames() {
    SLOW_FRAMES.store(0, Ordering::Relaxed);
}

// ---------------------------------------------------------------------------------------------
// Load figures for the application's Settings line
// ---------------------------------------------------------------------------------------------

/// What the application's Settings page shows under the drawing method.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct LoadSnapshot {
    /// The busiest 3D engine of the system in percent, this process's own use left out; `None`
    /// while nobody watches the load (see [`watch_load`]) or no counter could be opened.
    pub gpu_percent: Option<f32>,
    /// The whole system's processor use in percent; `None` while nobody watches the load.
    pub cpu_percent: Option<f32>,
    /// What the most recent frame took (draw and present) in milliseconds, 0 before the first.
    pub last_frame_ms: f32,
}

/// How long a [`watch_load`] request keeps the sampling going without being repeated.
const WATCH_LEASE_MS: u64 = 30_000;
/// "No figure" in the load atomics.
const NO_FIGURE: u32 = u32::MAX;

static LAST_FRAME_US: AtomicU64 = AtomicU64::new(0);
static GPU_X10: AtomicU32 = AtomicU32::new(NO_FIGURE);
static CPU_X10: AtomicU32 = AtomicU32::new(NO_FIGURE);
/// Until when (`now_ms`) the load is wanted; 0 is not at all.
static WATCH_UNTIL_MS: AtomicU64 = AtomicU64::new(0);
static LOAD_THREAD_RUNNING: AtomicBool = AtomicBool::new(false);

/// The latest load figures: the last frame's time is always there (the renderers time every
/// frame); the two loads are there while [`watch_load`] is on.
pub fn load_snapshot() -> LoadSnapshot {
    let load = |a: &AtomicU32| {
        let v = a.load(Ordering::Relaxed);
        (v != NO_FIGURE).then(|| v as f32 / 10.0)
    };
    LoadSnapshot {
        gpu_percent: load(&GPU_X10),
        cpu_percent: load(&CPU_X10),
        last_frame_ms: LAST_FRAME_US.load(Ordering::Relaxed) as f32 / 1000.0,
    }
}

/// Called by a renderer after each presented frame: one atomic store.
pub(crate) fn note_frame_time(elapsed: Duration) {
    LAST_FRAME_US.store(elapsed.as_micros() as u64, Ordering::Relaxed);
}

/// Asks for the two loads of [`load_snapshot`] (the application turns it on while its Settings
/// page shows them) or lets them go. The sampling is its own thread with its own counters and is
/// no part of the automatic policy: nothing is moved because of it, and while it is off nothing
/// runs and nothing is held. An `on` request lasts 30 s and is renewed by asking again, so a page
/// that is closed without asking for `false` does not leave the thread running; opening the
/// counters costs some 300 ms of one core, on that thread.
pub fn watch_load(on: bool) {
    if !on {
        WATCH_UNTIL_MS.store(0, Ordering::Relaxed);
        return;
    }
    WATCH_UNTIL_MS.store(now_ms() + WATCH_LEASE_MS, Ordering::Relaxed);
    if LOAD_THREAD_RUNNING.swap(true, Ordering::AcqRel) {
        return;
    }
    let started = std::thread::Builder::new()
        .name("LoadWatch".into())
        .spawn(load_watch_main);
    if let Err(err) = started {
        LOAD_THREAD_RUNNING.store(false, Ordering::Release);
        log::error!("could not start the load watch: {err}");
    }
}

fn load_wanted() -> bool {
    now_ms() < WATCH_UNTIL_MS.load(Ordering::Relaxed)
}

fn load_watch_main() {
    loop {
        let mut gpu_counter = GpuCounter::open();
        let mut cpu = CpuSampler::new();
        while load_wanted() {
            std::thread::sleep(TICK);
            let store = |a: &AtomicU32, v: Option<f32>| {
                a.store(
                    v.map_or(NO_FIGURE, |v| (v * 10.0).round() as u32),
                    Ordering::Relaxed,
                );
            };
            store(&GPU_X10, gpu_counter.as_mut().and_then(GpuCounter::sample));
            store(&CPU_X10, cpu.sample());
        }
        drop(gpu_counter);
        GPU_X10.store(NO_FIGURE, Ordering::Relaxed);
        CPU_X10.store(NO_FIGURE, Ordering::Relaxed);
        LOAD_THREAD_RUNNING.store(false, Ordering::Release);
        // (a request that came between the last look and the flag has found the flag set)
        if !load_wanted() || LOAD_THREAD_RUNNING.swap(true, Ordering::AcqRel) {
            return;
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Policy
// ---------------------------------------------------------------------------------------------

/// Tunables of the automatic policy.
#[derive(Copy, Clone, Debug)]
pub(crate) struct PolicyConfig {
    /// GPU utilization at or above which the card counts as saturated.
    pub gpu_busy: f32,
    /// ...for at least this long.
    pub gpu_busy_for: Duration,
    /// Only move to WARP when the CPU is at or below this.
    pub cpu_ok_for_warp: f32,
    /// GPU utilization at or below which the card counts as free again.
    pub gpu_free: f32,
    /// ...for at least this long (back to the card).
    pub gpu_free_for: Duration,
    /// CPU utilization at or above which the CPU counts as saturated.
    pub cpu_busy: f32,
    /// ...for at least this long (back to the card, if it is not saturated).
    pub cpu_busy_for: Duration,
    /// Frame-time trigger: this many consecutive slow frames.
    pub slow_frames: u32,
    /// Never switch more often than this.
    pub min_dwell: Duration,
}

impl Default for PolicyConfig {
    fn default() -> Self {
        Self {
            gpu_busy: 90.0,
            gpu_busy_for: Duration::from_millis(1500),
            cpu_ok_for_warp: 70.0,
            gpu_free: 60.0,
            gpu_free_for: Duration::from_secs(3),
            cpu_busy: 90.0,
            cpu_busy_for: Duration::from_secs(2),
            slow_frames: 3,
            min_dwell: Duration::from_secs(5),
        }
    }
}

pub(crate) struct Policy {
    cfg: PolicyConfig,
    last_switch: Instant,
    gpu_high_since: Option<Instant>,
    gpu_low_since: Option<Instant>,
    cpu_high_since: Option<Instant>,
}

impl Policy {
    /// A frame (draw and present) slower than this counts as slow.
    pub(crate) const SLOW_FRAME: Duration = Duration::from_millis(50);

    pub(crate) fn new(cfg: PolicyConfig, now: Instant) -> Self {
        Self {
            cfg,
            last_switch: now,
            gpu_high_since: None,
            gpu_low_since: None,
            cpu_high_since: None,
        }
    }

    /// The samples taken so far are not to be built on (the monitor slept): the timers start again.
    pub(crate) fn forget_samples(&mut self) {
        self.gpu_high_since = None;
        self.gpu_low_since = None;
        self.cpu_high_since = None;
    }

    /// A switch was started: for the dwell time, and the timers start again.
    pub(crate) fn note_switch(&mut self, now: Instant) {
        self.last_switch = now;
        self.forget_samples();
    }

    /// Looks at one sample. `gpu` and `cpu` are percentages (`None`: unknown), `slow_frames` the
    /// number of slow frames in a row lately. Returns the device to move to, if any.
    pub(crate) fn evaluate(
        &mut self,
        now: Instant,
        current: RendererBackend,
        gpu: Option<f32>,
        cpu: Option<f32>,
        slow_frames: u32,
    ) -> Option<RendererBackend> {
        let track = |since: &mut Option<Instant>, cond: bool| {
            if cond {
                since.get_or_insert(now);
            } else {
                *since = None;
            }
        };
        track(
            &mut self.gpu_high_since,
            gpu.is_some_and(|g| g >= self.cfg.gpu_busy),
        );
        track(
            &mut self.gpu_low_since,
            gpu.is_some_and(|g| g <= self.cfg.gpu_free),
        );
        track(
            &mut self.cpu_high_since,
            cpu.is_some_and(|c| c >= self.cfg.cpu_busy),
        );

        if now.duration_since(self.last_switch) < self.cfg.min_dwell {
            return None;
        }
        let held =
            |since: Option<Instant>, d: Duration| since.is_some_and(|s| now.duration_since(s) >= d);
        match current {
            RendererBackend::Gpu => {
                let cpu_has_headroom = cpu.is_none_or(|c| c <= self.cfg.cpu_ok_for_warp);
                if held(self.gpu_high_since, self.cfg.gpu_busy_for) && cpu_has_headroom {
                    return Some(RendererBackend::Cpu);
                }
                // Frames stall though the card's counter looks calm (or is not there). A little
                // more CPU headroom is wanted than for the card rule: WARP burns CPU.
                let cpu_ok_for_slow = cpu.is_none_or(|c| c <= 85.0);
                if slow_frames >= self.cfg.slow_frames && cpu_ok_for_slow {
                    return Some(RendererBackend::Cpu);
                }
            }
            RendererBackend::Cpu => {
                if held(self.gpu_low_since, self.cfg.gpu_free_for) {
                    return Some(RendererBackend::Gpu);
                }
                let gpu_not_saturated = gpu.is_none_or(|g| g < self.cfg.gpu_busy - 10.0);
                if held(self.cpu_high_since, self.cfg.cpu_busy_for) && gpu_not_saturated {
                    return Some(RendererBackend::Gpu);
                }
                if slow_frames >= self.cfg.slow_frames && gpu_not_saturated {
                    return Some(RendererBackend::Gpu);
                }
            }
        }
        None
    }
}

// ---------------------------------------------------------------------------------------------
// The load monitor
// ---------------------------------------------------------------------------------------------

const TICK: Duration = Duration::from_millis(500);

/// With no frame presented for this long the interface is idle: nothing is drawn, so there is
/// nothing to move and nothing to measure, and the monitor sleeps until the next frame.
const IDLE_AFTER: Duration = Duration::from_secs(3);

/// When the last frame was presented (`now_ms`), while the monitor runs.
static LAST_FRAME_MS: AtomicU64 = AtomicU64::new(0);
/// The monitor is asleep until the next frame.
static MONITOR_ASLEEP: AtomicBool = AtomicBool::new(false);
static WAKE_MONITOR: Mutex<bool> = Mutex::new(false);
static WAKE_MONITOR_CV: parking_lot::Condvar = parking_lot::Condvar::new();

fn interface_idle(now_ms: u64, last_frame_ms: u64) -> bool {
    now_ms.saturating_sub(last_frame_ms) > IDLE_AFTER.as_millis() as u64
}

/// Called by a renderer when a frame was presented, while the monitor runs: wakes the monitor if it
/// sleeps. A few atomic operations per frame.
pub(crate) fn note_frame_presented() {
    LAST_FRAME_MS.store(now_ms(), Ordering::SeqCst);
    if MONITOR_ASLEEP.load(Ordering::SeqCst) {
        wake_monitor();
    }
}

fn wake_monitor() {
    *WAKE_MONITOR.lock() = true;
    WAKE_MONITOR_CV.notify_all();
}

/// Sleeps until a frame is presented (or something asks for the monitor), when the interface is
/// idle. Returns whether it slept.
fn sleep_while_idle() -> bool {
    sleep_until_woken(|| interface_idle(now_ms(), LAST_FRAME_MS.load(Ordering::SeqCst)))
}

fn sleep_until_woken(is_idle: impl Fn() -> bool) -> bool {
    let mut woken = WAKE_MONITOR.lock();
    MONITOR_ASLEEP.store(true, Ordering::SeqCst);
    // (a frame that came between the look and here has not seen the flag: look again)
    let idle = is_idle();
    if idle && !*woken {
        WAKE_MONITOR_CV.wait_while(&mut woken, |woken| !*woken);
    }
    *woken = false;
    MONITOR_ASLEEP.store(false, Ordering::SeqCst);
    idle
}

fn monitor_wanted() -> bool {
    mode() == RendererMode::Auto && AUTO_POLICY.load(Ordering::Relaxed)
}

/// A running monitor, perhaps asleep, looks again at what is wanted.
fn poke_monitor() {
    if MONITOR_RUNNING.load(Ordering::Acquire) {
        wake_monitor();
    }
}

/// The monitor thread ends: a poke that came for it is of no use to the next one.
fn retire_monitor() {
    MONITOR_RUNNING.store(false, Ordering::Release);
    *WAKE_MONITOR.lock() = false;
}

/// Starts the load monitor when the mode is `Auto` and the application asked for the policy.
fn start_monitor() {
    if !monitor_wanted() {
        return;
    }
    if MONITOR_RUNNING.swap(true, Ordering::AcqRel) {
        return;
    }
    // (it has not seen a frame yet: it is not idle)
    LAST_FRAME_MS.store(now_ms(), Ordering::SeqCst);
    let started = std::thread::Builder::new()
        .name("RendererMonitor".into())
        .spawn(monitor_main);
    if let Err(err) = started {
        MONITOR_RUNNING.store(false, Ordering::Release);
        log::error!("could not start the renderer monitor: {err}");
    }
}

fn monitor_main() {
    let mut gpu_counter = GpuCounter::open();
    if gpu_counter.is_none() {
        log::warn!("the GPU utilization counter is not available; only frame times are used");
    }
    let mut cpu = CpuSampler::new();
    // (the monitor starts because of trouble: the dwell time since a move is long over, and the
    // first move is not to wait another 5 s)
    let now = Instant::now();
    let mut policy = Policy::new(
        PolicyConfig::default(),
        now.checked_sub(PolicyConfig::default().min_dwell)
            .unwrap_or(now),
    );
    loop {
        std::thread::sleep(TICK);
        if !monitor_wanted() {
            retire_monitor();
            return;
        }
        if interface_idle(now_ms(), LAST_FRAME_MS.load(Ordering::SeqCst)) {
            if devices_in_use() == 1 {
                // Nothing is drawn and the card draws it: nothing to watch. The counters are let
                // go; the first slow frames after this start the monitor again.
                retire_monitor();
                return;
            }
            sleep_while_idle();
            // What was seen before the sleep says nothing about now.
            policy.forget_samples();
            continue;
        }
        if monitor_may_end(
            devices_in_use() == 1,
            LAST_TROUBLE_MS.load(Ordering::Relaxed),
            now_ms(),
        ) {
            retire_monitor();
            return;
        }
        let now = Instant::now();
        let gpu = gpu_counter.as_mut().and_then(GpuCounter::sample);
        let cpu_percent = cpu.sample();
        let current = match devices_in_use() {
            1 => RendererBackend::Gpu,
            2 => RendererBackend::Cpu,
            _ => continue,
        };
        // A move is still under way: the devices in use are not what is wanted yet.
        if (current == RendererBackend::Cpu) != wanted_software() {
            continue;
        }
        if HARDWARE_UNAVAILABLE.load(Ordering::Relaxed) {
            continue;
        }
        let slow = if now_ms().saturating_sub(LAST_SLOW_AT_MS.load(Ordering::Relaxed)) < 2000 {
            SLOW_FRAMES.load(Ordering::Relaxed)
        } else {
            0
        };
        if let Some(target) = policy.evaluate(now, current, gpu, cpu_percent, slow) {
            log::info!(
                "renderer switch: {} -> {} (gpu {:?}%, cpu {:?}%, slow frames {slow})",
                current.label(),
                target.label(),
                gpu.map(f32::round),
                cpu_percent.map(f32::round)
            );
            policy.note_switch(now);
            LAST_TROUBLE_MS.store(now_ms(), Ordering::Relaxed);
            AUTO_SOFTWARE.store(target == RendererBackend::Cpu, Ordering::Relaxed);
            notify();
        }
    }
}

struct CpuSampler {
    prev: Option<(u64, u64, u64)>,
}

impl CpuSampler {
    fn new() -> Self {
        Self { prev: Self::read() }
    }

    fn read() -> Option<(u64, u64, u64)> {
        let (mut idle, mut kernel, mut user) = (
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
        );
        unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.ok()?;
        let ticks = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
        Some((ticks(idle), ticks(kernel), ticks(user)))
    }

    fn sample(&mut self) -> Option<f32> {
        let cur = Self::read()?;
        let prev = self.prev.replace(cur)?;
        let idle = cur.0.wrapping_sub(prev.0);
        // (the kernel's time includes the idle time)
        let total = cur.1.wrapping_sub(prev.1) + cur.2.wrapping_sub(prev.2);
        if total == 0 {
            return None;
        }
        Some((100.0 * (1.0 - idle as f64 / total as f64)).clamp(0.0, 100.0) as f32)
    }
}

/// `\GPU Engine(*engtype_3D)\Utilization Percentage` through PDH.
struct GpuCounter {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
    buf: Vec<u64>,
    own_pid: u32,
}

// SAFETY: the PDH handles are opaque and used from the monitor thread only.
unsafe impl Send for GpuCounter {}

impl GpuCounter {
    fn open() -> Option<Self> {
        unsafe {
            let mut query = PDH_HQUERY::default();
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 {
                return None;
            }
            let mut counter = PDH_HCOUNTER::default();
            let path = w!("\\GPU Engine(*engtype_3D)\\Utilization Percentage");
            if PdhAddEnglishCounterW(query, path, 0, &mut counter) != 0 {
                PdhCloseQuery(query);
                return None;
            }
            // The first collection only sets the baseline.
            PdhCollectQueryData(query);
            Some(Self {
                query,
                counter,
                buf: Vec::new(),
                own_pid: std::process::id(),
            })
        }
    }

    /// The utilization of the busiest 3D engine: instances of one engine are added up and capped at
    /// 100, this process's own use is left out, and the highest of all engines and adapters counts.
    fn sample(&mut self) -> Option<f32> {
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return None;
            }
            let (mut size, mut count) = (0u32, 0u32);
            let status = PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut size,
                &mut count,
                None,
            );
            if status != PDH_MORE_DATA || size == 0 {
                return None;
            }
            self.buf.resize((size as usize).div_ceil(8) + 1, 0);
            let items = self.buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
            let status = PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut size,
                &mut count,
                Some(items),
            );
            if status != 0 {
                return None;
            }
            let items = std::slice::from_raw_parts(items, count as usize);
            let own_prefix = format!("pid_{}_", self.own_pid);
            let mut engines: Vec<(String, f64)> = Vec::new();
            for item in items {
                if item.FmtValue.CStatus != 0 {
                    continue;
                }
                let Ok(name) = item.szName.to_string() else {
                    continue;
                };
                if name.starts_with(&own_prefix) {
                    continue;
                }
                // "pid_123_luid_0x.._0x.._phys_0_eng_0_engtype_3D" -> the engine "luid_..._eng_0"
                let key = name.split_once("luid_").map_or(name.as_str(), |(_, r)| r);
                let key = key.split("_engtype_").next().unwrap_or(key).to_owned();
                let value = item.FmtValue.Anonymous.doubleValue;
                match engines.iter_mut().find(|(k, _)| *k == key) {
                    Some((_, sum)) => *sum += value,
                    None => engines.push((key, value)),
                }
            }
            Some(
                engines
                    .iter()
                    .map(|(_, v)| v.min(100.0))
                    .fold(0.0f64, f64::max) as f32,
            )
        }
    }
}

impl Drop for GpuCounter {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.query) };
    }
}

/// The statics above are shared by every test of this process: a test that sets or reads them holds
/// this for its whole length.
#[cfg(test)]
pub(crate) static TEST_STATE: Mutex<()> = Mutex::new(());

/// Sets a mode for a test and puts `Auto` back when the test ends, also when it fails.
#[cfg(test)]
pub(crate) struct TestMode;

#[cfg(test)]
impl TestMode {
    pub(crate) fn set(mode: RendererMode) -> Self {
        set_mode(mode);
        Self
    }
}

#[cfg(test)]
impl Drop for TestMode {
    fn drop(&mut self) {
        set_mode(RendererMode::Auto);
        set_software_rendering(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(base: Instant, secs: f64) -> Instant {
        base + Duration::from_secs_f64(secs)
    }

    #[test]
    fn switches_to_warp_after_sustained_gpu_load_only() {
        let base = Instant::now();
        let mut p = Policy::new(PolicyConfig::default(), base);
        // Within the dwell time nothing happens.
        assert_eq!(
            p.evaluate(
                t(base, 1.0),
                RendererBackend::Gpu,
                Some(10.0),
                Some(20.0),
                0
            ),
            None
        );
        // The card is busy from 6.0 s; 1.5 s later we switch.
        assert_eq!(
            p.evaluate(
                t(base, 6.0),
                RendererBackend::Gpu,
                Some(99.0),
                Some(20.0),
                0
            ),
            None
        );
        assert_eq!(
            p.evaluate(
                t(base, 7.0),
                RendererBackend::Gpu,
                Some(99.0),
                Some(20.0),
                0
            ),
            None
        );
        assert_eq!(
            p.evaluate(
                t(base, 7.6),
                RendererBackend::Gpu,
                Some(99.0),
                Some(20.0),
                0
            ),
            Some(RendererBackend::Cpu)
        );
    }

    #[test]
    fn stays_on_gpu_when_cpu_is_busy_too() {
        let base = Instant::now();
        let mut p = Policy::new(PolicyConfig::default(), base);
        for i in 0..40 {
            let r = p.evaluate(
                t(base, 6.0 + i as f64 * 0.5),
                RendererBackend::Gpu,
                Some(99.0),
                Some(95.0),
                0,
            );
            assert_eq!(r, None);
        }
    }

    #[test]
    fn switches_back_after_gpu_is_free_for_three_seconds() {
        let base = Instant::now();
        let mut p = Policy::new(PolicyConfig::default(), base);
        assert_eq!(
            p.evaluate(
                t(base, 6.0),
                RendererBackend::Cpu,
                Some(30.0),
                Some(40.0),
                0
            ),
            None
        );
        assert_eq!(
            p.evaluate(
                t(base, 8.9),
                RendererBackend::Cpu,
                Some(30.0),
                Some(40.0),
                0
            ),
            None
        );
        assert_eq!(
            p.evaluate(
                t(base, 9.1),
                RendererBackend::Cpu,
                Some(30.0),
                Some(40.0),
                0
            ),
            Some(RendererBackend::Gpu)
        );
    }

    #[test]
    fn slow_frames_trigger_and_dwell_prevents_flapping() {
        let base = Instant::now();
        let mut p = Policy::new(PolicyConfig::default(), base);
        assert_eq!(
            p.evaluate(
                t(base, 6.0),
                RendererBackend::Gpu,
                Some(10.0),
                Some(30.0),
                3
            ),
            Some(RendererBackend::Cpu)
        );
        p.note_switch(t(base, 6.0));
        // Right after a switch even strong signals are ignored for 5 s.
        assert_eq!(
            p.evaluate(t(base, 8.0), RendererBackend::Cpu, Some(0.0), Some(0.0), 0),
            None
        );
        assert_eq!(
            p.evaluate(t(base, 10.9), RendererBackend::Cpu, Some(0.0), Some(0.0), 0),
            None
        );
    }

    #[test]
    fn the_interface_is_idle_after_a_few_seconds_without_a_frame() {
        assert!(!interface_idle(10_000, 9_000));
        assert!(!interface_idle(10_000, 7_000));
        assert!(interface_idle(10_001, 7_000));
        // (a clock that reads earlier than the last frame is not idle)
        assert!(!interface_idle(5, 10));
    }

    #[test]
    fn the_monitor_sleeps_until_a_frame_is_presented() {
        let _state = TEST_STATE.lock();
        let began = Instant::now();
        let waker = std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(80));
            note_frame_presented();
        });
        assert!(sleep_until_woken(|| true));
        let slept = began.elapsed();
        waker.join().unwrap();
        assert!(
            slept >= Duration::from_millis(60),
            "woke too early: {slept:?}"
        );
        assert!(slept < Duration::from_secs(5), "woke too late: {slept:?}");
        assert!(!MONITOR_ASLEEP.load(Ordering::SeqCst));
        // A frame that is already there: no sleep at all.
        let began = Instant::now();
        assert!(!sleep_until_woken(|| false));
        assert!(began.elapsed() < Duration::from_millis(50));
    }

    #[test]
    fn samples_from_before_a_sleep_are_not_built_on() {
        let base = Instant::now();
        let mut p = Policy::new(PolicyConfig::default(), base);
        // The card is free from 6 s on...
        assert_eq!(
            p.evaluate(
                t(base, 6.0),
                RendererBackend::Cpu,
                Some(10.0),
                Some(10.0),
                0
            ),
            None
        );
        // ...the monitor sleeps, and wakes a minute later: the card was free for 3 s on the
        // first sample only if the old sample is counted.
        p.forget_samples();
        assert_eq!(
            p.evaluate(
                t(base, 66.0),
                RendererBackend::Cpu,
                Some(10.0),
                Some(10.0),
                0
            ),
            None
        );
        assert_eq!(
            p.evaluate(
                t(base, 69.1),
                RendererBackend::Cpu,
                Some(10.0),
                Some(10.0),
                0
            ),
            Some(RendererBackend::Gpu)
        );
    }

    #[test]
    fn what_is_wanted_follows_the_mode() {
        let _state = TEST_STATE.lock();
        let _restore = TestMode::set(RendererMode::Auto);
        set_software_rendering(false);
        set_mode(RendererMode::Auto);
        assert!(!wanted_software());
        set_software_rendering(true);
        assert!(wanted_software());
        set_mode(RendererMode::Gpu);
        assert!(!wanted_software());
        set_mode(RendererMode::Cpu);
        assert!(wanted_software());
        set_mode(RendererMode::Auto);
        set_software_rendering(false);
        assert!(!wanted_software());
        // No monitor thread unless the policy was asked for.
        assert!(!monitor_running());
    }

    #[test]
    fn slow_frames_make_a_streak_only_when_they_are_close() {
        assert_eq!(next_slow_count(0, 0, 10_000), 1);
        assert_eq!(next_slow_count(1, 10_000, 10_100), 2);
        assert_eq!(next_slow_count(2, 10_100, 10_200), 3);
        // (the last slow frame was long ago: the streak starts again)
        assert_eq!(next_slow_count(2, 10_000, 12_001), 1);
        assert_eq!(next_slow_count(2, 10_000, 12_000), 3);
    }

    #[test]
    fn the_monitor_is_needed_for_trouble_only() {
        // a calm interface on the card: never
        assert!(!monitor_needed(0, 0, 100_000, false));
        assert!(!monitor_needed(2, 0, 100_000, false));
        // three slow frames in a row
        assert!(monitor_needed(3, 0, 100_000, false));
        // on WARP: not at the first frames (the fast start), after a while yes
        assert!(!monitor_needed(0, 99_900, 100_000, false));
        assert!(monitor_needed(0, 98_400, 100_000, false));
        // with no card to go back to there is nothing to watch
        assert!(!monitor_needed(5, 98_000, 100_000, true));
    }

    #[test]
    fn the_monitor_ends_only_on_the_card_after_a_calm_minute() {
        assert!(!monitor_may_end(true, 100_000, 130_000));
        assert!(monitor_may_end(true, 100_000, 160_000));
        assert!(!monitor_may_end(false, 100_000, 400_000));
    }

    #[test]
    fn a_calm_program_never_starts_the_monitor_and_trouble_does() {
        let _state = TEST_STATE.lock();
        let _restore = TestMode::set(RendererMode::Auto);
        set_mode(RendererMode::Auto);
        set_auto_policy(true);
        assert!(watching_frames());
        for _ in 0..200 {
            record_frame(Duration::from_millis(8));
        }
        assert!(!monitor_running(), "a thread was started for nothing");
        // two slow frames and a fast one: no streak
        record_frame(Duration::from_millis(80));
        record_frame(Duration::from_millis(80));
        record_frame(Duration::from_millis(8));
        record_frame(Duration::from_millis(80));
        assert!(!monitor_running());
        for _ in 0..3 {
            record_frame(Duration::from_millis(80));
        }
        assert!(monitor_running(), "slow frames did not start the monitor");
        // turning the policy off ends it
        set_auto_policy(false);
        assert!(!watching_frames());
        let until = Instant::now() + Duration::from_secs(10);
        while monitor_running() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!monitor_running(), "the monitor did not end");
        forget_frames();
    }

    #[test]
    fn the_loads_are_sampled_only_while_they_are_watched() {
        let _state = TEST_STATE.lock();
        note_frame_time(Duration::from_micros(2500));
        let idle = load_snapshot();
        assert_eq!(idle.last_frame_ms, 2.5);
        assert_eq!(
            idle.cpu_percent, None,
            "the load was read with nobody watching"
        );
        assert!(!LOAD_THREAD_RUNNING.load(Ordering::Acquire));
        watch_load(true);
        let until = Instant::now() + Duration::from_secs(10);
        while load_snapshot().cpu_percent.is_none() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        let cpu = load_snapshot()
            .cpu_percent
            .expect("no CPU load while watching");
        assert!((0.0..=100.0).contains(&cpu));
        watch_load(false);
        let until = Instant::now() + Duration::from_secs(10);
        while LOAD_THREAD_RUNNING.load(Ordering::Acquire) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            !LOAD_THREAD_RUNNING.load(Ordering::Acquire),
            "the load watch did not end"
        );
        assert_eq!(load_snapshot().cpu_percent, None);
        assert_eq!(load_snapshot().gpu_percent, None);
    }
}
