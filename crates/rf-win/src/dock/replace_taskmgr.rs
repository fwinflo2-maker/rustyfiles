//! Making Ctrl+Shift+Esc open HyperTask instead of Windows' Task Manager (issue 2247): the Image File
//! Execution Options `Debugger` value on `taskmgr.exe`, the way Process Explorer's "Replace Task Manager"
//! works. Settings › Dock › "Ctrl+Shift+Esc opens HyperTask" is the switch; HyperTask's own copy of it is
//! gelenmedya/hypertask#4, and whichever lands first, the other should not duplicate it.
//!
//! The value lives under HKLM, so writing it needs administrator rights. rustyfiles itself never elevates
//! and never writes it: an elevated copy of rustyfiles started with the "runas" verb ([`replace_elevated`])
//! does the one write and ends ([`helper_main`]), exactly as the Public Desktop delete does
//! (`super::shared_delete`). The elevated copy trusts nothing it is given: the add-on's path arrives as an
//! argument, and a copy that is not elevated refuses before touching the registry.
//!
//! Only a value that points at HyperTask is ever removed. A `Debugger` someone else set (Process Explorer, a
//! debugger the user attached) is reported by [`replacement`] and left alone, and enabling reports it
//! instead of overwriting it quietly. There is no way to start the real Task Manager past the value: a
//! renamed copy of `taskmgr.exe` exits at once with no window (measured on Windows 11: exit code 58), the
//! same wart Process Explorer has.

use std::path::Path;

/// The first argument of the elevated copy, for enabling.
pub const REPLACE_ARG: &str = "--replace-task-manager";
/// The first argument of the elevated copy, for restoring.
pub const RESTORE_ARG: &str = "--restore-task-manager";

/// The Image File Execution Options key for `taskmgr.exe`, relative to HKLM.
const IFEO_TASKMGR: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\taskmgr.exe";

/// The value Windows consults when an executable named `taskmgr.exe` is started.
const DEBUGGER: &str = "Debugger";

/// What the replacement is: the `Debugger` value is absent, HyperTask's, or another program's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Replacement {
    /// No `Debugger` value: Windows' Task Manager is the one that opens.
    Windows,
    /// The value points at HyperTask: it opens in place of Windows' Task Manager.
    Ours { path: String },
    /// The value points at another program: left untouched.
    Other { value: String },
}

/// The `Debugger` value's text, or `None` when there is none (or it cannot be read).
fn debugger_value() -> Option<String> {
    let key = windows_registry::LOCAL_MACHINE.open(IFEO_TASKMGR).ok()?;
    let value = key.get_string(DEBUGGER).ok()?;
    (!value.trim().is_empty()).then_some(value)
}

/// The `Debugger` data for `exe`: its quoted path, as Process Explorer writes it, so a path with spaces
/// works. `None` when the path cannot be used (it is not absolute, or holds a quote).
pub fn debugger_data(exe: &Path) -> Option<String> {
    if !exe.is_absolute() {
        return None;
    }
    let s = exe.to_str()?;
    if s.contains('"') {
        return None;
    }
    Some(format!("\"{s}\""))
}

/// Whether a `Debugger` value names `exe`: quoted or not, any case, slashes either way, and nothing but the
/// path (a value with arguments after the path is not HyperTask's).
pub fn same_program(value: &str, exe: &str) -> bool {
    fn norm(s: &str) -> String {
        s.trim().trim_matches('"').replace('/', "\\").to_lowercase()
    }
    !exe.is_empty() && norm(value) == norm(exe)
}

/// Whether a `Debugger` value points at HyperTask at all, whichever build wrote it: the stable `current`
/// program, or a versioned add-on path (`…\addons\hypertask\<version>\hypertask.exe`). This is how restore
/// and the switch's truth are judged when the add-on is not installed, so turning the switch off still
/// works after HyperTask was removed (issue 2247 review).
pub fn is_hypertask_value(value: &str) -> bool {
    let exe = value.trim().trim_matches('"');
    let mut parts = exe.rsplit(['\\', '/']);
    parts.next().is_some_and(|name| name.eq_ignore_ascii_case("hypertask.exe"))
}

/// The current state, read without administrator rights (the key is world-readable). `addon` is HyperTask's
/// program as installed ([`crate::addons::program`] in rf-app), or `None` when it is not installed; the
/// value counts as ours when it points at a HyperTask program (see [`is_hypertask_value`]), so the state
/// survives the add-on being updated or removed.
pub fn replacement(addon: Option<&Path>) -> Replacement {
    match debugger_value() {
        None => Replacement::Windows,
        Some(value) if is_hypertask_value(&value) => Replacement::Ours { path: value },
        Some(value) => match addon {
            Some(exe) if same_program(&value, &exe.to_string_lossy()) => Replacement::Ours { path: value },
            _ => Replacement::Other { value },
        },
    }
}

/// Whether this process runs as administrator (`TokenElevation`).
#[cfg(windows)]
fn is_elevated() -> bool {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut size = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elevation as *mut TOKEN_ELEVATION as *mut core::ffi::c_void),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut size,
        )
        .is_ok();
        let _ = windows::Win32::Foundation::CloseHandle(token);
        ok && elevation.TokenIsElevated != 0
    }
}

#[cfg(not(windows))]
fn is_elevated() -> bool {
    false
}

/// How an elevated toggle ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The registry now holds what was asked.
    Done,
    /// The user said no to Windows' question (UAC). Nothing was changed.
    Declined,
    /// The copy could not be started, or the write was refused (another program owns the value, or the
    /// helper was not elevated): nothing was changed either way.
    Refused,
}

impl Outcome {
    /// The outcome of an elevated copy's exit code: 0 done, 1 declined or not started, 2 refused.
    pub fn from_exit(code: u32) -> Self {
        match code {
            0 => Outcome::Done,
            2 => Outcome::Refused,
            _ => Outcome::Declined,
        }
    }
}

/// Turns the replacement on in an elevated copy of this program, after Windows' administrator prompt:
/// `taskmgr.exe` starts `addon` from now on. Blocks until the copy ends (at most a minute): call it off
/// the interface thread.
#[cfg(windows)]
pub fn replace_elevated(addon: &Path) -> Outcome {
    run_elevated(REPLACE_ARG, Some(addon))
}

/// Turns the replacement off in an elevated copy. No path is needed: restore judges the value by the
/// program it names ([`is_hypertask_value`]), so it works after the add-on was updated or removed — the
/// case where it matters most, since a stale value would otherwise leave Task Manager unstartable.
/// Blocks until the copy ends: call it off the interface thread.
#[cfg(windows)]
pub fn restore_elevated() -> Outcome {
    run_elevated(RESTORE_ARG, None)
}

#[cfg(not(windows))]
pub fn replace_elevated(_addon: &Path) -> Outcome {
    Outcome::Refused
}

#[cfg(not(windows))]
pub fn restore_elevated() -> Outcome {
    Outcome::Refused
}

/// Starts an elevated copy of this program with `flag` (and `addon` quoted after it, for enabling only) and
/// waits for its exit code. A declined prompt is `ERROR_CANCELLED` from the start call.
#[cfg(windows)]
fn run_elevated(flag: &str, addon: Option<&Path>) -> Outcome {
    use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
    use windows::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
    use windows::core::{PCWSTR, w};
    let mut params = flag.to_string();
    if let Some(exe) = addon {
        // (the add-on's path is quoted whole: Windows paths cannot contain a quote, and a trailing
        // backslash would escape the closing one, so a path that cannot be passed safely refuses here)
        let s = exe.to_string_lossy();
        if s.is_empty() || s.contains('"') || s.ends_with('\\') {
            return Outcome::Refused;
        }
        params.push_str(" \"");
        params.push_str(&s);
        params.push('"');
    }
    let Ok(exe) = std::env::current_exe() else { return Outcome::Refused };
    if !exe.is_file() {
        return Outcome::Refused;
    }
    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (file, args) = (wide(&exe.to_string_lossy()), wide(&params));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    unsafe {
        if let Err(e) = ShellExecuteExW(&mut info) {
            if e.code() == ERROR_CANCELLED.to_hresult() {
                return Outcome::Declined;
            }
            log::warn!("task manager replacement: the elevated copy could not start: {e}");
            return Outcome::Refused;
        }
        if info.hProcess.is_invalid() {
            return Outcome::Refused;
        }
        let waited = WaitForSingleObject(info.hProcess, 60_000);
        let mut code = 1u32;
        let ok = waited == WAIT_OBJECT_0 && GetExitCodeProcess(info.hProcess, &mut code).is_ok();
        let _ = CloseHandle(info.hProcess);
        if !ok {
            log::warn!("task manager replacement: the elevated copy did not answer in time");
            return Outcome::Refused;
        }
        Outcome::from_exit(code)
    }
}

/// The elevated copy: `args` are what follows the flag. Enabling takes the add-on's path as its one
/// argument; restoring takes none. 0 when the registry holds what was asked, 1 when the arguments are not
/// understood, 2 when the copy is not elevated or the write was refused (another program owns the value).
pub fn helper_main(flag: &str, args: &[String]) -> i32 {
    if !is_elevated() {
        log::warn!("task manager replacement: the helper was started without administrator rights; refusing");
        return 2;
    }
    match flag {
        REPLACE_ARG => {
            let [path] = args else { return 1 };
            let exe = Path::new(path);
            let Some(data) = debugger_data(exe) else { return 2 };
            match replacement(Some(exe)) {
                // (already replaced — by us, or by HyperTask's own switch: the same value, one switch.
                // Rewriting it to the path we were given would only churn; the stable path is refreshed
                // by the caller before it starts us)
                Replacement::Ours { .. } => 0,
                Replacement::Other { .. } => 2,
                Replacement::Windows => match set_debugger(&data) {
                    Ok(()) => 0,
                    Err(e) => {
                        log::warn!("task manager replacement: writing the Debugger value failed: {e}");
                        2
                    }
                },
            }
        }
        RESTORE_ARG => {
            if !args.is_empty() {
                return 1;
            }
            // (restore removes a value pointing at any installed add-on folder's program: the value itself
            // names the program, and it is HyperTask's when its file name is hypertask.exe; see restore_value)
            match restore_value() {
                Ok(()) => 0,
                Err(e) => {
                    log::warn!("task manager replacement: removing the Debugger value failed: {e}");
                    2
                }
            }
        }
        _ => 1,
    }
}

/// Writes the `Debugger` value, creating the key when it is not there yet.
fn set_debugger(data: &str) -> std::io::Result<()> {
    let key = windows_registry::LOCAL_MACHINE.create(IFEO_TASKMGR).map_err(|e| std::io::Error::other(e.to_string()))?;
    key.set_string(DEBUGGER, data).map_err(|e| std::io::Error::other(e.to_string()))
}

/// Removes the `Debugger` value, but only when it points at HyperTask ([`is_hypertask_value`]): another
/// program's value (Process Explorer, a debugger) is left alone and reported as an error. A value that has
/// just been removed by someone else is success. The check needs no installed add-on, so restore works
/// after HyperTask was updated or removed (the stale-value case the review flagged).
fn restore_value() -> std::io::Result<()> {
    let value = debugger_value();
    match value {
        None => Ok(()),
        Some(v) => {
            if !is_hypertask_value(&v) {
                return Err(std::io::Error::other(format!("the Task Manager replacement points at {v}, not at HyperTask")));
            }
            let key = windows_registry::LOCAL_MACHINE.open(IFEO_TASKMGR).map_err(|e| std::io::Error::other(e.to_string()))?;
            match key.remove_value(DEBUGGER) {
                Ok(()) => Ok(()),
                Err(e) if e.code() == windows::core::HRESULT::from_win32(2) => Ok(()),
                Err(e) => Err(std::io::Error::other(e.to_string())),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_debugger_data_is_the_quoted_path() {
        assert_eq!(debugger_data(Path::new(r"C:\tools\hypertask.exe")).as_deref(), Some("\"C:\\tools\\hypertask.exe\""));
        assert_eq!(debugger_data(Path::new(r"C:\Program Files\HyperTask\hypertask.exe")).as_deref(), Some("\"C:\\Program Files\\HyperTask\\hypertask.exe\""));
        assert_eq!(debugger_data(Path::new("C:\\bad\"name.exe")), None);
        assert_eq!(debugger_data(Path::new("relative\\hypertask.exe")), None);
    }

    #[test]
    fn only_our_own_path_counts_as_ours() {
        let exe = r"C:\data\addons\hypertask\0.1.1\hypertask.exe";
        assert!(same_program("\"C:\\data\\addons\\hypertask\\0.1.1\\hypertask.exe\"", exe));
        assert!(same_program(exe, exe));
        assert!(same_program("c:/DATA/Addons/HyperTask/0.1.1/HYPERTASK.EXE", exe));
        assert!(!same_program(r"C:\tools\procexp64.exe", exe));
        assert!(!same_program("\"C:\\data\\addons\\hypertask\\0.1.1\\hypertask.exe\" --url", exe));
        assert!(!same_program(exe, ""));
    }

    #[test]
    fn any_hypertask_path_counts_as_ours() {
        // (the stable current program, a versioned add-on path, HyperTask's own install: all one switch)
        assert!(is_hypertask_value(r#""C:\data\addons\hypertask\current\hypertask.exe""#));
        assert!(is_hypertask_value(r#""C:\data\addons\hypertask\0.1.0\hypertask.exe""#));
        assert!(is_hypertask_value(r"C:\tools\HYPERTASK.EXE"));
        assert!(is_hypertask_value("c:/tools/hypertask.exe"));
        assert!(!is_hypertask_value(r"C:\tools\procexp64.exe"));
        assert!(!is_hypertask_value(r"C:\tools\hypertask.exe.bak"));
        assert!(!is_hypertask_value(""));
        // (the same_program check still pins an exact path where one is known)
        let exe = r"C:\data\addons\hypertask\0.1.1\hypertask.exe";
        assert!(same_program("\"C:\\data\\addons\\hypertask\\0.1.1\\hypertask.exe\"", exe));
        assert!(!same_program(r"C:\data\addons\hypertask\0.1.0\hypertask.exe", exe));
    }

    #[test]
    fn only_hypertask_exe_is_ours_to_remove() {
        let ours = is_hypertask_value;
        assert!(ours(r#""C:\data\addons\hypertask\0.1.0\hypertask.exe""#));
        assert!(ours(r"C:\tools\HYPERTASK.EXE"));
        assert!(!ours(r"C:\tools\procexp64.exe"));
        assert!(!ours(r"C:\tools\hypertask.exe.bak"));
        assert!(!ours(""));
    }

    #[test]
    fn the_exit_codes_are_read_as_the_outcomes() {
        assert_eq!(Outcome::from_exit(0), Outcome::Done);
        assert_eq!(Outcome::from_exit(2), Outcome::Refused);
        assert_eq!(Outcome::from_exit(1), Outcome::Declined);
        assert_eq!(Outcome::from_exit(1223), Outcome::Declined);
    }
}
