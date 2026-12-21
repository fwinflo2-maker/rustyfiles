//! Settings › Advanced › "rustyfiles as the Windows shell" (experimental): the per-user Winlogon `Shell` value, which Windows reads at
//! sign-in instead of starting Explorer. It names `rustyfiles-shellguard.exe`, the watchdog that starts rustyfiles' shell and gives the
//! user Explorer back when it cannot (a crash loop, Safe Mode, Shift held at sign-in: see rf-shellguard's `machine`).
//!
//! Only `HKCU\Software\Microsoft\Windows NT\CurrentVersion\Winlogon\Shell` is written or deleted: one value of the user's own, no
//! administrator rights, nothing machine-wide. It takes effect at the next sign-in; switching it off and signing out again brings
//! Explorer back. A running Explorer is never closed from here (on this PC, closing Explorer could hang its process: notes of
//! 2026-11-12).

use std::path::{Path, PathBuf};

const WINLOGON: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Winlogon";
/// Where a pre-existing `Winlogon\Shell` value and its registry type are kept while ours stands in its place.
pub const BACKUP_KEY: &str = r"Software\rustyfiles\ShellSwitchBackup";

/// The guard's file name, next to rustyfiles.exe in an installed copy.
pub const GUARD_FILE: &str = "rustyfiles-shellguard.exe";

const ERROR_FILE_NOT_FOUND_HR: i32 = 0x8007_0002u32 as i32;

fn is_not_found(err: &windows::core::Error) -> bool {
    err.code().0 == ERROR_FILE_NOT_FOUND_HR
}

/// Exact state of the per-user Winlogon `Shell` value, separating missing, access failure, ours, and a foreign shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellState {
    Missing,
    Ours(String),
    Foreign(String),
    AccessError(String),
}

fn program_of(command: &str) -> Option<&str> {
    let c = command.trim();
    let p = match c.strip_prefix('"') {
        Some(rest) => rest.split('"').next()?,
        None => c.split_whitespace().next()?,
    };
    (!p.is_empty()).then_some(p)
}

fn value_type_tag(ty: windows_registry::Type) -> &'static str {
    if matches!(ty, windows_registry::Type::ExpandString) { "REG_EXPAND_SZ" } else { "REG_SZ" }
}

fn set_typed_string(key: &windows_registry::Key, name: &str, value: &str, ty: &str) -> windows::core::Result<()> {
    if ty == "REG_EXPAND_SZ" {
        key.set_expand_string(name, value)
    } else {
        key.set_string(name, value)
    }
}

fn read_typed_string(key: &windows_registry::Key, name: &str) -> Result<Option<(String, &'static str)>, String> {
    match key.get_value(name) {
        Ok(raw) => {
            let ty = value_type_tag(raw.ty());
            match key.get_string(name) {
                Ok(s) => Ok(Some((s, ty))),
                Err(e) => Err(e.to_string()),
            }
        }
        Err(e) if is_not_found(&e) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// Reads the state of `Shell` under `winlogon_key`, distinguishing missing, access denied, ours, and another shell.
pub fn read_state_in(winlogon_key: &str) -> ShellState {
    let key = match windows_registry::CURRENT_USER.open(winlogon_key) {
        Ok(k) => k,
        Err(e) if is_not_found(&e) => return ShellState::Missing,
        Err(e) => return ShellState::AccessError(e.to_string()),
    };
    match read_typed_string(&key, "Shell") {
        Ok(None) => ShellState::Missing,
        Ok(Some((v, _))) if v.trim().is_empty() => ShellState::Missing,
        Ok(Some((v, _))) if is_ours(&v) => ShellState::Ours(v),
        Ok(Some((v, _))) => ShellState::Foreign(v),
        Err(e) => ShellState::AccessError(e),
    }
}

/// Reads the state of the user's Winlogon `Shell` value.
pub fn read_state() -> ShellState {
    read_state_in(WINLOGON)
}

/// Path to Windows' `ShellAppRuntime.exe` (present on Windows 11 22H2+; absent on Windows 10),
/// matching `rf-shellguard`'s lookup.
pub fn shell_app_runtime_path_in(system_root: Option<&std::ffi::OsStr>) -> PathBuf {
    let root = system_root.filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    root.join("System32").join("ShellAppRuntime.exe")
}

/// Whether `ShellAppRuntime.exe` exists on this Windows installation. Without it (such as on Windows 10), packaged UWP apps,
/// Windows Settings, and some native file dialogs cannot complete activation or RPC when `explorer.exe` is not running.
pub fn has_shell_app_runtime() -> bool {
    shell_app_runtime_path_in(std::env::var_os("SystemRoot").as_deref()).is_file()
}

/// The guard next to `exe` (rustyfiles.exe), when there is one: a build without it (a development build) cannot offer the switch.
pub fn guard_next_to(exe: &Path) -> Option<PathBuf> {
    Some(exe.parent()?.join(GUARD_FILE)).filter(|g| g.is_file())
}

/// The value written for `guard`: its path in quotes (a path with spaces is one program to Winlogon then).
pub fn value_for(guard: &Path) -> String {
    format!("\"{}\"", guard.display())
}

/// Whether `value` (the `Shell` value as read) names `guard`, quoted or not, in any letter case.
pub fn names_guard(value: &str, guard: &Path) -> bool {
    let v = value.trim().trim_matches('"');
    v.eq_ignore_ascii_case(&guard.display().to_string())
}

/// The user's `Shell` value now, when there is one.
pub fn current() -> Option<String> {
    windows_registry::CURRENT_USER.open(WINLOGON).ok()?.get_string("Shell").ok().filter(|v| !v.trim().is_empty())
}

/// Whether the switch is on: the user's `Shell` value names this guard.
pub fn is_on(guard: &Path) -> bool {
    current().is_some_and(|v| names_guard(&v, guard))
}

/// Turns it on (from the next sign-in) or off (restoring the previous shell or Explorer at the next sign-in).
/// Refuses to overwrite a foreign shell value unless `allow_foreign` is true, preserves the previous value and its
/// registry type before writing, verifies ownership before reverting, and removes the backup only after the restore
/// is confirmed.
pub fn set_in(winlogon_key: &str, backup_key: &str, guard: &Path, on: bool, allow_foreign: bool) -> anyhow::Result<bool> {
    if on {
        let state = read_state_in(winlogon_key);
        let prev = match state {
            ShellState::AccessError(e) => anyhow::bail!("could not read Winlogon Shell value: {e}"),
            ShellState::Foreign(existing) if !allow_foreign => {
                anyhow::bail!("another Windows shell is already configured ({existing}); refusing to overwrite it")
            }
            ShellState::Foreign(existing) => {
                let key = windows_registry::CURRENT_USER.open(winlogon_key)?;
                let ty = read_typed_string(&key, "Shell").map_err(|e| anyhow::anyhow!(e))?.map(|(_, t)| t).unwrap_or("REG_SZ");
                Some((existing, ty))
            }
            ShellState::Missing | ShellState::Ours(_) => None,
        };
        let key = windows_registry::CURRENT_USER.create(winlogon_key)?;
        let backup = windows_registry::CURRENT_USER.create(backup_key)?;
        if backup.get_string("Saved").is_err() {
            match prev {
                Some((val, ty)) => {
                    backup.set_string("PrevPresent", "1")?;
                    backup.set_string("PrevValue", &val)?;
                    backup.set_string("PrevType", ty)?;
                }
                None => {
                    backup.set_string("PrevPresent", "0")?;
                    backup.set_string("PrevValue", "")?;
                    backup.set_string("PrevType", "REG_SZ")?;
                }
            }
            backup.set_string("Saved", "1")?;
        }
        let target = value_for(guard);
        backup.set_string("Written", &target)?;
        key.set_string("Shell", &target)?;
        let verified = key.get_string("Shell")?;
        anyhow::ensure!(names_guard(&verified, guard), "Winlogon Shell value read-back did not match after write");
        Ok(true)
    } else {
        match read_state_in(winlogon_key) {
            ShellState::AccessError(e) => anyhow::bail!("could not read Winlogon Shell value: {e}"),
            ShellState::Missing => {
                // Only drop a backup that recorded no prior shell; if a prior shell was backed up and Shell vanished, keep the backup.
                if let Ok(backup) = windows_registry::CURRENT_USER.open(backup_key)
                    && backup.get_string("PrevPresent").as_deref() == Ok("0")
                {
                    let _ = windows_registry::CURRENT_USER.remove_tree(backup_key);
                }
                Ok(false)
            }
            ShellState::Foreign(_) => {
                // The user or another program changed Shell after us: never clobber it.
                Ok(false)
            }
            ShellState::Ours(current_val) => {
                let backup = windows_registry::CURRENT_USER.open(backup_key).ok();
                let written = backup.as_ref().and_then(|b| b.get_string("Written").ok());
                let owned_by_this = if guard.as_os_str().is_empty() {
                    true
                } else {
                    names_guard(&current_val, guard)
                        || written.as_deref().is_some_and(|w| w.trim().trim_matches('"').eq_ignore_ascii_case(current_val.trim().trim_matches('"')))
                };
                if !owned_by_this {
                    return Ok(false);
                }
                let key = windows_registry::CURRENT_USER.create(winlogon_key)?;
                let has_prev = backup.as_ref().is_some_and(|b| b.get_string("Saved").is_ok() && b.get_string("PrevPresent").as_deref() == Ok("1"));
                if has_prev {
                    let b = backup.as_ref().unwrap();
                    let prev_val = b.get_string("PrevValue").unwrap_or_default();
                    let prev_ty = b.get_string("PrevType").unwrap_or_else(|_| "REG_SZ".into());
                    set_typed_string(&key, "Shell", &prev_val, &prev_ty)?;
                    let verified = key.get_string("Shell")?;
                    anyhow::ensure!(verified == prev_val, "Winlogon Shell restore verification failed");
                } else {
                    match key.remove_value("Shell") {
                        Ok(()) => {}
                        Err(e) if is_not_found(&e) => {}
                        Err(e) => return Err(e.into()),
                    }
                    anyhow::ensure!(matches!(read_state_in(winlogon_key), ShellState::Missing), "Winlogon Shell value remained after removal");
                }
                // Confirmed restored or removed: now safe to delete the backup.
                drop(backup);
                let _ = windows_registry::CURRENT_USER.remove_tree(backup_key);
                Ok(true)
            }
        }
    }
}

/// Turns it on (from the next sign-in) or off (restoring the previous shell or Explorer at the next sign-in).
/// Refuses to overwrite a foreign shell value; use [`set_allow_foreign`] only after explicit user confirmation.
pub fn set(guard: &Path, on: bool) -> anyhow::Result<()> {
    set_in(WINLOGON, BACKUP_KEY, guard, on, false).map(|_| ())
}

/// Same as [`set`], with an explicit decision on whether an existing foreign `Shell` value may be backed up and replaced.
pub fn set_allow_foreign(guard: &Path, on: bool, allow_foreign: bool) -> anyhow::Result<bool> {
    set_in(WINLOGON, BACKUP_KEY, guard, on, allow_foreign)
}

/// Whether a `Shell` value (as read) is one of ours: its executable file name is `rustyfiles-shellguard.exe`. Pure.
pub fn is_ours(value: &str) -> bool {
    program_of(value)
        .and_then(|p| Path::new(p).file_name())
        .is_some_and(|n| n.eq_ignore_ascii_case(GUARD_FILE))
}

/// Whether Explorer is this session's shell right now: the shell's window is a visible window of an explorer.exe process.
pub fn explorer_is_shell() -> bool {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
    use windows::Win32::UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId, IsWindowVisible};
    // SAFETY: plain queries; the process handle is closed here.
    unsafe {
        let hwnd = GetShellWindow();
        if hwnd.0.is_null() || !IsWindowVisible(hwnd).as_bool() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let named = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(process);
        named && Path::new(&String::from_utf16_lossy(&buf[..len as usize])).file_name().is_some_and(|n| n.eq_ignore_ascii_case("explorer.exe"))
    }
}

/// The event a guard watching this session's shell keeps open for its whole life (its escape chord's, see rf-shellguard's `main`).
pub const GUARD_EVENT: &str = "Local\\rustyfiles-shellguard-escape";

/// Whether a guard may be watching this session's shell: its event can be opened, or any `rustyfiles-shellguard.exe` runs in this
/// session. The process counts too because a guard Winlogon has just started makes its event only after it has started the app in
/// the background (the sign-in of 2026-12-11: that app saw no event, started a second guard, the two shell hosts met, and the first
/// guard fell back to Explorer with the Shell value deleted). After an update none runs at all: Velopack ends them all.
pub fn guard_running() -> bool {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
    use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
    use windows::Win32::System::Threading::{GetCurrentProcessId, OpenEventW, SYNCHRONIZATION_SYNCHRONIZE};
    let name: Vec<u16> = GUARD_EVENT.encode_utf16().chain(Some(0)).collect();
    // SAFETY: `name` is NUL-terminated; every handle opened is closed here.
    unsafe {
        if let Ok(h) = OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, windows::core::PCWSTR(name.as_ptr())) {
            let _ = CloseHandle(h);
            return true;
        }
        let mut mine = 0u32;
        let _ = ProcessIdToSessionId(GetCurrentProcessId(), &mut mine);
        // a list that cannot be read counts as "a guard runs": starting a second one is the harm to avoid
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return true };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = false;
        let mut more = Process32FirstW(snap, &mut e).is_ok();
        while more {
            let n = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            if String::from_utf16_lossy(&e.szExeFile[..n]).eq_ignore_ascii_case(GUARD_FILE) {
                let mut session = u32::MAX;
                if ProcessIdToSessionId(e.th32ProcessID, &mut session).is_err() || session == mine {
                    found = true;
                    break;
                }
            }
            more = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
        found
    }
}

/// Starts `guard` as this session's shell, the way Winlogon starts it at sign-in: its own process, no console, its working folder
/// the user's profile (one inside the install folder would keep the next update from replacing it), and without the shell host's
/// ready event in its environment (the guard makes its own).
pub fn start_guard(guard: &Path) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    let mut cmd = std::process::Command::new(guard);
    if let Some(home) = std::env::var_os("USERPROFILE").filter(|h| !h.is_empty()) {
        cmd.current_dir(home);
    }
    cmd.env_remove(crate::shellhost::ready::VAR)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
        .spawn()
        .map(|_| ())
}

/// Checks that `path` is a readable PE executable (`MZ` DOS header + `PE\0\0` NT header).
fn is_valid_pe(path: &Path) -> Result<(), String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).map_err(|e| format!("cannot open {}: {e}", path.display()))?;
    let mut dos = [0u8; 64];
    f.read_exact(&mut dos).map_err(|e| format!("{} is too small to be a Windows executable: {e}", path.display()))?;
    if &dos[0..2] != b"MZ" {
        return Err(format!("{} does not have an MZ executable header", path.display()));
    }
    let pe_off = u32::from_le_bytes([dos[60], dos[61], dos[62], dos[63]]) as u64;
    f.seek(SeekFrom::Start(pe_off)).map_err(|e| format!("invalid PE offset in {}: {e}", path.display()))?;
    let mut sig = [0u8; 4];
    f.read_exact(&mut sig).map_err(|e| format!("cannot read PE signature in {}: {e}", path.display()))?;
    if &sig != b"PE\0\0" {
        return Err(format!("{} does not have a valid PE signature", path.display()));
    }
    Ok(())
}

/// Pre-activation check before switching Windows' shell to `guard`: verifies both `exe` and `guard` are present valid PE
/// binaries, signature trust matches (never allowing an invalid signature, or an unsigned guard beside a signed app),
/// and `guard --check` runs cleanly with the expected version and ready-signal self-check. Blocking; run off the UI thread.
pub fn verify_guard_ready(exe: &Path, guard: &Path, expected_version: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    use std::time::{Duration, Instant};
    if !exe.is_file() {
        return Err(format!("host executable not found: {}", exe.display()));
    }
    if !guard.is_file() {
        return Err(format!("shell guard not found: {}", guard.display()));
    }
    is_valid_pe(exe)?;
    is_valid_pe(guard)?;

    // Signature check: a tampered/untrusted signature always blocks; a signed app requires a validly signed guard from the same signer.
    let exe_sig = crate::signature::read(exe);
    let guard_sig = crate::signature::read(guard);
    if let Some(gs) = &guard_sig {
        if let Err(reason) = &gs.verdict {
            return Err(format!("shell guard signature is invalid: {reason}"));
        }
    }
    if let Some(es) = &exe_sig {
        if let Err(reason) = &es.verdict {
            return Err(format!("host executable signature is invalid: {reason}"));
        }
        let Some(gs) = &guard_sig else {
            return Err("host executable is signed, but rustyfiles-shellguard.exe is unsigned".into());
        };
        let exe_signer = es.list.first().map(|s| s.signer.as_str()).unwrap_or("");
        let guard_signer = gs.list.first().map(|s| s.signer.as_str()).unwrap_or("");
        if !exe_signer.is_empty() && !guard_signer.is_empty() && !exe_signer.eq_ignore_ascii_case(guard_signer) {
            return Err(format!("signature publisher mismatch: host={exe_signer}, guard={guard_signer}"));
        }
    }

    // Run `guard --check` in an isolated temp state directory with a bounded timeout to verify runnability, version match, and ready event creation.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let probe_dir = std::env::temp_dir().join(format!("rf-guard-preflight-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&probe_dir);
    let mut child = std::process::Command::new(guard)
        .args(["--check", "--state-dir"])
        .arg(&probe_dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("failed to launch {}: {e}", guard.display()))?;
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = std::fs::remove_dir_all(&probe_dir);
                return Err("rustyfiles-shellguard.exe --check timed out".into());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(25)),
            Err(e) => {
                let _ = std::fs::remove_dir_all(&probe_dir);
                return Err(format!("failed waiting for shell guard check: {e}"));
            }
        }
    }
    let output = child.wait_with_output().map_err(|e| format!("failed to read shell guard output: {e}"))?;
    let _ = std::fs::remove_dir_all(&probe_dir);
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(format!("shell guard --check failed ({}): {}{}", output.status, stdout.trim(), stderr.trim()));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let expected = format!("rustyfiles-shellguard {expected_version} ok");
    if !expected_version.is_empty() && !stdout.contains(&expected) {
        return Err(format!("shell guard version mismatch: expected '{expected}', got '{}'", stdout.trim()));
    }
    Ok(())
}

/// Outcome of undoing the shell switch during uninstall: returns `Ok(false)` when Winlogon `Shell` was not ours,
/// `Ok(true)` only when our `Shell` value was confirmed removed/restored AND Explorer is running (or was started),
/// and `Err(reason)` if either the registry undo or starting Explorer failed.
pub fn undo_for_uninstall_in(
    winlogon_key: &str,
    backup_key: &str,
    explorer_running: impl FnOnce() -> bool,
    start_explorer: impl FnOnce() -> std::io::Result<()>,
) -> Result<bool, String> {
    match read_state_in(winlogon_key) {
        ShellState::Missing | ShellState::Foreign(_) => return Ok(false),
        ShellState::AccessError(e) => return Err(format!("could not read Winlogon Shell value: {e}")),
        ShellState::Ours(_) => {}
    }
    let mut errors = Vec::new();
    if let Err(e) = set_in(winlogon_key, backup_key, Path::new(""), false, false) {
        let msg = format!("the Winlogon Shell value could not be restored: {e:#}");
        log::warn!("uninstall: {msg}");
        errors.push(msg);
    }
    if !explorer_running() {
        if let Err(e) = start_explorer() {
            let msg = format!("Explorer could not be started: {e}");
            log::warn!("uninstall: {msg}");
            errors.push(msg);
        }
    }
    if errors.is_empty() {
        Ok(true)
    } else {
        Err(errors.join("; "))
    }
}

/// At uninstall: Windows gets its previous shell (or Explorer) back. Returns `Ok(true)` only when our switch was on
/// and both the registry restore and Explorer availability succeeded; `Ok(false)` when the switch was not ours; `Err`
/// when any step failed.
///
/// WHY (issue 1086: "Uninstall leaves HKCU\...\Winlogon\Shell pointing to deleted rustyfiles-shellguard.exe"). The uninstall took
/// every other change in Windows back but not this one, so the next sign-in tried to start a file that was gone and the user had
/// no desktop and no taskbar until the value was deleted by hand. The value goes first, which is what the next sign-in reads. And
/// when rustyfiles is the shell of THIS session, Explorer is started so that the session is not left with no shell either: with
/// the value gone and no shell running, a started explorer.exe becomes the shell. When Explorer is the shell already (the switch
/// was only set for the next sign-in) nothing is started: a second explorer.exe would just open a folder window.
/// NOT tried on a session whose shell is rustyfiles (the real shell is never switched on this PC).
pub fn undo_for_uninstall() -> Result<bool, String> {
    undo_for_uninstall_in(WINLOGON, BACKUP_KEY, explorer_is_shell, || {
        let root = std::env::var_os("SystemRoot").filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        std::process::Command::new(root.join("explorer.exe")).spawn().map(|_| ())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shell_value_is_ours_when_it_names_the_guard_wherever_it_was_installed() {
        assert!(is_ours(r#""C:\Users\Me\AppData\Local\rustyfiles\current\rustyfiles-shellguard.exe""#));
        assert!(is_ours(r"D:\Apps\RUSTYFILES-SHELLGUARD.EXE"));
        assert!(!is_ours("explorer.exe"));
        assert!(!is_ours(r"C:\Program Files\OtherShell\shell.exe"));
        assert!(!is_ours(r"C:\rustyfiles-shellguard.exe\evil.exe"), "only the executable file name counts, not a folder name");
        assert!(!is_ours(r"cmd.exe /c echo rustyfiles-shellguard.exe"), "arguments naming the guard are not ours");
    }

    #[test]
    fn shell_switch_refuses_foreign_shell_preserves_expand_sz_and_protects_newer_changes() {
        let base = format!(r"Software\rustyfiles-test-shell-{}", std::process::id());
        let winlogon = format!(r"{base}\Winlogon");
        let backup = format!(r"{base}\Backup");
        let _ = windows_registry::CURRENT_USER.remove_tree(&base);
        let guard = Path::new(r"C:\Apps\rustyfiles\rustyfiles-shellguard.exe");

        assert_eq!(read_state_in(&winlogon), ShellState::Missing);

        // Pre-existing foreign REG_EXPAND_SZ shell: refused unless explicitly allowed.
        let k = windows_registry::CURRENT_USER.create(&winlogon).unwrap();
        k.set_expand_string("Shell", r"%SystemRoot%\custom-shell.exe").unwrap();
        assert_eq!(read_state_in(&winlogon), ShellState::Foreign(r"%SystemRoot%\custom-shell.exe".into()));
        assert!(set_in(&winlogon, &backup, guard, true, false).is_err(), "foreign shell must not be overwritten silently");
        assert_eq!(read_state_in(&winlogon), ShellState::Foreign(r"%SystemRoot%\custom-shell.exe".into()));

        // Explicitly allowed: backed up with its type, written, and restored with REG_EXPAND_SZ intact.
        assert!(set_in(&winlogon, &backup, guard, true, true).unwrap());
        assert_eq!(read_state_in(&winlogon), ShellState::Ours(value_for(guard)));
        // Enabling a second time must not overwrite the saved foreign backup with our own value.
        assert!(set_in(&winlogon, &backup, guard, true, false).unwrap());
        assert!(set_in(&winlogon, &backup, guard, false, false).unwrap());
        assert_eq!(read_state_in(&winlogon), ShellState::Foreign(r"%SystemRoot%\custom-shell.exe".into()));
        let restored = windows_registry::CURRENT_USER.open(&winlogon).unwrap().get_value("Shell").unwrap();
        assert!(matches!(restored.ty(), windows_registry::Type::ExpandString), "previous REG_EXPAND_SZ type must be preserved");
        assert!(windows_registry::CURRENT_USER.open(&backup).is_err(), "backup removed only after confirmed restore");

        // Repeated disable is idempotent and leaves foreign shell alone.
        assert!(!set_in(&winlogon, &backup, guard, false, false).unwrap());
        assert_eq!(read_state_in(&winlogon), ShellState::Foreign(r"%SystemRoot%\custom-shell.exe".into()));

        // If user switches to another shell after we enabled, disable must leave the user's newer change alone.
        assert!(set_in(&winlogon, &backup, guard, true, true).unwrap());
        windows_registry::CURRENT_USER.create(&winlogon).unwrap().set_string("Shell", r"C:\NewShell\shell.exe").unwrap();
        assert!(!set_in(&winlogon, &backup, guard, false, false).unwrap());
        assert_eq!(read_state_in(&winlogon), ShellState::Foreign(r"C:\NewShell\shell.exe".into()));

        let _ = windows_registry::CURRENT_USER.remove_tree(&base);
    }

    #[test]
    fn undo_for_uninstall_reports_errors_and_only_acts_on_ours() {
        let base = format!(r"Software\rustyfiles-test-uninstall-{}", std::process::id());
        let winlogon = format!(r"{base}\Winlogon");
        let backup = format!(r"{base}\Backup");
        let _ = windows_registry::CURRENT_USER.remove_tree(&base);
        let guard = Path::new(r"C:\Apps\rustyfiles\rustyfiles-shellguard.exe");

        // Not set: Ok(false), Explorer not started.
        assert_eq!(undo_for_uninstall_in(&winlogon, &backup, || false, || panic!("must not start")).unwrap(), false);

        // Set to ours, Explorer fails to start: must return Err, not Ok(true).
        set_in(&winlogon, &backup, guard, true, false).unwrap();
        let err = undo_for_uninstall_in(&winlogon, &backup, || false, || Err(std::io::Error::other("spawn failed")));
        assert!(err.is_err(), "failed Explorer start must report error");
        assert_eq!(read_state_in(&winlogon), ShellState::Missing, "Shell value still removed before reporting Explorer error");

        // Set to ours, Explorer starts cleanly: Ok(true).
        set_in(&winlogon, &backup, guard, true, false).unwrap();
        assert_eq!(undo_for_uninstall_in(&winlogon, &backup, || false, || Ok(())).unwrap(), true);
        assert_eq!(read_state_in(&winlogon), ShellState::Missing);

        let _ = windows_registry::CURRENT_USER.remove_tree(&base);
    }

    /// (on a developer's or CI's ordinary session Explorer is the shell; where the tests run with no desktop there is no shell
    /// window at all and the answer is no)
    #[test]
    fn the_shell_question_answers_without_failing() {
        let _ = explorer_is_shell();
    }

    #[test]
    fn the_value_is_the_guard_in_quotes_and_is_recognised_either_way() {
        let g = Path::new(r"C:\Users\Me\AppData\Local\rustyfiles\current\rustyfiles-shellguard.exe");
        assert_eq!(value_for(g), r#""C:\Users\Me\AppData\Local\rustyfiles\current\rustyfiles-shellguard.exe""#);
        assert!(names_guard(&value_for(g), g));
        assert!(names_guard(r"c:\users\me\appdata\local\rustyfiles\current\RUSTYFILES-SHELLGUARD.EXE", g));
        assert!(!names_guard("explorer.exe", g));
    }

    #[test]
    fn shell_app_runtime_path_falls_back_to_c_windows() {
        use std::ffi::OsStr;
        assert_eq!(shell_app_runtime_path_in(None), Path::new(r"C:\Windows\System32\ShellAppRuntime.exe"));
        assert_eq!(shell_app_runtime_path_in(Some(OsStr::new(""))), Path::new(r"C:\Windows\System32\ShellAppRuntime.exe"));
        assert_eq!(shell_app_runtime_path_in(Some(OsStr::new(r"D:\Win"))), Path::new(r"D:\Win\System32\ShellAppRuntime.exe"));
    }
}
