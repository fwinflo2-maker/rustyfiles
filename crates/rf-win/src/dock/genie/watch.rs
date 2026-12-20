//! What the effect listens to: windows coming forward, moving, minimizing, restoring and disappearing; the pointer on a title
//! bar; Win held or a system menu open.
//!
//! Ported from MacDock `Genie.cs` (the `Run` hooks, `OnEvent`, `Note`, `VisibleRect`, `OnCaption`, `PointerMoved`, `Keys`,
//! `HoldOver`, `Ready`, `IsAnimatable`) on the experiment branch. The watch never touches a flight: it sends [`WatchEvent`]s to
//! the engine thread, which owns the flight and its windows.
//!
//! `Prepare` is MacDock's title-bar pre-warm: while the pointer is on the top strip of a window (48 logical px), the picture a
//! minimize needs is copied in the background and kept; nothing is drawn over the window. Win held and the system menu do the
//! same, because Win+Down / Alt+Space, N minimize without a pointer move.

use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows::Win32::System::Threading::{GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VIRTUAL_KEY, VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_LWIN, VK_MENU, VK_RWIN};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GA_ROOT, GWL_EXSTYLE, GWL_STYLE, GW_OWNER, GetAncestor, GetClassNameW, GetCursorPos, GetForegroundWindow, GetMessageW, GetWindow, GetWindowLongW, GetWindowRect,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, MSG, PostThreadMessageW, SM_CXPADDEDBORDER, SM_CXSIZE, SM_CXSIZEFRAME, SM_CYCAPTION, SMTO_ABORTIFHUNG,
    SendMessageTimeoutW, TranslateMessage, WM_NCHITTEST, WM_QUIT, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WS_CAPTION, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW, WindowFromPoint,
};

use crate::dock::anchor::{self, Target};
use crate::dock::layout::Rect;

const EVENT_SYSTEM_FOREGROUND: u32 = 0x0003;
const EVENT_SYSTEM_MENUSTART: u32 = 0x0004;
const EVENT_SYSTEM_MENUEND: u32 = 0x0005;
const EVENT_SYSTEM_MINIMIZESTART: u32 = 0x0016;
const EVENT_SYSTEM_MINIMIZEEND: u32 = 0x0017;
const EVENT_OBJECT_DESTROY: u32 = 0x8001;
const EVENT_OBJECT_HIDE: u32 = 0x8003;
const EVENT_OBJECT_LOCATIONCHANGE: u32 = 0x800B;
const OBJID_CURSOR: i32 = -9;
const OBJID_SYSMENU: i32 = -1;
/// `WM_NCHITTEST` answer for the standard minimize button.
const HTMINBUTTON: usize = 8;
/// A thread message to the watch: re-arm the window now in front and look at the pointer again (MacDock `ReadyFront`).
const WM_READY_FRONT: u32 = 0x8000 + 1;
/// A thread message to the watch: the Win key is held, so prepare the foreground window (MacDock's `Keys` timer, on the
/// effect's own thread; the poller only posts it).
const WM_HOLD_OVER: u32 = 0x8000 + 2;

/// What the watch tells the engine. Everything is a value: the engine may be busy with an earlier event.
#[derive(Clone, Debug)]
pub enum WatchEvent {
    /// The window came forward (MacDock `Ready`): arm its stand-in, no copy yet.
    Arm { hwnd: isize, seen: Rect },
    /// The pointer is on its title bar (or Win / the system menu does the same): copy the picture in the background.
    Prepare { hwnd: isize, seen: Rect },
    /// It moved: move the armed stand-in with it.
    Moved { hwnd: isize, seen: Rect },
    /// Windows has minimized it (the title-bar path; `minimize_now` is false because Windows did it).
    Minimize { hwnd: isize, seen: Rect, target: Target },
    /// It is no longer minimized.
    Restored { hwnd: isize },
    /// It closed or hid. `destroyed` is true for a closed window (its handle may be handed out again), false for a hidden one.
    Gone { hwnd: isize, destroyed: bool },
}

/// The listener. Dropping it stops the hooks and the key poller.
pub struct Watch {
    thread: u32,
    closing: Arc<AtomicBool>,
}

impl Watch {
    /// Registers the WinEvent hooks and starts the Win-key poller. The events go to `events`; a full channel drops an event,
    /// never blocks the hook thread.
    pub fn start(events: Sender<WatchEvent>) -> Option<Watch> {
        let closing = Arc::new(AtomicBool::new(false));
        let watch_id = Arc::new(AtomicU32::new(0));
        let key_id = watch_id.clone();
        let key_closing = closing.clone();
        if let Err(e) = thread::Builder::new().name("rf-genie-keys".into()).spawn(move || poll_keys(key_id, key_closing)) {
            log::warn!("genie: the Win-key poller did not start: {e}");
        }

        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<u32>();
        thread::Builder::new()
            .name("rf-genie-watch".into())
            .spawn(move || run(events, ready_tx))
            .ok()?;
        let thread = ready_rx.recv_timeout(Duration::from_secs(5)).ok()?;
        watch_id.store(thread, Ordering::SeqCst);
        Some(Watch { thread, closing })
    }
}

impl Watch {
    /// After a flight: arm the window now in front and prepare the copy if the pointer is already resting on its title bar.
    /// A pointer that has not moved since the last click sends no move event, so without this the next click would have no
    /// ready picture (MacDock `ReadyFront`).
    pub fn ready_front(&self) {
        let _ = unsafe { PostThreadMessageW(self.thread, WM_READY_FRONT, WPARAM(0), LPARAM(0)) };
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.closing.store(true, Ordering::Relaxed);
        let _ = unsafe { PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
    }
}

fn run(events: Sender<WatchEvent>, ready: std::sync::mpsc::Sender<u32>) {
    // This thread must hear `MINIMIZESTART` before the compositor has a chance to show the bare desktop; it waits in
    // `GetMessage` and does only cheap work, so it can sit above the dock's own threads without taking the CPU from them.
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL) };
    EVENTS.with(|e| *e.borrow_mut() = Some(events));
    // (No sweep of every top-level window here: resetting `DWMWA_TRANSITIONS_FORCEDISABLED` on windows this process did
    // not calm turns off flags other programs -- and the effect's own overlays -- set on purpose. The engine turns back
    // only the windows it calmed when it stops; a window a crash left calmed gets its transitions back when it is next
    // calmed and uncalmed by the effect, or when it is closed.)
    let hooks = register_hooks();
    // The window already in front has not moved: arm it now, so a click on a title bar that has not moved since the dock
    // started is prepared too (MacDock's Ready(GetForegroundWindow())).
    self::ready(unsafe { GetForegroundWindow() }.0 as isize);
    let _ = ready.send(unsafe { GetCurrentThreadId() });
    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.message == WM_READY_FRONT {
                self::ready(GetForegroundWindow().0 as isize);
                pointer_moved();
                continue;
            }
            if msg.message == WM_HOLD_OVER {
                hold_over(GetForegroundWindow().0 as isize);
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        for hook in hooks {
            let _ = UnhookWinEvent(hook);
        }
    }
    EVENTS.with(|e| *e.borrow_mut() = None);
}

fn register_hooks() -> Vec<HWINEVENTHOOK> {
    let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
    let ranges = [
        (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
        (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
        (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE),
        (EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE),
        (EVENT_SYSTEM_MENUSTART, EVENT_SYSTEM_MENUEND),
    ];
    ranges
        .iter()
        .filter_map(|&(min, max)| {
            let hook = unsafe { SetWinEventHook(min, max, None, Some(on_event), 0, 0, flags) };
            if hook.is_invalid() {
                log::warn!("genie: a WinEvent hook ({min:#x}..{max:#x}) could not be set");
                None
            } else {
                Some(hook)
            }
        })
        .collect()
}

/// The window under the pointer and its title strip, kept so a mouse move only needs the cursor, the window under it and a
/// few comparisons. It is dropped when that window moves or resizes.
struct Hover {
    hwnd: isize,
    seen: Rect,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    animatable: bool,
}

thread_local! {
    static EVENTS: RefCell<Option<Sender<WatchEvent>>> = const { RefCell::new(None) };
    static HOVER: RefCell<Option<Hover>> = const { RefCell::new(None) };
    /// The window last tested for a standard minimize button, and the answer.
    static STANDARD: RefCell<Option<(isize, bool)>> = const { RefCell::new(None) };
    static MENU: Cell<bool> = const { Cell::new(false) };
    /// The last title-bar prepare sent: a pointer travelling along the caption sends one, not one per pixel.
    static LAST_PREPARE: RefCell<Option<(isize, Rect, Instant)>> = const { RefCell::new(None) };
}

fn send(event: WatchEvent) {
    EVENTS.with(|e| {
        if let Some(events) = e.borrow().as_ref() {
            let _ = events.try_send(event);
        }
    });
}

unsafe extern "system" fn on_event(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _thread: u32,
    _time: u32,
) {
    let hwnd = hwnd.0 as isize;
    match event {
        EVENT_OBJECT_LOCATIONCHANGE if id_object == OBJID_CURSOR => {
            pointer_moved();
            return;
        }
        EVENT_SYSTEM_MENUSTART => {
            // Only the window's own system menu: an app's menus must never be covered.
            if id_object == OBJID_SYSMENU {
                MENU.with(|m| m.set(true));
                hold_over(hwnd);
            }
            return;
        }
        EVENT_SYSTEM_MENUEND => {
            MENU.with(|m| m.set(false));
            return;
        }
        _ => {}
    }
    if id_object != 0 || hwnd == 0 {
        return;
    }
    match event {
        EVENT_OBJECT_DESTROY | EVENT_OBJECT_HIDE => {
            if id_child == 0 {
                send(WatchEvent::Gone { hwnd, destroyed: event == EVENT_OBJECT_DESTROY });
            }
        }
        EVENT_OBJECT_LOCATIONCHANGE => {
            if id_child == 0 {
                location_changed(hwnd);
            }
        }
        EVENT_SYSTEM_MINIMIZESTART => minimize(hwnd),
        EVENT_SYSTEM_FOREGROUND => {
            ready(hwnd);
            // The pointer can already be resting on the new front window's title bar (the last click's place): no move
            // event will come, and the next click there would otherwise have no picture (MacDock `Ready` + `PointerMoved`).
            pointer_moved();
        }
        EVENT_SYSTEM_MINIMIZEEND => {
            send(WatchEvent::Restored { hwnd });
        }
        _ => {}
    }
}

/// A window moved or resized. Only the armed stand-in follows a window, and only the hovered window's title strip has to be
/// recomputed; a move/resize of anything else is not this effect's business.
fn location_changed(hwnd: isize) {
    let top = unsafe { GetAncestor(HWND(hwnd as *mut _), GA_ROOT) }.0 as isize;
    if top == 0 {
        return;
    }
    HOVER.with(|h| {
        let mut h = h.borrow_mut();
        if h.as_ref().is_some_and(|c| c.hwnd == top) {
            *h = None;
        }
    });
    if top == super::standin::armed_source() {
        if let Some(seen) = visible_rect(top) {
            send(WatchEvent::Moved { hwnd: top, seen });
        }
    }
}

/// A window came forward: arm its stand-in (nothing is drawn yet).
fn ready(hwnd: isize) {
    if !animatable(hwnd) {
        return;
    }
    let Some(seen) = visible_rect(hwnd) else { return };
    send(WatchEvent::Arm { hwnd, seen });
}

/// Win+Down, Alt+Space, N: prepare the foreground window the same way a title-bar hover does.
fn hold_over(hwnd: isize) {
    if hwnd == 0 || close_keys() || !animatable(hwnd) {
        return;
    }
    let Some(seen) = visible_rect(hwnd) else { return };
    send(WatchEvent::Prepare { hwnd, seen });
}

/// Windows has hidden the window; the effect starts where a copy was prepared (or takes one from the stand-in).
fn minimize(hwnd: isize) {
    // This is the thread and the callback that heard the minimize, so put the stand-in up and calm the window here, before
    // the event crosses to the effect thread (MacDock did the same in `OnEvent`: `CalmWindow`, then `Begin`'s
    // `Place`/`Cloak(false)`). Doing it on the effect thread instead left the window's own fade, and sometimes a bare
    // desktop, visible for the one frame it took the event to get there.
    super::reveal_minimize(hwnd);
    if !animatable(hwnd) {
        return;
    }
    // The window is already iconic, so `visible_rect` is gone; the effect uses the armed thumbnail's own rectangle, and
    // this is only the value for a window that is not armed at all (which does not fly).
    let seen = visible_rect(hwnd).unwrap_or_default();
    let Some(target) = anchor::target(hwnd) else { return };
    send(WatchEvent::Minimize { hwnd, seen, target });
}

/// A window with a registered, standard minimize button (a point on it answers `HTMINBUTTON`) is handled entirely by the
/// minimize-button hook; the hover pre-warm is only needed for a title bar that draws its own button and answers
/// `HTCLIENT` there. The answer is cached per hovered window: the capability does not change as the pointer moves.
fn standard_minimize(hwnd: isize) -> bool {
    STANDARD.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some((cached, standard)) = *cache {
            if cached == hwnd {
                return standard;
            }
        }
        let standard = has_standard_minimize(hwnd);
        *cache = Some((hwnd, standard));
        standard
    })
}

fn has_standard_minimize(hwnd: isize) -> bool {
    let h = HWND(hwnd as *mut _);
    let mut rect = RECT::default();
    if unsafe { GetWindowRect(h, &mut rect) }.is_err() {
        return false;
    }
    let dpi = unsafe { GetDpiForWindow(h) }.max(96);
    let width = unsafe { GetSystemMetricsForDpi(SM_CXSIZE, dpi) }.max(1);
    let caption = unsafe { GetSystemMetricsForDpi(SM_CYCAPTION, dpi) }.max(1);
    let frame = unsafe { GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi) } + unsafe { GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi) };
    let y = rect.top + caption / 2;
    // Close, maximize and minimize sit at the right end in that order; the minimize is the third one from the right. The
    // metric can differ from the theme's drawn button width, so the right-hand strip is also sampled at a few fractions.
    let base = rect.right - frame - width * 5 / 2;
    let zone = 200 * dpi as i32 / 96;
    let xs = [base, rect.right - zone / 5, rect.right - zone * 2 / 5, rect.right - zone * 3 / 5, rect.right - zone * 4 / 5];
    for x in xs {
        let mut hit = 0usize;
        let lp = ((y as isize) << 16) | (x as isize & 0xFFFF);
        let _ = unsafe { SendMessageTimeoutW(h, WM_NCHITTEST, WPARAM(0), LPARAM(lp), SMTO_ABORTIFHUNG, 20, Some(&mut hit)) };
        if hit == HTMINBUTTON {
            return true;
        }
    }
    false
}

/// The pointer moved: is it on the title bar of a window we know?
fn pointer_moved() {
    if close_keys() {
        return;
    }
    let mut point = POINT::default();
    if unsafe { GetCursorPos(&mut point) }.is_err() {
        return;
    }
    let under = unsafe { WindowFromPoint(point) };
    if under.is_invalid() {
        return;
    }
    let root = unsafe { GetAncestor(under, GA_ROOT) };
    if root.is_invalid() {
        return;
    }
    let hwnd = root.0 as isize;
    // A standard minimize button is the minimize-button hook's job; nothing about this move needs the hover path.
    if standard_minimize(hwnd) {
        return;
    }
    // The title strip and `animatable` are the same for every move over this window: compute them when the pointer enters
    // it (or after it moves) and compare against the cached bounds otherwise.
    let Some((seen, left, top, right, bottom, can)) = HOVER.with(|h| {
        let mut h = h.borrow_mut();
        if let Some(cached) = h.as_ref() {
            if cached.hwnd == hwnd {
                return Some((cached.seen, cached.left, cached.top, cached.right, cached.bottom, cached.animatable));
            }
        }
        let Some(seen) = visible_rect(hwnd) else {
            *h = None;
            return None;
        };
        let (left, top, right, bottom) = caption_bounds_at(hwnd, seen);
        let can = animatable(hwnd);
        *h = Some(Hover { hwnd, seen, left, top, right, bottom, animatable: can });
        Some((seen, left, top, right, bottom, can))
    }) else {
        return;
    };
    if !can {
        return;
    }
    if point.x < left || point.x >= right || point.y < top || point.y >= bottom {
        return;
    }
    let now = Instant::now();
    let send_it = LAST_PREPARE.with(|last| {
        let mut last = last.borrow_mut();
        match *last {
            Some((h, r, at)) if h == hwnd && r == seen && now.duration_since(at) < Duration::from_millis(200) => false,
            _ => {
                *last = Some((hwnd, seen, now));
                true
            }
        }
    });
    if send_it {
        send(WatchEvent::Prepare { hwnd, seen });
    }
}

/// A Win-key poller (MacDock's 15 ms `Keys` timer): while Win is held, ask the watch thread to prepare the foreground
/// window. It posts the request instead of touching the seen table itself: MacDock's timer runs on the effect's thread, and
/// that table (and the hover mark) belongs to it.
fn poll_keys(watch: Arc<AtomicU32>, closing: Arc<AtomicBool>) {
    let mut win_held = false;
    let mut win_since = std::time::Instant::now();
    loop {
        if closing.load(Ordering::Relaxed) {
            return;
        }
        thread::sleep(Duration::from_millis(15));
        let win = down(VK_LWIN) || down(VK_RWIN);
        if win && !win_held {
            win_since = std::time::Instant::now();
        }
        // (Windows can report Win as held after the lock screen; do not hold it for ever)
        let hold = win && win_since.elapsed() < Duration::from_secs(8);
        // MacDock asks on the first tick Win is held even if Down is already pressed (`!winHeld || !Down`), so a Win+Down
        // pressed together still gets a picture.
        if hold && (!win_held || !down(VK_DOWN)) {
            let thread = watch.load(Ordering::Relaxed);
            if thread != 0 {
                let _ = unsafe { PostThreadMessageW(thread, WM_HOLD_OVER, WPARAM(0), LPARAM(0)) };
            }
        }
        win_held = win;
    }
}

fn down(key: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(key.0 as i32) & 0x8000u16 as i16 != 0 }
}

/// Alt, Ctrl or Esc held: a system menu or a shortcut is the next thing, not a minimize (MacDock `CloseKeys`).
fn keys_down() -> bool {
    down(VK_MENU) || down(VK_CONTROL) || down(VK_ESCAPE)
}

/// [`keys_down`], except while the window's own system menu is open: there Alt+Space, N is the minimize being prepared.
fn close_keys() -> bool {
    !MENU.with(|m| m.get()) && keys_down()
}

/// Is this an ordinary top-level app window (MacDock `IsAnimatable`)?
pub fn animatable(hwnd: isize) -> bool {
    if hwnd == 0 || !unsafe { IsWindowVisible(HWND(hwnd as *mut _)) }.as_bool() {
        return false;
    }
    if unsafe { GetAncestor(HWND(hwnd as *mut _), GA_ROOT) }.0 as isize != hwnd {
        return false;
    }
    let ex = unsafe { GetWindowLongW(HWND(hwnd as *mut _), GWL_EXSTYLE) };
    let style = unsafe { GetWindowLongW(HWND(hwnd as *mut _), GWL_STYLE) };
    if ex & WS_EX_TOOLWINDOW.0 as i32 != 0 && ex & WS_EX_APPWINDOW.0 as i32 == 0 {
        return false;
    }
    if style & WS_CAPTION.0 as i32 != WS_CAPTION.0 as i32 && ex & WS_EX_APPWINDOW.0 as i32 == 0 && anchor::target(hwnd).is_none() {
        // Apps with a title bar of their own (WPS Office: class OpusApp) carry no WS_CAPTION; an icon in the dock is the
        // second opinion.
        return false;
    }
    if unsafe { GetWindow(HWND(hwnd as *mut _), GW_OWNER) }.is_ok_and(|owner| !owner.is_invalid()) && ex & WS_EX_APPWINDOW.0 as i32 == 0 {
        return false;
    }
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(HWND(hwnd as *mut _), Some(&mut pid)) };
    if pid == std::process::id() {
        return false;
    }
    let mut cloaked = 0u32;
    if unsafe { DwmGetWindowAttribute(HWND(hwnd as *mut _), DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, 4) }.is_ok() && cloaked != 0 {
        return false;
    }
    let mut class = [0u16; 64];
    let len = unsafe { GetClassNameW(HWND(hwnd as *mut _), &mut class) };
    let class = String::from_utf16_lossy(&class[..len.max(0) as usize]);
    !matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "XamlExplorerHostIslandWindow")
}

/// The window as it is seen, without the invisible resize borders; only while it is not minimized (MacDock `VisibleRect`).
pub fn visible_rect(hwnd: isize) -> Option<Rect> {
    if hwnd == 0 || unsafe { IsIconic(HWND(hwnd as *mut _)) }.as_bool() {
        return None;
    }
    let raw = HWND(hwnd as *mut _);
    let mut rect = RECT::default();
    if unsafe { DwmGetWindowAttribute(raw, DWMWA_EXTENDED_FRAME_BOUNDS, &mut rect as *mut _ as *mut _, 16) }.is_err()
        && unsafe { GetWindowRect(raw, &mut rect) }.is_err()
    {
        return None;
    }
    let mut seen = Rect::new(rect.left, rect.top, rect.right, rect.bottom);
    if unsafe { IsZoomed(raw) }.as_bool() || seen.covers(&work_area(raw)) {
        seen = intersect(seen, work_area(raw));
    }
    (seen.width() > 40 && seen.height() > 40).then_some(seen)
}

fn work_area(hwnd: HWND) -> Rect {
    let mon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    if !unsafe { GetMonitorInfoW(mon, &mut info) }.as_bool() {
        return Rect::default();
    }
    Rect::new(info.rcWork.left, info.rcWork.top, info.rcWork.right, info.rcWork.bottom)
}

/// The window's title strip: the top 48 logical px of the window, whatever draws it; no button is guessed. It is computed
/// once per hovered window and cached in [`Hover`], not on every mouse move.
fn caption_bounds_at(hwnd: isize, seen: Rect) -> (i32, i32, i32, i32) {
    let mut whole = RECT::default();
    let window = unsafe { GetWindowRect(HWND(hwnd as *mut _), &mut whole) }
        .is_ok()
        .then(|| Rect::new(whole.left, whole.top, whole.right, whole.bottom))
        .filter(|r| r.right > r.left && r.bottom > r.top);
    let dpi = unsafe { GetDpiForWindow(HWND(hwnd as *mut _)) };
    caption_bounds(seen, window, dpi)
}

fn caption_bounds(seen: Rect, window: Option<Rect>, dpi: u32) -> (i32, i32, i32, i32) {
    let (left, top, right) = match window {
        Some(whole) => (seen.left.min(whole.left), seen.top.min(whole.top), seen.right.max(whole.right)),
        None => (seen.left, seen.top, seen.right),
    };
    let scale = dpi.max(96) as f64 / 96.0;
    (left, top, right, top + (48.0 * scale) as i32)
}

#[cfg(test)]
fn caption_contains(seen: Rect, window: Option<Rect>, dpi: u32, point: POINT) -> bool {
    let (left, top, right, bottom) = caption_bounds(seen, window, dpi);
    point.x >= left && point.x < right && point.y >= top && point.y < bottom
}

fn intersect(a: Rect, b: Rect) -> Rect {
    Rect::new(a.left.max(b.left), a.top.max(b.top), a.right.min(b.right), a.bottom.min(b.bottom))
}

#[cfg(test)]
mod tests {
    use super::caption_contains;
    use windows::Win32::Foundation::POINT;

    #[test]
    fn the_caption_strip_is_the_top_48_logical_pixels() {
        let seen = crate::dock::layout::Rect::new(100, 200, 500, 400);
        assert!(caption_contains(seen, None, 96, POINT { x: 120, y: 210 }), "the top-left of the strip");
        assert!(caption_contains(seen, None, 96, POINT { x: 499, y: 247 }), "the bottom of the strip at 96 dpi");
        assert!(!caption_contains(seen, None, 96, POINT { x: 499, y: 248 }), "below the strip");
        assert!(!caption_contains(seen, None, 96, POINT { x: 99, y: 210 }), "left of the window");
        assert!(!caption_contains(seen, None, 96, POINT { x: 500, y: 210 }), "right of the window");
        // 150%: the strip is 72 device px, and the wider window rect is taken into account
        let wide = crate::dock::layout::Rect::new(90, 190, 510, 410);
        assert!(caption_contains(seen, Some(wide), 144, POINT { x: 95, y: 250 }));
        assert!(!caption_contains(seen, Some(wide), 144, POINT { x: 95, y: 262 }));
    }
}
