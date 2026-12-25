//! Starting Task Manager from the dock on Linux: stage 1 keeps the pure StartGate (the shared UI starts it once) and returns a
//! placeholder command; the real system monitor launcher arrives with the desktop integration.

use std::path::{Path, PathBuf};

use super::model::Launch;

/// What is started: Task Manager's usual program name.
pub const PROGRAM: &str = "taskmgr.exe";

/// The system folder: `/usr/bin` on Linux in stage 1.
pub fn system_dir() -> PathBuf {
    PathBuf::from("/usr/bin")
}

/// The command for Task Manager in `system_dir`.
pub fn launch_in(system_dir: &Path) -> Launch {
    Launch::Exe { path: system_dir.join(PROGRAM), args: String::new() }
}

/// [`launch_in`] of the default system folder.
pub fn launch() -> Launch {
    launch_in(&system_dir())
}

/// Whether a failed start only means that the user declined a prompt. Never on Linux in stage 1.
pub fn was_cancelled(_e: &anyhow::Error) -> bool {
    false
}

/// How long a start may hold the gate before it is taken as lost.
pub const MAX_BUSY_MS: u64 = 300_000;
/// How long after a start returned that another right click is still not a new start.
pub const COOLDOWN_MS: u64 = 2_000;

/// Lets one start through at a time and not again for a moment after. Times are milliseconds on one clock of the caller's choosing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StartGate {
    busy_since: Option<u64>,
    quiet_until: u64,
}

impl StartGate {
    /// A gate that is open (const, so it can sit in a `static`).
    pub const fn new() -> StartGate {
        StartGate { busy_since: None, quiet_until: 0 }
    }

    /// A right click at `now`: true when Task Manager is to be started (the gate is closed behind it until [`StartGate::finished`]).
    pub fn begin(&mut self, now: u64) -> bool {
        if let Some(since) = self.busy_since
            && now.saturating_sub(since) < MAX_BUSY_MS
        {
            return false;
        }
        if now < self.quiet_until {
            return false;
        }
        self.busy_since = Some(now);
        true
    }

    /// The start call came back (well or badly) at `now`: the gate stays shut for the cooldown, then opens.
    pub fn finished(&mut self, now: u64) {
        self.busy_since = None;
        self.quiet_until = now + COOLDOWN_MS;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn after_it_started_the_gate_stays_shut_for_the_cooldown_and_then_opens() {
        let mut g = StartGate::default();
        assert!(g.begin(0));
        g.finished(300);
        assert!(!g.begin(301), "the window has not appeared yet");
        assert!(!g.begin(300 + COOLDOWN_MS - 1));
        assert!(g.begin(300 + COOLDOWN_MS), "a later right click starts it again (or brings the open one forward)");
    }

    #[test]
    fn a_start_that_never_came_back_does_not_shut_the_door_for_good() {
        let mut g = StartGate::default();
        assert!(g.begin(0));
        assert!(!g.begin(MAX_BUSY_MS - 1));
        assert!(g.begin(MAX_BUSY_MS));
    }

    #[test]
    fn a_start_waiting_for_the_user_at_an_elevation_prompt_keeps_the_door_shut() {
        let mut g = StartGate::default();
        assert!(g.begin(0));
        assert!(!g.begin(60_000));
        assert!(!g.begin(120_000));
        g.finished(125_000);
        assert!(!g.begin(125_001));
        assert!(g.begin(125_000 + COOLDOWN_MS));
    }

    #[test]
    fn a_failed_start_also_waits_out_the_cooldown() {
        let mut g = StartGate::default();
        assert!(g.begin(10));
        g.finished(20);
        assert!(!g.begin(21));
        assert!(g.begin(20 + COOLDOWN_MS));
    }
}
