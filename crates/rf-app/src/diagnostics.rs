//! Settings › Advanced › Diagnostics › "Copy diagnostics": the version, this PC, the settings and the end of the log in one text,
//! to paste into a bug report (the suggestion under issue 2118: a button that hands over the settings would help with many issues).
//!
//! The settings in it are the ones Settings › Advanced › Back up settings › Export settings writes ([`crate::settings_transfer`]):
//! the private keys (search history, sessions, the calendar's address, Ferry's name and inbox, ...) stay out and the profile's paths
//! are written as `%USERPROFILE%`, so the text can go into a public issue as it is. The same writing hides this PC's profile folder
//! in the log lines too (a log line carries full paths: the add-ons folder, a file being converted, ...), so the Windows username
//! does not travel with them either. The machine's lines and the end of the log are what a report otherwise has to ask for one by one.

use crate::settings::Settings;

/// Lines of `rustyfiles.log` a copy keeps: the end of the file, where the latest run is.
const LOG_LINES: usize = 200;

/// Lines of `crash.log` a copy keeps.
const CRASH_LINES: usize = 60;

/// The lines about this machine alone: the version and which copy it is, Windows and its build, and each display as the dock sees
/// it.
pub fn machine_lines() -> Vec<String> {
    let copy = copy_kind();
    let version = format!("rustyfiles {}", crate::installer::version_full());
    let mut lines = vec![if copy.is_empty() { version } else { format!("{version} ({copy})") }];
    let build = rf_win::osver::build_full();
    lines.push(match build.is_empty() {
        true => format!("{} · {}", std::env::consts::OS, std::env::consts::ARCH),
        false => format!("Windows build {build} · {}", std::env::consts::ARCH),
    });
    let displays = display_lines();
    if !displays.is_empty() {
        lines.push(format!("Displays: {}", displays.len()));
        lines.extend(displays.into_iter().map(|d| format!("  {d}")));
    }
    lines
}

/// Which copy this is: the Store edition (an MSIX package), a portable copy (`data\` beside `current\`, marked by `.portable`) or an
/// installed one (`current\` under a folder without that file). Empty for a build started from its target folder: its version line
/// already carries the commit and the build time.
fn copy_kind() -> &'static str {
    #[cfg(windows)]
    {
        if rf_win::package::is_packaged() {
            return "Store";
        }
        let Ok(exe) = std::env::current_exe() else { return "" };
        let in_current = exe.parent().and_then(|c| c.file_name()).is_some_and(|n| n.eq_ignore_ascii_case("current"));
        if !in_current {
            return "";
        }
        return if rf_win::portable::data_dir_for(&exe, &|p| p.is_file()).is_some() { "portable" } else { "installed" };
    }
    #[cfg(not(windows))]
    {
        ""
    }
}

/// One display's line: `\\.\DISPLAY1 2560x1440, work 2560x1400, 96 dpi, primary`. Pure.
#[cfg(windows)]
fn display_line(d: &rf_win::dock::monitors::Display) -> String {
    let (r, w) = (d.info.rect, d.info.work);
    format!(
        "{} {}x{}, work {}x{}, {} dpi{}",
        d.name,
        r.right - r.left,
        r.bottom - r.top,
        w.right - w.left,
        w.bottom - w.top,
        d.info.dpi,
        if d.primary { ", primary" } else { "" }
    )
}

/// Every display as the dock sees it.
#[cfg(windows)]
fn display_lines() -> Vec<String> {
    rf_win::dock::monitors::displays().iter().map(display_line).collect()
}

/// Nothing to list off Windows: the Linux layer has no monitor list yet.
#[cfg(not(windows))]
fn display_lines() -> Vec<String> {
    Vec::new()
}

/// The text of `rustyfiles.log` and `crash.log` of this PC, empty when a file is missing or cannot be read. Each can be a
/// megabyte, so call it off the interface thread.
pub fn read_logs() -> (String, String) {
    let read = |path: std::path::PathBuf| std::fs::read(&path).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let log = crate::logfile::path().map(read).unwrap_or_default();
    let crash = crate::settings::app_dir().map(|d| d.join("crash.log")).map(read).unwrap_or_default();
    (log, crash)
}

/// The whole copy: the machine's lines, the settings, the end of `rustyfiles.log` and, when it has something in it, the end of
/// `crash.log`. `log` and `crash` are the files' text, empty when there is no file. Pure.
pub fn diagnostics_text(machine: &[String], settings: &Settings, dialogs_on: bool, profile: &str, log: &str, crash: &str) -> String {
    let mut out = String::new();
    for line in machine {
        out.push_str(line);
        out.push('\n');
    }
    out.push_str("\n--- settings (exported; search history, sessions and other private settings stay out) ---\n");
    match toml::Table::try_from(settings) {
        Ok(table) => match crate::settings_transfer::export_text(&table, dialogs_on, profile) {
            Ok(text) => out.push_str(&text),
            Err(e) => out.push_str(&format!("(the settings could not be written: {e})\n")),
        },
        Err(e) => out.push_str(&format!("(the settings could not be written: {e})\n")),
    }
    out.push('\n');
    out.push_str(&section("rustyfiles.log", &plain_logs(log, profile), LOG_LINES));
    if !crash.trim().is_empty() {
        out.push_str(&section("crash.log", &plain_logs(crash, profile), CRASH_LINES));
    }
    out
}

/// `text` with this PC's profile folder written as `%USERPROFILE%`: a log line carries whatever path the line was about (the add-ons
/// folder, a file being converted), so a plain prefix replacement would only hide a path at a line's start and a path after a quote.
/// Any letter case counts, each `\` may be doubled (a debug-quoted path), and only as a whole path part: `C:\Users\Me` hiding under
/// `C:\Users\Myselfie\...` is another user's folder, not this profile. Pure.
fn plain_logs(text: &str, profile: &str) -> String {
    crate::settings_transfer::hide_profile(text, profile)
}

/// One file's part of the copy: a heading that says how many lines it has (and how many were left out), then the last `max`
/// lines. Pure.
fn section(name: &str, text: &str, max: usize) -> String {
    let total = text.lines().count();
    if total == 0 {
        return format!("--- {name} (empty) ---\n");
    }
    let (kept, skipped) = tail(text, max);
    let heading = match skipped {
        0 => format!("--- {name} ({total} lines) ---\n"),
        _ => format!("--- {name} (last {max} of {total} lines) ---\n"),
    };
    format!("{heading}{kept}\n")
}

/// The last `max` lines of `text`, and how many lines came before them. Pure.
fn tail(text: &str, max: usize) -> (String, usize) {
    let lines: Vec<&str> = text.lines().collect();
    let skipped = lines.len().saturating_sub(max);
    (lines[skipped..].join("\n"), skipped)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_copy_carries_the_settings_without_their_private_ones_and_the_end_of_the_log() {
        let mut s = Settings::default();
        s.search_history = vec!["secret-query".into()];
        let text = diagnostics_text(&["rustyfiles test".into()], &s, false, r"C:\Users\Me", "first\nsecond\nlast\n", "");
        assert!(text.starts_with("rustyfiles test\n"), "{text}");
        assert!(text.contains("--- settings"), "{text}");
        assert!(text.contains("show_hidden"), "the settings travel: {text}");
        assert!(!text.contains("secret-query"), "the search history stays out");
        assert!(text.contains("last\n"), "the log is in it");
        assert!(!text.contains("crash.log"), "no crash part without a crash log");
    }

    #[test]
    fn the_log_parts_hide_this_pcs_profile_folder_too() {
        // (review on the pull request: a log line carries full paths, so the username travelled in the log sections)
        let s = Settings::default();
        let log = "add-ons: moved to C:\\Users\\Me\\AppData\\Roaming\\rustyfiles\\addons: hypertask\nconvert to PDF: C:\\Users\\Me\\Pictures\\a b.pdf: not written\nlowercase c:\\users\\me\\docs\\x.txt\nanother user C:\\Users\\Myselfie\\Desktop\\y.txt\ndebug \"C:\\\\Users\\\\Me\\\\file.txt\"\n";
        let crash = "crash in C:\\Users\\Me\\AppData\\Local\\rustyfiles\\crash.dmp\n";
        let text = diagnostics_text(&["rustyfiles test".into()], &s, false, r"C:\Users\Me", log, crash);
        assert!(text.contains(r"%USERPROFILE%\AppData\Roaming\rustyfiles\addons"), "{text}");
        assert!(text.contains(r"%USERPROFILE%\Pictures\a b.pdf"), "{text}");
        assert!(text.contains(r"%USERPROFILE%\docs\x.txt"), "any letter case: {text}");
        assert!(text.contains(r"C:\Users\Myselfie\Desktop\y.txt"), "another user's folder is not this profile: {text}");
        assert!(text.contains(r"%USERPROFILE%\\file.txt"), "a debug-quoted path: {text}");
        assert!(text.contains(r"%USERPROFILE%\AppData\Local\rustyfiles\crash.dmp"), "the crash log too: {text}");
        assert!(!text.contains("c:\\users\\me\\") && !text.contains("Users\\\\Me\\"), "no profile path is left: {text}");
    }

    #[test]
    fn the_log_part_keeps_the_end_and_says_what_it_left_out() {
        let log: String = (1..=300).map(|i| format!("line {i}\n")).collect();
        let text = section("rustyfiles.log", &log, LOG_LINES);
        assert!(text.starts_with("--- rustyfiles.log (last 200 of 300 lines) ---\n"), "{}", &text[..60]);
        assert!(!text.contains("line 99\n") && !text.contains("line 100\n"));
        assert!(text.contains("line 101\n") && text.contains("line 300\n"));
        assert_eq!(tail("a\nb\nc", 2), ("b\nc".to_string(), 1));
        assert_eq!(tail("only", 5), ("only".to_string(), 0));
        assert_eq!(section("x.log", "", 200), "--- x.log (empty) ---\n");
        assert_eq!(section("x.log", "a\nb\n", 200), "--- x.log (2 lines) ---\na\nb\n");
    }

    #[cfg(windows)]
    #[test]
    fn a_display_is_one_line() {
        use rf_win::dock::layout::Rect;
        use rf_win::dock::monitors::Display;
        use rf_win::dock::system::MonitorInfo;
        let d = Display {
            name: r"\\.\DISPLAY1".into(),
            info: MonitorInfo { handle: 0, rect: Rect::new(0, 0, 2560, 1440), work: Rect::new(0, 0, 2560, 1400), dpi: 96 },
            primary: true,
        };
        assert_eq!(display_line(&d), r"\\.\DISPLAY1 2560x1440, work 2560x1400, 96 dpi, primary");
        let other = Display { primary: false, ..d };
        assert_eq!(display_line(&other), r"\\.\DISPLAY1 2560x1440, work 2560x1400, 96 dpi");
    }
}
