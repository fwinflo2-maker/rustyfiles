//! Explorer windows that other programs open, taken over: the window is read (its folder and the selected item), kept alive
//! while rustyfiles confirms opening the same place, and closed ONLY after confirmation (restored on failure). An option, off by default.
//!
//! WHY (issue 37: download managers such as IDM and Mister Download Manager opened File Explorer for "Open containing folder"
//! although rustyfiles is the default file manager). Such a program starts `explorer.exe /select,"<file>"` by name, so nothing
//! that decides the default is asked; the only thing rustyfiles can do is notice the window that appears.
//!
//! HOW. A WinEvent hook (out of context, no code in Explorer) reports every window shown; a top-level `CabinetWClass` window not
//! seen before is looked at a moment later (its view has to be there), through the shell's list of its windows. A window whose
//! folder is no file-system folder (This PC, Control Panel), matches a configured path/app exclusion or a SOLIDWORKS PDM vault,
//! or appears while rustyfiles itself is opening Explorer ([`quiet_for`]), is left alone.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EVENT_OBJECT_SHOW, GA_ROOT, GetAncestor, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, KillTimer, MSG, OBJID_WINDOW, PostMessageW, SW_HIDE,
    SW_SHOW, SetTimer, ShowWindow, TranslateMessage, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_CLOSE, WM_TIMER,
};

/// Where an Explorer window was: its folder, and the item selected in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Caught {
    pub folder: PathBuf,
    pub selected: Option<PathBuf>,
}

/// Exclusions evaluated before taking over an Explorer window or direct folder association.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exclusions {
    /// Leave SOLIDWORKS PDM vault views to File Explorer (shell namespace extension relies on Explorer).
    pub exclude_pdm_vaults: bool,
    /// Folder prefixes that must always remain in File Explorer.
    pub excluded_paths: Vec<String>,
    /// Executable names (e.g. `sldworks.exe`) whose triggered Explorer windows must stay in File Explorer.
    pub excluded_apps: Vec<String>,
}

impl Default for Exclusions {
    fn default() -> Self {
        Self { exclude_pdm_vaults: true, excluded_paths: Vec::new(), excluded_apps: Vec::new() }
    }
}

/// Result of handing a caught Explorer window to rustyfiles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaughtOutcome {
    CloseExplorer,
    RestoreExplorer,
}

/// Pure decision: only close the original Explorer window when rustyfiles explicitly confirmed opening the location.
pub fn finalize_caught(confirmed: bool) -> CaughtOutcome {
    if confirmed { CaughtOutcome::CloseExplorer } else { CaughtOutcome::RestoreExplorer }
}

static ON: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicBool = AtomicBool::new(false);
/// Until when (milliseconds since 1970) a new Explorer window is left alone: rustyfiles is opening one itself.
static QUIET_UNTIL: AtomicU64 = AtomicU64::new(0);
static HANDLER: Mutex<Option<Arc<dyn Fn(Caught) -> bool + Send + Sync>>> = Mutex::new(None);
static EXCLUSIONS: Mutex<Exclusions> = Mutex::new(Exclusions { exclude_pdm_vaults: true, excluded_paths: Vec::new(), excluded_apps: Vec::new() });

/// How long after it appears a window is read (Explorer fills its view after showing the frame).
const SETTLE: Duration = Duration::from_millis(600);
/// How long a window that is not ready yet is tried again.
const GIVE_UP: Duration = Duration::from_secs(4);
/// SOLIDWORKS PDM (Enterprise PDM / Conisio) shell folder extension CLSID found in vault `desktop.ini`.
const SOLIDWORKS_PDM_CLSID: &str = "{630222a2-c53a-40a6-94f2-09f230e3b2e5}";

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Updates the active path, app, and SOLIDWORKS PDM exclusion rules.
pub fn set_exclusions(exclusions: Exclusions) {
    if let Ok(mut guard) = EXCLUSIONS.lock() {
        *guard = exclusions;
    }
}

/// Snapshot of the current exclusion rules.
pub fn exclusions() -> Exclusions {
    EXCLUSIONS.lock().map(|g| g.clone()).unwrap_or_default()
}

fn normalize_path_cmp(s: &str) -> String {
    let trimmed = s.trim().trim_matches('"').strip_prefix(r"\\?\").unwrap_or(s.trim().trim_matches('"'));
    trimmed.replace('/', "\\").trim_end_matches('\\').to_ascii_lowercase()
}

/// Whether `path` equals `prefix` or is nested inside `prefix` on a path-separator boundary (case-insensitive).
pub fn path_matches_prefix(path: &Path, prefix: &str) -> bool {
    let pref = normalize_path_cmp(prefix);
    if pref.is_empty() {
        return false;
    }
    let candidate = normalize_path_cmp(&path.to_string_lossy());
    candidate == pref || candidate.strip_prefix(&pref).is_some_and(|rest| rest.starts_with('\\'))
}

/// Whether `exe_name` matches any entry in `excluded_apps` (case-insensitive, with or without `.exe`).
pub fn is_app_excluded(exe_name: &str, ex: &Exclusions) -> bool {
    let norm = |s: &str| {
        let base = Path::new(s.trim().trim_matches('"')).file_name().and_then(|n| n.to_str()).unwrap_or(s.trim()).to_ascii_lowercase();
        base.strip_suffix(".exe").unwrap_or(&base).to_string()
    };
    let target = norm(exe_name);
    if target.is_empty() {
        return false;
    }
    ex.excluded_apps.iter().any(|entry| {
        let e = norm(entry);
        !e.is_empty() && e == target
    })
}

/// Whether a `desktop.ini` body marks a SOLIDWORKS PDM (Conisio / Enterprise PDM) vault folder.
pub fn is_pdm_desktop_ini(content: &str) -> bool {
    let low = content.to_ascii_lowercase();
    low.contains(SOLIDWORKS_PDM_CLSID) || low.contains("conisio") || low.contains("edmshell")
}

/// Whether `path` lies inside any known SOLIDWORKS PDM vault root.
pub fn path_in_pdm_roots(path: &Path, roots: &[PathBuf]) -> bool {
    roots.iter().any(|r| path_matches_prefix(path, &r.to_string_lossy()))
}

/// Reads registered SOLIDWORKS PDM local vault view roots from HKCU / HKLM (best-effort, read-only).
pub fn pdm_vault_roots() -> Vec<PathBuf> {
    use windows_registry::{CURRENT_USER, Key, LOCAL_MACHINE};
    fn collect_from(root: &Key, key_path: &str, out: &mut Vec<PathBuf>) {
        let Ok(vaults) = root.open(key_path) else { return };
        let Ok(names) = vaults.keys() else { return };
        for name in names {
            if let Ok(sub) = vaults.open(&name) {
                for val_name in ["ShellRoot", "VaultRoot", "RootPath"] {
                    if let Ok(p) = sub.get_string(val_name)
                        && !p.trim().is_empty()
                    {
                        out.push(PathBuf::from(p.trim()));
                    }
                }
            }
        }
    }
    let mut roots = Vec::new();
    for base in [
        r"Software\SolidWorks\Applications\PDMWorks Enterprise\Vaults",
        r"Software\WOW6432Node\SolidWorks\Applications\PDMWorks Enterprise\Vaults",
    ] {
        collect_from(&CURRENT_USER, base, &mut roots);
        collect_from(&LOCAL_MACHINE, base, &mut roots);
    }
    roots
}

/// Detects whether `path` is inside a SOLIDWORKS PDM vault view (via registered vault roots or an ancestor `desktop.ini`
/// referencing the SOLIDWORKS PDM shell namespace extension).
pub fn is_pdm_vault_path(path: &Path) -> bool {
    if path_in_pdm_roots(path, &pdm_vault_roots()) {
        return true;
    }
    let mut cur = Some(path);
    for _ in 0..8 {
        let Some(dir) = cur else { break };
        let ini = dir.join("desktop.ini");
        if let Ok(bytes) = std::fs::read(&ini) {
            let text = if bytes.starts_with(&[0xFF, 0xFE]) {
                let units: Vec<u16> = bytes[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                String::from_utf16_lossy(&units)
            } else {
                String::from_utf8_lossy(&bytes).into_owned()
            };
            if is_pdm_desktop_ini(&text) {
                return true;
            }
        }
        cur = dir.parent();
    }
    false
}

/// Whether `path` must remain in File Explorer according to `exclusions` (explicit path prefixes or SOLIDWORKS PDM vault).
pub fn is_path_excluded(path: &Path, ex: &Exclusions) -> bool {
    if ex.excluded_paths.iter().any(|p| path_matches_prefix(path, p)) {
        return true;
    }
    ex.exclude_pdm_vaults && is_pdm_vault_path(path)
}

/// Convenience check against the active global exclusion configuration.
pub fn is_path_excluded_now(path: &Path) -> bool {
    let ex = exclusions();
    is_path_excluded(path, &ex)
}

fn foreground_exe_name() -> Option<String> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(h);
        if !ok {
            return None;
        }
        let path = PathBuf::from(String::from_utf16_lossy(&buf[..len as usize]));
        path.file_name().and_then(|n| n.to_str()).map(str::to_owned)
    }
}

/// Leaves the Explorer windows that appear in the next `d` alone: rustyfiles is opening Explorer itself (a place it hands back,
/// "Open in File Explorer").
pub fn quiet_for(d: Duration) {
    QUIET_UNTIL.store(now_ms() + d.as_millis() as u64, Ordering::Relaxed);
}

/// Switches the taking over on or off. The first switch on starts the watching thread; `found` must return `true` only once
/// rustyfiles has confirmed opening the location and selection. The original Explorer window is closed ONLY after `found`
/// returns `true`, and shown again if `found` returns `false`.
pub fn set(on: bool, found: impl Fn(Caught) -> bool + Send + Sync + 'static) {
    ON.store(on, Ordering::Relaxed);
    if !on {
        return;
    }
    if let Ok(mut h) = HANDLER.lock() {
        *h = Some(Arc::new(found));
    }
    if STARTED.swap(true, Ordering::Relaxed) {
        return;
    }
    std::thread::Builder::new().name("explorer-catch".into()).spawn(run).ok();
}

thread_local! {
    /// Windows seen (shown at least once), and those waiting to be read: (window, first seen, foreground exe at show).
    static SEEN: std::cell::RefCell<HashSet<isize>> = std::cell::RefCell::new(HashSet::new());
    static WAITING: std::cell::RefCell<Vec<(isize, Instant, Option<String>)>> = const { std::cell::RefCell::new(Vec::new()) };
}

unsafe extern "system" fn on_show(_: HWINEVENTHOOK, _: u32, hwnd: HWND, id_object: i32, id_child: i32, _: u32, _: u32) {
    if id_object != OBJID_WINDOW.0 || id_child != 0 || hwnd.is_invalid() || !ON.load(Ordering::Relaxed) {
        return;
    }
    // top-level Explorer frames only
    if unsafe { GetAncestor(hwnd, GA_ROOT) } != hwnd || crate::look::target::class_of(hwnd) != "CabinetWClass" {
        return;
    }
    let key = hwnd.0 as isize;
    if !SEEN.with(|s| s.borrow_mut().insert(key)) {
        return;
    }
    if now_ms() < QUIET_UNTIL.load(Ordering::Relaxed) {
        return;
    }
    let caller_app = foreground_exe_name().filter(|n| !n.eq_ignore_ascii_case("explorer.exe"));
    if let Some(app) = &caller_app
        && is_app_excluded(app, &exclusions())
    {
        log::info!("explorer catch: left window alone for excluded app {app}");
        return;
    }
    // Hidden at once, while it is read (issue 781: it was seen for about 750 ms before it closed; hidden here, about 18 ms). The
    // shell's list of windows still reads a hidden window. One that turns out not to be ours, is excluded, or fails handover is
    // shown again (`look_at_waiting`).
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
    WAITING.with(|w| w.borrow_mut().push((key, Instant::now(), caller_app)));
}

/// Shows again a window that was hidden while it was read and is not taken over.
fn give_back(key: isize) {
    unsafe {
        let _ = ShowWindow(HWND(key as *mut _), SW_SHOW);
    }
}

fn run() {
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let hook = unsafe {
        SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, None, Some(on_show), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS)
    };
    if hook.is_invalid() {
        log::warn!("explorer catch: the window hook could not be set");
        return;
    }
    // a look at the waiting windows five times a second
    let timer = unsafe { SetTimer(None, 0, 200, None) };
    let mut msg = MSG::default();
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
        if msg.message == WM_TIMER {
            look_at_waiting();
            continue;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    let _ = unsafe { KillTimer(None, timer) };
}

fn look_at_waiting() {
    let due: Vec<(isize, Instant, Option<String>)> = WAITING.with(|w| w.borrow().iter().filter(|(_, t, _)| t.elapsed() >= SETTLE).cloned().collect());
    for (key, first, caller_app) in due {
        if !ON.load(Ordering::Relaxed) {
            // switched off meanwhile: every window still waiting is shown again
            for (k, _, _) in WAITING.with(|w| std::mem::take(&mut *w.borrow_mut())) {
                give_back(k);
            }
            return;
        }
        use crate::look::target::ExplorerPlace;
        let done = match crate::look::target::explorer_place_now(key) {
            ExplorerPlace::Folder(c) => {
                let ex = exclusions();
                if caller_app.as_deref().is_some_and(|a| is_app_excluded(a, &ex)) || is_path_excluded(&c.folder, &ex) {
                    log::info!("explorer catch: leaving excluded folder {:?} in Explorer", c.folder);
                    give_back(key);
                } else {
                    let handler = HANDLER.lock().ok().and_then(|h| h.clone());
                    match handler {
                        Some(f) => {
                            // Hand off off the hook thread so we never block WinEvent processing, and close Explorer ONLY after confirmation.
                            let _ = std::thread::Builder::new().name("explorer-catch-handoff".into()).spawn(move || {
                                let folder = c.folder.clone();
                                let confirmed = f(c);
                                match finalize_caught(confirmed) {
                                    CaughtOutcome::CloseExplorer => {
                                        let _ = unsafe { PostMessageW(Some(HWND(key as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
                                        log::info!("explorer catch: confirmed and took over {:?}", folder);
                                    }
                                    CaughtOutcome::RestoreExplorer => {
                                        give_back(key);
                                        log::warn!("explorer catch: rustyfiles did not confirm opening {:?}; restored Explorer window", folder);
                                    }
                                }
                            });
                        }
                        None => give_back(key),
                    }
                }
                true
            }
            // no file-system folder (This PC, Control Panel): left alone, and seen again at once
            ExplorerPlace::Elsewhere => {
                give_back(key);
                true
            }
            // not ready yet: tried again for a while, then left alone (and shown)
            ExplorerPlace::NotReady => {
                let over = first.elapsed() >= GIVE_UP;
                if over {
                    give_back(key);
                }
                over
            }
        };
        if done {
            WAITING.with(|w| w.borrow_mut().retain(|(k, _, _)| *k != key));
        }
    }
}

/// The command line that shows a caught place in rustyfiles: the selected item in its folder, or the folder.
pub fn args_for(c: &Caught) -> Vec<std::ffi::OsString> {
    match &c.selected {
        Some(item) if item.parent() == Some(c.folder.as_path()) => {
            let mut a = std::ffi::OsString::from("/select,");
            a.push(item.as_os_str());
            vec![a]
        }
        _ => vec![c.folder.clone().into_os_string()],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_selected_item_of_the_folder_is_selected_and_anything_else_opens_the_folder() {
        let c = |f: &str, s: Option<&str>| Caught { folder: PathBuf::from(f), selected: s.map(PathBuf::from) };
        assert_eq!(args_for(&c(r"C:\Downloads", Some(r"C:\Downloads\a.zip"))), vec![std::ffi::OsString::from(r"/select,C:\Downloads\a.zip")]);
        assert_eq!(args_for(&c(r"C:\Downloads", None)), vec![std::ffi::OsString::from(r"C:\Downloads")]);
        // (a selection outside the folder, as a search's would be: the folder)
        assert_eq!(args_for(&c(r"C:\Downloads", Some(r"D:\x\a.zip"))), vec![std::ffi::OsString::from(r"C:\Downloads")]);
    }

    #[test]
    fn explorer_window_closes_only_after_confirmed_open_and_restores_on_failure() {
        assert_eq!(finalize_caught(true), CaughtOutcome::CloseExplorer);
        assert_eq!(finalize_caught(false), CaughtOutcome::RestoreExplorer);
    }

    #[test]
    fn path_app_and_solidworks_pdm_exclusions_work_on_boundaries() {
        let ex = Exclusions {
            exclude_pdm_vaults: true,
            excluded_paths: vec![r"C:\CAD\Vault\".into()],
            excluded_apps: vec!["SLDWORKS.exe".into(), "ViewServer".into()],
        };
        assert!(path_matches_prefix(Path::new(r"C:\CAD\Vault"), r"C:\CAD\Vault\"));
        assert!(path_matches_prefix(Path::new(r"c:\cad\vault\Assembly\Part1"), r"C:\CAD\Vault"));
        assert!(!path_matches_prefix(Path::new(r"C:\CAD\Vault2\Part1"), r"C:\CAD\Vault"));
        assert!(is_path_excluded(Path::new(r"C:\CAD\Vault\Sub"), &ex));
        assert!(is_app_excluded("sldworks.exe", &ex));
        assert!(is_app_excluded("viewserver.exe", &ex));
        assert!(!is_app_excluded("notepad.exe", &ex));

        // Synthetic SOLIDWORKS PDM vault folder detection via desktop.ini CLSID.
        let dir = std::env::temp_dir().join(format!("rf-pdm-test-{}", std::process::id()));
        let sub = dir.join("Projects").join("Assembly");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(dir.join("desktop.ini"), "[.ShellClassInfo]\r\nCLSID={630222A2-C53A-40A6-94F2-09F230E3B2E5}\r\n").unwrap();
        assert!(is_pdm_desktop_ini("[.ShellClassInfo]\nCLSID={630222A2-C53A-40A6-94F2-09F230E3B2E5}"));
        assert!(is_pdm_vault_path(&sub), "nested folder inside synthetic PDM vault must be detected");
        assert!(is_path_excluded(&sub, &Exclusions { exclude_pdm_vaults: true, excluded_paths: vec![], excluded_apps: vec![] }));
        assert!(!is_path_excluded(&sub, &Exclusions { exclude_pdm_vaults: false, excluded_paths: vec![], excluded_apps: vec![] }));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
