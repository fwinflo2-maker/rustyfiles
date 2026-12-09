//! The display clock: one tick per compositor refresh while a flight is running.
//!
//! Ported from MacDock `Vsync.cs` (originally `mac-dock/Anim.cs`, lines 30-244) on the experiment branch. The driver waits on
//! `DCompositionWaitForCompositorClock` (a tick at the display's composition rate), with `DwmFlush` as the fallback and a
//! short sleep when DWM is off. The per-monitor D3DKMT vblank wait in MacDock is deliberately left out: it made the user's
//! monitor glitch while scrolling, and MacDock had already turned it off (`UseVblankWait = false`).
//!
//! The tick is sent to the flight engine through a channel: the UI thread never waits for a frame and the engine owns all of
//! the animation state.

use std::mem::size_of;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use windows::Win32::Graphics::DirectComposition::DCompositionWaitForCompositorClock;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::{DEVMODEW, ENUM_CURRENT_SETTINGS, ENUM_DISPLAY_SETTINGS_MODE, EnumDisplaySettingsW};
use windows::Win32::Media::timeBeginPeriod;
use windows::core::PCWSTR;

/// The primary monitor's refresh interval in seconds, from the display settings (MacDock `DisplayDt`).
///
/// The current mode is read first, then every mode of the same resolution is walked for the fastest rate the monitor offers,
/// which is MacDock's rule. 60 Hz when the settings cannot be read. The measured ticks refine this at run time.
pub fn display_dt() -> f64 {
    static DT: OnceLock<f64> = OnceLock::new();
    *DT.get_or_init(|| {
        let mut current = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
        if !unsafe { EnumDisplaySettingsW(PCWSTR::null(), ENUM_CURRENT_SETTINGS, &mut current) }.as_bool() {
            return 1.0 / 60.0;
        }
        let (width, height) = (current.dmPelsWidth, current.dmPelsHeight);
        let mut hz = current.dmDisplayFrequency.max(2);
        let mut mode = 0u32;
        loop {
            let mut dev = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
            if !unsafe { EnumDisplaySettingsW(PCWSTR::null(), ENUM_DISPLAY_SETTINGS_MODE(mode), &mut dev) }.as_bool() {
                break;
            }
            if dev.dmPelsWidth == width && dev.dmPelsHeight == height && dev.dmDisplayFrequency > hz {
                hz = dev.dmDisplayFrequency;
            }
            mode += 1;
            if mode > 10_000 {
                break;
            }
        }
        if hz > 1 { 1.0 / hz as f64 } else { 1.0 / 60.0 }
    })
}

/// One flight's clock: an atomic active flag and a worker that sends a tick per refresh.
pub struct Vsync {
    state: Arc<State>,
    dt: Arc<AtomicU32>,
    thread: Option<JoinHandle<()>>,
    /// The carried-over error of [`Vsync::frame`].
    lag: f64,
}

struct State {
    active: Mutex<bool>,
    wakes: Condvar,
    closing: Mutex<bool>,
}

impl Vsync {
    /// Starts the driver. Ticks are sent to `ticks` (a full channel drops the tick: a slow engine must not queue frames).
    pub fn start(ticks: Sender<()>) -> Vsync {
        let state = Arc::new(State { active: Mutex::new(false), wakes: Condvar::new(), closing: Mutex::new(false) });
        let dt = Arc::new(AtomicU32::new((display_dt() as f32).to_bits()));
        let worker_state = state.clone();
        let worker_dt = dt.clone();
        let thread = match thread::Builder::new().name("rf-genie-vsync".into()).spawn(move || run(worker_state, worker_dt, ticks)) {
            Ok(thread) => Some(thread),
            Err(e) => {
                log::warn!("genie: the vsync thread did not start: {e}");
                None
            }
        };
        Vsync { state, dt, thread, lag: 0.0 }
    }

    /// Starts sending ticks (MacDock `Wake`).
    pub fn wake(&self) {
        *self.state.active.lock().unwrap_or_else(|p| p.into_inner()) = true;
        self.state.wakes.notify_all();
    }

    /// Stops sending ticks until the next [`Vsync::wake`] (MacDock `Sleep`).
    pub fn sleep(&self) {
        *self.state.active.lock().unwrap_or_else(|p| p.into_inner()) = false;
    }

    /// The smoothed refresh interval in seconds.
    pub fn dt(&self) -> f64 {
        f32::from_bits(self.dt.load(Ordering::Relaxed)) as f64
    }

    /// The time to advance by for a measured frame gap (MacDock `Frame`): about one refresh, with the difference carried over
    /// so motion runs at real time whatever rate the frames arrive at.
    pub fn frame(&mut self, real: f64) -> f64 {
        let step = self.dt();
        if real >= step * 1.6 {
            self.lag = 0.0;
            return real;
        }
        self.lag += real - step;
        let used = (step + self.lag * 0.25).max(0.0);
        self.lag -= used - step;
        used
    }

    /// Stops the worker (MacDock `Dispose`).
    pub fn stop(&mut self) {
        *self.state.closing.lock().unwrap_or_else(|p| p.into_inner()) = true;
        self.state.wakes.notify_all();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Vsync {
    fn drop(&mut self) {
        self.stop();
    }
}

fn active(state: &State) -> bool {
    *state.active.lock().unwrap_or_else(|p| p.into_inner())
}

fn run(state: Arc<State>, dt: Arc<AtomicU32>, ticks: Sender<()>) {
    unsafe {
        timeBeginPeriod(1);
    }
    let mut wait = Wait::new();
    let mut previous: Option<Instant> = None;
    loop {
        {
            let mut on = state.active.lock().unwrap_or_else(|p| p.into_inner());
            while !*on && !*state.closing.lock().unwrap_or_else(|p| p.into_inner()) {
                let (guard, _) = state.wakes.wait_timeout(on, Duration::from_millis(250)).unwrap_or_else(|p| p.into_inner());
                on = guard;
            }
            if *state.closing.lock().unwrap_or_else(|p| p.into_inner()) {
                return;
            }
        }
        wait.frame();
        let now = Instant::now();
        if let Some(before) = previous {
            let gap = now.duration_since(before).as_secs_f64();
            // A gap near one refresh is the display's rate; a stall or a wake from idle is not.
            if gap > 1.0 / 300.0 && gap < 1.0 / 30.0 {
                let old = f32::from_bits(dt.load(Ordering::Relaxed)) as f64;
                dt.store(((old * 0.85 + gap * 0.15) as f32).to_bits(), Ordering::Relaxed);
            }
        }
        previous = Some(now);
        if !active(&state) {
            continue;
        }
        // (a full channel means the engine has not stepped yet: this frame is dropped, not queued)
        let _ = ticks.try_send(());
    }
}

/// The compositor tick, with MacDock's cooldown when it does not tick (DWM off, a remote session).
struct Wait {
    misses: u32,
    retry_at: Instant,
}

impl Wait {
    fn new() -> Wait {
        Wait { misses: 0, retry_at: Instant::now() }
    }

    fn frame(&mut self) {
        if Instant::now() >= self.retry_at {
            // DCompositionWaitForCompositorClock returns 0 when it saw a tick; a timeout or an error is a miss.
            if unsafe { DCompositionWaitForCompositorClock(None, 25) } == 0 {
                self.misses = 0;
                return;
            }
            self.misses += 1;
            if self.misses >= 4 {
                self.misses = 0;
                self.retry_at = Instant::now() + Duration::from_secs(10);
            } else {
                return;
            }
        }
        if unsafe { DwmFlush() }.is_err() {
            thread::sleep(Duration::from_millis(4)); // DWM off: about 250 Hz polling
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Vsync;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::{Arc, Condvar, Mutex};

    fn driver(dt: f64) -> Vsync {
        Vsync {
            state: Arc::new(super::State { active: Mutex::new(false), wakes: Condvar::new(), closing: Mutex::new(false) }),
            dt: Arc::new(AtomicU32::new((dt as f32).to_bits())),
            thread: None,
            lag: 0.0,
        }
    }

    #[test]
    fn a_frame_near_one_refresh_is_evened_out_and_the_difference_is_carried() {
        let mut vsync = driver(1.0 / 60.0);
        let step = vsync.dt();
        assert!((vsync.frame(step) - step).abs() < 1e-9);
        let late = step * 1.2;
        let used = vsync.frame(late);
        assert!(used > step && used < late, "used {used}, step {step}, real {late}");
        let early = step * 0.8;
        let used = vsync.frame(early);
        assert!(used < step && used > early, "the carried error is still being paid back");
        assert!((vsync.frame(step * 2.0) - step * 2.0).abs() < 1e-9, "a stall is the clock, not a step");
    }

    #[test]
    fn the_dt_is_the_initial_refresh_until_the_worker_measures_one() {
        let vsync = driver(1.0 / 144.0);
        assert!((vsync.dt() - 1.0 / 144.0).abs() < 1e-6);
        vsync.dt.store((1.0f32 / 60.0).to_bits(), Ordering::Relaxed);
        assert!((vsync.dt() - 1.0 / 60.0).abs() < 1e-6);
    }
}
