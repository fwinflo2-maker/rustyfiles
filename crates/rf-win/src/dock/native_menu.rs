//! Windows prepares Start on the primary taskbar before it takes focus. Place its
//! paired surfaces while hidden so neither animation flashes on the other screen.
use super::layout::Rect;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Target {
    pub screen: Rect,
    /// Reserved thickness of the visible Dock, in physical pixels.
    pub band: i32,
}

fn offset(host: Rect, panel: Rect, target: Target) -> Option<(i32, i32)> {
    let screen = target.screen;
    // The full-width host and the smaller search panel share a baseline.
    // Leave unfamiliar shell layouts alone, including full-screen Start.
    if panel.width() <= 0 || panel.height() <= 0 || panel.width() >= host.width()
        || panel.left < host.left || panel.right > host.right || panel.top < host.top
        || panel.bottom != host.bottom || panel.width() > screen.width()
        || panel.height() > screen.height() || target.band <= 0 {
        return None;
    }
    let left = screen.left + (screen.width() - panel.width()) / 2;
    let bottom = (screen.bottom - target.band).max(screen.top + panel.height());
    Some((left - panel.left, bottom - panel.bottom))
}

fn owner(h: HWND, expected: &str) -> bool {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)); }
    crate::tasklist::exe_of(pid).is_some_and(|p| p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(expected)))
}

fn bounds(h: HWND) -> Option<Rect> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(h, &mut r) }.ok()?;
    Some(Rect::new(r.left, r.top, r.right, r.bottom))
}

fn place(h: HWND, x: i32, y: i32) -> bool {
    unsafe { SetWindowPos(h, None, x, y, 0, 0, SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSIZE) }.is_ok()
}

const START: &str = "StartMenuExperienceHost.exe";
const SEARCH: &str = "SearchHost.exe";

struct Layer {
    handle: isize,
    original: Rect,
    owner: &'static str,
}

fn pair() -> Option<[Layer; 2]> {
    let mut after = None;
    let (mut host, mut search) = (None, None);
    for _ in 0..64 {
        let Ok(h) = (unsafe { FindWindowExW(None, after, w!("Windows.UI.Core.CoreWindow"), None) }) else { break };
        after = Some(h);
        if !unsafe { IsWindowVisible(h) }.as_bool() { continue; }
        let Some(original) = bounds(h) else { continue };
        if original.width() < 300 || original.height() < 300 { continue; }
        let layer = |owner| Layer { handle: h.0 as isize, original, owner };
        if owner(h, START) && original.left == 0 && original.top == 0
            && original.width() == unsafe { GetSystemMetrics(SM_CXSCREEN) } {
            host = Some(layer(START));
        } else if owner(h, SEARCH) {
            search = Some(layer(SEARCH));
        }
    }
    Some([host?, search?])
}

#[derive(Default)]
pub struct Watch {
    target: Option<Target>,
    moved: Vec<(Layer, i32, i32)>,
    open: bool,
    closed: Option<Instant>,
    retry: Option<Instant>,
}

impl Watch {
    fn restore(&mut self) {
        for (layer, x, y) in self.moved.drain(..) {
            let h = HWND(layer.handle as _);
            if bounds(h).is_some_and(|r| r.left == x && r.top == y) && owner(h, layer.owner) {
                place(h, layer.original.left, layer.original.top);
            }
        }
        self.target = None;
    }

    fn align(&mut self, target: Target) -> bool {
        let Some([host, panel]) = pair() else { return false };
        let Some((dx, dy)) = offset(host.original, panel.original, target) else { return false };
        for layer in [host, panel] {
            let (x, y) = (layer.original.left + dx, layer.original.top + dy);
            if !place(HWND(layer.handle as _), x, y) {
                self.restore();
                return false;
            }
            self.moved.push((layer, x, y));
        }
        self.target = Some(target);
        true
    }

    /// Only dispatch work for a transition, a lost window or a pending retry.
    pub fn needs_update(&self, pointer: Option<Target>) -> bool {
        let fg = unsafe { GetForegroundWindow() };
        let open = self.moved.iter().any(|(l, _, _)| l.handle == fg.0 as isize);
        if open != self.open { return true; }
        if open || self.closed.is_some_and(|t| t.elapsed() < Duration::from_millis(350)) { return false; }
        if self.retry.is_some_and(|t| Instant::now() < t) { return false; }
        self.target != pointer || self.moved.iter().any(|(l, _, _)| !unsafe { IsWindow(Some(HWND(l.handle as _))) }.as_bool())
    }

    /// Called off the UI thread. Keep the target when the pointer leaves the
    /// monitor during use, including the end of the closing animation.
    pub fn update(&mut self, pointer: Option<Target>) -> Option<Rect> {
        let fg = unsafe { GetForegroundWindow() };
        let now = Instant::now();
        let open = self.moved.iter().any(|(l, _, _)| l.handle == fg.0 as isize);
        if self.open && !open { self.closed = Some(now); }
        self.open = open;
        if open { return self.target.map(|t| t.screen); }
        if self.closed.is_some_and(|t| t.elapsed() < Duration::from_millis(350)) { return None; }
        if self.target == pointer && self.moved.iter().all(|(l, _, _)| unsafe { IsWindow(Some(HWND(l.handle as _))) }.as_bool()) {
            return None;
        }
        self.restore();
        if let Some(target) = pointer && self.retry.is_none_or(|t| now >= t) {
            self.retry = (!self.align(target)).then_some(now + Duration::from_secs(2));
        }
        None
    }
}

impl Drop for Watch {
    fn drop(&mut self) { self.restore(); }
}

#[cfg(test)]
mod tests {
    use super::*;
    const HOST: Rect = Rect::new(0, 0, 2560, 1392);
    const PANEL: Rect = Rect::new(851, 502, 1709, 1392);

    #[test]
    fn follows_the_reserved_band_on_each_display() {
        for band in [48, 64, 72, 96, 144] {
            for screen in [Rect::new(0, 0, 2560, 1440), Rect::new(2560, 0, 4480, 1080), Rect::new(-1920, -180, 0, 900)] {
                let (dx, dy) = offset(HOST, PANEL, Target { screen, band }).unwrap();
                assert_eq!(PANEL.left + dx, screen.left + (screen.width() - PANEL.width()) / 2);
                assert_eq!(HOST.bottom + dy, screen.bottom - band);
                assert_eq!(PANEL.bottom + dy, HOST.bottom + dy);
            }
        }
    }

    #[test]
    fn avoids_clipping_the_top_and_skips_unrelated_windows() {
        let mut t = Target { screen: Rect::new(0, -920, 1600, 0), band: 100 };
        assert_eq!(PANEL.top + offset(HOST, PANEL, t).unwrap().1, -920);
        assert!(offset(HOST, HOST, t).is_none());
        t.screen = Rect::new(0, 0, 1280, 720);
        assert!(offset(HOST, PANEL, t).is_none());
    }
}
