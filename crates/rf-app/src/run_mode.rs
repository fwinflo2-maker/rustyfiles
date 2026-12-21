//! "How rustyfiles runs": one choice at the top of Settings › General that sets the switches people kept asking about together
//! (Discord and GitHub, December 2026: "the Windows key opens Windows' Start", "am I in shell mode?", "Win+E opens Explorer"). The
//! switches stay where they are, for fine control; the card says "Custom" when they do not match a mode.
//!
//! The four modes are the four set-ups people really use:
//! * beside Explorer: an app, nothing of Windows is changed;
//! * instead of Explorer: folders and Win+E open in rustyfiles (default file manager, Explorer's folder windows caught), and it starts
//!   with Windows and waits in the background so Win+E is caught at once;
//! * instead of Explorer with the Dock: and the Dock, Start and desktop in place of Windows' taskbar, Explorer still underneath;
//! * the Windows shell (experimental): Explorer does not start from the next sign-in.
//!
//! Left out on purpose: rustyfiles in other programs' Open / Save dialogs (it runs inside those programs and has its own risks,
//! issue 1162), and the parts' own troubleshooting values. This file is the pure rules; the card is in `settings_view`.

/// What is on now, as the card reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Facts {
    pub default_fm: bool,
    pub catch_explorer: bool,
    pub background: bool,
    pub start_with_windows: bool,
    pub dock: bool,
    /// The shell switch (the Winlogon value naming our guard): `None` where there is no guard (a portable or Store copy).
    pub shell: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Beside,
    Instead,
    WithDock,
    Shell,
}

impl Mode {
    pub const ALL: [Mode; 4] = [Mode::Beside, Mode::Instead, Mode::WithDock, Mode::Shell];
}

/// The mode the switches make, or `None` ("Custom") when they make none. Starting with Windows is not looked at: it is set when a
/// mode is chosen but turning it off later does not make a different set-up.
pub fn mode_of(f: &Facts) -> Option<Mode> {
    let shell = f.shell.unwrap_or(false);
    match (f.default_fm, f.catch_explorer, f.background, f.dock, shell) {
        (false, false, _, false, false) => Some(Mode::Beside),
        (true, true, true, false, false) => Some(Mode::Instead),
        (true, true, true, true, false) => Some(Mode::WithDock),
        (true, _, _, true, true) => Some(Mode::Shell),
        _ => None,
    }
}

/// What choosing a mode changes: `None` leaves a switch as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Plan {
    pub default_fm: Option<bool>,
    pub catch_explorer: Option<bool>,
    pub background: Option<bool>,
    pub start_with_windows: Option<bool>,
    pub dock: Option<bool>,
    pub shell: Option<bool>,
    /// The Dock was to go off but stays on: this sign-in has rustyfiles as the shell, and without the Dock there would be no taskbar
    /// at all until the next sign-in. The card says so.
    pub dock_kept_for_now: bool,
}

/// What choosing `to` changes, from what is on now. `running_as_shell`: this sign-in has no Explorer (rustyfiles is the shell now,
/// whatever the switch says for the next one).
pub fn plan(to: Mode, now: &Facts, running_as_shell: bool) -> Plan {
    let mut p = Plan::default();
    let set = |slot: &mut Option<bool>, current: bool, want: bool| {
        if current != want {
            *slot = Some(want);
        }
    };
    let leaving_replacement = now.default_fm || now.catch_explorer || now.dock || now.shell == Some(true);
    let (fm, catch, bg, start, dock, shell) = match to {
        Mode::Beside => (
            false,
            false,
            leaving_replacement.then_some(false),
            leaving_replacement.then_some(false),
            false,
            false,
        ),
        Mode::Instead => (true, true, Some(true), Some(true), false, false),
        Mode::WithDock => (true, true, Some(true), Some(true), true, false),
        Mode::Shell => (true, true, Some(true), None, true, true),
    };
    // (Linux: a start at sign-in opens a window there, as there is no tray icon to start beside yet, which no mode asks for; the
    // switch is left to the user)
    let start = start.filter(|_| !cfg!(target_os = "linux"));
    set(&mut p.default_fm, now.default_fm, fm);
    set(&mut p.catch_explorer, now.catch_explorer, catch);
    if let Some(bg) = bg {
        set(&mut p.background, now.background, bg);
    }
    if let Some(start) = start {
        set(&mut p.start_with_windows, now.start_with_windows, start);
    }
    if !dock && now.dock && running_as_shell {
        p.dock_kept_for_now = true;
    } else {
        set(&mut p.dock, now.dock, dock);
    }
    if let Some(on) = now.shell {
        set(&mut p.shell, on, shell);
    }
    p
}

/// The facts of the plain settings (the rest live in Windows' registry and are read by the card).
pub fn facts(s: &crate::settings::Settings, default_fm: bool, start_with_windows: bool, shell: Option<bool>) -> Facts {
    Facts { default_fm, catch_explorer: s.catch_explorer_windows, background: s.run_in_background, start_with_windows, dock: s.dock_enabled, shell }
}

/// The plain settings of a plan put into `s` (only after the system/registry operations succeed).
pub fn apply_settings(s: &mut crate::settings::Settings, plan: &Plan) {
    if let Some(v) = plan.catch_explorer {
        s.catch_explorer_windows = v;
    }
    if let Some(v) = plan.background {
        s.run_in_background = v;
    }
    if let Some(v) = plan.dock {
        s.dock_enabled = v;
    }
}

/// System/registry operations performed as part of a run-mode transition, injectable for unit testing.
pub trait SystemOps {
    fn set_shell(&mut self, on: bool) -> Result<(), String>;
    fn set_default_fm(&mut self, on: bool) -> Result<(), String>;
    fn set_start_with_windows(&mut self, on: bool) -> Result<(), String>;
}

/// Outcome of executing the system/registry steps of a [`Plan`] transactionally.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransitionResult {
    /// Every planned system step succeeded and was verified.
    Applied,
    /// A step failed, and every earlier step in this transaction was rolled back cleanly.
    RolledBack { step: &'static str, error: String },
    /// A step failed, AND rolling back one or more earlier steps also failed.
    RollbackFailed { step: &'static str, error: String, rollback_errors: Vec<String> },
}

#[derive(Clone, Copy)]
enum DoneStep {
    Shell(bool),
    DefaultFm(bool),
    StartWithWindows(bool),
}

/// Executes the system steps of `plan` in order (`shell` -> `default_fm` -> `start_with_windows`).
/// Stops immediately on the first failure and rolls back all completed steps in reverse order.
pub fn execute_system_plan(plan: &Plan, ops: &mut impl SystemOps) -> TransitionResult {
    let mut completed: Vec<DoneStep> = Vec::new();
    let steps: [Option<DoneStep>; 3] = [
        plan.shell.map(DoneStep::Shell),
        plan.default_fm.map(DoneStep::DefaultFm),
        plan.start_with_windows.map(DoneStep::StartWithWindows),
    ];
    for step in steps.into_iter().flatten() {
        let (name, res) = match step {
            DoneStep::Shell(on) => ("Windows shell", ops.set_shell(on)),
            DoneStep::DefaultFm(on) => ("Default file manager", ops.set_default_fm(on)),
            DoneStep::StartWithWindows(on) => ("Start with Windows", ops.set_start_with_windows(on)),
        };
        match res {
            Ok(()) => completed.push(step),
            Err(error) => {
                let mut rollback_errors = Vec::new();
                for prev in completed.into_iter().rev() {
                    let (rname, rres) = match prev {
                        DoneStep::Shell(on) => ("Windows shell", ops.set_shell(!on)),
                        DoneStep::DefaultFm(on) => ("Default file manager", ops.set_default_fm(!on)),
                        DoneStep::StartWithWindows(on) => ("Start with Windows", ops.set_start_with_windows(!on)),
                    };
                    if let Err(re) = rres {
                        rollback_errors.push(format!("{rname}: {re}"));
                    }
                }
                return if rollback_errors.is_empty() {
                    TransitionResult::RolledBack { step: name, error }
                } else {
                    TransitionResult::RollbackFailed { step: name, error, rollback_errors }
                };
            }
        }
    }
    TransitionResult::Applied
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(default_fm: bool, catch_explorer: bool, background: bool, dock: bool, shell: bool) -> Facts {
        Facts { default_fm, catch_explorer, background, start_with_windows: false, dock, shell: Some(shell) }
    }

    #[test]
    fn the_switches_make_one_mode_or_custom() {
        assert_eq!(mode_of(&Facts::default()), Some(Mode::Beside));
        // (Linux: no mode turns the start at sign-in on, since it opens a window there)
        assert_eq!(plan(Mode::Instead, &Facts::default(), false).start_with_windows, (!cfg!(target_os = "linux")).then_some(true));
        assert_eq!(mode_of(&facts(false, false, true, false, false)), Some(Mode::Beside), "running in the background alone is still beside");
        assert_eq!(mode_of(&facts(true, true, true, false, false)), Some(Mode::Instead));
        assert_eq!(mode_of(&facts(true, true, true, true, false)), Some(Mode::WithDock));
        assert_eq!(mode_of(&facts(true, true, true, true, true)), Some(Mode::Shell));
        // the Dock beside Explorer without the file manager, the default file manager alone: neither is one of the modes
        assert_eq!(mode_of(&facts(false, false, false, true, false)), None);
        assert_eq!(mode_of(&facts(true, false, false, false, false)), None);
        // no guard (portable): the shell is read as off
        assert_eq!(mode_of(&Facts { shell: None, ..facts(true, true, true, true, false) }), Some(Mode::WithDock));
    }

    #[test]
    fn choosing_a_mode_makes_the_switches_read_as_that_mode() {
        let starts = [Facts::default(), facts(false, false, false, false, false), facts(true, true, true, true, true), facts(false, false, false, true, false), facts(true, false, true, false, false)];
        for now in starts {
            // (the shell is offered only where there is a guard: `shell: None` has no switch to set)
            for to in Mode::ALL.into_iter().filter(|m| *m != Mode::Shell || now.shell.is_some()) {
                let p = plan(to, &now, false);
                let after = Facts {
                    default_fm: p.default_fm.unwrap_or(now.default_fm),
                    catch_explorer: p.catch_explorer.unwrap_or(now.catch_explorer),
                    background: p.background.unwrap_or(now.background),
                    start_with_windows: p.start_with_windows.unwrap_or(now.start_with_windows),
                    dock: p.dock.unwrap_or(now.dock),
                    shell: p.shell.or(now.shell),
                };
                assert_eq!(mode_of(&after), Some(to), "from {now:?} to {to:?}");
            }
        }
    }

    #[test]
    fn a_mode_changes_only_what_differs() {
        let now = facts(true, true, true, false, false);
        assert_eq!(plan(Mode::Instead, &Facts { start_with_windows: true, ..now }, false), Plan::default());
        let p = plan(Mode::WithDock, &now, false);
        // (on Linux the sign-in start is not part of a mode: `plan` leaves it to its own switch)
        assert_eq!(p, Plan { dock: Some(true), start_with_windows: (!cfg!(target_os = "linux")).then_some(true), ..Plan::default() });
        // leaving a replacement mode back to Beside also turns off background and start-with-windows
        let p = plan(Mode::Beside, &Facts { start_with_windows: true, ..now }, false);
        assert_eq!(p.background, Some(false));
        assert_eq!(p.start_with_windows, (!cfg!(target_os = "linux")).then_some(false));
        // already in Beside: choosing Beside leaves background and start alone
        let already_beside = Facts { background: true, start_with_windows: true, ..Facts::default() };
        assert_eq!(plan(Mode::Beside, &already_beside, false), Plan::default());
    }

    #[test]
    fn transactional_plan_stops_on_error_rolls_back_earlier_steps_and_reports_rollback_failure() {
        struct FakeOps {
            log: Vec<String>,
            fail_on: Vec<(String, String)>,
        }
        impl FakeOps {
            fn run(&mut self, key: &str, on: bool) -> Result<(), String> {
                let tag = format!("{key}={on}");
                self.log.push(tag.clone());
                if let Some(pos) = self.fail_on.iter().position(|(k, _)| k == &tag) {
                    return Err(self.fail_on.remove(pos).1);
                }
                Ok(())
            }
        }
        impl SystemOps for FakeOps {
            fn set_shell(&mut self, on: bool) -> Result<(), String> { self.run("shell", on) }
            fn set_default_fm(&mut self, on: bool) -> Result<(), String> { self.run("fm", on) }
            fn set_start_with_windows(&mut self, on: bool) -> Result<(), String> { self.run("start", on) }
        }

        let plan = Plan { shell: Some(true), default_fm: Some(true), start_with_windows: Some(true), ..Plan::default() };

        // Step 1 fails: later steps never run.
        let mut ops = FakeOps { log: vec![], fail_on: vec![("shell=true".into(), "denied".into())] };
        assert_eq!(execute_system_plan(&plan, &mut ops), TransitionResult::RolledBack { step: "Windows shell", error: "denied".into() });
        assert_eq!(ops.log, vec!["shell=true"]);

        // Step 3 fails: steps 2 and 1 roll back in reverse order.
        let mut ops = FakeOps { log: vec![], fail_on: vec![("start=true".into(), "task failed".into())] };
        assert_eq!(execute_system_plan(&plan, &mut ops), TransitionResult::RolledBack { step: "Start with Windows", error: "task failed".into() });
        assert_eq!(ops.log, vec!["shell=true", "fm=true", "start=true", "fm=false", "shell=false"]);

        // Step 2 fails AND rolling back step 1 also fails: RollbackFailed reports both.
        let mut ops = FakeOps {
            log: vec![],
            fail_on: vec![("fm=true".into(), "reg locked".into()), ("shell=false".into(), "undo denied".into())],
        };
        assert_eq!(
            execute_system_plan(&plan, &mut ops),
            TransitionResult::RollbackFailed {
                step: "Default file manager",
                error: "reg locked".into(),
                rollback_errors: vec!["Windows shell: undo denied".into()],
            }
        );
    }

    #[test]
    fn leaving_the_shell_while_it_runs_keeps_the_dock_until_the_next_sign_in() {
        let now = facts(true, true, true, true, true);
        let p = plan(Mode::Instead, &now, true);
        assert_eq!((p.shell, p.dock, p.dock_kept_for_now), (Some(false), None, true));
        // beside Explorer (no shell running) the Dock goes at once
        let p = plan(Mode::Instead, &now, false);
        assert_eq!((p.dock, p.dock_kept_for_now), (Some(false), false));
    }

    #[test]
    fn without_a_guard_the_shell_switch_is_not_touched() {
        let now = Facts { shell: None, ..facts(false, false, false, false, false) };
        assert_eq!(plan(Mode::Shell, &now, false).shell, None);
    }
}
