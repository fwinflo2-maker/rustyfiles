//! HyperGlass behind the notch: the same glass as the dock's islands (`rf-glass`), in place of Windows' own blur, which is a flat colour
//! while "Transparency effects" are off.
//!
//! The engine draws the glass as a rectangle inside the notch's window, beneath the compositor's visuals. Those move by themselves
//! (`island.rs`), so a thread here moves the rectangle along the same spring, once per screen refresh while it moves, and is idle
//! otherwise but for a look at the engine's state every two seconds.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use rf_glass::{GlassOptions, GlassState};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::events::WM_APP_GLASS;

/// Left, top, width, height, corner radius (px, in the window).
pub type Shape = [f32; 5];

enum Cmd {
    Go(Shape, bool),
    /// Light words on it, so the dark tint.
    Dark(bool),
    /// Whether the glass is wanted: not for a solid theme.
    On(bool),
}

/// Dropping it takes the glass off.
pub struct Hyper {
    /// None only while it is dropped: the thread ends as this goes.
    tx: Option<Sender<Cmd>>,
    thread: Option<JoinHandle<()>>,
}

/// What the engine needs to let go of a window's swap chain and of the screen's capture after it was told to. It doesn't say when it
/// has; it takes a few milliseconds.
pub const LET_GO: Duration = Duration::from_millis(150);

impl Drop for Hyper {
    fn drop(&mut self) {
        self.tx = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// How often the engine is asked whether the glass is there: soon after a start, seldom later.
const LOOK_SOON: Duration = Duration::from_millis(50);
const LOOK: Duration = Duration::from_secs(2);
/// A failed glass is tried again after this, and this often.
const AGAIN: Duration = Duration::from_secs(10);
const TRIES: u32 = 6;

impl Hyper {
    pub fn new(hwnd: isize, damping: f32, period_s: f32) -> Hyper {
        let (tx, rx) = channel();
        let spawned = std::thread::Builder::new().name("notch-glass".into()).spawn(move || Mover::new(hwnd, damping, period_s).run(&rx));
        let thread = spawned.inspect_err(|e| crate::log::debug(&format!("glass thread failed: {e}"))).ok();
        Hyper { tx: Some(tx), thread }
    }

    fn send(&self, c: Cmd) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(c);
        }
    }

    pub fn go(&self, to: Shape, animate: bool) {
        self.send(Cmd::Go(to, animate));
    }

    pub fn dark(&self, dark: bool) {
        self.send(Cmd::Dark(dark));
    }

    pub fn on(&self, on: bool) {
        self.send(Cmd::On(on));
    }
}

/// One value on its way along a damped spring, as Windows' own spring animations go.
#[derive(Clone, Copy, Default)]
struct Spring {
    at: f32,
    speed: f32,
    to: f32,
}

impl Spring {
    fn step(&mut self, dt: f32, damping: f32, omega: f32) {
        // Small steps: one per refresh would be too coarse for a spring this quick.
        const SUB: f32 = 0.001;
        let mut left = dt;
        while left > 0.0 {
            let h = left.min(SUB);
            self.speed += (omega * omega * (self.to - self.at) - 2.0 * damping * omega * self.speed) * h;
            self.at += self.speed * h;
            left -= h;
        }
        if (self.to - self.at).abs() < 0.2 && self.speed.abs() < 20.0 {
            (self.at, self.speed) = (self.to, 0.0);
        }
    }

    fn rests(&self) -> bool {
        self.at == self.to && self.speed == 0.0
    }
}

struct Mover {
    hwnd: isize,
    damping: f32,
    omega: f32,
    springs: [Spring; 5],
    dark: bool,
    on: bool,
    attached: bool,
    /// What the window was last told: the glass is there.
    told: bool,
    failed: Option<Instant>,
    tries: u32,
}

impl Mover {
    fn new(hwnd: isize, damping: f32, period_s: f32) -> Mover {
        Mover { hwnd, damping, omega: std::f32::consts::TAU / period_s, springs: Default::default(), dark: true, on: false, attached: false, told: false, failed: None, tries: 0 }
    }

    fn run(mut self, rx: &Receiver<Cmd>) {
        loop {
            let cmd = if self.moves() {
                // Waits for the next refresh.
                let _ = unsafe { DwmFlush() };
                rx.try_recv().map_err(|e| match e {
                    std::sync::mpsc::TryRecvError::Empty => RecvTimeoutError::Timeout,
                    std::sync::mpsc::TryRecvError::Disconnected => RecvTimeoutError::Disconnected,
                })
            } else {
                rx.recv_timeout(if self.on && self.attached && !self.told { LOOK_SOON } else { LOOK })
            };
            match cmd {
                Ok(c) => {
                    self.take(c);
                    while let Ok(c) = rx.try_recv() {
                        self.take(c);
                    }
                    self.send();
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            if self.moves() {
                self.glide();
            }
            self.look();
        }
        rf_glass::detach(self.hwnd);
    }

    fn moves(&self) -> bool {
        self.on && self.attached && !self.springs.iter().all(Spring::rests)
    }

    fn take(&mut self, c: Cmd) {
        match c {
            Cmd::Go(to, animate) => {
                for (s, to) in self.springs.iter_mut().zip(to) {
                    s.to = to;
                    // Unseen glass has nowhere to come from.
                    if !animate || !self.attached {
                        (s.at, s.speed) = (to, 0.0);
                    }
                }
            }
            Cmd::Dark(d) => self.dark = d,
            Cmd::On(on) => {
                self.on = on;
                self.tries = 0;
                self.failed = None;
            }
        }
    }

    fn glide(&mut self) {
        // One refresh at 60 to 240 Hz; what a slow frame misses, the next ones make up.
        thread_local!(static LAST: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) });
        let now = Instant::now();
        let dt = LAST.replace(Some(now)).map_or(1.0 / 60.0, |l| now.duration_since(l).as_secs_f32()).min(1.0 / 30.0);
        for s in &mut self.springs {
            s.step(dt, self.damping, self.omega);
        }
        self.send();
        if self.springs.iter().all(Spring::rests) {
            LAST.set(None);
        }
    }

    fn options(&self) -> GlassOptions {
        let [x, y, w, h, r] = self.springs.map(|s| s.at);
        // A thin line is too low for its radius.
        let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
        GlassOptions { dark: self.dark, radius_px: Some(r), cut_corners: true, shape: Some([x, y, w.max(0.0), h.max(0.0)]), shadow: None }
    }

    fn send(&mut self) {
        if !self.on {
            if self.attached {
                rf_glass::detach(self.hwnd);
                self.attached = false;
            }
        } else if self.attached {
            rf_glass::set_options(self.hwnd, self.options());
        } else if self.failed.is_none() && self.springs[2].to > 0.0 {
            self.attached = rf_glass::attach_with(self.hwnd, self.options());
            if !self.attached {
                self.give_up();
            }
        }
    }

    fn give_up(&mut self) {
        rf_glass::detach(self.hwnd);
        self.attached = false;
        self.failed = Some(Instant::now());
        self.tries += 1;
    }

    /// Tells the window when the glass came or went, and tries a failed one again.
    fn look(&mut self) {
        if self.attached && matches!(rf_glass::state(self.hwnd), GlassState::Failed(_)) {
            self.give_up();
        }
        if self.failed.is_some_and(|t| t.elapsed() >= AGAIN) && self.tries < TRIES {
            self.failed = None;
            self.send();
        }
        let there = self.on && self.attached && rf_glass::state(self.hwnd) == GlassState::Running;
        if there != self.told {
            self.told = there;
            let _ = unsafe { PostMessageW(Some(HWND(self.hwnd as *mut _)), WM_APP_GLASS, WPARAM(there as usize), LPARAM(0)) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spring_arrives_and_rests_there() {
        let mut s = Spring { at: 200.0, speed: 0.0, to: 560.0 };
        let mut frames = 0;
        while !s.rests() {
            s.step(1.0 / 60.0, 0.82, std::f32::consts::TAU / 0.045);
            frames += 1;
            assert!(s.at < 580.0 && frames < 60, "{} after {frames}", s.at);
        }
        assert_eq!(s.at, 560.0);
    }

    #[test]
    fn the_glass_of_a_thin_line_has_no_larger_radius_than_fits() {
        let mut m = Mover::new(0, 0.82, 0.045);
        m.take(Cmd::Go([10.0, -3.0, 120.0, 9.0, 17.0], true));
        let o = m.options();
        assert_eq!(o.shape, Some([10.0, -3.0, 120.0, 9.0]), "nothing to glide from before it is seen");
        assert_eq!(o.radius_px, Some(4.5));
    }
}
