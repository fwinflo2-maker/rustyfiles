//! Explorer windows that other programs open, taken over: the window is read (its folder and the selected item), closed, and the
//! same place is opened in rustyfiles. An option, off by default.
//!
//! WHY (issue 37: download managers such as IDM and Mister Download Manager opened File Explorer for "Open containing folder"
//! although rustyfiles is the default file manager). Such a program starts `explorer.exe /select,"<file>"` by name, so nothing
//! that decides the default is asked; the only thing rustyfiles can do is notice the window that appears.
//!
//! HOW. A lightweight `FindWindowExW("CabinetWClass")` sweep plus `EVENT_SYSTEM_FOREGROUND` and `EVENT_OBJECT_SHOW` hooks catch
//! new top-level `CabinetWClass` frames while they are still hidden (typically 120–400 ms before `ShowWindow`) and veil them at
//! alpha zero with DWM transitions disabled before the first opaque frame can paint — without subscribing to high-volume global
//! `EVENT_OBJECT_CREATE` / `EVENT_OBJECT_NAMECHANGE` streams. A caught window is read a moment after it is shown (its view has to
//! be there), through the shell's list of its windows. A window whose folder is no file-system folder (This PC, Control Panel) is
//! left alone and cleanly restored, and so is every window shown while rustyfiles itself is opening Explorer ([`quiet_for`]).

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_TRANSITIONS_FORCEDISABLED, DwmSetWindowAttribute};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EVENT_OBJECT_SHOW, EVENT_SYSTEM_FOREGROUND, FindWindowExW, GA_ROOT, GWL_EXSTYLE, GetAncestor,
    GetLayeredWindowAttributes, GetMessageW, GetWindowLongPtrW, IsWindow, IsWindowVisible, KillTimer, LAYERED_WINDOW_ATTRIBUTES_FLAGS,
    LWA_ALPHA, MSG, OBJID_WINDOW, PostMessageW, SW_HIDE, SW_SHOW, SetLayeredWindowAttributes, SetTimer, SetWindowLongPtrW, ShowWindow,
    TranslateMessage, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_CLOSE, WM_TIMER, WS_EX_LAYERED,
};
use windows::core::{PCWSTR, w};

/// Where an Explorer window was: its folder, and the item selected in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Caught {
    pub folder: PathBuf,
    pub selected: Option<PathBuf>,
}

#[derive(Clone, Copy, Debug)]
struct WaitingWindow {
    key: isize,
    veiled_at: Instant,
    shown_at: Option<Instant>,
}

static ON: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicBool = AtomicBool::new(false);
/// Until when (milliseconds since 1970) a new Explorer window is left alone: rustyfiles is opening one itself.
static QUIET_UNTIL: AtomicU64 = AtomicU64::new(0);
static HANDLER: Mutex<Option<Box<dyn Fn(Caught) + Send>>> = Mutex::new(None);

/// Interval of the lightweight `FindWindowExW("CabinetWClass")` pre-show sweep (~1.5 us per tick when idle).
const SWEEP_MS: u32 = 15;
/// How often waiting windows are inspected via `IShellWindows` (five times a second).
const INSPECT_EVERY: Duration = Duration::from_millis(200);
/// How long after it becomes visible a window is read (Explorer fills its view and selection after showing the frame).
const SETTLE: Duration = Duration::from_millis(600);
/// How long a visible window that is not ready yet is tried again before giving it back.
const GIVE_UP: Duration = Duration::from_secs(4);
/// Maximum wait if a veiled hidden window never becomes visible.
const PRE_SHOW_GIVE_UP: Duration = Duration::from_secs(6);

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Leaves the Explorer windows that appear in the next `d` alone: rustyfiles is opening Explorer itself (a place it hands back,
/// "Open in File Explorer"). The moment is also written where the resident process can read it. The process that hands a shell
/// place to Explorer ends at once and the window hook lives in the resident process. A signal held only in memory here never
/// reaches that hook and Control Panel is veiled and given back behind the window in front (issue 4557).
pub fn quiet_for(d: Duration) {
    let until = now_ms() + d.as_millis() as u64;
    QUIET_UNTIL.store(until, Ordering::Relaxed);
    let _ = std::fs::write(quiet_log(), until.to_string());
}

/// Where the quiet moment is shared between the short lived process and the resident process.
fn quiet_log() -> PathBuf {
    std::env::temp_dir().join("rustyfiles-explorer-quiet.txt")
}

/// The quiet moment a shared note holds. Anything unreadable is no quiet at all.
fn quiet_until_in(text: &str) -> u64 {
    text.trim().parse().unwrap_or(0)
}

/// True while rustyfiles itself is opening Explorer. The shared note counts beside the memory of this process.
fn quiet_now() -> bool {
    let now = now_ms();
    if now < QUIET_UNTIL.load(Ordering::Relaxed) {
        return true;
    }
    std::fs::read_to_string(quiet_log()).is_ok_and(|text| now < quiet_until_in(&text))
}

/// Switches the taking over on or off. The first switch on starts the watching thread; `found` is called (on that thread) for
/// every window taken over, after it was closed.
pub fn set(on: bool, found: impl Fn(Caught) + Send + 'static) {
    ON.store(on, Ordering::Relaxed);
    if !on {
        return;
    }
    if let Ok(mut h) = HANDLER.lock() {
        *h = Some(Box::new(found));
    }
    if STARTED.swap(true, Ordering::Relaxed) {
        return;
    }
    std::thread::Builder::new().name("explorer-catch".into()).spawn(run).ok();
}

thread_local! {
    /// Top-level `CabinetWClass` HWNDs already seen (either caught or intentionally left alone).
    static SEEN: std::cell::RefCell<HashSet<isize>> = std::cell::RefCell::new(HashSet::new());
    /// Windows currently veiled and waiting to be read.
    static WAITING: std::cell::RefCell<Vec<WaitingWindow>> = const { std::cell::RefCell::new(Vec::new()) };
    /// How each waiting window was put out of sight: its extended style before it was made see-through, or `None` when it had to
    /// be hidden.
    static VEILED: std::cell::RefCell<Vec<(isize, Option<isize>)>> = const { std::cell::RefCell::new(Vec::new()) };
    static LAST_INSPECT: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
    static SWEEP_TICKS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// True for the low-volume WinEvent notifications we subscribe to (`EVENT_SYSTEM_FOREGROUND` and `EVENT_OBJECT_SHOW`).
fn is_relevant_event(event: u32, id_object: i32, id_child: i32) -> bool {
    id_child == 0 && id_object == OBJID_WINDOW.0 && (event == EVENT_SYSTEM_FOREGROUND || event == EVENT_OBJECT_SHOW)
}

/// Pure decision for an unseen `CabinetWClass` window: veil it if it is still hidden (before `ShowWindow`), or on its own
/// `EVENT_OBJECT_SHOW`. An already-visible window seen via foreground/sweep is pre-existing and left alone.
fn should_catch_new(already_seen: bool, is_visible: bool, is_root_show: bool, quiet: bool) -> bool {
    if already_seen || quiet {
        return false;
    }
    !is_visible || is_root_show
}

/// Pure decision for whether a waiting veiled window is ready to inspect (or has timed out waiting to show).
fn is_due_to_inspect(veiled_elapsed: Duration, shown_elapsed: Option<Duration>) -> bool {
    match shown_elapsed {
        Some(shown) => shown >= SETTLE,
        None => veiled_elapsed >= PRE_SHOW_GIVE_UP,
    }
}

/// Inspects a top-level `CabinetWClass` window and veils it if unseen and eligible.
fn handle_cabinet(hwnd: HWND, is_root_show: bool) {
    if !ON.load(Ordering::Relaxed) {
        return;
    }
    let key = hwnd.0 as isize;
    let now = Instant::now();
    let is_visible = unsafe { IsWindowVisible(hwnd) }.as_bool();

    let mut was_waiting = false;
    WAITING.with(|w| {
        if let Some(entry) = w.borrow_mut().iter_mut().find(|e| e.key == key) {
            was_waiting = true;
            if entry.shown_at.is_none() && (is_visible || is_root_show) {
                entry.shown_at = Some(now);
            }
        }
    });
    if was_waiting {
        keep_veiled(hwnd, key);
        return;
    }

    let already_seen = SEEN.with(|s| s.borrow().contains(&key));
    if already_seen {
        return;
    }
    if is_visible && !is_root_show {
        // Pre-existing Explorer window (e.g. opened while catching was off): remember and leave it alone.
        SEEN.with(|s| s.borrow_mut().insert(key));
        return;
    }
    SEEN.with(|s| s.borrow_mut().insert(key));
    if !should_catch_new(false, is_visible, is_root_show, quiet_now()) {
        return;
    }
    // Out of sight before Explorer shows it (issue 781: hooking only EVENT_OBJECT_SHOW still let the first opaque frame flash).
    // Made fully see-through, not hidden: a hidden window gives the foreground away, and one that turns out not to be ours
    // (Control Panel) came back behind the window in front, after a flash (issues 4556 and 2864). Hidden only when it cannot be
    // made see-through.
    let how = veil(hwnd);
    VEILED.with(|v| v.borrow_mut().push((key, how)));
    WAITING.with(|w| {
        w.borrow_mut().push(WaitingWindow {
            key,
            veiled_at: now,
            shown_at: (is_visible || is_root_show).then_some(now),
        })
    });
}

unsafe extern "system" fn on_event(_: HWINEVENTHOOK, event: u32, hwnd: HWND, id_object: i32, id_child: i32, _: u32, _: u32) {
    if hwnd.is_invalid() || !is_relevant_event(event, id_object, id_child) || !ON.load(Ordering::Relaxed) {
        return;
    }
    // Top-level Explorer frames only.
    if unsafe { GetAncestor(hwnd, GA_ROOT) } != hwnd || crate::look::target::class_of(hwnd) != "CabinetWClass" {
        return;
    }
    handle_cabinet(hwnd, event == EVENT_OBJECT_SHOW);
}

/// Re-applies full transparency to a window currently held in `WAITING` if Explorer cleared its layered style or alpha.
fn keep_veiled(hwnd: HWND, key: isize) {
    let layered_veil = VEILED.with(|v| v.borrow().iter().find(|(k, _)| *k == key).and_then(|(_, how)| *how).is_some());
    if !layered_veil {
        return;
    }
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let mut alpha: u8 = 255;
        let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
        let ok = GetLayeredWindowAttributes(hwnd, None, Some(&mut alpha), Some(&mut flags)).is_ok();
        if ex & WS_EX_LAYERED.0 as isize == 0 || !ok || flags.0 & LWA_ALPHA.0 == 0 || alpha != 0 {
            if ex & WS_EX_LAYERED.0 as isize == 0 {
                let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | WS_EX_LAYERED.0 as isize);
            }
            let _ = SetLayeredWindowAttributes(hwnd, windows::Win32::Foundation::COLORREF(0), 0, LWA_ALPHA);
        }
    }
}

/// Makes an Explorer window fully see-through (it stays shown, active and in its place); its extended style before, or `None`
/// when that did not work and it was hidden instead.
fn veil(hwnd: HWND) -> Option<isize> {
    unsafe {
        let one: u32 = 1;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, &one as *const u32 as *const _, std::mem::size_of::<u32>() as u32);
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        if ex & WS_EX_LAYERED.0 as isize == 0 {
            let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | WS_EX_LAYERED.0 as isize);
        }
        if SetLayeredWindowAttributes(hwnd, windows::Win32::Foundation::COLORREF(0), 0, LWA_ALPHA).is_ok() {
            return Some(ex);
        }
        let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex);
        let _ = ShowWindow(hwnd, SW_HIDE);
        None
    }
}

/// Brings back a window that was put out of sight while it was read and is not taken over.
fn give_back(key: isize) {
    let hwnd = HWND(key as *mut _);
    let how = VEILED.with(|v| {
        let mut v = v.borrow_mut();
        let at = v.iter().position(|(k, _)| *k == key);
        at.map(|i| v.remove(i).1)
    });
    unsafe {
        match how {
            Some(Some(ex)) => {
                let _ = SetLayeredWindowAttributes(hwnd, windows::Win32::Foundation::COLORREF(0), 255, LWA_ALPHA);
                if ex & WS_EX_LAYERED.0 as isize == 0 {
                    let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex);
                }
            }
            _ => {
                let _ = ShowWindow(hwnd, SW_SHOW);
            }
        }
        let zero: u32 = 0;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, &zero as *const u32 as *const _, std::mem::size_of::<u32>() as u32);
    }
}

/// Walks every top-level `CabinetWClass` window via the kernel class-atom lookup (no heap allocation when none exist).
fn for_each_cabinet(mut f: impl FnMut(HWND)) {
    let mut after: Option<HWND> = None;
    loop {
        let Ok(hwnd) = (unsafe { FindWindowExW(None, after, w!("CabinetWClass"), PCWSTR::null()) }) else {
            break;
        };
        if hwnd.0.is_null() {
            break;
        }
        f(hwnd);
        after = Some(hwnd);
    }
}

fn seed_existing_cabinets() {
    for_each_cabinet(|hwnd| {
        if unsafe { IsWindowVisible(hwnd) }.as_bool() {
            SEEN.with(|s| s.borrow_mut().insert(hwnd.0 as isize));
        }
    });
}

fn on_sweep_tick() {
    let now = Instant::now();

    if ON.load(Ordering::Relaxed) {
        for_each_cabinet(|hwnd| {
            let key = hwnd.0 as isize;
            if !SEEN.with(|s| s.borrow().contains(&key)) {
                handle_cabinet(hwnd, false);
            }
        });
    } else if WAITING.with(|w| !w.borrow().is_empty()) {
        for entry in WAITING.with(|w| std::mem::take(&mut *w.borrow_mut())) {
            give_back(entry.key);
        }
    }

    // Track ShowWindow transitions and keep waiting windows veiled until look_at_waiting decides.
    let mut dead: Vec<isize> = Vec::new();
    let mut active_keep: Vec<(HWND, isize)> = Vec::new();
    WAITING.with(|w| {
        for entry in w.borrow_mut().iter_mut() {
            let hwnd = HWND(entry.key as *mut _);
            if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
                dead.push(entry.key);
                continue;
            }
            if entry.shown_at.is_none() && unsafe { IsWindowVisible(hwnd) }.as_bool() {
                entry.shown_at = Some(now);
            }
            active_keep.push((hwnd, entry.key));
        }
    });
    for key in dead {
        SEEN.with(|s| s.borrow_mut().remove(&key));
        WAITING.with(|w| w.borrow_mut().retain(|e| e.key != key));
        VEILED.with(|v| v.borrow_mut().retain(|(k, _)| *k != key));
    }
    for (hwnd, key) in active_keep {
        keep_veiled(hwnd, key);
    }

    let inspect_due = LAST_INSPECT.with(|c| c.get().is_none_or(|t| now.duration_since(t) >= INSPECT_EVERY));
    if inspect_due {
        LAST_INSPECT.with(|c| c.set(Some(now)));
        if WAITING.with(|w| !w.borrow().is_empty()) {
            look_at_waiting();
        }
    }

    // Periodically prune destroyed HWNDs from SEEN (~every 2 s) so recycled handles are caught cleanly.
    let ticks = SWEEP_TICKS.with(|t| {
        let next = t.get().wrapping_add(1);
        t.set(next);
        next
    });
    if ticks & 0x7F == 0 {
        SEEN.with(|s| {
            let mut set = s.borrow_mut();
            if !set.is_empty() {
                set.retain(|&k| {
                    let h = HWND(k as *mut _);
                    unsafe { IsWindow(Some(h)) }.as_bool() && crate::look::target::class_of(h) == "CabinetWClass"
                });
            }
        });
    }
}

fn run() {
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    seed_existing_cabinets();
    let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
    let ranges = [
        (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
        (EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW),
    ];
    let mut hooks = Vec::with_capacity(ranges.len());
    for (min, max) in ranges {
        let hook = unsafe { SetWinEventHook(min, max, None, Some(on_event), 0, 0, flags) };
        if !hook.is_invalid() {
            hooks.push(hook);
        }
    }
    if hooks.is_empty() {
        log::warn!("explorer catch: the window hook could not be set");
    }
    let timer = unsafe { SetTimer(None, 0, SWEEP_MS, None) };
    let mut msg = MSG::default();
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
        if msg.message == WM_TIMER {
            on_sweep_tick();
            continue;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    let _ = unsafe { KillTimer(None, timer) };
    for hook in hooks {
        let _ = unsafe { UnhookWinEvent(hook) };
    }
}

fn look_at_waiting() {
    let now = Instant::now();
    let due: Vec<WaitingWindow> = WAITING.with(|w| {
        w.borrow()
            .iter()
            .copied()
            .filter(|e| is_due_to_inspect(now.duration_since(e.veiled_at), e.shown_at.map(|s| now.duration_since(s))))
            .collect()
    });
    for entry in due {
        let key = entry.key;
        if !ON.load(Ordering::Relaxed) {
            // switched off meanwhile: every window still waiting is shown again
            for e in WAITING.with(|w| std::mem::take(&mut *w.borrow_mut())) {
                give_back(e.key);
            }
            return;
        }
        let hwnd = HWND(key as *mut _);
        if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
            SEEN.with(|s| s.borrow_mut().remove(&key));
            VEILED.with(|v| v.borrow_mut().retain(|(k, _)| *k != key));
            WAITING.with(|w| w.borrow_mut().retain(|e| e.key != key));
            continue;
        }
        // A hidden window that timed out without ever showing: restore and stop tracking it.
        if entry.shown_at.is_none() {
            give_back(key);
            WAITING.with(|w| w.borrow_mut().retain(|e| e.key != key));
            continue;
        }
        use crate::look::target::ExplorerPlace;
        let done = match crate::look::target::explorer_place_now(key) {
            ExplorerPlace::Folder(c) => {
                VEILED.with(|v| v.borrow_mut().retain(|(k, _)| *k != key));
                let _ = unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) };
                log::info!("explorer catch: took over {:?}", c.folder);
                if let Ok(h) = HANDLER.lock()
                    && let Some(f) = h.as_ref()
                {
                    f(c);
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
                let over = entry.shown_at.is_some_and(|s| now.duration_since(s) >= GIVE_UP);
                if over {
                    give_back(key);
                }
                over
            }
        };
        if done {
            WAITING.with(|w| w.borrow_mut().retain(|e| e.key != key));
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

    /// Issue 4557: the quiet moment crosses from the process that ends to the resident process through the shared note.
    #[test]
    fn the_shared_quiet_note_reads_back() {
        assert_eq!(quiet_until_in("1797838378000"), 1797838378000);
        assert_eq!(quiet_until_in(" 1797838378000\n"), 1797838378000);
        assert_eq!(quiet_until_in(""), 0);
        assert_eq!(quiet_until_in("soon"), 0);
    }

    #[test]
    fn a_selected_item_of_the_folder_is_selected_and_anything_else_opens_the_folder() {
        let c = |f: &str, s: Option<&str>| Caught { folder: PathBuf::from(f), selected: s.map(PathBuf::from) };
        assert_eq!(args_for(&c(r"C:\Downloads", Some(r"C:\Downloads\a.zip"))), vec![std::ffi::OsString::from(r"/select,C:\Downloads\a.zip")]);
        assert_eq!(args_for(&c(r"C:\Downloads", None)), vec![std::ffi::OsString::from(r"C:\Downloads")]);
        // (a selection outside the folder, as a search's would be: the folder)
        assert_eq!(args_for(&c(r"C:\Downloads", Some(r"D:\x\a.zip"))), vec![std::ffi::OsString::from(r"C:\Downloads")]);
    }

    #[test]
    fn only_low_volume_window_events_are_relevant() {
        assert!(is_relevant_event(EVENT_OBJECT_SHOW, OBJID_WINDOW.0, 0));
        assert!(is_relevant_event(EVENT_SYSTEM_FOREGROUND, OBJID_WINDOW.0, 0));
        assert!(!is_relevant_event(EVENT_OBJECT_SHOW, -4, 0));
        assert!(!is_relevant_event(EVENT_OBJECT_SHOW, OBJID_WINDOW.0, 1));
    }

    #[test]
    fn pre_show_windows_are_veiled_and_pre_existing_visible_ones_are_left_alone() {
        assert!(should_catch_new(false, false, false, false), "hidden frame caught before ShowWindow");
        assert!(should_catch_new(false, true, true, false), "frame first seen at root SHOW is caught");
        assert!(!should_catch_new(false, true, false, false), "already-visible window seen via sweep/foreground is left alone");
        assert!(!should_catch_new(true, false, true, false), "already seen window is not caught again");
        assert!(!should_catch_new(false, false, false, true), "quiet window opened by rustyfiles is left alone");
    }

    #[test]
    fn settle_waits_for_shown_window_and_pre_show_timeout_protects_hidden_windows() {
        assert!(!is_due_to_inspect(Duration::from_millis(800), None), "hidden window does not settle before ShowWindow");
        assert!(is_due_to_inspect(PRE_SHOW_GIVE_UP, None), "hidden window eventually times out safely");
        assert!(!is_due_to_inspect(Duration::from_secs(1), Some(Duration::from_millis(200))), "waits SETTLE after ShowWindow");
        assert!(is_due_to_inspect(Duration::from_secs(1), Some(SETTLE)), "inspects once SETTLE elapsed after ShowWindow");
    }
}
