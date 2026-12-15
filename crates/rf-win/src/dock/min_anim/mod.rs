//! macOS-style Genie and Scale minimize/restore animation controller: `SPI_SETANIMATION` guard, WinEvent + Raw Input watcher,
//! async snapshot worker, and D3D11 overlay dispatcher.

pub mod capture;
pub mod math;
pub mod render;

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MONITORINFO, GetMonitorInfoW, MonitorFromWindow};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetThreadDpiAwarenessContext};
use windows::Win32::UI::Input::{
    GetRawInputData, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RID_INPUT, RIDEV_INPUTSINK, RIDEV_REMOVE, RIM_TYPEMOUSE,
    RegisterRawInputDevices,
};
use windows::Win32::UI::WindowsAndMessaging::{
    ANIMATIONINFO, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, EVENT_OBJECT_DESTROY, EVENT_SYSTEM_FOREGROUND,
    EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MOVESIZEEND, GA_ROOT, GetAncestor, GetCursorPos,
    GetForegroundWindow, GetMessageW, HWND_MESSAGE, KillTimer, MSG, PostThreadMessageW, RegisterClassExW, RI_MOUSE_LEFT_BUTTON_DOWN,
    SPI_GETANIMATION, SPI_SETANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SetTimer, SystemParametersInfoW, TranslateMessage,
    WINEVENT_OUTOFCONTEXT, WM_INPUT, WM_QUIT, WM_TIMER, WNDCLASSEXW, WindowFromPoint,
};
use windows::core::w;

use crate::dock::layout::DockEdge;
use crate::shellhost::shellhook::min_target_for;

pub use math::{Direction, Style};
use math::{RectF, fallback_target, is_titlebar_hit};

const TIMER_REFRESH_ID: usize = 1;
const TIMER_DEBOUNCE_ID: usize = 2;
const REFRESH_INTERVAL_MS: u32 = 950;
const FOREGROUND_DEBOUNCE_MS: u32 = 100;
const SNAPSHOT_STALE_MS: u64 = 900;
const PREPARED_DEDUP_MS: u64 = 600;

static ACTIVE_STYLE: AtomicU8 = AtomicU8::new(0);
static ACTIVE_EDGE: AtomicU8 = AtomicU8::new(0);

fn encode_edge(edge: DockEdge) -> u8 {
    match edge {
        DockEdge::Bottom => 0,
        DockEdge::Right => 1,
    }
}

fn decode_edge(v: u8) -> DockEdge {
    match v {
        1 => DockEdge::Right,
        _ => DockEdge::Bottom,
    }
}

fn current_style() -> Style {
    Style::from_u8(ACTIVE_STYLE.load(Ordering::Relaxed))
}

fn current_edge() -> DockEdge {
    decode_edge(ACTIVE_EDGE.load(Ordering::Relaxed))
}

pub fn is_active() -> bool {
    current_style() != Style::Off
}

// ---------------------------------------------------------------------------------------------------------------------------------
// Windows `SPI_SETANIMATION` guard: suppresses the native minimize flight while active and always restores the user's setting on exit.
// ---------------------------------------------------------------------------------------------------------------------------------

struct MinAnimateGuard {
    saved_min_animate: Option<i32>,
}

impl MinAnimateGuard {
    const fn new() -> Self {
        Self { saved_min_animate: None }
    }

    fn engage(&mut self) {
        if self.saved_min_animate.is_some() {
            return;
        }
        let mut info = ANIMATIONINFO { cbSize: size_of::<ANIMATIONINFO>() as u32, iMinAnimate: 0 };
        let ok = unsafe { SystemParametersInfoW(SPI_GETANIMATION, info.cbSize, Some(&mut info as *mut ANIMATIONINFO as *mut c_void), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
        if ok.is_ok() {
            let orig = info.iMinAnimate;
            self.saved_min_animate = Some(orig);
            if orig != 0 {
                let mut off = ANIMATIONINFO { cbSize: size_of::<ANIMATIONINFO>() as u32, iMinAnimate: 0 };
                if let Err(e) = unsafe {
                    SystemParametersInfoW(SPI_SETANIMATION, off.cbSize, Some(&mut off as *mut ANIMATIONINFO as *mut c_void), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0))
                } {
                    log::warn!("min_anim: SPI_SETANIMATION(0) failed: {e}");
                }
            }
        }
    }

    fn restore(&mut self) {
        if let Some(orig) = self.saved_min_animate.take() {
            let mut info = ANIMATIONINFO { cbSize: size_of::<ANIMATIONINFO>() as u32, iMinAnimate: orig };
            if let Err(e) = unsafe {
                SystemParametersInfoW(SPI_SETANIMATION, info.cbSize, Some(&mut info as *mut ANIMATIONINFO as *mut c_void), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0))
            } {
                log::warn!("min_anim: SPI_SETANIMATION restore({orig}) failed: {e}");
            }
        }
    }
}

impl Drop for MinAnimateGuard {
    fn drop(&mut self) {
        self.restore();
    }
}

// ---------------------------------------------------------------------------------------------------------------------------------
// Shared runtime state
// ---------------------------------------------------------------------------------------------------------------------------------

enum CapReq {
    Capture(isize),
    Shutdown,
}

struct Runtime {
    watcher_tid: u32,
    watcher_thread: Option<JoinHandle<()>>,
    cap_tx: Sender<CapReq>,
    cap_thread: Option<JoinHandle<()>>,
    render_tx: render::RenderSender,
    render_thread: Option<JoinHandle<()>>,
    guard: MinAnimateGuard,
}

struct Shared {
    cache: capture::WindowCache,
    prepared: HashMap<isize, Instant>,
    runtime: Option<Runtime>,
}

static SHARED: OnceLock<Mutex<Shared>> = OnceLock::new();

fn shared() -> &'static Mutex<Shared> {
    SHARED.get_or_init(|| {
        Mutex::new(Shared {
            cache: capture::WindowCache::default(),
            prepared: HashMap::new(),
            runtime: None,
        })
    })
}

pub fn set_config(style: Style, edge: DockEdge) {
    ACTIVE_STYLE.store(style.to_u8(), Ordering::Relaxed);
    ACTIVE_EDGE.store(encode_edge(edge), Ordering::Relaxed);
    if style == Style::Off {
        shutdown();
        return;
    }
    let mut s = shared().lock().unwrap_or_else(|p| p.into_inner());
    if s.runtime.is_some() {
        return;
    }
    match start_runtime() {
        Ok(mut rt) => {
            rt.guard.engage();
            s.runtime = Some(rt);
        }
        Err(e) => {
            log::warn!("min_anim: failed to start: {e:#}");
            ACTIVE_STYLE.store(0, Ordering::Relaxed);
        }
    }
}

pub fn shutdown() {
    ACTIVE_STYLE.store(0, Ordering::Relaxed);
    let mut rt = {
        let mut s = shared().lock().unwrap_or_else(|p| p.into_inner());
        s.cache.clear();
        s.prepared.clear();
        s.runtime.take()
    };
    if let Some(ref mut rt) = rt {
        rt.guard.restore();
        unsafe {
            let _ = PostThreadMessageW(rt.watcher_tid, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        let _ = rt.cap_tx.send(CapReq::Shutdown);
        let _ = rt.render_tx.send(render::RenderCmd::Shutdown);
        if let Some(t) = rt.watcher_thread.take() {
            let _ = t.join();
        }
        if let Some(t) = rt.cap_thread.take() {
            let _ = t.join();
        }
        if let Some(t) = rt.render_thread.take() {
            let _ = t.join();
        }
    }
}

/// Called from `launch::minimize` right before `ShowWindowAsync(SW_MINIMIZE)`. Captures a fresh snapshot immediately and launches
/// the minimize animation without waiting for `EVENT_SYSTEM_MINIMIZESTART`.
pub fn prepare_minimize(hwnd: isize) {
    let style = current_style();
    if style == Style::Off || hwnd == 0 {
        return;
    }
    let snap = capture::capture_screen_window(HWND(hwnd as *mut _)).map(Arc::new);
    let snap = {
        let mut s = shared().lock().unwrap_or_else(|p| p.into_inner());
        s.prepared.insert(hwnd, Instant::now());
        if let Some(fresh) = snap {
            s.cache.insert(hwnd, fresh.clone());
            s.cache.mark_minimized(hwnd, true);
            fresh
        } else if let Some(cached) = s.cache.get(hwnd) {
            s.cache.mark_minimized(hwnd, true);
            cached
        } else {
            return;
        }
    };
    dispatch_flight(hwnd, style, current_edge(), Direction::Minimize, snap, None, None);
}

/// Called from `launch::activate` when restoring a minimized window. Plays the reverse animation and invokes `show_real` underneath
/// the overlay on the final frame. Returns `false` if no snapshot is available so the caller falls back to normal restore.
pub fn animate_restore_and_show(hwnd: isize, show_real: impl FnOnce()) -> bool {
    let style = current_style();
    if style == Style::Off || hwnd == 0 {
        return false;
    }
    let snap = {
        let s = shared().lock().unwrap_or_else(|p| p.into_inner());
        s.cache.get(hwnd)
    };
    let Some(snap) = snap else {
        return false;
    };
    let (ready_tx, ready_rx) = std::sync::mpsc::channel();
    let (shown_tx, shown_rx) = std::sync::mpsc::channel();
    if !dispatch_flight(hwnd, style, current_edge(), Direction::Restore, snap, Some(ready_tx), Some(shown_rx)) {
        return false;
    }
    // Wait until the final full-size frame is presented on the overlay, then show the real window underneath.
    let _ = ready_rx.recv_timeout(Duration::from_millis(600));
    show_real();
    let _ = shown_tx.send(());
    let mut s = shared().lock().unwrap_or_else(|p| p.into_inner());
    s.cache.mark_minimized(hwnd, false);
    true
}

fn monitor_for_window(hwnd: isize, fallback_rect: [i32; 4]) -> (isize, [i32; 4]) {
    let hmon = unsafe { MonitorFromWindow(HWND(hwnd as *mut _), MONITOR_DEFAULTTONEAREST) };
    let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let rect = if unsafe { GetMonitorInfoW(hmon, &mut mi).as_bool() } {
        [mi.rcMonitor.left, mi.rcMonitor.top, mi.rcMonitor.right, mi.rcMonitor.bottom]
    } else {
        fallback_rect
    };
    (hmon.0 as isize, rect)
}

fn dispatch_flight(
    hwnd: isize,
    style: Style,
    edge: DockEdge,
    direction: Direction,
    snapshot: Arc<capture::Snapshot>,
    restore_ready: Option<Sender<()>>,
    restore_shown: Option<Receiver<()>>,
) -> bool {
    let (monitor_hmon, monitor_rect) = monitor_for_window(hwnd, snapshot.rect);
    let target_rect = min_target_for(hwnd).unwrap_or_else(|| {
        let r = fallback_target(RectF::from_i32(monitor_rect), edge);
        [r.left as i32, r.top as i32, r.right as i32, r.bottom as i32]
    });
    let tx = {
        let s = shared().lock().unwrap_or_else(|p| p.into_inner());
        s.runtime.as_ref().map(|r| r.render_tx.clone())
    };
    let Some(tx) = tx else {
        return false;
    };
    tx.send(render::RenderCmd::Start(render::FlightRequest {
        hwnd,
        style,
        edge,
        direction,
        snapshot,
        target_rect,
        monitor_hmon,
        monitor_rect,
        restore_ready,
        restore_shown,
    }))
}

fn start_runtime() -> anyhow::Result<Runtime> {
    let wake = render::WakeEvent::new()?;
    let (tx, render_rx) = std::sync::mpsc::channel();
    let render_tx = render::RenderSender::new(tx, wake.clone());
    let render_thread = std::thread::Builder::new()
        .name("rf-min-anim-d3d".into())
        .spawn(move || render::run_renderer(render_rx, wake))?;

    let cap_render_tx = render_tx.clone();
    let (cap_tx, cap_rx) = std::sync::mpsc::channel();
    let cap_thread = std::thread::Builder::new()
        .name("rf-min-anim-cap".into())
        .spawn(move || run_capture_worker(cap_rx, cap_render_tx))?;

    let (tid_tx, tid_rx) = std::sync::mpsc::channel::<Result<u32, String>>();
    let cap_tx_watch = cap_tx.clone();
    let watcher_thread = std::thread::Builder::new()
        .name("rf-min-anim-watch".into())
        .spawn(move || run_watcher(cap_tx_watch, tid_tx))?;

    let watcher_tid = tid_rx
        .recv_timeout(Duration::from_secs(5))
        .map_err(|e| anyhow::anyhow!("watcher startup timeout: {e}"))?
        .map_err(|e| anyhow::anyhow!("watcher startup failed: {e}"))?;

    Ok(Runtime {
        watcher_tid,
        watcher_thread: Some(watcher_thread),
        cap_tx,
        cap_thread: Some(cap_thread),
        render_tx,
        render_thread: Some(render_thread),
        guard: MinAnimateGuard::new(),
    })
}

fn run_capture_worker(rx: Receiver<CapReq>, render_tx: render::RenderSender) {
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    while let Ok(first) = rx.recv() {
        let mut latest = match first {
            CapReq::Capture(h) => h,
            CapReq::Shutdown => return,
        };
        while let Ok(next) = rx.try_recv() {
            match next {
                CapReq::Capture(h) => latest = h,
                CapReq::Shutdown => return,
            }
        }
        if let Some(snap) = capture::capture_screen_window(HWND(latest as *mut _)) {
            let arc = Arc::new(snap);
            {
                let mut s = shared().lock().unwrap_or_else(|p| p.into_inner());
                s.cache.insert(latest, arc.clone());
            }
            render_tx.send(render::RenderCmd::Preload(latest, arc));
        }
    }
}

struct WatcherCtx {
    hwnd: HWND,
    cap_tx: Sender<CapReq>,
    pending_fg: Option<isize>,
}

thread_local! {
    static WATCHER_CTX: std::cell::RefCell<Option<WatcherCtx>> = const { std::cell::RefCell::new(None) };
}

fn send_capture(hwnd: HWND) {
    if hwnd.0.is_null() {
        return;
    }
    WATCHER_CTX.with(|c| {
        if let Some(ctx) = c.borrow().as_ref() {
            let _ = ctx.cap_tx.send(CapReq::Capture(hwnd.0 as isize));
        }
    });
}

fn schedule_debounced_capture(hwnd: HWND, delay_ms: u32) {
    WATCHER_CTX.with(|c| {
        if let Some(ctx) = c.borrow_mut().as_mut() {
            ctx.pending_fg = Some(hwnd.0 as isize);
            unsafe {
                let _ = SetTimer(Some(ctx.hwnd), TIMER_DEBOUNCE_ID, delay_ms, None);
            }
        }
    });
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if id_object != 0 || id_child != 0 || hwnd.0.is_null() {
        return;
    }
    let raw = hwnd.0 as isize;
    match event {
        EVENT_SYSTEM_FOREGROUND | EVENT_SYSTEM_MOVESIZEEND => {
            if capture::is_eligible_window(hwnd) {
                schedule_debounced_capture(hwnd, FOREGROUND_DEBOUNCE_MS);
            }
        }
        EVENT_SYSTEM_MINIMIZESTART => {
            let style = current_style();
            if style == Style::Off {
                return;
            }
            let snap = {
                let mut s = shared().lock().unwrap_or_else(|p| p.into_inner());
                let recent_prep = s.prepared.get(&raw).is_some_and(|t| t.elapsed() < Duration::from_millis(PREPARED_DEDUP_MS));
                if recent_prep {
                    s.prepared.remove(&raw);
                    None
                } else {
                    let out = s.cache.get(raw);
                    s.cache.mark_minimized(raw, true);
                    out
                }
            };
            if let Some(snap) = snap {
                dispatch_flight(raw, style, current_edge(), Direction::Minimize, snap, None, None);
            }
        }
        EVENT_SYSTEM_MINIMIZEEND => {
            let mut s = shared().lock().unwrap_or_else(|p| p.into_inner());
            s.cache.mark_minimized(raw, false);
            drop(s);
            if capture::is_eligible_window(hwnd) {
                schedule_debounced_capture(hwnd, 80);
            }
        }
        EVENT_OBJECT_DESTROY => {
            let tx = {
                let mut s = shared().lock().unwrap_or_else(|p| p.into_inner());
                s.cache.remove(raw);
                s.prepared.remove(&raw);
                s.runtime.as_ref().map(|r| r.render_tx.clone())
            };
            if let Some(tx) = tx {
                tx.send(render::RenderCmd::DropPreload(raw));
            }
        }
        _ => {}
    }
}

unsafe extern "system" fn watcher_wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_INPUT => {
            let mut size = 0u32;
            let hdr_size = size_of::<RAWINPUTHEADER>() as u32;
            if unsafe { GetRawInputData(HRAWINPUT(lp.0 as *mut _), RID_INPUT, None, &mut size, hdr_size) } == 0 && size > 0 {
                let mut buf = vec![0u8; size as usize];
                if unsafe { GetRawInputData(HRAWINPUT(lp.0 as *mut _), RID_INPUT, Some(buf.as_mut_ptr() as *mut c_void), &mut size, hdr_size) }
                    != u32::MAX
                    && buf.len() >= size_of::<RAWINPUT>()
                {
                    let raw = unsafe { &*(buf.as_ptr() as *const RAWINPUT) };
                    if raw.header.dwType == RIM_TYPEMOUSE.0 {
                        let btn = unsafe { raw.data.mouse.Anonymous.Anonymous.usButtonFlags };
                        if (btn & RI_MOUSE_LEFT_BUTTON_DOWN as u16) != 0 {
                            let mut pt = POINT::default();
                            if unsafe { GetCursorPos(&mut pt) }.is_ok() {
                                let under = unsafe { WindowFromPoint(pt) };
                                let root = if !under.0.is_null() { unsafe { GetAncestor(under, GA_ROOT) } } else { HWND::default() };
                                let target = if !root.0.is_null() { root } else { unsafe { GetForegroundWindow() } };
                                if let Some(ext) = capture::window_ext_rect(target) {
                                    let dpi = unsafe { GetDpiForWindow(target) };
                                    let scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
                                    if is_titlebar_hit((pt.x, pt.y), RectF::from_i32(ext), scale) && capture::is_eligible_window(target) {
                                        send_capture(target);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        WM_TIMER => {
            if wp.0 == TIMER_DEBOUNCE_ID {
                let pending = WATCHER_CTX.with(|c| {
                    let mut b = c.borrow_mut();
                    b.as_mut().and_then(|ctx| {
                        unsafe { let _ = KillTimer(Some(ctx.hwnd), TIMER_DEBOUNCE_ID); }
                        ctx.pending_fg.take()
                    })
                });
                if let Some(h) = pending {
                    send_capture(HWND(h as *mut _));
                }
            } else if wp.0 == TIMER_REFRESH_ID {
                let fg = unsafe { GetForegroundWindow() };
                if !fg.0.is_null() {
                    let stale = {
                        let s = shared().lock().unwrap_or_else(|p| p.into_inner());
                        s.cache.age_of(fg.0 as isize).is_none_or(|a| a > Duration::from_millis(SNAPSHOT_STALE_MS))
                    };
                    if stale && capture::is_eligible_window(fg) {
                        send_capture(fg);
                    }
                }
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

fn register_raw_mouse(hwnd: HWND, on: bool) {
    let dev = RAWINPUTDEVICE {
        usUsagePage: 0x01,
        usUsage: 0x02,
        dwFlags: if on { RIDEV_INPUTSINK } else { RIDEV_REMOVE },
        hwndTarget: if on { hwnd } else { HWND::default() },
    };
    unsafe {
        let _ = RegisterRawInputDevices(&[dev], size_of::<RAWINPUTDEVICE>() as u32);
    }
}

fn run_watcher(cap_tx: Sender<CapReq>, tid_tx: Sender<Result<u32, String>>) {
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let Ok(hinst) = (unsafe { GetModuleHandleW(None) }) else {
        let _ = tid_tx.send(Err("GetModuleHandleW failed".into()));
        return;
    };
    let cls = w!("RustyfilesMinAnimWatch");
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(watcher_wndproc),
        hInstance: hinst.into(),
        lpszClassName: cls,
        ..Default::default()
    };
    unsafe { RegisterClassExW(&wc) };
    let hwnd = match unsafe { CreateWindowExW(Default::default(), cls, w!(""), Default::default(), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(hinst.into()), None) } {
        Ok(h) => h,
        Err(e) => {
            let _ = tid_tx.send(Err(format!("CreateWindowExW: {e}")));
            return;
        }
    };
    WATCHER_CTX.with(|c| {
        *c.borrow_mut() = Some(WatcherCtx { hwnd, cap_tx, pending_fg: None });
    });

    register_raw_mouse(hwnd, true);
    let hooks = unsafe {
        [
            SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(win_event_proc), 0, 0, WINEVENT_OUTOFCONTEXT),
            SetWinEventHook(EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND, None, Some(win_event_proc), 0, 0, WINEVENT_OUTOFCONTEXT),
            SetWinEventHook(EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND, None, Some(win_event_proc), 0, 0, WINEVENT_OUTOFCONTEXT),
            SetWinEventHook(EVENT_OBJECT_DESTROY, EVENT_OBJECT_DESTROY, None, Some(win_event_proc), 0, 0, WINEVENT_OUTOFCONTEXT),
        ]
    };
    unsafe {
        let _ = SetTimer(Some(hwnd), TIMER_REFRESH_ID, REFRESH_INTERVAL_MS, None);
    }

    // Seed initial snapshot of the current foreground window immediately.
    let fg = unsafe { GetForegroundWindow() };
    if capture::is_eligible_window(fg) {
        send_capture(fg);
    }

    let _ = tid_tx.send(Ok(unsafe { windows::Win32::System::Threading::GetCurrentThreadId() }));

    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = KillTimer(Some(hwnd), TIMER_REFRESH_ID);
        let _ = KillTimer(Some(hwnd), TIMER_DEBOUNCE_ID);
        for h in hooks {
            if !h.is_invalid() {
                let _ = UnhookWinEvent(h);
            }
        }
        register_raw_mouse(hwnd, false);
        let _ = DestroyWindow(hwnd);
    }
    WATCHER_CTX.with(|c| {
        *c.borrow_mut() = None;
    });
}
