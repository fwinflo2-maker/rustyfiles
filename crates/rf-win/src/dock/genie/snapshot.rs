//! The screen copy a flight carries, with a few half-size copies for a squeezed window.
//!
//! Ported from MacDock `Genie.cs` (`Snap.Grab`, `Make`, `Round`, `Scale`, `Opaque`, `HalfRow`, `Dispose`) on the experiment
//! branch. The copy is premultiplied BGRA, top-down; the levels are half-size averages so a heavily squeezed window is averaged
//! instead of aliased. The C# version keeps GDI DIB sections; here each level is a plain `Vec<u32>` owned by the snapshot, so the
//! memory is Rust's and nothing has to be deleted by hand.
//!
//! The screen is copied with `BitBlt` after DWM has composed the stand-in there. The copy is taken on a worker thread: it blocks
//! for as long as GDI takes.

use std::ffi::c_void;

use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, HGDIOBJ, ReleaseDC, SRCCOPY,
    SelectObject,
};

use crate::dock::layout::Rect;

/// MacDock `Snap.Levels`.
const LEVELS: usize = 5;

/// One copy at one size: top-down premultiplied BGRA.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Level {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u32>,
}

/// A window's picture: the full copy and its half-size levels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    /// Level 0's size.
    pub width: i32,
    pub height: i32,
    /// Where on the screen it was copied.
    pub at: Rect,
    /// The dock spot the window went into (set when the copy is used for a minimize).
    pub into: (i32, i32),
    levels: Vec<Level>,
}

impl Snapshot {
    pub fn levels(&self) -> &[Level] {
        &self.levels
    }

    pub fn level(&self, index: usize) -> Option<&Level> {
        self.levels.get(index)
    }

    pub fn count(&self) -> usize {
        self.levels.len()
    }

    /// The first level's pixels: what the compositor uploads and the cache keeps.
    pub fn pixels(&self) -> Option<&[u32]> {
        self.levels.first().map(|l| l.pixels.as_slice())
    }

    /// How many bytes all the levels take: the restore cache's budget is counted with this.
    pub fn bytes(&self) -> u64 {
        self.levels.iter().map(|l| (l.width * l.height * 4) as u64).sum()
    }
}

/// Copies `area` from the screen, makes the rounded corners see-through and, when `smaller`, builds the half-size levels.
/// `None`: the area is too small, GDI failed, or the copy came back empty/black (MacDock `Snap.Grab`).
pub fn grab(area: Rect, radius: i32, smaller: bool) -> Option<Snapshot> {
    let (pixels, w, h) = grab_raw(area)?;
    finish(pixels, w as usize, h as usize, area, radius, smaller)
}

/// The screen itself, before anything is done to it. `grab` calls it; a caller that has to take the picture at a precise
/// moment can take it now and [`finish`] it later.
pub fn grab_raw(area: Rect) -> Option<(Vec<u32>, i32, i32)> {
    if area.width() < 8 || area.height() < 8 {
        return None;
    }
    copy_screen(area)
}

/// [`grab`]'s second half: reject an empty copy, make the corners see-through and build the half-size levels.
pub fn finish(mut pixels: Vec<u32>, w: usize, h: usize, area: Rect, radius: i32, smaller: bool) -> Option<Snapshot> {
    if !has_visible_pixels(&pixels, w, h) {
        return None;
    }
    for p in &mut pixels {
        *p |= 0xFF00_0000;
    }
    if radius > 0 {
        round_corners(&mut pixels, w, h, radius);
    }
    let mut levels = vec![Level { width: w, height: h, pixels }];
    if smaller {
        for _ in 1..LEVELS {
            let previous = levels.last()?;
            let nw = previous.width >> 1;
            let nh = previous.height >> 1;
            if nw < 2 || nh < 2 {
                break;
            }
            let pixels = half(previous, nw, nh);
            levels.push(Level { width: nw, height: nh, pixels });
        }
    }
    Some(Snapshot { width: area.width(), height: area.height(), at: area, into: (0, 0), levels })
}

/// The raw screen copy: `BitBlt` of `area` into a DIB section, read back into a `Vec<u32>`.
fn copy_screen(area: Rect) -> Option<(Vec<u32>, i32, i32)> {
    let w = area.width();
    let h = area.height();
    unsafe {
        let screen = GetDC(None);
        if screen.is_invalid() {
            return None;
        }
        let mem = CreateCompatibleDC(Some(screen));
        if mem.is_invalid() {
            ReleaseDC(None, screen);
            return None;
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                // (negative: top-down, the order the renderer samples)
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let dib = match CreateDIBSection(Some(screen), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
            Ok(b) if !bits.is_null() => b,
            _ => {
                let _ = DeleteDC(mem);
                ReleaseDC(None, screen);
                return None;
            }
        };
        let old = SelectObject(mem, HGDIOBJ(dib.0));
        let copied = BitBlt(mem, 0, 0, w, h, Some(screen), area.left, area.top, SRCCOPY).is_ok();
        let pixels = if copied { std::slice::from_raw_parts(bits as *const u32, w as usize * h as usize).to_vec() } else { Vec::new() };
        SelectObject(mem, old);
        let _ = DeleteObject(HGDIOBJ(dib.0));
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        copied.then_some((pixels, w, h))
    }
}

/// MacDock's 64-sample check: a copy that is all black (or all empty) is not a picture of anything.
fn has_visible_pixels(pixels: &[u32], w: usize, h: usize) -> bool {
    if w == 0 || h == 0 || pixels.len() < w * h {
        return false;
    }
    let mut seen = 0;
    for i in 0..64 {
        let y = h * (i % 8) / 8;
        let x = w * (i / 8) / 8;
        seen |= pixels[y * w + x] & 0x00FF_FFFF;
    }
    seen != 0
}

/// Window corners are round: the screen copy has the desktop in them. Make them see-through, anti-aliased (MacDock `Snap.Round`).
fn round_corners(pixels: &mut [u32], w: usize, h: usize, radius: i32) {
    let rad = (radius.max(0) as usize).min(w / 2).min(h / 2);
    for cy in 0..rad {
        for cx in 0..rad {
            let dx = rad as f64 - (cx as f64 + 0.5);
            let dy = rad as f64 - (cy as f64 + 0.5);
            let cov = (rad as f64 - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0);
            if cov >= 1.0 {
                continue;
            }
            scale_pixel(pixels, cy * w + cx, cov);
            scale_pixel(pixels, cy * w + (w - 1 - cx), cov);
            scale_pixel(pixels, (h - 1 - cy) * w + cx, cov);
            scale_pixel(pixels, (h - 1 - cy) * w + (w - 1 - cx), cov);
        }
    }
}

fn scale_pixel(pixels: &mut [u32], i: usize, f: f64) {
    let v = pixels[i];
    let a = (((v >> 24) & 255) as f64 * f) as u32;
    let r = (((v >> 16) & 255) as f64 * f) as u32;
    let g = (((v >> 8) & 255) as f64 * f) as u32;
    let b = ((v & 255) as f64 * f) as u32;
    pixels[i] = (a << 24) | (r << 16) | (g << 8) | b;
}

/// One half-size copy: each pixel the average of four (MacDock `Snap.HalfRow`).
fn half(source: &Level, dw: usize, dh: usize) -> Vec<u32> {
    let mut out = vec![0u32; dw * dh];
    let sw = source.width;
    let sh = source.height;
    if sw < 2 || sh < 2 || source.pixels.len() < sw * sh {
        return out;
    }
    for y in 0..dh {
        let sy = (y * 2).min(sh.saturating_sub(2));
        for x in 0..dw {
            let sx = (x * 2).min(sw.saturating_sub(2));
            let a = source.pixels[sy * sw + sx];
            let b = source.pixels[sy * sw + sx + 1];
            let c = source.pixels[(sy + 1) * sw + sx];
            let d = source.pixels[(sy + 1) * sw + sx + 1];
            let rb = (a & 0x00FF_00FF) + (b & 0x00FF_00FF) + (c & 0x00FF_00FF) + (d & 0x00FF_00FF) + 0x0002_0002;
            let ag = ((a >> 8) & 0x00FF_00FF) + ((b >> 8) & 0x00FF_00FF) + ((c >> 8) & 0x00FF_00FF) + ((d >> 8) & 0x00FF_00FF) + 0x0002_0002;
            out[y * dw + x] = ((rb >> 2) & 0x00FF_00FF) | ((ag << 6) & 0xFF00_FF00);
        }
    }
    out
}

#[cfg(test)]
impl Snapshot {
    /// A one-level picture for tests of the cache and the flight (no screen copy).
    pub(crate) fn sample(width: i32, height: i32, at: Rect, into: (i32, i32)) -> Snapshot {
        let w = width.max(1) as usize;
        let h = height.max(1) as usize;
        Snapshot { width, height, at, into, levels: vec![Level { width: w, height: h, pixels: vec![0xFF00_0000; w * h] }] }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level(width: usize, height: usize, pixels: Vec<u32>) -> Level {
        Level { width, height, pixels }
    }

    #[test]
    fn a_black_or_empty_copy_is_not_used() {
        let black = vec![0u32; 16 * 16];
        assert!(!has_visible_pixels(&black, 16, 16));
        let mut one = black;
        one[8 * 16 + 8] = 0x0000_0100;
        assert!(has_visible_pixels(&one, 16, 16));
        assert!(!has_visible_pixels(&[], 0, 0));
    }

    #[test]
    fn the_rounded_corners_are_see_through_and_the_middle_is_not() {
        let (w, h) = (8, 8);
        let mut pixels = vec![0xFFFF_FFFFu32; w * h];
        round_corners(&mut pixels, w, h, 2);
        assert!(pixels[0] >> 24 < 255, "the corner lost its alpha");
        assert_eq!(pixels[4 * w + 4], 0xFFFF_FFFF, "the middle is untouched");
        // a radius larger than half the picture is cut, not an out-of-bounds write
        let mut small = vec![0xFFFF_FFFFu32; 4];
        round_corners(&mut small, 2, 2, 16);
        assert_eq!(small.len(), 4);
    }

    #[test]
    fn the_half_copy_averages_each_block() {
        let mut pixels = vec![0u32; 16];
        for y in 0..2 {
            for x in 0..2 {
                pixels[y * 4 + x] = 0x00FF_FFFF;
            }
        }
        let out = half(&level(4, 4, pixels), 2, 2);
        assert_eq!(out, vec![0x00FF_FFFF, 0, 0, 0]);
    }

    #[test]
    fn the_mip_chain_halves_until_two_pixels_and_the_bytes_are_counted() {
        let pixels = vec![0xFF00_0000u32; 8 * 8];
        let snapshot = Snapshot {
            width: 8,
            height: 8,
            at: Rect::new(10, 20, 18, 28),
            into: (0, 0),
            levels: {
                let mut levels = vec![level(8, 8, pixels.clone())];
                levels.push(level(4, 4, vec![0xFF00_0000; 16]));
                levels.push(level(2, 2, vec![0xFF00_0000; 4]));
                levels
            },
        };
        assert_eq!(snapshot.count(), 3);
        assert_eq!(snapshot.pixels().map(|p| p.len()), Some(64));
        assert_eq!(snapshot.bytes(), (64 + 16 + 4) * 4);
        assert_eq!(snapshot.level(2).map(|l| (l.width, l.height)), Some((2, 2)));
        assert!(snapshot.level(3).is_none());
    }
}
