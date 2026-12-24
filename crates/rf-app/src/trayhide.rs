//! Hiding a window in the notification area by right-clicking its Minimize button (issue 3840), rustyfiles' side: starts the
//! helper `rustyfiles.exe --tray-hide` (`rf_win::trayhide`, which watches the mouse and puts the windows away) while the switch
//! `minimize_to_tray` is on, tells it the menu's words, and starts it again if it dies.
//!
//! WHICH PROCESS. One helper for the session, started by the process that is there the longest, the same owner rule as the
//! pointer effect's helper (`cursor_blur::owner`): the Dock's process while the Dock's switch is on (the shell host always);
//! with the Dock off, the file manager's first process.
//!
//! THE PIPE. The helper's stdin is ours: one JSON line of the tray menu's two words each time they change, and closing it ends
//! the helper (so it never outlives this process); the helper itself shows every window it hid again as it ends. When the helper
//! ends for any reason (a crash, a kill), the windows it hid are brought back from the state file it kept
//! (`rf_win::trayhide::restore_left`) before it is started again after 1 s, 5 s and 30 s; a fourth death leaves the switch without
//! effect until the next start of rustyfiles.
//!
//! Nothing here runs on the interface thread: `sync` only hands the wish to the supervisor's thread.

use std::io::Write;
use std::process::ChildStdin;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use rf_win::trayhide::Labels;

use crate::settings::Settings;
use crate::t;

pub use rf_win::trayhide::ARG;

pub fn is_arg(first: Option<&str>) -> bool {
    first == Some(ARG)
}

/// Runs the helper; the exit code of the process.
pub fn run() -> i32 {
    rf_win::trayhide::helper_main()
}

/// The words of the tray icon's menu in the interface's language.
pub fn labels() -> Labels {
    Labels { restore: t!("Geri yükle").into(), close: t!("Kapat").into() }
}

/// Whether the helper should run: the switch is on and this process is the one that owns it.
pub fn wanted(s: &Settings, owner: bool) -> bool {
    s.minimize_to_tray && owner
}

/// Settings changed (or were loaded): the helper runs with these settings exactly while the switch is on and this process owns it.
pub fn sync(s: &Settings) {
    let want = wanted(s, crate::cursor_blur::owner(s)).then(labels);
    // (called at every settings change, most of them about something else)
    static LAST: Mutex<Option<Labels>> = Mutex::new(None);
    {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if *last == want {
            return;
        }
        *last = want.clone();
    }
    static TX: OnceLock<Sender<Cmd>> = OnceLock::new();
    let tx = TX.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel();
        let back = tx.clone();
        let _ = std::thread::Builder::new().name("rf-tray-hide".into()).spawn(move || supervise(rx, back));
        tx
    });
    let _ = tx.send(Cmd::Want(want));
}

enum Cmd {
    /// The helper should run with these menu words, or not at all.
    Want(Option<Labels>),
    /// Helper number `.0` ended.
    Ended(u64),
}

/// How long after a death the helper is started again: 1 s, 5 s, 30 s, then never again this session (a helper that keeps dying
/// is broken on this machine; starting it forever would only burn the CPU).
#[derive(Default)]
struct Backoff {
    crashes: usize,
}

impl Backoff {
    const DELAYS: [Duration; 3] = [Duration::from_secs(1), Duration::from_secs(5), Duration::from_secs(30)];

    /// One more death: when to try again, `None` for never.
    fn crashed(&mut self) -> Option<Duration> {
        let d = Self::DELAYS.get(self.crashes).copied();
        self.crashes += 1;
        d
    }
}

struct Running {
    id: u64,
    stdin: ChildStdin,
}

fn supervise(rx: Receiver<Cmd>, tx: Sender<Cmd>) {
    let mut want: Option<Labels> = None;
    let mut running: Option<Running> = None;
    let mut next_id = 0u64;
    let mut backoff = Backoff::default();
    let mut retry_at: Option<Instant> = None;
    loop {
        let cmd = match retry_at {
            Some(at) => match rx.recv_timeout(at.saturating_duration_since(Instant::now())) {
                Ok(c) => Some(c),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            },
            None => match rx.recv() {
                Ok(c) => Some(c),
                Err(_) => return,
            },
        };
        match cmd {
            Some(Cmd::Want(w)) => {
                want = w;
                match (want.as_ref(), running.as_mut()) {
                    // off: closing its input ends the helper (its end is not counted as a crash: it is no longer the running one);
                    // turning the switch back on is a fresh start, with the delays again
                    (None, _) => {
                        running = None;
                        retry_at = None;
                        backoff = Backoff::default();
                    }
                    // (a write that fails means the helper is gone; its end comes as `Ended`)
                    (Some(l), Some(r)) => {
                        let _ = writeln!(r.stdin, "{}", l.line()).and_then(|_| r.stdin.flush());
                    }
                    (Some(_), None) => {}
                }
            }
            Some(Cmd::Ended(id)) => {
                if running.as_ref().is_some_and(|r| r.id == id) {
                    running = None;
                    if want.is_some() {
                        match backoff.crashed() {
                            Some(d) => {
                                log::warn!("tray hide: the helper ended; starting it again in {} s", d.as_secs());
                                retry_at = Some(Instant::now() + d);
                            }
                            None => log::warn!("tray hide: the helper keeps ending; it stays off until rustyfiles starts again"),
                        }
                    }
                }
                continue;
            }
            // the wait after a death is over
            None => retry_at = None,
        }
        if let Some(l) = want.as_ref()
            && running.is_none()
            && retry_at.is_none()
            && backoff.crashes <= Backoff::DELAYS.len()
        {
            next_id += 1;
            match start(next_id, l, tx.clone()) {
                Ok(r) => running = Some(r),
                Err(e) => {
                    log::warn!("tray hide: the helper could not start: {e}");
                    if let Some(d) = backoff.crashed() {
                        retry_at = Some(Instant::now() + d);
                    }
                }
            }
        }
    }
}

/// Starts the helper with the menu words as its first line; a thread of its own waits for its end.
fn start(id: u64, l: &Labels, tx: Sender<Cmd>) -> std::io::Result<Running> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut child = Command::new(std::env::current_exe()?)
        .arg(ARG)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()?;
    let Some(mut stdin) = child.stdin.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(std::io::Error::other("no pipe"));
    };
    let _ = writeln!(stdin, "{}", l.line()).and_then(|_| stdin.flush());
    std::thread::Builder::new().name("rf-tray-hide-wait".into()).spawn(move || {
        let _ = child.wait();
        // However it ended (killed, crashed, closed), the user's windows must not stay hidden with no icon to find them by: the
        // helper's state file says which were hidden and the owner shows them again (the helper's own ending left it empty).
        let back = rf_win::trayhide::restore_left();
        if back > 0 {
            log::warn!("tray hide: the helper ended with {back} window(s) hidden; brought them back");
        }
        let _ = tx.send(Cmd::Ended(id));
    })?;
    Ok(Running { id, stdin })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Off until asked for, and only the process that owns the helper acts on the switch.
    #[test]
    fn the_switch_is_off_by_default_and_needs_both_the_setting_and_its_owner() {
        let mut s = Settings::default();
        assert!(!s.minimize_to_tray);
        assert!(!wanted(&s, true));
        s.minimize_to_tray = true;
        assert!(wanted(&s, true));
        assert!(!wanted(&s, false), "the other process of the pair does nothing");
    }

    /// The two menu words are never empty, in either language the app speaks.
    #[test]
    fn the_menu_words_are_always_there() {
        let l = labels();
        assert!(!l.restore.trim().is_empty());
        assert!(!l.close.trim().is_empty());
        assert_eq!(Labels::parse(&l.line(), Labels::default()), l);
    }
}
