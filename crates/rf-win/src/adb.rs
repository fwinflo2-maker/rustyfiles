//! Windows side of `adb://` browsing (issue 1677): holds the off-by-default Settings switch
//! and optional `adb.exe` path, starts the local ADB server on demand (`adb start-server`,
//! `CREATE_NO_WINDOW`) only when the switch is on and `127.0.0.1:5037` refuses the connection,
//! and maps device/folder listings to `rf_core::Entry`.
//!
//! Blocking: never call on the UI thread.

use std::io;
use std::net::SocketAddr;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use rf_core::adb::{self as core_adb, AdbTarget, DEFAULT_ADDR, DownloadOutcome};
use rf_core::entry::{Entry, EntryKind, attrs};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const START_TIMEOUT: Duration = Duration::from_secs(10);

/// Off by default (`PRIVACY.md`, issue 1677): while false, nothing connects to `127.0.0.1:5037`
/// or runs `adb`.
static ENABLED: AtomicBool = AtomicBool::new(false);
static PROGRAM: Mutex<String> = Mutex::new(String::new());
static START_LOCK: Mutex<()> = Mutex::new(());
static OPEN_SEQ: AtomicU64 = AtomicU64::new(1);

/// Synchronised from `Settings::apply_side_effects`.
pub fn configure(enabled: bool, program: &str) {
    ENABLED.store(enabled, Ordering::Relaxed);
    *PROGRAM.lock().unwrap_or_else(|e| e.into_inner()) = program.trim().trim_matches('"').to_string();
}

pub fn is_enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

fn chosen_program() -> String {
    let p = PROGRAM.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if p.is_empty() { "adb".to_string() } else { p }
}

pub fn is_adb(p: &Path) -> bool {
    core_adb::is_adb(p)
}

pub fn is_adb_str(s: &str) -> bool {
    core_adb::is_adb_str(s)
}

fn disabled_err() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        crate::tr::tr("ADB browsing is off. Turn it on in Settings › Advanced › Developer tools."),
    )
}

fn start_adb_server(program: &str) -> io::Result<()> {
    let mut child = Command::new(program)
        .arg("start-server")
        .current_dir(std::env::temp_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    crate::tr::tr("Could not connect to the ADB server on 127.0.0.1:5037, and adb was not found. Start adb or choose adb.exe in Settings › Advanced › Developer tools."),
                )
            } else {
                io::Error::new(e.kind(), format!("adb start-server: {e}"))
            }
        })?;

    let began = Instant::now();
    loop {
        match child.try_wait()? {
            Some(status) if status.success() => return Ok(()),
            Some(status) => {
                return Err(io::Error::other(format!("adb start-server exited with {status}")));
            }
            None if began.elapsed() >= START_TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(io::Error::new(io::ErrorKind::TimedOut, "adb start-server timed out"));
            }
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

fn with_server_using<T>(
    start_lock: &Mutex<()>,
    enabled: bool,
    addr: SocketAddr,
    allow_autostart: bool,
    mut is_listening: impl FnMut(SocketAddr) -> bool,
    mut start: impl FnMut() -> io::Result<()>,
    mut op: impl FnMut(SocketAddr) -> io::Result<T>,
) -> io::Result<T> {
    if !enabled {
        return Err(disabled_err());
    }
    match op(addr) {
        Err(e) if allow_autostart && e.kind() == io::ErrorKind::ConnectionRefused => {
            {
                let _guard = start_lock.lock().unwrap_or_else(|e| e.into_inner());
                if !is_listening(addr) {
                    start()?;
                }
            }
            op(addr)
        }
        other => other,
    }
}

fn with_server<T>(
    enabled: bool,
    addr: SocketAddr,
    allow_autostart: bool,
    op: impl FnMut(SocketAddr) -> io::Result<T>,
) -> io::Result<T> {
    with_server_using(
        &START_LOCK,
        enabled,
        addr,
        allow_autostart,
        |a| std::net::TcpStream::connect_timeout(&a, Duration::from_millis(200)).is_ok(),
        || start_adb_server(&chosen_program()),
        op,
    )
}

fn list_at(enabled: bool, addr: SocketAddr, allow_autostart: bool, url: &str) -> io::Result<Vec<Entry>> {
    if !enabled {
        return Err(disabled_err());
    }
    let target = AdbTarget::parse(url)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, crate::tr::tr("invalid ADB address")))?;
    with_server(enabled, addr, allow_autostart, |a| match &target {
        AdbTarget::Devices => {
            let devices = core_adb::list_devices(a)?;
            let mut online = Vec::new();
            let mut unauthorized = None;
            let mut offline = None;
            for d in devices {
                if d.is_online() {
                    let mut e = Entry::new(&d.serial, EntryKind::Dir, 0, 0, 0, attrs::DIRECTORY);
                    let label = d.display_label();
                    if label != d.serial {
                        e.label = Some(label.into());
                    }
                    online.push(e);
                } else if d.state == "unauthorized" && unauthorized.is_none() {
                    unauthorized = Some(d.serial);
                } else if offline.is_none() {
                    offline = Some((d.serial, d.state));
                }
            }
            if online.is_empty() {
                if let Some(s) = unauthorized {
                    return Err(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        crate::tr::tr("Allow USB debugging on the Android device ({serial} is unauthorized)").replace("{serial}", &s),
                    ));
                }
                if let Some((s, st)) = offline {
                    return Err(io::Error::new(
                        io::ErrorKind::NotConnected,
                        format!("{s}: {st}"),
                    ));
                }
            }
            Ok(online)
        }
        AdbTarget::Path { serial, path } => core_adb::list_dir(a, serial, path),
    })
}

fn download_with_progress_at(
    enabled: bool,
    addr: SocketAddr,
    allow_autostart: bool,
    url: &str,
    dest: &Path,
    is_cancelled: &dyn Fn() -> bool,
    on_progress: &mut dyn FnMut(u64, u64),
) -> io::Result<DownloadOutcome> {
    if !enabled {
        return Err(disabled_err());
    }
    if is_cancelled() {
        return Ok(DownloadOutcome::Cancelled);
    }
    let Some(AdbTarget::Path { serial, path }) = AdbTarget::parse(url) else {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, crate::tr::tr("invalid ADB address")));
    };
    with_server(enabled, addr, allow_autostart, |a| {
        core_adb::download_file_with_progress(a, &serial, &path, dest, is_cancelled, on_progress)
    })
}

fn download_at(enabled: bool, addr: SocketAddr, allow_autostart: bool, url: &str, dest: &Path) -> io::Result<()> {
    download_with_progress_at(enabled, addr, allow_autostart, url, dest, &|| false, &mut |_, _| {}).map(|_| ())
}

/// Lists an `adb://` folder (or `adb://` connected devices). Refuses without touching the
/// network or starting `adb` when the Settings switch is off.
pub fn list(url: &str) -> io::Result<Vec<Entry>> {
    list_at(is_enabled(), DEFAULT_ADDR, true, url)
}

/// Downloads an `adb://<serial>/path` file to `dest`. Refuses without touching the network or
/// starting `adb` when the Settings switch is off.
pub fn download(url: &str, dest: &Path) -> io::Result<()> {
    download_at(is_enabled(), DEFAULT_ADDR, true, url, dest)
}

/// [`download`] with cancellation and byte-level progress callbacks (`(written, total)` against
/// `STA2`/`STAT` size) for Status Center opens (issue 1677).
pub fn download_with_progress(
    url: &str,
    dest: &Path,
    is_cancelled: &dyn Fn() -> bool,
    on_progress: &mut dyn FnMut(u64, u64),
) -> io::Result<DownloadOutcome> {
    download_with_progress_at(is_enabled(), DEFAULT_ADDR, true, url, dest, is_cancelled, on_progress)
}

/// Turns an Android file name into a safe Windows leaf name for `%TEMP%\rustyfiles-adb` when
/// opening a file, keeping its extension intact even if the name has `:` (`12:30:00.png`) or
/// matches a reserved DOS device (`CON.txt`).
pub fn safe_temp_name(raw: &str) -> String {
    let trimmed = raw.trim_matches(['/', '\\']);
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        return "adb-item".to_string();
    }
    let mut clean: String = trimmed
        .chars()
        .map(|c| {
            if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    const MAX_TEMP_CHARS: usize = 120;
    const MAX_EXT_CHARS: usize = 24;
    if clean.chars().count() > MAX_TEMP_CHARS {
        let ext = match clean.rsplit_once('.') {
            Some((stem, e)) if !stem.is_empty() && !e.is_empty() && e.chars().count() <= MAX_EXT_CHARS => Some(e),
            _ => None,
        };
        clean = match ext {
            Some(e) => {
                let keep = MAX_TEMP_CHARS.saturating_sub(e.chars().count() + 1);
                let prefix: String = clean.chars().take(keep).collect();
                format!("{prefix}.{e}")
            }
            None => clean.chars().take(MAX_TEMP_CHARS).collect(),
        };
    }
    if clean.ends_with(['.', ' ']) {
        clean.pop();
        clean.push('_');
    }
    let stem = clean.split('.').next().unwrap_or(&clean).trim_end_matches(' ');
    if matches!(
        stem.to_ascii_uppercase().as_str(),
        "CON" | "PRN" | "AUX" | "NUL"
            | "COM1" | "COM2" | "COM3" | "COM4" | "COM5" | "COM6" | "COM7" | "COM8" | "COM9"
            | "LPT1" | "LPT2" | "LPT3" | "LPT4" | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9"
    ) {
        clean.insert(0, '_');
    }
    clean
}

fn temp_root() -> PathBuf {
    std::env::temp_dir().join("rustyfiles-adb")
}

/// Returns a unique temporary destination under `%TEMP%\rustyfiles-adb\<pid>-<seq>\<safe_temp_name>`
/// for opening a file from an Android device, so two files with the same leaf name (or one locked
/// open in a viewer) never collide or fail `fs::rename` (issue 1677).
pub fn temp_open_path(raw: &str) -> io::Result<PathBuf> {
    let seq = OPEN_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = temp_root().join(format!("{}-{seq}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    Ok(dir.join(safe_temp_name(raw)))
}

fn parse_temp_dir_pid(name: &str) -> Option<u32> {
    let (pid_str, seq_str) = name.split_once('-')?;
    let pid = pid_str.parse::<u32>().ok()?;
    let _seq = seq_str.parse::<u64>().ok()?;
    Some(pid)
}

fn pid_is_running(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, STILL_ACTIVE};
    use windows::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    // SAFETY: the handle is closed before returning.
    unsafe {
        match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            Ok(h) => {
                let mut code = 0u32;
                let alive = GetExitCodeProcess(h, &mut code).is_ok() && code == STILL_ACTIVE.0 as u32;
                let _ = CloseHandle(h);
                alive
            }
            // Access denied means another (e.g. elevated) live process holds this PID: leave its folder alone.
            Err(e) => e.code() == ERROR_ACCESS_DENIED.to_hresult(),
        }
    }
}

fn cleanup_own_temp_dirs_in(root: &Path, my_pid: u32) {
    let Ok(entries) = std::fs::read_dir(root) else { return };
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else { continue };
        if !ft.is_dir() || ft.is_symlink() {
            continue;
        }
        if entry.file_name().to_str().and_then(parse_temp_dir_pid) == Some(my_pid) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
    let _ = std::fs::remove_dir(root);
}

fn cleanup_stale_temp_dirs_in(root: &Path, my_pid: u32, is_running: impl Fn(u32) -> bool) {
    let Ok(entries) = std::fs::read_dir(root) else { return };
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else { continue };
        if !ft.is_dir() || ft.is_symlink() {
            continue;
        }
        let Some(pid) = entry.file_name().to_str().and_then(parse_temp_dir_pid) else { continue };
        if pid != my_pid && !is_running(pid) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
    let _ = std::fs::remove_dir(root);
}

/// Removes this process's `%TEMP%\rustyfiles-adb\<pid>-*` folders on app exit (issue 1677).
/// Best-effort: files still locked open by an external viewer stay for a later startup sweep.
pub fn cleanup_own_temp_dirs() {
    cleanup_own_temp_dirs_in(&temp_root(), std::process::id());
}

/// Removes `%TEMP%\rustyfiles-adb\<pid>-*` folders belonging to processes that no longer run
/// (issue 1677). Called off the UI thread at startup; does nothing if the folder does not exist.
pub fn cleanup_stale_temp_dirs() {
    cleanup_stale_temp_dirs_in(&temp_root(), std::process::id(), pid_is_running);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn while_off_nothing_connects_or_starts_adb() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let accepts = Arc::new(AtomicUsize::new(0));

        let err1 = list_at(false, addr, true, "adb://").unwrap_err();
        assert_eq!(err1.kind(), io::ErrorKind::PermissionDenied);

        let dest = std::env::temp_dir().join("rf-adb-off-test.txt");
        let err2 = download_at(false, addr, true, "adb://SER/sdcard/a.txt", &dest).unwrap_err();
        assert_eq!(err2.kind(), io::ErrorKind::PermissionDenied);

        if listener.accept().is_ok() {
            accepts.fetch_add(1, Ordering::SeqCst);
        }
        assert_eq!(accepts.load(Ordering::SeqCst), 0, "must never connect while the ADB switch is off");
        assert!(!dest.exists());
    }

    #[test]
    fn concurrent_connection_refused_starts_server_once() {
        use std::sync::Barrier;

        let lock = Arc::new(Mutex::new(()));
        let started = Arc::new(AtomicBool::new(false));
        let starts = Arc::new(AtomicUsize::new(0));
        let barrier = Arc::new(Barrier::new(4));

        let mut handles = Vec::new();
        for id in 0..4usize {
            let (lock, started, starts, barrier) = (lock.clone(), started.clone(), starts.clone(), barrier.clone());
            handles.push(std::thread::spawn(move || {
                with_server_using(
                    &lock,
                    true,
                    DEFAULT_ADDR,
                    true,
                    |_| started.load(Ordering::SeqCst),
                    || {
                        starts.fetch_add(1, Ordering::SeqCst);
                        std::thread::sleep(Duration::from_millis(40));
                        started.store(true, Ordering::SeqCst);
                        Ok(())
                    },
                    |_| {
                        if !started.load(Ordering::SeqCst) {
                            // Ensure all 4 threads hit ConnectionRefused before any starts the server.
                            barrier.wait();
                            return Err(io::Error::new(io::ErrorKind::ConnectionRefused, "not running yet"));
                        }
                        Ok(id)
                    },
                )
            }));
        }
        let mut results: Vec<usize> = handles.into_iter().map(|h| h.join().unwrap().unwrap()).collect();
        results.sort_unstable();
        assert_eq!(results, vec![0, 1, 2, 3]);
        assert_eq!(starts.load(Ordering::SeqCst), 1, "concurrent callers must only spawn adb start-server once");
    }

    #[test]
    fn safe_temp_name_handles_android_timestamps_and_windows_reserved_names() {
        assert_eq!(safe_temp_name("IMG_20261210.jpg"), "IMG_20261210.jpg");
        assert_eq!(safe_temp_name("Screenshot_12:30:00.png"), "Screenshot_12_30_00.png");
        assert_eq!(safe_temp_name("CON.txt"), "_CON.txt");
        assert_eq!(safe_temp_name("CON .txt"), "_CON .txt");
        assert_eq!(safe_temp_name("aux   .log"), "_aux   .log");
        assert_eq!(safe_temp_name("nul"), "_nul");
        assert_eq!(safe_temp_name("trailing."), "trailing_");
        assert_eq!(safe_temp_name(".."), "adb-item");
        assert_eq!(safe_temp_name(""), "adb-item");

        let long_name = format!("{}.pdf", "a".repeat(240));
        let shortened = safe_temp_name(&long_name);
        assert!(shortened.chars().count() <= 120, "got {} chars", shortened.chars().count());
        assert!(shortened.ends_with(".pdf"), "extension must stay intact: {shortened}");

        let long_unicode = format!("{}.png", "ảnh_".repeat(60));
        let shortened_u = safe_temp_name(&long_unicode);
        assert!(shortened_u.chars().count() <= 120);
        assert!(shortened_u.ends_with(".png"));

        let a = temp_open_path("doc.pdf").unwrap();
        let b = temp_open_path("doc.pdf").unwrap();
        assert_ne!(a, b, "each open gets its own subfolder so locked/same-named files never collide");
        assert_eq!(a.file_name().and_then(|n| n.to_str()), Some("doc.pdf"));
        assert_eq!(b.file_name().and_then(|n| n.to_str()), Some("doc.pdf"));
        let _ = std::fs::remove_dir_all(a.parent().unwrap());
        let _ = std::fs::remove_dir_all(b.parent().unwrap());
    }

    #[test]
    fn temp_cleanup_removes_own_on_exit_and_dead_pids_on_start() {
        let root = std::env::temp_dir().join(format!("rf-adb-cleanup-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);

        let own1 = root.join("100-1");
        let own2 = root.join("100-2");
        let live = root.join("200-1");
        let dead = root.join("300-1");
        let unrelated = root.join("keep-me");
        for d in [&own1, &own2, &live, &dead, &unrelated] {
            std::fs::create_dir_all(d).unwrap();
            std::fs::write(d.join("file.bin"), b"abc").unwrap();
        }

        // Startup sweep: removes dead PIDs only, keeps own PID, live PIDs, and unrelated folders.
        cleanup_stale_temp_dirs_in(&root, 100, |pid| pid == 200);
        assert!(own1.exists());
        assert!(own2.exists());
        assert!(live.exists());
        assert!(!dead.exists(), "stale dead-PID folder must be removed");
        assert!(unrelated.exists(), "unrelated folder must stay untouched");

        // Exit cleanup: removes only this process's `<pid>-<seq>` folders.
        cleanup_own_temp_dirs_in(&root, 100);
        assert!(!own1.exists());
        assert!(!own2.exists());
        assert!(live.exists(), "another process's folder must stay untouched on exit");
        assert!(unrelated.exists());

        // Real OS check: current PID is running, PID 0 and an exited child process PID are not.
        assert!(pid_is_running(std::process::id()));
        assert!(!pid_is_running(0));
        let mut child = Command::new(std::env::current_exe().unwrap())
            .arg("--help")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .unwrap();
        let dead_pid = child.id();
        let _ = child.wait();
        assert!(!pid_is_running(dead_pid), "exited child process {dead_pid} must not report as running");

        // When no folders remain, the root folder itself is tidied up too.
        let _ = std::fs::remove_dir_all(&live);
        let _ = std::fs::remove_dir_all(&unrelated);
        let sole = root.join("100-9");
        std::fs::create_dir_all(&sole).unwrap();
        cleanup_own_temp_dirs_in(&root, 100);
        assert!(!root.exists(), "empty rustyfiles-adb root should be removed");
    }

    /// Read-only live device check when `RF_ADB_TEST=1` is set and an Android phone is attached.
    #[test]
    fn live_device() {
        if std::env::var_os("RF_ADB_TEST").is_none() {
            return;
        }
        let devices = list_at(true, DEFAULT_ADDR, false, "adb://").expect("adb:// list");
        assert!(!devices.is_empty(), "expected at least one online Android device");
        let serial = devices[0].name.to_string();
        eprintln!("device: {} (label={:?})", serial, devices[0].label);

        let root = list_at(true, DEFAULT_ADDR, false, &format!("adb://{serial}/")).expect("root list");
        let sdcard_link = root.iter().find(|e| &*e.name == "sdcard").expect("/sdcard in root");
        assert!(sdcard_link.is_dir(), "/sdcard symlink must resolve to Dir");

        let sdcard = list_at(true, DEFAULT_ADDR, false, &format!("adb://{serial}")).expect("/sdcard list");
        eprintln!("/sdcard has {} entries", sdcard.len());
        assert!(!sdcard.is_empty());

        // Unreadable folder (/data) must report PermissionDenied, not an empty folder
        let data_err = list_at(true, DEFAULT_ADDR, false, &format!("adb://{serial}/data")).unwrap_err();
        assert_eq!(data_err.kind(), io::ErrorKind::PermissionDenied, "expected PermissionDenied on /data, got {data_err:?}");

        // Missing folder must report NotFound
        let missing_err = list_at(true, DEFAULT_ADDR, false, &format!("adb://{serial}/sdcard/__rf_no_such_dir_1677__")).unwrap_err();
        assert_eq!(missing_err.kind(), io::ErrorKind::NotFound, "expected NotFound, got {missing_err:?}");

        // Symlink-heavy directory (/system/bin) must list cleanly
        let bin = list_at(true, DEFAULT_ADDR, false, &format!("adb://{serial}/system/bin")).expect("/system/bin list");
        eprintln!("/system/bin has {} entries ({} links)", bin.len(), bin.iter().filter(|e| e.link).count());
        assert!(!bin.is_empty());

        // `shell:` v1 subshell wrapper must preserve `exit N` codes and accept empty commands on real Android mksh
        let v1_out = core_adb::run_shell(DEFAULT_ADDR, &serial, false, "exit 13").expect("shell v1 exit 13");
        assert_eq!(v1_out.exit_code, 13);
        let v1_empty = core_adb::run_shell(DEFAULT_ADDR, &serial, false, "").expect("shell v1 empty");
        assert_eq!(v1_empty.exit_code, 0);

        // Listing a regular file must fail with Not a directory (InvalidInput)
        let not_dir = list_at(true, DEFAULT_ADDR, false, &format!("adb://{serial}/system/bin/sh")).unwrap_err();
        assert_eq!(not_dir.kind(), io::ErrorKind::InvalidInput, "expected InvalidInput on file, got {not_dir:?}");

        // Read-only download of a directory must fail cleanly without creating a temp file
        let dir_dest = std::env::temp_dir().join(format!("rf-adb-live-dir-{}.tmp", std::process::id()));
        let _ = std::fs::remove_file(&dir_dest);
        let dir_dl = download_at(true, DEFAULT_ADDR, false, &format!("adb://{serial}/sdcard"), &dir_dest).unwrap_err();
        assert_eq!(dir_dl.kind(), io::ErrorKind::InvalidInput);
        assert!(!dir_dest.exists());

        // Read-only download of `/system/build.prop` (or the first small file in `/sdcard/Download`) into `%TEMP%`
        let dest = std::env::temp_dir().join(format!("rf-adb-live-{}.tmp", std::process::id()));
        let _ = std::fs::remove_file(&dest);
        if download_at(true, DEFAULT_ADDR, false, &format!("adb://{serial}/system/build.prop"), &dest).is_ok() {
            let len = std::fs::metadata(&dest).unwrap().len();
            eprintln!("downloaded /system/build.prop ({len} bytes)");
            assert!(len > 0);
            let _ = std::fs::remove_file(&dest);
        } else if let Ok(dl) = list_at(true, DEFAULT_ADDR, false, &format!("adb://{serial}/sdcard/Download")) {
            if let Some(f) = dl.iter().find(|e| !e.is_dir() && e.size > 0 && e.size <= 4 * 1024 * 1024) {
                download_at(true, DEFAULT_ADDR, false, &format!("adb://{serial}/sdcard/Download/{}", f.name), &dest).expect("live download");
                let len = std::fs::metadata(&dest).unwrap().len();
                eprintln!("downloaded /sdcard/Download/{} ({len} bytes)", f.name);
                assert_eq!(len, f.size);
                let _ = std::fs::remove_file(&dest);
            }
            if let Some(u) = dl
                .iter()
                .find(|e| !e.is_dir() && e.size > 0 && e.size <= 4 * 1024 * 1024 && (!e.name.is_ascii() || e.name.contains(' ')))
            {
                let u_dest = temp_open_path(&u.name).expect("temp_open_path utf8");
                download_at(true, DEFAULT_ADDR, false, &format!("adb://{serial}/sdcard/Download/{}", u.name), &u_dest).expect("live utf8 download");
                let len = std::fs::metadata(&u_dest).unwrap().len();
                eprintln!("downloaded unicode/space /sdcard/Download/{} ({len} bytes)", u.name);
                assert_eq!(len, u.size);
                let _ = std::fs::remove_dir_all(u_dest.parent().unwrap());
            }
        }
    }
}
