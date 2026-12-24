//! Hide a window in the notification area by right-clicking its Minimize button (issue 3840, after RBTray).
//!
//! WHAT THE USER DOES. A right click on the Minimize button of a window that has one puts the window away: it is minimized and
//! hidden (so it leaves the taskbar and the Dock's running apps), and an icon with the window's own picture and title is added to
//! the notification area (Explorer's tray, or the Dock's tray strip in shell mode). A single click on that icon brings the same
//! window back, in front, with the keyboard; its menu has Restore and Close. Left click Minimize is not touched. The gesture is
//! off by default (`minimize_to_tray` in Settings > Windows integration) and the helper runs only while it is on.
//!
//! HOW THE MINIMIZE BUTTON IS FOUND. A low-level mouse hook (`WH_MOUSE_LL`; no DLL is put into other programs, which is what
//! antivirus tools flag) sees the right button go down. The window under the point and its root are asked `WM_NCHITTEST` for that
//! screen point (`SendMessageTimeoutW`: a window that does not answer is left alone after 100 ms); `HTMINBUTTON` (8) means the
//! point is over the window's own minimize button, however it draws its title bar. The classic frame, WinUI frames and
//! custom-drawn title bars that answer it (Notepad, Firefox, packaged apps) all work; a program that draws its own buttons and
//! answers `HTCLIENT` (Chrome's tab strip) is not a supported window and nothing happens. Windows of other programs that run
//! elevated refuse the message (UIPI): they are left alone, as the issue asks. The press is swallowed so the program never sees a
//! right click on its caption; the release, over the same minimize button, hides the window.
//!
//! WHY A HELPER PROCESS (`rustyfiles --tray-hide`, started by `crate::trayhide` in rf-app). A low-level hook lives in the process
//! that installed it: a fault in the hook would take the file manager (or the Dock) down with it, and a global hook is the one
//! thing that must not be able to do that. The helper owns one hidden window (the tray icon's message window and the mouse hook
//! share its thread and message loop). Its stdin is its settings: one JSON line of the two menu words each time they change, and
//! the end of input means the owner is gone or turned the switch off, on which it puts every window back. The windows it hides are
//! written to a state file in the temp folder BEFORE each hide, so that the owner (`restore_left`, called by rf-app when the
//! helper ends however it ends) can bring them back if the helper is killed or crashes; the helper also reads that file when it
//! starts, for a helper killed before its owner noticed.
//!
//! WHAT IT NEVER DOES: it does not touch left clicks, other mouse buttons, the keyboard, the registry or any window's style; it
//! does not hide a window whose `WM_NCHITTEST` did not answer `HTMINBUTTON`; if the notification area refuses the icon, the window
//! is shown again at once (a hidden window with no icon could not be found again).

/// The argument that runs the helper (`rustyfiles --tray-hide`).
pub const ARG: &str = "--tray-hide";

/// The state file in the user's temp folder: the windows the helper hid, a handle and the process it belonged to on each line.
pub const STATE_FILE: &str = "rustyfiles-tray-hide";

/// The tray icon's menu commands.
pub const RESTORE_CMD: usize = 1;
pub const CLOSE_CMD: usize = 2;

/// What a pick from the tray menu asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Restore,
    Close,
}

/// What an item of the tray menu means; `None` for "nothing was picked" (0) and anything else.
pub fn pick_of(id: usize) -> Option<Pick> {
    match id {
        RESTORE_CMD => Some(Pick::Restore),
        CLOSE_CMD => Some(Pick::Close),
        _ => None,
    }
}

/// The words of the tray icon's menu.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Labels {
    pub restore: String,
    pub close: String,
}

impl Default for Labels {
    fn default() -> Self {
        Labels { restore: "Restore".into(), close: "Close".into() }
    }
}

impl Labels {
    /// The line the owner writes on the helper's stdin.
    pub fn line(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// The words of one line; a word the line does not give (or gives empty) keeps what it was, and a line that is not ours
    /// changes nothing.
    pub fn parse(text: &str, last: Labels) -> Labels {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(text.trim()) else { return last };
        let word = |key: &str, old: &str| {
            v.get(key).and_then(|x| x.as_str()).map(str::trim).filter(|x| !x.is_empty()).map(str::to_string).unwrap_or_else(|| old.to_string())
        };
        Labels { restore: word("restore", &last.restore), close: word("close", &last.close) }
    }
}

/// Whether the hit test code `WM_NCHITTEST` answered is the Minimize button (`HTMINBUTTON`, the same code as `HTREDUCE`).
pub fn is_minimize_hit(nchittest: u32) -> bool {
    nchittest == windows::Win32::UI::WindowsAndMessaging::HTMINBUTTON
}

/// Whether the window can be put away by the gesture: it has a Minimize box, it is visible and enabled, and it is not an MDI
/// child (whose button would minimize only its own frame, not the window the user sees).
pub fn can_hide(style: u32, ex_style: u32, visible: bool, enabled: bool) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{WS_EX_MDICHILD, WS_MINIMIZEBOX};
    visible && enabled && style & WS_MINIMIZEBOX.0 != 0 && ex_style & WS_EX_MDICHILD.0 == 0
}

/// The icon's tooltip: the window's title, or its class name when it has none, cut to what `szTip` holds (128 units with its NUL;
/// a character is never cut in half).
pub fn tip_for(title: &str, class: &str) -> String {
    let t = title.trim();
    let s = if t.is_empty() { class.trim() } else { t };
    let mut out = String::new();
    let mut units = 0usize;
    for ch in s.chars() {
        let n = ch.len_utf16();
        if units + n > 127 {
            break;
        }
        out.push(ch);
        units += n;
    }
    out
}

/// Whether a tray callback event is a click on the icon that asks for the window back: the button up, the single select, the
/// double click — what Windows' own tray sends a version 4 icon for one click (`crate::tray` found the same three).
pub fn is_select_event(event: u32) -> bool {
    use windows::Win32::UI::Shell::NIN_SELECT;
    use windows::Win32::UI::WindowsAndMessaging::{WM_LBUTTONDBLCLK, WM_LBUTTONUP};
    event == WM_LBUTTONUP || event == NIN_SELECT || event == WM_LBUTTONDBLCLK
}

/// A version 4 tray callback's two words: the event in the low word of `lParam`, the icon id in the high word (its `wParam`
/// is the cursor position instead).
pub fn tray_event_words(lparam: u32) -> (u32, u32) {
    (lparam & 0xFFFF, (lparam >> 16) & 0xFFFF)
}

/// The lines of the state file: `handle pid` for each window the helper hid.
pub fn state_text(pairs: &[(isize, u32)]) -> String {
    pairs.iter().map(|(h, p)| format!("{h} {p}\n")).collect()
}

/// The pairs of a state file; anything that is not a pair of numbers is skipped (a half-written line from a killed helper).
pub fn parse_state(text: &str) -> Vec<(isize, u32)> {
    text.lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            let h = it.next()?.parse::<isize>().ok()?;
            let p = it.next()?.parse::<u32>().ok()?;
            (it.next().is_none() && h != 0).then_some((h, p))
        })
        .collect()
}

/// One window put away in the notification area: its handle, the process it belonged to when it was hidden, and the icon id
/// the tray knows it by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hidden {
    pub hwnd: isize,
    pub pid: u32,
    pub uid: u32,
}

/// The windows put away now, with the icon ids handed out (never reused while any entry holds one).
#[derive(Clone, Debug)]
pub struct HiddenSet {
    items: Vec<Hidden>,
    next: u32,
}

impl HiddenSet {
    pub const fn new() -> Self {
        HiddenSet { items: Vec::new(), next: 1 }
    }

    pub fn items(&self) -> &[Hidden] {
        &self.items
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn find(&self, hwnd: isize) -> Option<Hidden> {
        self.items.iter().copied().find(|h| h.hwnd == hwnd)
    }

    pub fn by_uid(&self, uid: u32) -> Option<Hidden> {
        self.items.iter().copied().find(|h| h.uid == uid)
    }

    /// Adds a window with the next free icon id; `None` for a window already put away (one entry, one icon). The id stays in
    /// the 16 bits a version 4 tray callback carries.
    pub fn add(&mut self, hwnd: isize, pid: u32) -> Option<Hidden> {
        if hwnd == 0 || self.find(hwnd).is_some() {
            return None;
        }
        let mut uid = self.next.max(1) & 0xFFFF;
        if uid == 0 {
            uid = 1;
        }
        let start = uid;
        while self.by_uid(uid).is_some() {
            uid = uid.wrapping_add(1) & 0xFFFF;
            if uid == 0 {
                uid = 1;
            }
            if uid == start {
                return None;
            }
        }
        self.next = if uid >= 0xFFFF { 1 } else { uid + 1 };
        let entry = Hidden { hwnd, pid, uid };
        self.items.push(entry);
        Some(entry)
    }

    pub fn remove(&mut self, uid: u32) -> Option<Hidden> {
        let at = self.items.iter().position(|h| h.uid == uid)?;
        Some(self.items.remove(at))
    }

    /// The entries the sweep found stale, taken out for their icons to go: the window no longer exists (`None`), another
    /// process owns its handle now (handles are reused), or it is visible again (its program showed it, or the user found it
    /// another way).
    pub fn sweep(&mut self, mut live: impl FnMut(isize) -> Option<(u32, bool)>) -> Vec<Hidden> {
        let mut gone = Vec::new();
        self.items.retain(|h| {
            let keep = match live(h.hwnd) {
                Some((pid, visible)) => pid == h.pid && !visible,
                None => false,
            };
            if !keep {
                gone.push(*h);
            }
            keep
        });
        gone
    }

    /// What the state file holds for these entries.
    pub fn pairs(&self) -> Vec<(isize, u32)> {
        self.items.iter().map(|h| (h.hwnd, h.pid)).collect()
    }
}

impl Default for HiddenSet {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(windows)]
pub use win::{helper_main, restore_left};

#[cfg(windows)]
mod win {
    use std::cell::Cell;
    use std::io::BufRead;
    use std::path::PathBuf;
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

    use parking_lot::Mutex;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Input::KeyboardAndMouse::{IsWindowEnabled, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey, VK_DOWN};
    use windows::Win32::UI::Shell::{
        NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_SETVERSION, NOTIFYICONDATAW, NOTIFYICON_VERSION_4, Shell_NotifyIconW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CallNextHookEx, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow, DispatchMessageW, GA_ROOT,
        GCLP_HICON, GCLP_HICONSM, GWL_EXSTYLE, GWL_STYLE, GetAncestor, GetClassNameW, GetClassLongPtrW, GetCursorPos, GetForegroundWindow, GetMessageW,
        GetWindowLongPtrW, GetWindowThreadProcessId, HC_ACTION, HICON, ICON_BIG, ICON_SMALL, IDI_APPLICATION, IsIconic, IsWindow,
        IsWindowVisible, LoadIconW, MF_STRING, MSG, MSLLHOOKSTRUCT, PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW,
        SMTO_ABORTIFHUNG, SMTO_BLOCK, SW_HIDE, SW_MINIMIZE, SW_RESTORE, SW_SHOW, SendMessageTimeoutW, SetForegroundWindow, SetTimer,
        SetWindowsHookExW, ShowWindow, TPM_BOTTOMALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, UnhookWindowsHookEx,
        WH_MOUSE_LL, WM_APP, WM_CLOSE, WM_CONTEXTMENU, WM_DESTROY, WM_GETICON, WM_HOTKEY, WM_LBUTTONDOWN, WM_NCHITTEST, WM_NULL, WM_RBUTTONDOWN,
        WM_RBUTTONUP, WM_TIMER, WNDCLASSW, WindowFromPoint, WS_EX_MDICHILD, WS_EX_TOOLWINDOW, WS_POPUP,
    };
    use windows::core::{PCWSTR, w};

    use super::*;

    /// The tray callback: NOTIFYICON_VERSION_4 puts the event in LOWORD(lParam) and the icon id in wParam.
    const WM_TRAY_EVENT: u32 = WM_APP + 31;
    /// The hook asks the window thread to put `lParam` (a window) away.
    const WM_APP_HIDE: u32 = WM_APP + 32;
    /// The owner closed our input (or is gone): put everything back and end.
    const WM_APP_QUIT: u32 = WM_APP + 33;

    const TIMER_SWEEP: usize = 1;
    /// The system-wide shortcut of the helper: Ctrl+Alt+Down puts the front window away (what RBTray binds).
    const HOTKEY_ID: i32 = 1;
    /// How often the hidden windows are looked at again (a closed or shown window loses its icon within this long).
    const SWEEP_MS: u32 = 2000;
    /// How long a window may take to answer `WM_NCHITTEST` / `WM_GETICON` before it is left alone (a hung program must not
    /// hold the mouse).
    const ANSWER_MS: u32 = 100;

    /// The menu words of the helper's last stdin line.
    static LABELS: Mutex<Labels> = Mutex::new(Labels { restore: String::new(), close: String::new() });
    /// The helper's message window (0 until it is made).
    static HWND_MSG: AtomicIsize = AtomicIsize::new(0);
    /// The owner closed our input before the window was up.
    static STDIN_CLOSED: AtomicBool = AtomicBool::new(false);
    /// The windows put away now.
    static HIDDEN: Mutex<HiddenSet> = Mutex::new(HiddenSet::new());

    thread_local! {
        /// The window whose minimize button the right button went down on, waiting for the release (0: none).
        static PRESSED: Cell<isize> = const { Cell::new(0) };
    }

    /// The state file in the user's temp folder (per user, needs no settings).
    fn state_path() -> PathBuf {
        std::env::temp_dir().join(STATE_FILE)
    }

    /// Writes the pairs (removing the file when there are none).
    fn write_state(pairs: &[(isize, u32)]) {
        let path = state_path();
        let r = if pairs.is_empty() { std::fs::remove_file(&path).map(|_| ()).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) }) } else { std::fs::write(&path, state_text(pairs)) };
        if let Err(e) = r {
            log::warn!("tray hide: the state file {}: {e}", path.display());
        }
    }

    /// Brings back every window a helper that ended left hidden: the state file names them by handle and process, and only a
    /// window that still belongs to that process and is still hidden is shown. Returns how many came back. Called by the owner
    /// when the helper ends (however it ends) and by the helper when it starts.
    pub fn restore_left() -> usize {
        let path = state_path();
        let Ok(text) = std::fs::read_to_string(&path) else { return 0 };
        let mut n = 0;
        for (hwnd, pid) in parse_state(&text) {
            if show_if_hidden(hwnd, pid) {
                n += 1;
            }
        }
        let _ = std::fs::remove_file(&path);
        n
    }

    /// Shows `hwnd` again if it is still that process's window and still hidden; true when it did.
    fn show_if_hidden(hwnd: isize, pid: u32) -> bool {
        let h = HWND(hwnd as *mut _);
        unsafe {
            if !IsWindow(Some(h)).as_bool() || IsWindowVisible(h).as_bool() {
                return false;
            }
            let mut now = 0u32;
            GetWindowThreadProcessId(h, Some(&mut now));
            if now != pid {
                return false;
            }
            show(h);
            true
        }
    }

    /// Shows the window again at the state it was minimized from (not in front: turning the switch off puts windows back
    /// without taking the keyboard from whatever the user is doing).
    fn show(h: HWND) {
        unsafe {
            if IsIconic(h).as_bool() {
                let _ = ShowWindow(h, SW_RESTORE);
            }
            let _ = ShowWindow(h, SW_SHOW);
        }
    }

    /// Shows the window again and gives it the front and the keyboard (the user clicked its icon).
    fn restore_window(hwnd: isize, pid: u32) {
        let h = HWND(hwnd as *mut _);
        let live = unsafe { hwnd != 0 && IsWindow(Some(h)).as_bool() };
        if !live {
            return;
        }
        let mut now = 0u32;
        unsafe { GetWindowThreadProcessId(h, Some(&mut now)) };
        if now != pid {
            return;
        }
        show(h);
        crate::window::bring_to_front(hwnd);
    }

    fn class_name(h: HWND) -> String {
        let mut buf = [0u16; 128];
        let n = unsafe { GetClassNameW(h, &mut buf) };
        if n <= 0 { String::new() } else { String::from_utf16_lossy(&buf[..n as usize]) }
    }

    /// The window's own picture: what it answers to `WM_GETICON` (small, then big), else its class's small or big icon, else the
    /// system's generic application icon. Never destroyed here: a handle the window gave is the window's, and the fallback is
    /// the system's shared one.
    fn window_icon(h: HWND) -> HICON {
        let from_window = |kind: u32| -> HICON {
            let mut result: usize = 0;
            let r = unsafe { SendMessageTimeoutW(h, WM_GETICON, WPARAM(kind as usize), LPARAM(0), SMTO_ABORTIFHUNG, ANSWER_MS, Some(&mut result as *mut usize)) };
            if r.0 != 0 && result != 0 { HICON(result as *mut _) } else { HICON(std::ptr::null_mut()) }
        };
        let mut icon = from_window(ICON_SMALL);
        if icon.is_invalid() {
            icon = from_window(ICON_BIG);
        }
        if icon.is_invalid() {
            icon = HICON(unsafe { GetClassLongPtrW(h, GCLP_HICONSM) } as *mut _);
        }
        if icon.is_invalid() {
            icon = HICON(unsafe { GetClassLongPtrW(h, GCLP_HICON) } as *mut _);
        }
        if icon.is_invalid() {
            icon = unsafe { LoadIconW(None, IDI_APPLICATION) }.unwrap_or(HICON(std::ptr::null_mut()));
        }
        icon
    }

    fn copy_into(dst: &mut [u16], s: &str) {
        let v: Vec<u16> = s.encode_utf16().take(dst.len() - 1).collect();
        dst[..v.len()].copy_from_slice(&v);
        dst[v.len()] = 0;
    }

    fn nid(hwnd: HWND, uid: u32) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW { cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: uid, ..Default::default() }
    }

    /// Adds the icon with version 4 callbacks (a single click is `NIN_SELECT`). False when the notification area refused it.
    fn add_icon(msg_hwnd: HWND, entry: &Hidden, tip: &str, icon: HICON) -> bool {
        let mut n = nid(msg_hwnd, entry.uid);
        n.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
        n.uCallbackMessage = WM_TRAY_EVENT;
        n.hIcon = icon;
        copy_into(&mut n.szTip, tip);
        unsafe {
            if !Shell_NotifyIconW(NIM_ADD, &n).as_bool() {
                return false;
            }
            n.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            if !Shell_NotifyIconW(NIM_SETVERSION, &n).as_bool() {
                let _ = Shell_NotifyIconW(NIM_DELETE, &n);
                return false;
            }
        }
        true
    }

    fn remove_icon(msg_hwnd: HWND, uid: u32) {
        let n = nid(msg_hwnd, uid);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &n);
        }
    }

    /// The window under the point, if the point is over its Minimize button (asked with `WM_NCHITTEST`, so the window itself
    /// says where its button is; a button drawn in a child window — Office's ribbon title bar — is asked on the child).
    unsafe fn minimize_target(pt: POINT) -> Option<HWND> {
        let hit = unsafe { WindowFromPoint(pt) };
        if hit.0.is_null() {
            return None;
        }
        let root = unsafe { GetAncestor(hit, GA_ROOT) };
        let h = if root.0.is_null() { hit } else { root };
        unsafe {
            if !IsWindow(Some(h)).as_bool() {
                return None;
            }
            let style = GetWindowLongPtrW(h, GWL_STYLE) as u32;
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
            if !can_hide(style, ex, IsWindowVisible(h).as_bool(), IsWindowEnabled(h).as_bool()) {
                return None;
            }
            if hit.0 != h.0 {
                // an MDI child's own button minimizes only its frame, not the window the user sees: left alone
                if GetWindowLongPtrW(hit, GWL_EXSTYLE) as u32 & WS_EX_MDICHILD.0 != 0 {
                    return None;
                }
                if is_minimize_button(hit, pt) {
                    return Some(h);
                }
            }
            is_minimize_button(h, pt).then_some(h)
        }
    }

    /// Whether the window answers `WM_NCHITTEST` for this screen point with `HTMINBUTTON` (a window that does not answer in
    /// time is not one).
    unsafe fn is_minimize_button(h: HWND, pt: POINT) -> bool {
        let mut result: usize = 0;
        let lparam = LPARAM(((((pt.y as u32) & 0xFFFF) << 16) | ((pt.x as u32) & 0xFFFF)) as isize);
        let r = unsafe { SendMessageTimeoutW(h, WM_NCHITTEST, WPARAM(0), lparam, SMTO_ABORTIFHUNG | SMTO_BLOCK, ANSWER_MS, Some(&mut result as *mut usize)) };
        r.0 != 0 && is_minimize_hit(result as u32)
    }

    /// The low-level mouse hook: a right press on a Minimize button is swallowed and remembered; a release over the same
    /// window's Minimize button is swallowed and asks the window thread to put the window away. Nothing here blocks or logs.
    unsafe extern "system" fn mouse_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 && lp.0 != 0 {
            let info = unsafe { &*(lp.0 as *const MSLLHOOKSTRUCT) };
            match wp.0 as u32 {
                WM_RBUTTONDOWN => {
                    let target = unsafe { minimize_target(info.pt) };
                    PRESSED.with(|p| p.set(target.map_or(0, |h| h.0 as isize)));
                    if target.is_some() {
                        return LRESULT(1);
                    }
                }
                WM_RBUTTONUP => {
                    let pressed = PRESSED.with(|p| p.replace(0));
                    if pressed != 0 && unsafe { minimize_target(info.pt) }.is_some_and(|h| h.0 as isize == pressed) {
                        let msg = HWND_MSG.load(Ordering::SeqCst);
                        if msg != 0 {
                            unsafe {
                                let _ = PostMessageW(Some(HWND(msg as *mut _)), WM_APP_HIDE, WPARAM(0), LPARAM(pressed));
                            }
                        }
                        return LRESULT(1);
                    }
                }
                WM_LBUTTONDOWN => PRESSED.with(|p| p.set(0)),
                _ => {}
            }
        }
        unsafe { CallNextHookEx(None, code, wp, lp) }
    }

    /// Ctrl+Alt+Down: the front window, put away the same way (a window whose own buttons do not answer `WM_NCHITTEST`
    /// works here too: the shortcut is the user's word, not a hit test).
    fn hide_foreground(msg_hwnd: HWND) {
        unsafe {
            let fg = GetForegroundWindow();
            if fg.0.is_null() {
                return;
            }
            let root = GetAncestor(fg, GA_ROOT);
            let target = if root.0.is_null() { fg } else { root };
            hide_window(msg_hwnd, target);
        }
    }

    /// Puts `target` away: minimized as its own button would, hidden, with a tray icon of its own picture and title.
    fn hide_window(msg_hwnd: HWND, target: HWND) {
        if target.0.is_null() {
            return;
        }
        unsafe {
            if !IsWindow(Some(target)).as_bool() {
                return;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(target, Some(&mut pid));
            if pid == 0 {
                return;
            }
            let hwnd = target.0 as isize;
            let style = GetWindowLongPtrW(target, GWL_STYLE) as u32;
            let ex = GetWindowLongPtrW(target, GWL_EXSTYLE) as u32;
            if !can_hide(style, ex, IsWindowVisible(target).as_bool(), IsWindowEnabled(target).as_bool()) {
                return;
            }
            let Some(entry) = HIDDEN.lock().add(hwnd, pid) else { return };
            // the state file first: if this process dies between the hide and the icon, the owner brings the window back
            write_state(&HIDDEN.lock().pairs());
            // minimize first, as the Minimize button does, then hide: the window leaves Windows' taskbar and the Dock's running apps
            let _ = ShowWindow(target, SW_MINIMIZE);
            let _ = ShowWindow(target, SW_HIDE);
            let tip = tip_for(&crate::dock::winops::window_title(hwnd), &class_name(target));
            let icon = window_icon(target);
            if !add_icon(msg_hwnd, &entry, &tip, icon) {
                // there would be no icon to find it by: undo it all and show it again
                log::warn!("tray hide: the notification area refused an icon for {hwnd:#x}; the window comes back");
                let rest = {
                    let mut set = HIDDEN.lock();
                    set.remove(entry.uid);
                    set.pairs()
                };
                write_state(&rest);
                show(target);
            }
        }
    }

    /// Takes the entry out, deletes its icon, rewrites the state file and shows the window again, in front.
    fn restore_entry(msg_hwnd: HWND, uid: u32) {
        let removed = {
            let mut set = HIDDEN.lock();
            let e = set.remove(uid);
            if e.is_some() {
                write_state(&set.pairs());
            }
            e
        };
        let Some(entry) = removed else { return };
        remove_icon(msg_hwnd, entry.uid);
        restore_window(entry.hwnd, entry.pid);
    }

    /// The sweep: puts the entries whose window is gone, another process's now, or visible again out of the set and deletes
    /// their icons.
    fn sweep(msg_hwnd: HWND) {
        let gone = {
            let mut set = HIDDEN.lock();
            let gone = set.sweep(|hwnd| unsafe {
                let h = HWND(hwnd as *mut _);
                if !IsWindow(Some(h)).as_bool() {
                    return None;
                }
                let mut pid = 0u32;
                GetWindowThreadProcessId(h, Some(&mut pid));
                (pid != 0).then(|| (pid, IsWindowVisible(h).as_bool()))
            });
            if !gone.is_empty() {
                write_state(&set.pairs());
            }
            gone
        };
        for e in gone {
            remove_icon(msg_hwnd, e.uid);
        }
    }

    /// Shows every hidden window again, deletes every icon and empties the state file; returns how many windows came back.
    fn restore_everything(msg_hwnd: HWND) -> usize {
        let entries = {
            let mut set = HIDDEN.lock();
            let v = set.items().to_vec();
            *set = HiddenSet::new();
            v
        };
        for e in &entries {
            remove_icon(msg_hwnd, e.uid);
        }
        write_state(&[]);
        for e in &entries {
            let _ = show_if_hidden(e.hwnd, e.pid);
        }
        entries.len()
    }

    /// Puts everything back and ends the message loop (WM_APP_QUIT, WM_CLOSE).
    fn quit(msg_hwnd: HWND) {
        let n = restore_everything(msg_hwnd);
        if n > 0 {
            log::info!("tray hide: {n} window(s) brought back from the notification area");
        }
        unsafe {
            let _ = DestroyWindow(msg_hwnd);
        }
    }

    /// The tray icon's menu: Restore and Close, at the cursor, in the app's menu theme.
    fn menu(msg_hwnd: HWND, uid: u32) {
        let Some(entry) = HIDDEN.lock().by_uid(uid) else { return };
        let labels = LABELS.lock().clone();
        unsafe {
            let Ok(m) = CreatePopupMenu() else { return };
            let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
            let (r, c) = (wide(&labels.restore), wide(&labels.close));
            let _ = AppendMenuW(m, MF_STRING, RESTORE_CMD, PCWSTR(r.as_ptr()));
            let _ = AppendMenuW(m, MF_STRING, CLOSE_CMD, PCWSTR(c.as_ptr()));
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            // required so the menu closes when clicking elsewhere
            let _ = SetForegroundWindow(msg_hwnd);
            crate::menu_theme::apply();
            let id = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, pt.x, pt.y, Some(0), msg_hwnd, None);
            let _ = DestroyMenu(m);
            let _ = PostMessageW(Some(msg_hwnd), WM_NULL, WPARAM(0), LPARAM(0));
            match pick_of(id.0 as usize) {
                Some(Pick::Restore) => restore_entry(msg_hwnd, uid),
                Some(Pick::Close) => {
                    // (the way the window's own close button asks; a hidden window that asks "save?" shows its dialog)
                    let _ = PostMessageW(Some(HWND(entry.hwnd as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
                None => {}
            }
        }
    }

    /// A version 4 tray callback: lParam's low word is the event, its high word the icon id (wParam carries the cursor
    /// position instead, which nothing here needs).
    fn tray_event(msg_hwnd: HWND, lp: u32) {
        let (event, uid) = tray_event_words(lp);
        if is_select_event(event) {
            restore_entry(msg_hwnd, uid);
        } else if event == WM_CONTEXTMENU {
            menu(msg_hwnd, uid);
        }
    }

    /// A new taskbar asked for the icons again (Explorer restarted, or the Dock's tray host took the tray over): add ours back.
    fn readd_icons(msg_hwnd: HWND) {
        for e in HIDDEN.lock().items().to_vec() {
            let h = HWND(e.hwnd as *mut _);
            if !unsafe { IsWindow(Some(h)) }.as_bool() {
                continue;
            }
            let tip = tip_for(&crate::dock::winops::window_title(e.hwnd), &class_name(h));
            let _ = add_icon(msg_hwnd, &e, &tip, window_icon(h));
        }
    }

    unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        static TASKBAR_CREATED: OnceLock<u32> = OnceLock::new();
        let taskbar_created = *TASKBAR_CREATED.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) });
        if taskbar_created != 0 && msg == taskbar_created {
            readd_icons(hwnd);
            return LRESULT(0);
        }
        match msg {
            WM_APP_HIDE => {
                hide_window(hwnd, HWND(lp.0 as *mut _));
                LRESULT(0)
            }
            WM_APP_QUIT | WM_CLOSE => {
                quit(hwnd);
                LRESULT(0)
            }
            WM_TRAY_EVENT => {
                tray_event(hwnd, lp.0 as u32);
                LRESULT(0)
            }
            WM_TIMER => {
                if wp.0 == TIMER_SWEEP {
                    sweep(hwnd);
                }
                LRESULT(0)
            }
            WM_HOTKEY => {
                if wp.0 == HOTKEY_ID as usize {
                    hide_foreground(hwnd);
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                unsafe { PostQuitMessage(0) };
                LRESULT(0)
            }
            _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
        }
    }

    fn make_window() -> Option<HWND> {
        unsafe {
            let hinst = GetModuleHandleW(None).ok()?;
            let class = w!("rustyfiles.TrayHide");
            let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst.into(), lpszClassName: class, ..Default::default() };
            RegisterClassW(&wc);
            CreateWindowExW(WS_EX_TOOLWINDOW, class, w!(""), WS_POPUP, 0, 0, 0, 0, None, None, Some(hinst.into()), None).ok()
        }
    }

    /// The helper's stdin reader: one JSON line of the menu words changes them; the end of input ends the helper.
    fn read_stdin() {
        let stdin = std::io::stdin();
        let mut lock = stdin.lock();
        let mut line = String::new();
        loop {
            line.clear();
            match lock.read_line(&mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    let last = LABELS.lock().clone();
                    *LABELS.lock() = Labels::parse(&line, last);
                }
            }
        }
        STDIN_CLOSED.store(true, Ordering::SeqCst);
        let msg = HWND_MSG.load(Ordering::SeqCst);
        if msg != 0 {
            unsafe {
                let _ = PostMessageW(Some(HWND(msg as *mut _)), WM_APP_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }

    /// Runs the helper; the exit code of the process. Ends when its stdin closes (the owner is gone or turned the switch off),
    /// with every window it hid shown again.
    pub fn helper_main() -> i32 {
        *LABELS.lock() = Labels::default();
        // (a helper killed before it ended: show what it hid)
        let _ = restore_left();
        if std::thread::Builder::new().name("rf-tray-hide-in".into()).spawn(read_stdin).is_err() {
            return 1;
        }
        let Some(hwnd) = make_window() else { return 2 };
        HWND_MSG.store(hwnd.0 as isize, Ordering::SeqCst);
        let hook = unsafe { GetModuleHandleW(None).ok().and_then(|h| SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), Some(h.into()), 0).ok()) };
        let Some(hook) = hook else {
            // (no hook: the helper cannot do anything; the owner starts it again after a while and logs the death)
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            return 2;
        };
        // (Ctrl+Alt+Down; taken by another program: no shortcut, the mouse gesture still works)
        let hotkey = unsafe { RegisterHotKey(Some(hwnd), HOTKEY_ID, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, VK_DOWN.0 as u32).is_ok() };
        if STDIN_CLOSED.load(Ordering::SeqCst) {
            // (the owner closed our input before the window was up)
            restore_everything(hwnd);
            unsafe {
                let _ = UnhookWindowsHookEx(hook);
                let _ = DestroyWindow(hwnd);
            }
            return 0;
        }
        unsafe {
            let _ = SetTimer(Some(hwnd), TIMER_SWEEP, SWEEP_MS, None);
        }
        let mut msg = MSG::default();
        loop {
            let r = unsafe { GetMessageW(&mut msg, None, 0, 0) };
            if r.0 <= 0 {
                break;
            }
            unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        restore_everything(hwnd);
        unsafe {
            if hotkey {
                let _ = UnregisterHotKey(Some(hwnd), HOTKEY_ID);
            }
            let _ = UnhookWindowsHookEx(hook);
        }
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::Shell::NIN_SELECT;
    use windows::Win32::UI::WindowsAndMessaging::{
        HTCAPTION, HTCLIENT, HTCLOSE, HTMAXBUTTON, HTMINBUTTON, HTREDUCE, WS_EX_MDICHILD, WS_MINIMIZEBOX,
    };

    #[test]
    fn the_minimize_button_is_the_code_windows_answers_for_it() {
        assert!(is_minimize_hit(HTMINBUTTON));
        assert!(is_minimize_hit(HTREDUCE), "the same code under its other name");
        for other in [0, HTCLIENT, HTCAPTION, HTMAXBUTTON, HTCLOSE] {
            assert!(!is_minimize_hit(other), "hit test {other} is not the Minimize button");
        }
    }

    #[test]
    fn only_a_visible_enabled_window_with_a_minimize_box_and_no_mdi_frame_can_be_put_away() {
        let box_only = WS_MINIMIZEBOX.0;
        assert!(can_hide(box_only, 0, true, true));
        assert!(!can_hide(0, 0, true, true), "no Minimize box");
        assert!(!can_hide(box_only, 0, false, true), "hidden already");
        assert!(!can_hide(box_only, 0, true, false), "disabled (a dialog holds its owner)");
        assert!(!can_hide(box_only, WS_EX_MDICHILD.0, true, true), "an MDI child minimizes only its own frame");
    }

    #[test]
    fn the_tip_is_the_title_or_the_class_and_never_longer_than_sz_tip() {
        assert_eq!(tip_for("  Notepad  ", "Notepad"), "Notepad");
        assert_eq!(tip_for("", "Chrome_WidgetWin_1"), "Chrome_WidgetWin_1", "no title: the class name, not an empty tip");
        assert_eq!(tip_for("   ", ""), "");
        let long = "a".repeat(200);
        assert_eq!(tip_for(&long, "x").len(), 127);
        // an emoji is two UTF-16 units: at the edge it is left out whole, never cut in half
        let edge = format!("{}😀", "a".repeat(126));
        assert_eq!(tip_for(&edge, "x"), "a".repeat(126));
        let fits = format!("{}😀", "a".repeat(125));
        assert_eq!(tip_for(&fits, "x"), fits, "125 + 2 units fit in 127");
    }

    #[test]
    fn a_click_on_the_icon_is_a_select_and_the_menu_has_two_keys() {
        use windows::Win32::UI::WindowsAndMessaging::{WM_CONTEXTMENU, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE};
        for e in [WM_LBUTTONUP, NIN_SELECT, WM_LBUTTONDBLCLK] {
            assert!(is_select_event(e), "{e:#x}");
        }
        for e in [WM_CONTEXTMENU, WM_MOUSEMOVE, WM_LBUTTONDOWN] {
            assert!(!is_select_event(e), "{e:#x}");
        }
        assert_eq!(pick_of(RESTORE_CMD), Some(Pick::Restore));
        assert_eq!(pick_of(CLOSE_CMD), Some(Pick::Close));
        assert_eq!(pick_of(0), None, "the menu closed without a pick");
        assert_eq!(pick_of(99), None);
        // a version 4 callback carries the icon id in the high word of lParam, not in wParam
        assert_eq!(tray_event_words((7 << 16) | NIN_SELECT), (NIN_SELECT, 7));
        assert_eq!(tray_event_words((7 << 16) | WM_CONTEXTMENU), (WM_CONTEXTMENU, 7));
    }

    #[test]
    fn the_menu_words_survive_their_line_and_a_bad_line_changes_nothing() {
        let l = Labels { restore: "Geri yükle".into(), close: "Kapat".into() };
        assert_eq!(Labels::parse(&l.line(), Labels::default()), l);
        let last = Labels::default();
        assert_eq!(Labels::parse("not json", last.clone()), last);
        assert_eq!(Labels::parse(r#"{"restore":"Bring back"}"#, last.clone()), Labels { restore: "Bring back".into(), close: "Close".into() }, "a word the line does not give keeps what it was");
        assert_eq!(Labels::parse(r#"{"restore":"","close":"  "}"#, last.clone()), last, "an empty word changes nothing");
        assert_eq!(Labels::parse(r#"{"restore":1}"#, last.clone()), last);
    }

    #[test]
    fn the_state_file_lists_the_hidden_windows_and_skips_junk() {
        let pairs = [(0x100usize as isize, 7u32), (0x2a0, 1234)];
        assert_eq!(parse_state(&state_text(&pairs)), pairs);
        assert_eq!(parse_state(""), Vec::new());
        assert_eq!(parse_state("garbage\n12 34\n5 x\n7 8 9\n0 9\n\n  40 50 \n"), vec![(12, 34), (40, 50)], "half-written and malformed lines are skipped");
    }

    #[test]
    fn a_window_is_put_away_once_and_each_entry_keeps_its_own_icon_id() {
        let mut set = HiddenSet::new();
        let a = set.add(0x100, 7).unwrap();
        assert_eq!(a.uid, 1);
        assert!(set.add(0x100, 7).is_none(), "the same window twice: still one entry and one icon");
        assert!(set.add(0, 7).is_none());
        let b = set.add(0x200, 7).unwrap();
        assert_ne!(b.uid, a.uid);
        assert_eq!(set.by_uid(b.uid), Some(b));
        assert_eq!(set.find(0x200), Some(b));
        assert_eq!(set.remove(b.uid), Some(b));
        assert_eq!(set.remove(b.uid), None, "removed once");
        let c = set.add(0x300, 9).unwrap();
        assert!(c.uid != a.uid && c.uid != b.uid, "an id is not handed out again");
        assert_eq!(set.pairs(), vec![(0x100, 7), (0x300, 9)]);
        // the id a version 4 tray callback carries is 16 bits: the last one is 0xFFFF, then it starts again
        let mut set = HiddenSet::new();
        set.next = 0xFFFF;
        assert_eq!(set.add(0x50, 1).unwrap().uid, 0xFFFF);
        assert_eq!(set.add(0x60, 1).unwrap().uid, 1);
    }

    #[test]
    fn a_window_gone_reused_or_shown_again_is_swept_and_only_the_hidden_one_stays() {
        let mut set = HiddenSet::new();
        let gone = set.add(0x10, 1).unwrap();
        let reused = set.add(0x20, 2).unwrap();
        let shown = set.add(0x30, 3).unwrap();
        let kept = set.add(0x40, 4).unwrap();
        let swept = set.sweep(|hwnd| match hwnd {
            0x10 => None,
            0x20 => Some((99, false)),
            0x30 => Some((3, true)),
            _ => Some((4, false)),
        });
        assert_eq!(swept, vec![gone, reused, shown]);
        assert_eq!(set.items(), &[kept]);
    }
}
