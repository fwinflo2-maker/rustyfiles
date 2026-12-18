//! The usage widget: a small window on the desktop that shows how much of a Claude or Codex plan's limits is left. It runs in a helper
//! process of its own, `rustyfiles.exe --usage-widget`, which rf-app's `usage_widget` starts, feeds and watches, as it does for the
//! pointer's motion blur (`cursor_blur.rs`): a crash or a hang here takes only the widget away, never the Dock or a file window.
//!
//! LITTLE MEMORY. No GPUI and no Direct2D / Direct3D (loading D3D alone holds tens of MB): one layered window, painted here in plain
//! Rust and GDI text into bitmaps that live only while it is painted. Between two paints the process holds the window, a few numbers
//! and two sleeping threads. The one exception is the HyperGlass background, which needs the glass engine and so a graphics device; it
//! is a choice, not the default, and leaving it ends the process that loaded the engine (rf-app's side).
//!
//! IDLE IS NEARLY FREE. It wakes once a minute to look at the files' dates (`rf_core::usage::Reader`) and when another window comes to
//! the front, and paints only when something it shows changed.
//!
//! WHERE IT STANDS: on the desktop, under every program: directly above Explorer's desktop or above rustyfiles' own (the marked cover
//! windows). Show Desktop raises the desktop over everything, so after each change of the foreground window it looks whether it is
//! still in its place ([`insert_after`]). It never takes the focus. It is dragged with the mouse and remembers where it was put; a
//! double click opens its settings.
//!
//! The pure parts (layout, painting, place in the z-order) are at the top and tested; the Win32 parts below them.

use rf_core::usage::{Background, Limits, Params, Style, Usage, Which, Window};

/// The helper's argument: `rustyfiles.exe --usage-widget`.
pub const ARG: &str = "--usage-widget";

// ---------------------------------------------------------------- layout

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Align {
    Left,
    Centre,
    Right,
}

/// One thing to draw; lengths in logical px.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Text { x: f32, y: f32, w: f32, h: f32, size: f32, bold: bool, dim: bool, align: Align, text: String },
    /// `share`: how much of it is full, 0 to 1; `None` while nothing is known.
    Bar { x: f32, y: f32, w: f32, h: f32, share: Option<f32> },
    Ring { cx: f32, cy: f32, r: f32, share: Option<f32> },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub w: f32,
    pub h: f32,
    pub items: Vec<Item>,
}

const PAD: f32 = 14.0;
const GAP: f32 = 10.0;
const NAME_H: f32 = 20.0;
/// The corner radius of the background.
pub const RADIUS: f32 = 16.0;
/// Half the width of a ring's line where the limit is not used up, and where it is.
const RING_HALF: f32 = 3.5;
const RING_THIN: f32 = 0.6;

/// One limit's cell: its size, and whether a service's cells stand under each other.
fn cell(style: Style) -> (f32, f32, bool) {
    match style {
        Style::RingPercent | Style::Ring => (64.0, 78.0, false),
        Style::Percent => (64.0, 42.0, false),
        Style::BarPercent => (168.0, 20.0, true),
        Style::Bar => (130.0, 20.0, true),
    }
}

/// The share that is drawn: what is left, or what is used.
fn share_of(w: Option<Window>, show_used: bool, now: i64) -> Option<f32> {
    w.map(|w| {
        let used = w.used_at(now) / 100.0;
        if show_used { used } else { 1.0 - used }
    })
}

/// What the widget shows: a service under the other, its limits beside each other (rings, numbers) or under each other (bars).
pub fn layout(p: &Params, usage: &Usage, now: i64) -> Layout {
    let (cw, ch, stacked) = cell(p.style);
    let mut services: Vec<(&str, Limits)> = Vec::with_capacity(2);
    if p.source.claude() {
        services.push(("Claude", usage.claude));
    }
    if p.source.codex() {
        services.push(("Codex", usage.codex));
    }
    let mut out = Layout::default();
    let mut y = PAD;
    for (i, (name, limits)) in services.into_iter().enumerate() {
        if i > 0 {
            y += GAP;
        }
        // (a limit nothing is known about keeps its place under its usual name)
        let mut cells: Vec<(Option<Window>, String)> = Vec::with_capacity(2);
        if p.which != Which::Weekly {
            cells.push((limits.short, limits.short.map_or("5h".into(), |w| w.label())));
        }
        if p.which != Which::Short {
            cells.push((limits.weekly, limits.weekly.map_or("7d".into(), |w| w.label())));
        }
        let n = cells.len() as f32;
        let (w, h) = if stacked { (cw, ch * n) } else { (cw * n + GAP * (n - 1.0), ch) };
        let align = if stacked { Align::Left } else { Align::Centre };
        out.items.push(Item::Text { x: PAD, y, w, h: 16.0, size: 12.0, bold: true, dim: false, align, text: name.into() });
        y += NAME_H;
        for (i, (window, label)) in cells.into_iter().enumerate() {
            let i = i as f32;
            let (cx, cy) = if stacked { (PAD, y + ch * i) } else { (PAD + (cw + GAP) * i, y) };
            let share = share_of(window, p.show_used, now);
            let percent = share.map_or("–".to_string(), |s| format!("{}%", (s * 100.0).round() as u32));
            let number = |x: f32, y: f32, w: f32, h: f32, size: f32, align: Align| Item::Text { x, y, w, h, size, bold: true, dim: false, align, text: percent.clone() };
            let caption = |x: f32, y: f32, w: f32, align: Align| Item::Text { x, y, w, h: 16.0, size: 11.0, bold: false, dim: true, align, text: label.clone() };
            match p.style {
                Style::RingPercent | Style::Ring => {
                    out.items.push(Item::Ring { cx: cx + cw / 2.0, cy: cy + 30.0, r: 26.0, share });
                    if p.style == Style::RingPercent {
                        out.items.push(number(cx, cy + 20.0, cw, 20.0, 14.0, Align::Centre));
                    }
                    out.items.push(caption(cx, cy + 62.0, cw, Align::Centre));
                }
                Style::Percent => {
                    out.items.push(number(cx, cy, cw, 26.0, 21.0, Align::Centre));
                    out.items.push(caption(cx, cy + 26.0, cw, Align::Centre));
                }
                Style::BarPercent | Style::Bar => {
                    let room = if p.style == Style::BarPercent { 38.0 } else { 0.0 };
                    out.items.push(caption(cx, cy + 2.0, 24.0, Align::Left));
                    out.items.push(Item::Bar { x: cx + 26.0, y: cy + 7.0, w: cw - 26.0 - room, h: 6.0, share });
                    if room > 0.0 {
                        out.items.push(number(cx + cw - room, cy + 1.0, room, 18.0, 12.0, Align::Right));
                    }
                }
            }
        }
        y += h;
        out.w = out.w.max(w + 2.0 * PAD);
    }
    out.h = y + PAD;
    out
}

// ---------------------------------------------------------------- painting

/// The colours of one paint, 0xRRGGBB.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colours {
    pub accent: u32,
    pub text: u32,
    /// The background and its opacity, 0 to 1.
    pub back: (u32, f32),
    /// A dark edge under the text: there is no background that the text could be read on.
    pub shadow: bool,
}

/// Whether light text belongs on a colour (the eye's weights).
fn is_dark(c: u32) -> bool {
    let ch = |s: u32| ((c >> s) & 0xFF) as f32;
    0.299 * ch(16) + 0.587 * ch(8) + 0.114 * ch(0) < 140.0
}

pub fn colours(p: &Params, dark: bool, system_accent: u32) -> Colours {
    /// A window drawn with a per-pixel alpha lets the mouse through where it is fully clear: the least there is keeps it draggable.
    const TOUCH: f32 = 1.0 / 255.0;
    let plain = p.background_color.unwrap_or(if dark { 0x202020 } else { 0xF3F3F3 });
    let (back, on_dark) = match p.background {
        Background::Solid => ((plain, 1.0), is_dark(plain)),
        Background::Tint => ((plain, 0.72), is_dark(plain)),
        // (the glass has the theme's tone of its own; a colour the user chose lies thinly over it)
        Background::Glass => match p.background_color {
            Some(c) => ((c, 0.35), is_dark(c)),
            None => ((0, TOUCH), dark),
        },
        Background::None => ((0, TOUCH), true),
    };
    let text = if on_dark { 0xFFFFFF } else { 0x1A1A1A };
    Colours { accent: p.accent.unwrap_or(system_accent), text, back, shadow: p.background == Background::None }
}

/// Premultiplied ARGB pixels, top row first.
pub struct Canvas<'a> {
    pub px: &'a mut [u32],
    pub w: usize,
    pub h: usize,
}

impl Canvas<'_> {
    fn blend(&mut self, i: usize, colour: u32, alpha: f32) {
        if alpha <= 0.0 {
            return;
        }
        let a = alpha.min(1.0);
        let d = self.px[i];
        let ch = |shift: u32, top: f32| ((top * a + ((d >> shift) & 0xFF) as f32 * (1.0 - a)).round() as u32).min(255) << shift;
        let c = |shift: u32| ((colour >> shift) & 0xFF) as f32;
        self.px[i] = ch(24, 255.0) | ch(16, c(16)) | ch(8, c(8)) | ch(0, c(0));
    }

    /// Calls `f` for the pixels of a box (device px), cut to the canvas, with each one's index and centre.
    fn each(&mut self, [x0, y0, x1, y1]: [f32; 4], mut f: impl FnMut(&mut Self, usize, f32, f32)) {
        let cut = |v: f32, max: usize| v.clamp(0.0, max as f32) as usize;
        let (xs, ys) = (cut(x0.floor(), self.w)..cut(x1.ceil(), self.w), cut(y0.floor(), self.h)..cut(y1.ceil(), self.h));
        for y in ys {
            for x in xs.clone() {
                let i = y * self.w + x;
                f(self, i, x as f32 + 0.5, y as f32 + 0.5);
            }
        }
    }

    /// A rectangle (x, y, w, h) with round corners, its edge smoothed.
    fn round_rect(&mut self, [x, y, w, h]: [f32; 4], r: f32, colour: u32, alpha: f32) {
        let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
        let (mx, my) = (x + w / 2.0, y + h / 2.0);
        self.each([x, y, x + w, y + h], |c, i, px, py| {
            let (dx, dy) = ((px - mx).abs() - (w / 2.0 - r), (py - my).abs() - (h / 2.0 - r));
            let outside = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r;
            c.blend(i, colour, alpha * (0.5 - outside).clamp(0.0, 1.0));
        });
    }

    /// The ring: its line is thin where the share is gone, and swells to its full width where the share begins ([`fullness`]).
    fn ring(&mut self, (cx, cy): (f32, f32), r: f32, scale: f32, share: f32, show_used: bool, colours: &Colours) {
        let out = r + RING_HALF * scale + 1.0;
        self.each([cx - out, cy - out, cx + out, cy + out], |c, i, px, py| {
            let (dx, dy) = (px - cx, py - cy);
            let off = (dx.hypot(dy) - r).abs();
            if off > RING_HALF * scale + 1.0 {
                return;
            }
            let turn = (dx.atan2(-dy) / std::f32::consts::TAU).rem_euclid(1.0);
            let full = fullness(turn, share, show_used);
            let half = (RING_THIN + (RING_HALF - RING_THIN) * full) * scale;
            let (colour, alpha) = if full > 0.0 { (colours.accent, 1.0) } else { (colours.text, 0.35) };
            c.blend(i, colour, alpha * (half + 0.5 - off).clamp(0.0, 1.0));
        });
    }
}

/// How much of its full width a ring's line has at `turn` (0 to 1, clockwise from the top). What is left goes away clockwise from the
/// top, what is used grows the same way: either way the moving end is where the hand of a clock would be.
pub fn fullness(turn: f32, share: f32, show_used: bool) -> f32 {
    /// The part of the circle over which the line swells.
    const SWELL: f32 = 0.10;
    if share >= 1.0 {
        return 1.0;
    }
    let turn = if show_used { turn } else { 1.0 - turn };
    let t = ((share - turn) / SWELL).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Everything but the text.
pub fn paint_shapes(c: &mut Canvas, l: &Layout, scale: f32, show_used: bool, colours: &Colours) {
    let all = [0.0, 0.0, c.w as f32, c.h as f32];
    c.round_rect(all, RADIUS * scale, colours.back.0, colours.back.1);
    for item in &l.items {
        match item {
            Item::Text { .. } => {}
            Item::Bar { x, y, w, h, share } => {
                let (x, y, w, h) = (x * scale, y * scale, w * scale, h * scale);
                c.round_rect([x, y, w, h], h / 2.0, colours.text, 0.22);
                if let Some(s) = share.filter(|s| *s > 0.0) {
                    // (never shorter than it is high: a sliver would not be seen as a bar)
                    c.round_rect([x, y, (w * s).max(h), h], h / 2.0, colours.accent, 1.0);
                }
            }
            Item::Ring { cx, cy, r, share } => c.ring((cx * scale, cy * scale), r * scale, scale, share.unwrap_or(0.0), show_used, colours),
        }
    }
}

/// Lays the text over the picture: `mask` is the text in white (grey for dim text) on black, as GDI draws it; GDI writes no alpha.
pub fn lay_text(c: &mut Canvas, mask: &[u32], colours: &Colours, scale: f32) {
    let cover = |i: usize| (mask[i] & 0xFF) as f32 / 255.0;
    if colours.shadow {
        let d = scale.round().max(1.0) as usize;
        for y in d..c.h {
            for x in d..c.w {
                let i = y * c.w + x;
                c.blend(i, 0, 0.7 * cover(i - d * c.w - d));
            }
        }
    }
    for i in 0..c.px.len().min(mask.len()) {
        c.blend(i, colours.text, cover(i));
    }
}

// ---------------------------------------------------------------- place in the z-order

/// Where a window of ours goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// It is there already.
    Kept,
    /// Directly under this window.
    Under(isize),
    /// Nothing is above the desktop: on top.
    Top,
}

/// Where the widget goes so that it stands directly above the desktop: `order` is the z-order from the top, `desktop` the windows that
/// are the desktop (Explorer's, and one of rustyfiles' per monitor), `mine` the widget's windows from the top.
pub fn insert_after(order: &[isize], desktop: &[isize], mine: &[isize]) -> Place {
    let Some(at) = order.iter().position(|h| desktop.contains(h)) else { return Place::Kept };
    let above = &order[..at];
    if above.ends_with(mine) {
        return Place::Kept;
    }
    above.iter().rev().find(|h| !mine.contains(h)).map_or(Place::Top, |h| Place::Under(*h))
}

/// The top left corner that keeps a window of `size` inside `area` (left, top, right, bottom).
pub fn keep_inside((x, y): (i32, i32), size: (i32, i32), area: [i32; 4]) -> (i32, i32) {
    (x.min(area[2] - size.0).max(area[0]), y.min(area[3] - size.1).max(area[1]))
}

#[cfg(windows)]
pub use win::helper_main;

#[cfg(windows)]
mod win {
    use std::io::BufRead;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicIsize, Ordering};

    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        AC_SRC_ALPHA, AC_SRC_OVER, ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CLIP_DEFAULT_PRECIS, CreateCompatibleDC, CreateDIBSection,
        CreateFontW, DEFAULT_CHARSET, DIB_RGB_COLORS, DT_CENTER, DT_LEFT, DT_NOCLIP, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject, DrawTextW,
        GdiFlush, GetMonitorInfoW, HBITMAP, HDC, HGDIOBJ, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect, OUT_DEFAULT_PRECIS, SelectObject, SetBkMode, SetTextColor,
        TRANSPARENT,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
    use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, EVENT_SYSTEM_FOREGROUND, GWL_EXSTYLE, GetMessageW, GetShellWindow, GetWindowLongPtrW, GetWindowRect, HTCAPTION,
        HWND_BOTTOM, HWND_TOP, IDC_ARROW, KillTimer, LoadCursorW, MA_NOACTIVATE, MSG, PostMessageW, RegisterClassExW, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE,
        SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SetTimer, SetWindowPos, ShowWindow, ULW_ALPHA, UpdateLayeredWindow, WINDOW_EX_STYLE, WINEVENT_OUTOFCONTEXT,
        WINEVENT_SKIPOWNPROCESS, WM_APP, WM_CLOSE, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_EXITSIZEMOVE, WM_MOUSEACTIVATE, WM_MOVE, WM_NCHITTEST, WM_NCLBUTTONDBLCLK,
        WM_SETTINGCHANGE, WM_TIMER, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    };
    use windows::core::w;

    use rf_core::usage::Reader;

    use super::*;

    /// The settings the input thread read last.
    static PARAMS: Mutex<Option<Params>> = Mutex::new(None);
    /// The widget's window, and the one under it that carries the glass (0: none). The window procedure and the event hook reach them here.
    static WIDGET: AtomicIsize = AtomicIsize::new(0);
    static GLASS: AtomicIsize = AtomicIsize::new(0);

    /// Something it shows may have changed (settings, theme, scale, screens).
    const APP_LOOK: u32 = WM_APP + 1;
    /// It was dragged to another place.
    const APP_MOVED: u32 = WM_APP + 2;
    /// The foreground window changed: is it still directly above the desktop?
    const APP_PLACE: u32 = WM_APP + 3;

    const TIMER_READ: usize = 1;
    const TIMER_PLACE: usize = 2;
    /// How often the files' dates are looked at.
    const READ_MS: u32 = 60_000;
    /// Show Desktop raises the desktop a moment after the foreground changed: a second look.
    const PLACE_MS: u32 = 300;
    /// How far from the screen's corner it stands until it is dragged somewhere, px.
    const MARGIN: i32 = 24;

    fn hwnd_of(h: isize) -> HWND {
        HWND(h as *mut _)
    }

    fn post(msg: u32) {
        let h = WIDGET.load(Ordering::Relaxed);
        if h != 0 {
            unsafe {
                let _ = PostMessageW(Some(hwnd_of(h)), msg, WPARAM(0), LPARAM(0));
            }
        }
    }

    /// Runs the helper; the exit code of the process. `data`: rustyfiles' folder for data that can be rebuilt, where the widget's place
    /// is kept; `claude_file`: what the status line command keeps. Ends when its input closes (the parent is gone or the switch went off).
    pub fn helper_main(data: PathBuf, claude_file: PathBuf) -> i32 {
        // (when the exe's manifest says so already this fails, which is fine)
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        let mut first = String::new();
        if std::io::stdin().lock().read_line(&mut first).unwrap_or(0) == 0 {
            return 0;
        }
        let params = Params::parse(&first).unwrap_or_default();
        *PARAMS.lock().unwrap_or_else(|e| e.into_inner()) = Some(params);
        let Some(mut widget) = Widget::new(params, data, claude_file) else { return 2 };
        let reader = std::thread::Builder::new().name("rf-usage-in".into()).stack_size(128 * 1024).spawn(|| {
            let mut lock = std::io::stdin().lock();
            let mut line = String::new();
            loop {
                line.clear();
                match lock.read_line(&mut line) {
                    Ok(0) | Err(_) => std::process::exit(0),
                    Ok(_) => {
                        if let Some(p) = Params::parse(&line) {
                            *PARAMS.lock().unwrap_or_else(|e| e.into_inner()) = Some(p);
                            post(APP_LOOK);
                        }
                    }
                }
            }
        });
        if reader.is_err() {
            return 1;
        }
        widget.run()
    }

    /// What the last paint showed: the same again is not painted.
    #[derive(PartialEq)]
    struct Shown {
        layout: Layout,
        colours: Colours,
        show_used: bool,
        scale: f32,
        /// The glass' look and whether it is dark; `None`: no glass.
        glass: Option<([u8; 4], bool)>,
    }

    struct Widget {
        win: HWND,
        reader: Reader,
        usage: Usage,
        params: Params,
        shown: Option<Shown>,
        size: (i32, i32),
        place_file: PathBuf,
    }

    impl Widget {
        fn new(params: Params, data: PathBuf, claude_file: PathBuf) -> Option<Widget> {
            unsafe {
                let hinst = GetModuleHandleW(None).ok()?;
                let class = w!("rustyfiles.UsageWidget");
                let wc = WNDCLASSEXW {
                    cbSize: size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(window_proc),
                    hInstance: hinst.into(),
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    lpszClassName: class,
                    ..Default::default()
                };
                RegisterClassExW(&wc);
                // no taskbar button, not in Alt+Tab, never the focus
                let ex = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
                let make = |ex: WINDOW_EX_STYLE| CreateWindowExW(ex, class, w!(""), WS_POPUP, 0, 0, 1, 1, None, None, Some(hinst.into()), None).ok();
                let win = make(ex | WS_EX_LAYERED)?;
                WIDGET.store(win.0 as isize, Ordering::Relaxed);
                if params.background == Background::Glass
                    && let Some(g) = make(ex | WS_EX_NOREDIRECTIONBITMAP | WS_EX_TRANSPARENT)
                {
                    GLASS.store(g.0 as isize, Ordering::Relaxed);
                }
                // (out of context: the events come through this thread's message loop; the hook ends with the process)
                let _ = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(on_foreground), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
                SetTimer(Some(win), TIMER_READ, READ_MS, None);
                let reader = Reader::new(codex_sessions(), claude_file);
                Some(Widget { win, reader, usage: Usage::default(), params, shown: None, size: (1, 1), place_file: data.join("usage-widget-place.txt") })
            }
        }

        fn run(&mut self) -> i32 {
            // The window goes to its monitor before the first paint, which needs that monitor's scale.
            let kept = read_place(&self.place_file);
            let at = kept.unwrap_or_else(|| {
                let area = work_area((0, 0), (1, 1));
                (area[2] - MARGIN, area[1] + MARGIN)
            });
            self.move_to(keep_inside(at, (1, 1), work_area(at, (1, 1))));
            self.refresh();
            if kept.is_none() {
                // never placed: the top right corner, as far from the desktop's first icons as it gets
                self.move_to((at.0 - self.size.0, at.1));
            }
            self.keep_on_screen();
            let glass = GLASS.load(Ordering::Relaxed);
            unsafe {
                for h in [glass, self.win.0 as isize].into_iter().filter(|h| *h != 0) {
                    let _ = ShowWindow(hwnd_of(h), SW_SHOWNOACTIVATE);
                }
            }
            if glass != 0 {
                rf_glass::shown(glass);
            }
            self.place();
            loop {
                let mut msg = MSG::default();
                if unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 <= 0 {
                    return 0;
                }
                if msg.hwnd != self.win {
                    unsafe { DispatchMessageW(&msg) };
                    continue;
                }
                match (msg.message, msg.wParam.0) {
                    (WM_TIMER, TIMER_READ) => self.refresh(),
                    (WM_TIMER, TIMER_PLACE) => {
                        unsafe {
                            let _ = KillTimer(Some(self.win), TIMER_PLACE);
                        }
                        self.place();
                    }
                    (APP_PLACE, _) => {
                        self.place();
                        unsafe { SetTimer(Some(self.win), TIMER_PLACE, PLACE_MS, None) };
                    }
                    (APP_LOOK, _) => {
                        self.refresh();
                        self.keep_on_screen();
                    }
                    (APP_MOVED, _) => {
                        // (settings that came during the drag went to the system's own loop, which drops them: taken up here)
                        self.refresh();
                        self.keep_on_screen();
                        self.place();
                        let r = self.rect();
                        if let Some(dir) = self.place_file.parent() {
                            let _ = std::fs::create_dir_all(dir);
                        }
                        let _ = std::fs::write(&self.place_file, format!("{} {}", r.left, r.top));
                    }
                    _ => unsafe {
                        DispatchMessageW(&msg);
                    },
                }
            }
        }

        fn rect(&self) -> RECT {
            let mut r = RECT::default();
            unsafe {
                let _ = GetWindowRect(self.win, &mut r);
            }
            r
        }

        /// (The glass follows in the window procedure.)
        fn move_to(&self, (x, y): (i32, i32)) {
            unsafe {
                let _ = SetWindowPos(self.win, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            }
        }

        /// A screen that went away or changed its size must not take the widget with it.
        fn keep_on_screen(&self) {
            let r = self.rect();
            let at = (r.left, r.top);
            let to = keep_inside(at, self.size, work_area(at, self.size));
            if to != at {
                self.move_to(to);
            }
        }

        /// Takes the newest settings, reads the files that changed, and paints if any of it shows.
        fn refresh(&mut self) {
            if let Some(p) = *PARAMS.lock().unwrap_or_else(|e| e.into_inner()) {
                self.params = p;
            }
            self.usage = self.reader.read(self.params.source);
            self.paint();
        }

        fn paint(&mut self) {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
            let dark = crate::accent::apps_use_dark();
            let scale = unsafe { GetDpiForWindow(self.win) }.max(96) as f32 / 96.0 * f32::from(self.params.size.clamp(50, 200)) / 100.0;
            let mut params = self.params;
            let glass = GLASS.load(Ordering::Relaxed);
            // no glass on this PC (an old Windows, no capture): the see-through colour instead of nothing behind the numbers
            if params.background == Background::Glass && (glass == 0 || matches!(rf_glass::state(glass), rf_glass::GlassState::Failed(_))) {
                params.background = Background::Tint;
            }
            let show = Shown {
                layout: layout(&params, &self.usage, now),
                colours: colours(&params, dark, crate::accent::color()),
                show_used: params.show_used,
                scale,
                glass: (params.background == Background::Glass).then_some((params.look, dark)),
            };
            if self.shown.as_ref() == Some(&show) {
                return;
            }
            let size = ((show.layout.w * scale).ceil() as i32, (show.layout.h * scale).ceil() as i32);
            if !draw(self.win, size, &show) {
                return;
            }
            self.size = size;
            if let Some((look, dark)) = show.glass {
                unsafe {
                    let _ = SetWindowPos(hwnd_of(glass), None, 0, 0, size.0, size.1, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
                }
                let [frost, tint, refraction, saturation] = look.map(f32::from);
                rf_glass::set_look(rf_glass::LookParams { frost, tint, refraction, saturation });
                // (the numbers stand above the glass in a window of their own: they must not be bent into it)
                rf_glass::exclude_from_capture(self.win.0 as isize, true);
                rf_glass::attach_with(glass, rf_glass::GlassOptions { radius_px: Some(RADIUS * scale), cut_corners: true, ..rf_glass::GlassOptions::window(dark) });
            }
            self.shown = Some(show);
        }

        /// Puts the widget, and the glass under it, directly above the desktop if it is not there.
        fn place(&self) {
            let order = crate::desktop::cover::visible_order();
            let mut desktop: Vec<isize> = order.iter().copied().filter(|h| crate::desktop::cover::is_marked_cover(*h)).collect();
            let shell = unsafe { GetShellWindow() };
            if !shell.0.is_null() {
                desktop.push(crate::desktop::wallhost::explorer_desktop_anchor(shell.0 as isize));
            }
            let mine: Vec<isize> = [self.win.0 as isize, GLASS.load(Ordering::Relaxed)].into_iter().filter(|h| *h != 0).collect();
            let mut after = if desktop.is_empty() {
                HWND_BOTTOM
            } else {
                match insert_after(&order, &desktop, &mine) {
                    Place::Kept => return,
                    // (under a window that is always on top it would become one itself)
                    Place::Under(h) if unsafe { GetWindowLongPtrW(hwnd_of(h), GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST.0 == 0 => hwnd_of(h),
                    _ => HWND_TOP,
                }
            };
            for h in mine {
                unsafe {
                    let _ = SetWindowPos(hwnd_of(h), Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
                }
                after = hwnd_of(h);
            }
        }
    }

    /// Codex's session files: in `CODEX_HOME` when it is set, as Codex itself does.
    fn codex_sessions() -> PathBuf {
        let home = std::env::var_os("CODEX_HOME").filter(|d| !d.is_empty()).map(PathBuf::from);
        home.unwrap_or_else(|| PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join(".codex")).join("sessions")
    }

    fn read_place(file: &Path) -> Option<(i32, i32)> {
        let text = std::fs::read_to_string(file).ok()?;
        let mut n = text.split_whitespace().map(str::parse::<i32>);
        Some((n.next()?.ok()?, n.next()?.ok()?))
    }

    /// The work area (left, top, right, bottom) of the monitor nearest to a window.
    fn work_area((x, y): (i32, i32), (w, h): (i32, i32)) -> [i32; 4] {
        let r = RECT { left: x, top: y, right: x + w, bottom: y + h };
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        unsafe {
            let _ = GetMonitorInfoW(MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST), &mut mi);
        }
        [mi.rcWork.left, mi.rcWork.top, mi.rcWork.right, mi.rcWork.bottom]
    }

    /// A 32-bit bitmap in a device context of its own; both are given back when it goes.
    struct Bitmap {
        dc: HDC,
        bmp: HBITMAP,
        old: HGDIOBJ,
        bits: *mut u32,
        len: usize,
    }

    impl Bitmap {
        fn new((w, h): (i32, i32)) -> Option<Bitmap> {
            if w <= 0 || h <= 0 {
                return None;
            }
            unsafe {
                let dc = CreateCompatibleDC(None);
                if dc.is_invalid() {
                    return None;
                }
                let bmi = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: w,
                        biHeight: -h,
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
                match CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
                    Ok(bmp) if !bits.is_null() => Some(Bitmap { dc, bmp, old: SelectObject(dc, HGDIOBJ(bmp.0)), bits: bits.cast(), len: w as usize * h as usize }),
                    _ => {
                        let _ = DeleteDC(dc);
                        None
                    }
                }
            }
        }

        fn pixels(&mut self) -> &mut [u32] {
            // SAFETY: the section's own memory, `len` pixels, alive as long as the bitmap; GDI has finished with it (GdiFlush)
            unsafe {
                let _ = GdiFlush();
                std::slice::from_raw_parts_mut(self.bits, self.len)
            }
        }
    }

    impl Drop for Bitmap {
        fn drop(&mut self) {
            unsafe {
                SelectObject(self.dc, self.old);
                let _ = DeleteObject(HGDIOBJ(self.bmp.0));
                let _ = DeleteDC(self.dc);
            }
        }
    }

    /// Paints the widget and hands the picture to the window, which keeps it: both bitmaps go away here.
    fn draw(win: HWND, size: (i32, i32), show: &Shown) -> bool {
        let (Some(mut picture), Some(mut mask)) = (Bitmap::new(size), Bitmap::new(size)) else { return false };
        for item in &show.layout.items {
            draw_text(mask.dc, item, show.scale);
        }
        let mut canvas = Canvas { px: picture.pixels(), w: size.0 as usize, h: size.1 as usize };
        paint_shapes(&mut canvas, &show.layout, show.scale, show.show_used, &show.colours);
        lay_text(&mut canvas, mask.pixels(), &show.colours, show.scale);
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        let (sz, src) = (SIZE { cx: size.0, cy: size.1 }, POINT::default());
        unsafe { UpdateLayeredWindow(win, None, None, Some(&sz), Some(picture.dc), Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA) }.is_ok()
    }

    /// White text (grey when dim) on the black mask. Smoothed in greys, not ClearType: its colours mean nothing on a clear background.
    fn draw_text(dc: HDC, item: &Item, scale: f32) {
        let Item::Text { x, y, w, h, size, bold, dim, align, text } = item else { return };
        let px = |v: f32| (v * scale).round() as i32;
        let mut text: Vec<u16> = text.encode_utf16().collect();
        let mut r = RECT { left: px(*x), top: px(*y), right: px(x + w), bottom: px(y + h) };
        let side = match align {
            Align::Left => DT_LEFT,
            Align::Centre => DT_CENTER,
            Align::Right => DT_RIGHT,
        };
        let weight = if *bold { 600 } else { 400 };
        unsafe {
            let font = CreateFontW(-px(*size), 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, w!("Segoe UI"));
            let old = SelectObject(dc, HGDIOBJ(font.0));
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, COLORREF(if *dim { 0x00B0_B0B0 } else { 0x00FF_FFFF }));
            DrawTextW(dc, &mut text, &mut r, side | DT_VCENTER | DT_SINGLELINE | DT_NOCLIP | DT_NOPREFIX);
            SelectObject(dc, old);
            let _ = DeleteObject(HGDIOBJ(font.0));
        }
    }

    unsafe extern "system" fn on_foreground(_: HWINEVENTHOOK, _event: u32, _hwnd: HWND, _object: i32, _child: i32, _thread: u32, _time: u32) {
        post(APP_PLACE);
    }

    unsafe extern "system" fn window_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        if h.0 as isize != WIDGET.load(Ordering::Relaxed) {
            return unsafe { DefWindowProcW(h, m, w, l) };
        }
        match m {
            // the whole of it is a handle to drag it by
            WM_NCHITTEST => return LRESULT(HTCAPTION as isize),
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            // (the system would maximize it)
            WM_NCLBUTTONDBLCLK => {
                open_settings();
                return LRESULT(0);
            }
            // (the switch in Settings is what closes it)
            WM_CLOSE => return LRESULT(0),
            // the glass goes along, also during a drag, whose message loop is the system's
            WM_MOVE => {
                let g = GLASS.load(Ordering::Relaxed);
                let mut r = RECT::default();
                if g != 0 && unsafe { GetWindowRect(h, &mut r) }.is_ok() {
                    unsafe {
                        let _ = SetWindowPos(hwnd_of(g), None, r.left, r.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                    }
                }
            }
            WM_EXITSIZEMOVE => post(APP_MOVED),
            WM_SETTINGCHANGE | WM_DISPLAYCHANGE | WM_DPICHANGED => post(APP_LOOK),
            _ => {}
        }
        unsafe { DefWindowProcW(h, m, w, l) }
    }

    /// The widget's own page in Settings (a second launch hands the request to the running copy and ends).
    fn open_settings() {
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe).arg("--settings=shell/widgets").spawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use rf_core::usage::Source;

    use super::*;

    const STYLES: [Style; 5] = [Style::RingPercent, Style::Ring, Style::BarPercent, Style::Bar, Style::Percent];

    fn some_usage() -> Usage {
        let l = Limits { short: Some(Window { used: 25.0, resets_at: 100, minutes: 300 }), weekly: Some(Window { used: 60.0, resets_at: 100, minutes: 10080 }) };
        Usage { claude: l, codex: l }
    }

    fn texts(l: &Layout) -> Vec<&str> {
        l.items.iter().filter_map(|i| if let Item::Text { text, .. } = i { Some(text.as_str()) } else { None }).collect()
    }

    #[test]
    fn every_choice_stays_inside_the_widget() {
        for style in STYLES {
            for source in [Source::Both, Source::Claude, Source::Codex] {
                for which in [Which::Both, Which::Short, Which::Weekly] {
                    let l = layout(&Params { style, source, which, ..Params::default() }, &some_usage(), 0);
                    for i in &l.items {
                        let [x0, y0, x1, y1] = match i {
                            Item::Text { x, y, w, h, .. } | Item::Bar { x, y, w, h, .. } => [*x, *y, x + w, y + h],
                            Item::Ring { cx, cy, r, .. } => [cx - r - RING_HALF, cy - r - RING_HALF, cx + r + RING_HALF, cy + r + RING_HALF],
                        };
                        assert!(x0 >= 0.0 && y0 >= 0.0 && x1 <= l.w && y1 <= l.h, "{style:?} {source:?} {which:?}: {i:?} in {} x {}", l.w, l.h);
                    }
                }
            }
        }
    }

    #[test]
    fn it_shows_what_was_chosen() {
        let p = Params { source: Source::Codex, which: Which::Weekly, ..Params::default() };
        assert_eq!(texts(&layout(&p, &some_usage(), 0)), ["Codex", "40%", "7d"], "what is left");
        assert_eq!(texts(&layout(&Params { show_used: true, ..p }, &some_usage(), 0)), ["Codex", "60%", "7d"]);
        assert_eq!(texts(&layout(&p, &some_usage(), 100)), ["Codex", "100%", "7d"], "the window started again");
        assert_eq!(texts(&layout(&p, &Usage::default(), 0)), ["Codex", "–", "7d"], "nothing is known yet");
        assert_eq!(texts(&layout(&Params { style: Style::Bar, ..p }, &some_usage(), 0)), ["Codex", "7d"], "only a bar");
        assert_eq!(texts(&layout(&Params { style: Style::Ring, ..p }, &some_usage(), 0)), ["Codex", "7d"], "only a ring");
    }

    #[test]
    fn the_ring_gets_thin_clockwise_as_the_limit_is_used_up() {
        // 40 % left: gone from the top to 60 % of the way round, whole just before the top
        assert_eq!(fullness(0.01, 0.4, false), 0.0);
        assert_eq!(fullness(0.59, 0.4, false), 0.0);
        assert!((0.1..0.9).contains(&fullness(0.65, 0.4, false)), "it swells");
        assert_eq!(fullness(0.99, 0.4, false), 1.0);
        // 40 % used: whole from the top, gone after 40 %
        assert_eq!(fullness(0.01, 0.4, true), 1.0);
        assert_eq!(fullness(0.41, 0.4, true), 0.0);
        for turn in [0.0, 0.5, 0.999] {
            assert_eq!((fullness(turn, 1.0, false), fullness(turn, 0.0, false)), (1.0, 0.0));
        }
    }

    #[test]
    fn the_picture_is_premultiplied_and_round_at_the_corners() {
        let p = Params { background: Background::Tint, ..Params::default() };
        let l = layout(&p, &some_usage(), 0);
        let (w, h) = (l.w.ceil() as usize, l.h.ceil() as usize);
        let mut px = vec![0u32; w * h];
        paint_shapes(&mut Canvas { px: &mut px, w, h }, &l, 1.0, false, &colours(&p, true, 0x0078D4));
        assert_eq!(px[0], 0, "the corner is clear");
        for v in &px {
            let a = v >> 24;
            assert!([16, 8, 0].iter().all(|s| (v >> s) & 0xFF <= a), "{v:08x}");
        }
        // just left of the top of the first ring: the line is whole there
        let Some(Item::Ring { cx, cy, r, .. }) = l.items.iter().find(|i| matches!(i, Item::Ring { .. })) else { panic!("a ring") };
        assert_eq!(px[(cy - r) as usize * w + (cx - 2.0) as usize], 0xFF00_78D4);
    }

    #[test]
    fn the_text_can_be_read_on_the_background() {
        let on = |background, background_color, dark| colours(&Params { background, background_color, ..Params::default() }, dark, 0).text;
        assert_eq!(on(Background::Tint, None, true), 0xFFFFFF);
        assert_eq!(on(Background::Tint, None, false), 0x1A1A1A);
        assert_eq!(on(Background::Solid, Some(0xFFB900), true), 0x1A1A1A, "by the chosen colour, not by the theme");
        let none = colours(&Params { background: Background::None, ..Params::default() }, false, 0);
        assert!(none.shadow && none.back.1 > 0.0, "a shadow for the wallpaper, and still something to drag it by");
        assert_eq!(colours(&Params { accent: Some(0xE3008C), ..Params::default() }, true, 0x0078D4).accent, 0xE3008C);
    }

    #[test]
    fn it_stands_directly_above_the_desktop() {
        // 1, 2: programs; 8: rustyfiles' desktop over Explorer's, 9; 5, 6: the widget and its glass
        assert_eq!(insert_after(&[1, 2, 5, 6, 8, 9], &[8, 9], &[5, 6]), Place::Kept);
        assert_eq!(insert_after(&[5, 6, 1, 2, 9], &[9], &[5, 6]), Place::Under(2), "it came to the front");
        assert_eq!(insert_after(&[1, 9, 5, 2], &[9], &[5]), Place::Under(1), "the desktop was raised over it");
        assert_eq!(insert_after(&[9, 5, 1], &[9], &[5]), Place::Top, "Show Desktop");
        assert_eq!(insert_after(&[1, 6, 5, 9], &[9], &[5, 6]), Place::Under(1), "the glass is above the numbers");
        assert_eq!(insert_after(&[1, 5], &[], &[5]), Place::Kept);
    }

    #[test]
    fn it_stays_on_the_screen() {
        let area = [0, 0, 1920, 1040];
        assert_eq!(keep_inside((100, 100), (200, 100), area), (100, 100));
        assert_eq!(keep_inside((1900, 1030), (200, 100), area), (1720, 940));
        assert_eq!(keep_inside((-50, -50), (200, 100), area), (0, 0));
    }
}
