//! The notch (a setting, off by default): a pill at the top of the screen that opens into tabs, music, calendar, notes, a file shelf and
//! more. It is PixelPerch's island (`crates/rf-notch`), and the dock stays rustyfiles' own.
//!
//! THE PROCESS. `rustyfiles.exe --notch` is a process of its own, like `--dock`: a crash of the one does not take the other along. It is
//! a single instance of its own group ([`APP`]) whose pipe carries `stop`, `reload` (the glass's sliders) and `settings`. The main rustyfiles starts it at its own start and when the
//! switch goes on, and stops it when the switch goes off ([`sync`]). "Quit" in the notch's own menu ends it until the next start.
//! `RUSTYFILES_NO_NOTCH=1` keeps a rustyfiles from starting or stopping one.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::settings::Settings;

/// The single-instance group of the notch.
pub const APP: &str = "rustyfiles-notch";

/// What the process does for its arguments: None when they do not ask for the notch.
#[cfg(windows)]
pub fn run_if_asked() -> Option<i32> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) != Some(rf_notch::ARG) {
        return None;
    }
    // its "Restart": the one before still holds the single instance
    if let Some(pid) = restarted_after(&args) {
        rf_win::single_instance::wait_for_process(pid);
    }
    let rf_win::single_instance::Role::Primary(_guard) = rf_win::single_instance::acquire_app(APP, "hello") else { return Some(0) };
    rf_win::single_instance::serve_app(APP, |line| match line.trim() {
        "stop" => rf_notch::quit(),
        "reload" => take_glass_look(),
        "settings" => rf_notch::open_settings(),
        _ => {}
    });
    let Some(data) = crate::settings::path().and_then(|p| p.parent().map(|d| d.join("notch"))) else { return Some(1) };
    take_glass_look();
    Some(match rf_notch::run(data) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("notch: {e}");
            1
        }
    })
}

/// The glass is the dock's, so its sliders are too.
#[cfg(windows)]
fn take_glass_look() {
    // Read only: `Settings::load` applies the main app's side effects (its tray icon, the Explorer catch, the name index), and in
    // this process that put a second rustyfiles icon in the tray. A file that cannot be read right now keeps the look it has.
    let Some(s) = Settings::load_readonly() else { return };
    rf_notch::set_glass_look(s.hyperglass_look(), s.dock_opacity.map(|v| f32::from(v.min(100)) / 100.0));
}

#[cfg(windows)]
fn restarted_after(args: &[String]) -> Option<u32> {
    let at = args.iter().position(|a| a == rf_notch::AFTER_ARG)?;
    args.get(at + 1)?.parse().ok()
}

/// How long after a start the notch may still have no pipe.
const STARTING: Duration = Duration::from_secs(8);

/// What this rustyfiles last did about the notch: the switch it acted on, and when it started one.
struct Done {
    wanted: Option<bool>,
    started: Option<Instant>,
    /// The glass's sliders it was last told.
    look: Option<Look>,
}

type Look = ([u8; 4], Option<u8>);

static DONE: Mutex<Done> = Mutex::new(Done { wanted: None, started: None, look: None });

fn disabled_by_environment() -> bool {
    std::env::var_os("RUSTYFILES_NO_NOTCH").is_some_and(|v| !v.is_empty() && v != "0")
}

fn is_running() -> bool {
    rf_win::single_instance::send_to(APP, "ping")
}

/// Brings the notch in line with its switch. Only a CHANGE of the switch does something (and the first call): a notch the user ended
/// from its own menu does not come back because some other setting was saved. May wait for a moment: not on the UI thread.
pub fn sync(s: &Settings) {
    if crate::background::side_process() || disabled_by_environment() || std::env::args().nth(1).as_deref() == Some("--pick") {
        return;
    }
    let mut done = DONE.lock().unwrap_or_else(|p| p.into_inner());
    let look = ([s.hg_frost, s.hg_tint, s.hg_refraction, s.hg_saturation], s.dock_opacity);
    let look_changed = done.look.replace(look).is_some_and(|l| l != look);
    if done.wanted == Some(s.notch_enabled) {
        if look_changed && s.notch_enabled {
            rf_win::single_instance::send_to(APP, "reload");
        }
        return;
    }
    done.wanted = Some(s.notch_enabled);
    if !s.notch_enabled {
        let started = done.started.take();
        stop(started);
    } else if !is_running() {
        match start_process() {
            Ok(()) => {
                log::info!("notch: started");
                done.started = Some(Instant::now());
            }
            Err(e) => log::warn!("notch: cannot start: {e}"),
        }
    }
}

/// [`sync`] at the start of the main rustyfiles, off the interface thread.
pub fn start_if_wanted(s: &Settings) {
    if s.notch_enabled {
        let s = s.clone();
        std::thread::spawn(move || sync(&s));
    }
}

/// Tells the notch to end. One started a moment ago has no pipe yet and is waited for.
fn stop(started: Option<Instant>) {
    loop {
        if rf_win::single_instance::send_to(APP, "stop") {
            log::info!("notch: asked to stop");
            return;
        }
        if started.is_none_or(|t| t.elapsed() >= STARTING) {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The notch's own Settings window, from rustyfiles' settings page. A notch ended from its own menu is started first. Off the
/// interface thread: the pipe and a start may take a moment.
pub fn open_settings() {
    std::thread::spawn(|| {
        if rf_win::single_instance::send_to(APP, "settings") || disabled_by_environment() {
            return;
        }
        if let Err(e) = start_process() {
            log::warn!("notch: cannot start: {e}");
            return;
        }
        let started = Instant::now();
        while started.elapsed() < STARTING {
            std::thread::sleep(Duration::from_millis(200));
            if rf_win::single_instance::send_to(APP, "settings") {
                return;
            }
        }
    });
}

/// "Çıkış": the notch ends with rustyfiles; its switch stays, so the next start brings it back.
pub fn stop_now() {
    if !disabled_by_environment() {
        rf_win::single_instance::send_to(APP, "stop");
    }
}

/// Before the program files are replaced: the notch holds the exe open, as the dock does. Waits up to three seconds.
pub fn stop_for_update() {
    if disabled_by_environment() || !is_running() {
        return;
    }
    stop(None);
    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(100));
        if !is_running() {
            return;
        }
    }
}

fn start_process() -> std::io::Result<()> {
    let mut cmd = std::process::Command::new(std::env::current_exe()?);
    cmd.arg("--notch").stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
    cmd.spawn().map(|_| ())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn a_restart_names_the_process_to_wait_for() {
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(restarted_after(&args(&["--notch", "--after", "4711"])), Some(4711));
        assert_eq!(restarted_after(&args(&["--notch"])), None);
        assert_eq!(restarted_after(&args(&["--notch", "--after"])), None);
        assert_eq!(restarted_after(&args(&["--notch", "--after", "x"])), None);
    }
}
