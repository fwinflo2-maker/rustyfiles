//! The processor renderer: one bitmap per frame into one layered window.
//!
//! Ported from MacDock `Genie.cs` (`GenieLayer`, `Render`, `Draw`, `DrawRow`, `Mix`, `Soften`, `MakeDib`, `ReleaseDib`,
//! `Present`) on the experiment branch. The whole picture is one bitmap; a frame can never be half old and half new (the old
//! ~90-thumbnail version tore and showed ghost bands).
//!
//! The window is 1 x 1 until the first frame and is shown by the first `UpdateLayeredWindow`, without activation. Three DIB
//! buffers are kept so the flight can draw the next frame while the last one is on screen; [`Cpu::render`] picks the buffer.

use std::ffi::c_void;
use std::mem::size_of;

use windows::Win32::Foundation::{COLORREF, HWND, POINT};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, HGDIOBJ, SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GWL_STYLE, GetWindowLongW, HTTRANSPARENT, IsWindowVisible, LWA_ALPHA, MA_NOACTIVATE, RegisterClassExW,
    SetLayeredWindowAttributes, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos, ShowWindow, ULW_ALPHA, UpdateLayeredWindow,
    WINDOW_EX_STYLE, WM_MOUSEACTIVATE, WM_NCHITTEST, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP, WS_VISIBLE,
};
use windows::core::{w, PCWSTR};

use super::motion::{self, Flight, Pose};
use super::snapshot::Snapshot;
use super::turn::Turn;
use crate::dock::layout::Rect;

/// The layer's window class.
const CLASS: PCWSTR = w!("RustyfilesGenieLayer");
/// How many buffers the flight rotates through (MacDock `Buffers`).
pub const BUFFERS: usize = 3;

/// One drawn frame: which buffer holds it, where on screen it starts and how opaque it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
    pub alpha: u8,
    pub buffer: usize,
}

/// The layered window and its three DIB buffers.
pub struct Cpu {
    hwnd: HWND,
    buffers: Vec<Buffer>,
    base: Rect,
}

impl Cpu {
    /// Creates the hidden 1 x 1 layer.
    pub fn new() -> Option<Cpu> {
        let hinst = unsafe { GetModuleHandleW(None).ok()? };
        unsafe {
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(wndproc),
                hInstance: hinst.into(),
                lpszClassName: CLASS,
                ..Default::default()
            };
            let _ = RegisterClassExW(&wc);
            let style = WINDOW_EX_STYLE(WS_EX_LAYERED.0 | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0 | WS_EX_TRANSPARENT.0 | WS_EX_TOPMOST.0);
            let hwnd = CreateWindowExW(style, CLASS, w!(""), WS_POPUP, 0, 0, 1, 1, None, None, Some(hinst.into()), None).ok()?;
            // MacDock's layer form sets its own alpha in OnHandleCreated; UpdateLayeredWindow needs the layered style, and
            // this keeps the window consistent before the first frame.
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
            Some(Cpu { hwnd, buffers: Vec::new(), base: Rect::default() })
        }
    }

    /// Makes the screen-sized buffers at start-up, so the first flight does not pay for them (MacDock `Prepare`).
    pub fn prepare(&mut self, screen: Rect) -> bool {
        if !self.ensure(screen) {
            return false;
        }
        for b in &mut self.buffers {
            unsafe { std::ptr::write_bytes(b.bits, 0, b.width * b.height) };
        }
        true
    }

    pub fn hwnd(&self) -> isize {
        self.hwnd.0 as isize
    }

    /// The canvas the buffers were made for.
    pub fn base(&self) -> Rect {
        self.base
    }

    /// Makes sure there are three buffers at least as large as `base` (MacDock `MakeDib`: a smaller base reuses them).
    pub fn ensure(&mut self, base: Rect) -> bool {
        let w = base.width().max(1) as usize;
        let h = base.height().max(1) as usize;
        if self.buffers.first().is_some_and(|b| b.width >= w && b.height >= h) {
            self.base = base;
            return true;
        }
        self.release();
        for _ in 0..BUFFERS {
            match Buffer::new(w, h) {
                Some(b) => self.buffers.push(b),
                None => {
                    self.release();
                    return false;
                }
            }
        }
        self.base = base;
        true
    }

    fn release(&mut self) {
        self.buffers.clear();
    }

    /// Draws one frame into `buffer` (0..[`BUFFERS`]). `base` is the canvas on screen; the picture is computed in the plan
    /// and each of its rows lands on the screen line the turn gives it. `None`: no buffer of that index.
    pub fn render(&mut self, snapshot: &Snapshot, pose: &Pose, flight: &Flight, base: Rect, buffer: usize) -> Option<Frame> {
        if buffer >= self.buffers.len() || self.buffers[buffer].width < base.width().max(1) as usize || self.buffers[buffer].height < base.height().max(1) as usize {
            return None;
        }
        if base != self.base {
            self.base = base;
        }
        let span = motion::span(pose, flight, flight.turn.plan_rect(base));
        let screen = flight.turn.rect(Rect::new(span.left, span.top, span.right, span.bottom));
        let width = self.buffers[buffer].width;
        let stride = width as isize;
        let b = &mut self.buffers[buffer];
        let pixels = unsafe { std::slice::from_raw_parts_mut(b.bits, b.width * b.height) };
        // A reused buffer still holds the previous effect: clear the whole screen rectangle the pose paints. The rows are
        // consecutive in a top-down DIB; the buffer's width is the stride.
        for y in screen.top..screen.bottom {
            let start = (y - base.top).max(0) as usize * width + (screen.left - base.left).max(0) as usize;
            let len = screen.width().max(0) as usize;
            if let Some(row) = pixels.get_mut(start..start + len) {
                row.fill(0);
            }
        }
        let along_extent = (if flight.turn.swaps() { snapshot.width } else { snapshot.height }) as f64;
        for along in span.top..span.bottom {
            let Some(row) = pose.row(along as f64 + 0.5, flight, along_extent) else { continue };
            if row.right - row.left < 0.5 {
                continue;
            }
            let soft_left = row.soft_left.max(1.0);
            let soft_right = row.soft_right.max(1.0);
            let i_left = span.left.max((row.left - (soft_left - 1.0) / 2.0).floor() as i32);
            let i_right = span.right.min((row.right + (soft_right - 1.0) / 2.0).ceil() as i32);
            if i_right <= i_left {
                continue;
            }
            let (x, y) = flight.turn.pixel((i_left, along));
            let start = (y - base.top) as isize * stride + (x - base.left) as isize;
            let (dx, dy) = flight.turn.cross_step();
            draw_line(pixels, start, dx as isize + dy as isize * stride, &row, snapshot, pose, flight.turn, i_left, i_right);
        }
        Some(Frame {
            left: screen.left,
            top: screen.top,
            width: screen.width(),
            height: screen.height(),
            alpha: span.alpha,
            buffer,
        })
    }

    /// Hands a frame to the layered window and shows it without activation (MacDock `Present`).
    pub fn present(&self, frame: &Frame) {
        if frame.width < 1 || frame.height < 1 || frame.buffer >= self.buffers.len() {
            return;
        }
        let b = &self.buffers[frame.buffer];
        let origin = POINT { x: frame.left, y: frame.top };
        let size = windows::Win32::Foundation::SIZE { cx: frame.width, cy: frame.height };
        let src = POINT { x: frame.left - self.base.left, y: frame.top - self.base.top };
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: frame.alpha, AlphaFormat: AC_SRC_ALPHA as u8 };
        let _ = unsafe { UpdateLayeredWindow(self.hwnd, None, Some(&origin), Some(&size), Some(b.dc), Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA) };
        if unsafe { GetWindowLongW(self.hwnd, GWL_STYLE) } & WS_VISIBLE.0 as i32 == 0 {
            let _ = unsafe { ShowWindow(self.hwnd, SW_SHOWNOACTIVATE) };
        }
    }

    /// Stacks the layer under the given island (or at the top of the screen) after the first frame is up.
    pub fn stack(&self, under: Option<isize>) {
        let after = under.map_or(windows::Win32::UI::WindowsAndMessaging::HWND_TOPMOST, |h| HWND(h as *mut _));
        let _ = unsafe { SetWindowPos(self.hwnd, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
    }

    /// Takes the layer off the screen (MacDock `Cancel`: `ShowWindow(layer.Handle, 0)`).
    pub fn hide(&self) {
        let _ = unsafe { ShowWindow(self.hwnd, SW_HIDE) };
    }

    /// Whether the layer is visible; for the flight's handover bookkeeping.
    pub fn visible(&self) -> bool {
        unsafe { IsWindowVisible(self.hwnd).as_bool() }
    }
}

impl Drop for Cpu {
    fn drop(&mut self) {
        self.release();
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}

/// One screen line of the picture: the plan row `row` lands on a row, a column or a reversed row of the screen, so the copy
/// is read along that same line (bilinear, from the level that matches the squeeze) and is softened at the two cross edges
/// (MacDock `DrawRow`, with the turn in place of the fixed screen rows).
#[allow(clippy::too_many_arguments)]
fn draw_line(dst: &mut [u32], start: isize, step: isize, row: &motion::Row, snapshot: &Snapshot, pose: &Pose, turn: Turn, i_left: i32, i_right: i32) {
    if row.right - row.left < 0.5 || dst.is_empty() || i_right <= i_left {
        return;
    }
    let copy = (snapshot.width, snapshot.height);
    let cross_extent = (if turn.swaps() { copy.1 } else { copy.0 }) as f64;
    let along_extent = (if turn.swaps() { copy.0 } else { copy.1 }) as f64;
    let cross_scale = cross_extent / (row.right - row.left);
    let along_squeeze = along_extent / (pose.bottom - pose.top).max(0.5);
    let level_index = level_for(snapshot.count(), cross_scale, along_squeeze);
    let Some(level) = snapshot.level(level_index) else { return };
    let lw = level.width as i32;
    let lh = level.height as i32;
    if lw < 1 || lh < 1 || level.pixels.len() < (lw * lh) as usize {
        return;
    }
    let inv = 1.0 / (1u32 << level_index) as f64;
    // The plan's picture is the copy turned: its cross coordinate is the row's share of the copy's cross extent.
    let cross = (i_left as f64 + 0.5 - row.left) * cross_scale;
    let (cu, cv) = turn.copy_point(cross, row.source, copy);
    let (du, dv) = turn.copy_step();
    let mut fx = ((cu * inv - 0.5) * 65536.0) as i64;
    let mut fy = ((cv * inv - 0.5) * 65536.0) as i64;
    let sx = (du * cross_scale * inv * 65536.0) as i64;
    let sy = (dv * cross_scale * inv * 65536.0) as i64;
    let (last_x, last_y) = (lw - 1, lh - 1);
    let mut index = start;
    for _ in i_left..i_right {
        let wx = ((fx >> 8) & 255) as u32;
        let wy = ((fy >> 8) & 255) as u32;
        let (x0, x1) = taps((fx >> 16) as i32, last_x);
        let (y0, y1) = taps((fy >> 16) as i32, last_y);
        let a = level.pixels[y0 as usize * level.width + x0 as usize];
        let b = level.pixels[y0 as usize * level.width + x1 as usize];
        let c = level.pixels[y1 as usize * level.width + x0 as usize];
        let d = level.pixels[y1 as usize * level.width + x1 as usize];
        if let Some(p) = dst.get_mut(index as usize) {
            *p = mix(mix(a, b, wx), mix(c, d, wx), wy);
        }
        fx += sx;
        fy += sy;
        index += step;
    }
    let mut index = start;
    for i in i_left..i_right {
        let cover = (i as f64 + 0.5 - row.left) / row.soft_left.max(1.0) + 0.5;
        if cover >= 1.0 {
            break;
        }
        if let Some(p) = dst.get_mut(index as usize) {
            soften(p, cover);
        }
        index += step;
    }
    let mut index = start + (i_right - i_left - 1) as isize * step;
    for i in (i_left..i_right).rev() {
        let cover = (row.right - i as f64 - 0.5) / row.soft_right.max(1.0) + 0.5;
        if cover >= 1.0 {
            break;
        }
        if let Some(p) = dst.get_mut(index as usize) {
            soften(p, cover);
        }
        index -= step;
    }
}

/// The two source pixels a coordinate interpolates between, clamped to the level at its edges (MacDock `DrawRow`).
fn taps(at: i32, last: i32) -> (i32, i32) {
    if at < 0 {
        (0, 0)
    } else if at + 1 > last {
        (last, last)
    } else {
        (at, at + 1)
    }
}

/// The mip level whose pixels are at most 1.6 screen pixels wide/tall (MacDock `DrawRow`).
fn level_for(count: usize, x_step: f64, y_squeeze: f64) -> usize {
    let mut level = 0;
    let mut squeeze = x_step.max(y_squeeze).max(1.0);
    while level + 1 < count && squeeze >= 1.6 {
        squeeze /= 2.0;
        level += 1;
    }
    level
}

/// Blends two premultiplied pixels, two channels per multiplication; `w` is the share of `b` in 256ths (MacDock `Mix`).
fn mix(a: u32, b: u32, w: u32) -> u32 {
    let v = 256 - w;
    ((((a & 0x00FF_00FF) * v + (b & 0x00FF_00FF) * w) >> 8) & 0x00FF_00FF) | ((((a >> 8) & 0x00FF_00FF) * v + ((b >> 8) & 0x00FF_00FF) * w) & 0xFF00_FF00)
}

/// Scales a pixel's four channels by `coverage` (MacDock `Soften`).
fn soften(p: &mut u32, coverage: f64) {
    if coverage >= 1.0 {
        return;
    }
    let c = if coverage <= 0.0 { 0 } else { (coverage * 256.0) as u32 };
    let v = *p;
    *p = ((((v & 0x00FF_00FF) * c) >> 8) & 0x00FF_00FF) | ((((v >> 8) & 0x00FF_00FF) * c) & 0xFF00_FF00);
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: windows::Win32::Foundation::WPARAM, lp: windows::Win32::Foundation::LPARAM) -> windows::Win32::Foundation::LRESULT {
    match msg {
        WM_MOUSEACTIVATE => windows::Win32::Foundation::LRESULT(MA_NOACTIVATE as isize),
        WM_NCHITTEST => windows::Win32::Foundation::LRESULT(HTTRANSPARENT as isize),
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

/// One DIB section and the memory DC the layered window is presented from.
struct Buffer {
    width: usize,
    height: usize,
    bitmap: windows::Win32::Graphics::Gdi::HBITMAP,
    dc: windows::Win32::Graphics::Gdi::HDC,
    old: HGDIOBJ,
    bits: *mut u32,
}

impl Buffer {
    fn new(width: usize, height: usize) -> Option<Buffer> {
        let dc = unsafe { CreateCompatibleDC(None) };
        if dc.is_invalid() {
            return None;
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                // (negative: top-down, the order the renderer samples)
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bitmap = match unsafe { CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) } {
            Ok(b) if !bits.is_null() => b,
            _ => {
                let _ = unsafe { DeleteDC(dc) };
                return None;
            }
        };
        let old = unsafe { SelectObject(dc, HGDIOBJ(bitmap.0)) };
        Some(Buffer { width, height, bitmap, dc, old, bits: bits.cast::<u32>() })
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(HGDIOBJ(self.bitmap.0));
            let _ = DeleteDC(self.dc);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{level_for, mix, soften};

    #[test]
    fn the_blend_is_the_macdock_256th_mix() {
        assert_eq!(mix(0, 0xFFFF_FFFF, 128), 0x7F7F_7F7F);
        assert_eq!(mix(0x1234_5678, 0x1234_5678, 0), 0x1234_5678, "all of a");
        assert_eq!(mix(0x1234_5678, 0x1234_5678, 256), 0x1234_5678, "all of b");
    }

    #[test]
    fn the_soft_edge_scales_all_four_channels() {
        let mut white = 0xFFFF_FFFF;
        soften(&mut white, 0.5);
        assert_eq!(white, 0x7F7F_7F7F);
        let mut black = 0xFF00_0000;
        soften(&mut black, 0.0);
        assert_eq!(black, 0);
        soften(&mut black, 1.0);
        assert_eq!(black, 0, "full coverage leaves the pixel as it was");
    }

    #[test]
    fn the_mip_level_matches_the_squeeze() {
        assert_eq!(level_for(5, 1.0, 1.0), 0);
        assert_eq!(level_for(5, 2.0, 1.0), 1);
        assert_eq!(level_for(5, 4.0, 1.0), 2);
        assert_eq!(level_for(5, 100.0, 100.0), 4, "the last level");
        assert_eq!(level_for(1, 100.0, 100.0), 0, "one level only");
    }
}
