//! Peek from the dock's hover preview (issue 1957): resting the pointer on a window's card shows that window where it is, at its full
//! size, and turns the other windows into glass, as resting on a thumbnail of Windows' taskbar does. Leaving the cards brings them back.
//! It is only a look: the window is not activated and the program the user types in keeps the keyboard. A click on the card still
//! brings the window forward, as before.
//!
//! Windows has no documented call for it. The taskbar uses an export of `dwmapi.dll` that has no name, only the number 113
//! (`DwmpActivateLivePreview` in Microsoft's symbols), present since Windows 7. Window Walker (Microsoft's, now in PowerToys) and other
//! docks call it with five arguments: on or off, the window to show, the window to keep above it, what started it (3: the taskbar's
//! thumbnails) and a rectangle (none). A missing export is no error: the cards are only marked, as before.
//!
//! ONLY WITH THE `dwmapi.dll` IT WAS CHECKED ON ([`CHECKED_DWMAPI`]). The export is undocumented and called by its number, so a
//! Windows that changed what it takes could take the dock down with the call. The guard is the file's own version, not the Windows
//! build: the export lives in that file, and 24H2 (26100), 25H2 (26200) and 26H2 (26300) are one release switched on by enablement
//! packages that share it (10.0.26100.x). Checked with a real pointer on Windows 11 26H2 build 26300.10251, whose `dwmapi.dll` is
//! 10.0.26100.10068. With any other version nothing is called and the cards are only marked, as before.
//!
//! THE TIMING is [`Machine`] (pure, tested): a peek starts after the pointer has rested on one card for [`DELAY_MS`]; once one is on,
//! moving to another card shows that window at once, and leaving the cards ends it after [`LINGER_MS`] (the pointer crosses the gaps
//! between cards, and the toolkit may report the old card's leave after the new one's enter).
//!
//! THE CALLS go to DWM, another process, and wait for its answer, so they are made on a thread of their own and never on the
//! interface's; one thread, so that a start and the end after it reach DWM in that order.

use std::sync::OnceLock;
use std::sync::mpsc::{Sender, channel};

/// How long the pointer rests on a card before its window is shown, ms. The taskbar waits about as long; shorter, the windows flashed
/// while the pointer only crossed the cards.
pub const DELAY_MS: u64 = 500;

/// How long a peek stays after the pointer left the cards, ms: long enough to cross from one card to the next.
pub const LINGER_MS: u64 = 150;

/// What to do with the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Show this window (others glass).
    Show(isize),
    /// Bring the screen back.
    End,
    Nothing,
}

/// When a peek starts, moves and ends. Times are ms on the caller's clock.
#[derive(Debug, Default)]
pub struct Machine {
    /// The window of the card under the pointer, and since when.
    under: Option<(isize, u64)>,
    /// The window being shown.
    shown: Option<isize>,
    /// When the pointer left the cards while a window was shown.
    left_at: Option<u64>,
}

impl Machine {
    pub fn new() -> Machine {
        Machine::default()
    }

    /// The pointer came onto the card of `hwnd`.
    pub fn enter(&mut self, now: u64, hwnd: isize) -> Act {
        if self.under.map(|u| u.0) != Some(hwnd) {
            self.under = Some((hwnd, now));
        }
        self.left_at = None;
        match self.shown {
            // (one is shown already: the next card's window comes at once, as on the taskbar)
            Some(s) if s != hwnd => {
                self.shown = Some(hwnd);
                Act::Show(hwnd)
            }
            _ => Act::Nothing,
        }
    }

    /// The pointer left the card of `hwnd`. A leave of a card the pointer is no longer on (reported after the next card's enter) is
    /// nothing.
    pub fn leave(&mut self, now: u64, hwnd: isize) -> Act {
        if self.under.map(|u| u.0) == Some(hwnd) {
            self.under = None;
            if self.shown.is_some() {
                self.left_at = Some(now);
            }
        }
        Act::Nothing
    }

    /// The pointer is on none of the cards, as read from the screen: the toolkit sends no leave for a pointer that goes out of the
    /// window between two of its moves, and the peek must not stay up until the preview closes.
    pub fn off_cards(&mut self, now: u64) -> Act {
        match self.under {
            Some((h, _)) => self.leave(now, h),
            None => Act::Nothing,
        }
    }

    /// Time passed: what is due now.
    pub fn tick(&mut self, now: u64) -> Act {
        if let (Some((h, since)), None) = (self.under, self.shown)
            && now >= since + DELAY_MS
        {
            self.shown = Some(h);
            return Act::Show(h);
        }
        if let (None, Some(left)) = (self.under, self.left_at)
            && now >= left + LINGER_MS
        {
            return self.stop();
        }
        Act::Nothing
    }

    /// The preview closes, its cards change or one is clicked: the screen comes back now.
    pub fn stop(&mut self) -> Act {
        self.under = None;
        self.left_at = None;
        if self.shown.take().is_some() { Act::End } else { Act::Nothing }
    }

    /// When [`Machine::tick`] has something to do next, if ever.
    pub fn deadline(&self) -> Option<u64> {
        match (self.under, self.shown, self.left_at) {
            (Some((_, since)), None, _) => Some(since + DELAY_MS),
            (None, Some(_), Some(left)) => Some(left + LINGER_MS),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------- DWM

/// `DwmpActivateLivePreview(on, window to show, window kept above it, trigger, final rectangle)`.
type ActivateLivePreview = unsafe extern "system" fn(i32, isize, isize, u32, *const core::ffi::c_void) -> i32;

/// What started the peek: the taskbar's thumbnails ("Superbar"). Ending it is given 4 (Alt+Tab), as Window Walker does.
const TRIGGER_THUMBNAILS: u32 = 3;
const TRIGGER_END: u32 = 4;

/// The `dwmapi.dll` versions peek is called with: the ones it was checked on (see the top of this file), as major, minor and build.
/// The fourth part is left out: it is the monthly update's number, which changes every month without changing what the export takes.
/// Add a version only after trying it with a real pointer.
pub const CHECKED_DWMAPI: &[[u16; 3]] = &[[10, 0, 26100]];

/// Whether peek may be called with the `dwmapi.dll` of file version `version` ("10.0.26100.10068"; `None`, unreadable: never). Pure.
pub fn checked_dwmapi(version: Option<&str>) -> bool {
    let Some(version) = version else { return false };
    let mut parts = version.split('.').map(|p| p.trim().parse::<u16>().ok());
    let (Some(Some(major)), Some(Some(minor)), Some(Some(build))) = (parts.next(), parts.next(), parts.next()) else { return false };
    CHECKED_DWMAPI.contains(&[major, minor, build])
}

/// The export, looked up once. `None`: this Windows has none, or its `dwmapi.dll` is not a version it was checked on.
fn export() -> Option<ActivateLivePreview> {
    static F: OnceLock<usize> = OnceLock::new();
    let f = *F.get_or_init(|| unsafe {
        // the file the name below loads: dwmapi.dll is a known DLL, always the one in the system folder
        let version = crate::pe::info(&super::taskmgr::system_dir().join("dwmapi.dll")).and_then(|i| i.version);
        if !checked_dwmapi(version.as_deref()) {
            log::info!("dock: peek is off with dwmapi.dll {version:?} (checked on {CHECKED_DWMAPI:?})");
            return 0;
        }
        use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
        use windows::core::{PCSTR, w};
        let Ok(dwm) = LoadLibraryW(w!("dwmapi.dll")) else { return 0 };
        // (an export without a name is asked for by its number in the low word of the name pointer)
        GetProcAddress(dwm, PCSTR(113usize as *const u8)).map_or(0, |p| p as usize)
    });
    if f == 0 {
        return None;
    }
    Some(unsafe { std::mem::transmute::<usize, ActivateLivePreview>(f) })
}

/// The thread that talks to DWM, started at the first peek.
fn worker() -> Option<&'static Sender<(Act, isize)>> {
    static TX: OnceLock<Option<Sender<(Act, isize)>>> = OnceLock::new();
    TX.get_or_init(|| {
        let f = export()?;
        let (tx, rx) = channel::<(Act, isize)>();
        let spawned = std::thread::Builder::new().name("dock-peek".into()).spawn(move || {
            let mut on = false;
            for (act, keep_above) in rx {
                let hr = unsafe {
                    match act {
                        Act::Show(h) => {
                            on = true;
                            f(1, h, keep_above, TRIGGER_THUMBNAILS, std::ptr::null())
                        }
                        // (nothing shown: DWM is not asked)
                        Act::End if on => {
                            on = false;
                            f(0, 0, 0, TRIGGER_END, std::ptr::null())
                        }
                        _ => 0,
                    }
                };
                if hr < 0 {
                    log::debug!("dock: peek {act:?} answered {hr:#x}");
                }
            }
        });
        if let Err(e) = spawned {
            log::warn!("dock: no thread for peek: {e}");
            return None;
        }
        Some(tx)
    })
    .as_ref()
}

/// Whether this Windows can peek.
pub fn available() -> bool {
    export().is_some()
}

/// Carries out what the machine answered. `keep_above` is the window that stays over the peek (the preview). Returns at once.
pub fn apply(act: Act, keep_above: isize) {
    if act == Act::Nothing {
        return;
    }
    let Some(tx) = worker() else { return };
    let _ = tx.send((act, keep_above));
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: isize = 0x10;
    const B: isize = 0x20;

    #[test]
    fn a_window_is_shown_only_after_the_pointer_rests_on_its_card() {
        let mut m = Machine::new();
        assert_eq!(m.enter(0, A), Act::Nothing);
        assert_eq!(m.deadline(), Some(DELAY_MS));
        assert_eq!(m.tick(DELAY_MS - 1), Act::Nothing);
        assert_eq!(m.tick(DELAY_MS), Act::Show(A));
        assert_eq!(m.deadline(), None, "nothing more to wait for while it rests");
        assert_eq!(m.tick(DELAY_MS * 3), Act::Nothing, "shown once, not again");
    }

    #[test]
    fn crossing_a_card_shows_nothing() {
        let mut m = Machine::new();
        m.enter(0, A);
        m.leave(200, A);
        assert_eq!(m.deadline(), None);
        assert_eq!(m.tick(1000), Act::Nothing);
    }

    #[test]
    fn the_next_card_is_shown_at_once_once_a_peek_is_on() {
        let mut m = Machine::new();
        m.enter(0, A);
        m.tick(DELAY_MS);
        assert_eq!(m.leave(600, A), Act::Nothing);
        assert_eq!(m.enter(620, B), Act::Show(B));
        // (the toolkit's leave of the old card, after the new one's enter, changes nothing)
        assert_eq!(m.leave(621, A), Act::Nothing);
        assert_eq!(m.deadline(), None);
        assert_eq!(m.tick(5000), Act::Nothing, "B stays while the pointer is on it");
    }

    #[test]
    fn leaving_the_cards_ends_the_peek_after_a_moment() {
        let mut m = Machine::new();
        m.enter(0, A);
        m.tick(DELAY_MS);
        m.leave(700, A);
        assert_eq!(m.deadline(), Some(700 + LINGER_MS));
        assert_eq!(m.tick(700 + LINGER_MS - 1), Act::Nothing);
        assert_eq!(m.tick(700 + LINGER_MS), Act::End);
        assert_eq!(m.deadline(), None);
        // a new rest waits again
        m.enter(2000, A);
        assert_eq!(m.tick(2000 + DELAY_MS - 1), Act::Nothing);
        assert_eq!(m.tick(2000 + DELAY_MS), Act::Show(A));
    }

    #[test]
    fn coming_back_within_the_moment_keeps_the_same_window() {
        let mut m = Machine::new();
        m.enter(0, A);
        m.tick(DELAY_MS);
        m.leave(700, A);
        assert_eq!(m.enter(760, A), Act::Nothing, "already shown");
        assert_eq!(m.tick(700 + LINGER_MS + 10), Act::Nothing, "the end was called off");
    }

    #[test]
    fn a_pointer_read_off_the_cards_counts_as_leaving_them() {
        let mut m = Machine::new();
        assert_eq!(m.off_cards(0), Act::Nothing, "nothing under it: nothing");
        m.enter(0, A);
        m.tick(DELAY_MS);
        m.off_cards(800);
        assert_eq!(m.tick(800 + LINGER_MS), Act::End);
        // read off the cards while only resting: no peek comes later
        m.enter(2000, B);
        m.off_cards(2100);
        assert_eq!(m.tick(2000 + DELAY_MS), Act::Nothing);
    }

    #[test]
    fn peek_is_called_only_with_the_dwmapi_it_was_checked_on() {
        assert!(checked_dwmapi(Some("10.0.26100.10068")), "tried with a real pointer");
        assert!(checked_dwmapi(Some("10.0.26100.1")), "another monthly update of the same file");
        assert!(!checked_dwmapi(Some("10.0.26101.1")), "a newer file waits until it is tried");
        assert!(!checked_dwmapi(Some("10.0.22621.4111")), "Windows 11 23H2's file was not checked");
        assert!(!checked_dwmapi(Some("10.0.19041.5000")), "Windows 10's file was not checked");
        assert!(!checked_dwmapi(Some("10.0")), "a version cut short never");
        assert!(!checked_dwmapi(Some("ten")), "a version that is not numbers never");
        assert!(!checked_dwmapi(None), "an unreadable version never");
    }

    #[test]
    fn stopping_ends_a_peek_and_nothing_else() {
        let mut m = Machine::new();
        m.enter(0, A);
        assert_eq!(m.stop(), Act::Nothing, "nothing was shown yet");
        assert_eq!(m.tick(DELAY_MS), Act::Nothing, "and nothing comes later");
        m.enter(1000, A);
        m.tick(1000 + DELAY_MS);
        assert_eq!(m.stop(), Act::End);
        assert_eq!(m.stop(), Act::Nothing);
    }
}
