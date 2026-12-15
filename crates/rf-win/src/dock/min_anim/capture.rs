//! Fast non-blocking window snapshots (`BitBlt` from the screen DC, never `PrintWindow` / `SendMessage`) and bounded cache.

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{
    DWM_WINDOW_CORNER_PREFERENCE, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
    DWMWCP_ROUNDSMALL, DwmGetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, ReleaseDC,
    SRCCOPY, SelectObject, BitBlt,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetClassNameW, GetWindowLongPtrW, GetWindowRect, IsIconic, IsWindow, IsWindowVisible, IsZoomed, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW,
};

const MAX_CACHED_WINDOWS: usize = 12;
const MIN_WINDOW_W: i32 = 120;
const MIN_WINDOW_H: i32 = 80;
const MAX_CAPTURE_DIM: i32 = 8192;

static NEXT_SNAP_ID: AtomicU64 = AtomicU64::new(1);

pub struct Snapshot {
    pub id: u64,
    pub width: u32,
    pub height: u32,
    pub rect: [i32; 4],
    pub corner_radius: f32,
    pub bgra: Vec<u8>,
    pub captured_at: Instant,
}

pub fn window_ext_rect(hwnd: HWND) -> Option<[i32; 4]> {
    let mut r = RECT::default();
    let got = unsafe {
        DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut RECT as *mut c_void, size_of::<RECT>() as u32).is_ok()
    };
    if !got && unsafe { GetWindowRect(hwnd, &mut r) }.is_err() {
        return None;
    }
    if r.right <= r.left || r.bottom <= r.top {
        return None;
    }
    Some([r.left, r.top, r.right, r.bottom])
}

pub fn window_corner_radius(hwnd: HWND) -> f32 {
    if unsafe { IsZoomed(hwnd).as_bool() } {
        return 0.0;
    }
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    let scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
    let mut pref = DWM_WINDOW_CORNER_PREFERENCE(0);
    if unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &mut pref as *mut _ as *mut c_void,
            size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        )
    }
    .is_err()
        || pref == DWMWCP_DONOTROUND
    {
        0.0
    } else if pref == DWMWCP_ROUNDSMALL {
        4.0 * scale
    } else {
        8.0 * scale
    }
}

pub fn is_eligible_window(hwnd: HWND) -> bool {
    if hwnd.0.is_null() {
        return false;
    }
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() || !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return false;
        }
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        if (ex & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0)) != 0 {
            return false;
        }
        let mut cloaked = 0u32;
        if DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut c_void, size_of::<u32>() as u32).is_ok()
            && cloaked != 0
        {
            return false;
        }
        let mut buf = [0u16; 64];
        let n = GetClassNameW(hwnd, &mut buf);
        if n > 0 {
            let cls = String::from_utf16_lossy(&buf[..n as usize]);
            if matches!(cls.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
                return false;
            }
        }
    }
    let Some(r) = window_ext_rect(hwnd) else {
        return false;
    };
    (r[2] - r[0]) >= MIN_WINDOW_W && (r[3] - r[1]) >= MIN_WINDOW_H
}

pub fn capture_screen_window(hwnd: HWND) -> Option<Snapshot> {
    if !is_eligible_window(hwnd) {
        return None;
    }
    let rect = window_ext_rect(hwnd)?;
    let w = (rect[2] - rect[0]).clamp(1, MAX_CAPTURE_DIM);
    let h = (rect[3] - rect[1]).clamp(1, MAX_CAPTURE_DIM);
    let radius = window_corner_radius(hwnd);

    unsafe {
        let screen_dc = GetDC(None);
        if screen_dc.is_invalid() {
            return None;
        }
        let mem_dc = CreateCompatibleDC(Some(screen_dc));
        if mem_dc.is_invalid() {
            let _ = ReleaseDC(None, screen_dc);
            return None;
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let Ok(dib) = CreateDIBSection(Some(screen_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(mem_dc);
            let _ = ReleaseDC(None, screen_dc);
            return None;
        };
        let old = SelectObject(mem_dc, dib.into());
        let ok = BitBlt(mem_dc, 0, 0, w, h, Some(screen_dc), rect[0], rect[1], SRCCOPY).is_ok();
        let snap = if ok && !bits.is_null() {
            let len = (w as usize) * (h as usize) * 4;
            let bgra = std::slice::from_raw_parts(bits as *const u8, len).to_vec();
            Some(Snapshot {
                id: NEXT_SNAP_ID.fetch_add(1, Ordering::Relaxed),
                width: w as u32,
                height: h as u32,
                rect,
                corner_radius: radius,
                bgra,
                captured_at: Instant::now(),
            })
        } else {
            None
        };
        let _ = SelectObject(mem_dc, old);
        let _ = DeleteObject(dib.into());
        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(None, screen_dc);
        snap
    }
}

struct CacheEntry {
    snap: Arc<Snapshot>,
    minimized: bool,
}

#[derive(Default)]
pub struct WindowCache {
    map: HashMap<isize, CacheEntry>,
}

impl WindowCache {
    pub fn insert(&mut self, hwnd: isize, snap: Arc<Snapshot>) {
        self.map.insert(hwnd, CacheEntry { snap, minimized: false });
        self.evict();
    }

    pub fn get(&self, hwnd: isize) -> Option<Arc<Snapshot>> {
        self.map.get(&hwnd).map(|e| Arc::clone(&e.snap))
    }

    pub fn mark_minimized(&mut self, hwnd: isize, minimized: bool) {
        if let Some(e) = self.map.get_mut(&hwnd) {
            e.minimized = minimized;
        }
    }

    pub fn remove(&mut self, hwnd: isize) {
        self.map.remove(&hwnd);
    }

    pub fn age_of(&self, hwnd: isize) -> Option<std::time::Duration> {
        self.map.get(&hwnd).map(|e| e.snap.captured_at.elapsed())
    }

    pub fn clear(&mut self) {
        self.map.clear();
    }

    fn evict(&mut self) {
        while self.map.len() > MAX_CACHED_WINDOWS {
            // Prefer evicting non-minimized entries first so minimized windows keep their restore picture.
            let victim = self
                .map
                .iter()
                .filter(|(_, e)| !e.minimized)
                .min_by_key(|(_, e)| e.snap.captured_at)
                .or_else(|| self.map.iter().min_by_key(|(_, e)| e.snap.captured_at))
                .map(|(&k, _)| k);
            let Some(k) = victim else { break };
            self.map.remove(&k);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn fake_snap(id: u64, age_ms: u64) -> Arc<Snapshot> {
        Arc::new(Snapshot {
            id,
            width: 4,
            height: 4,
            rect: [0, 0, 4, 4],
            corner_radius: 0.0,
            bgra: vec![0u8; 64],
            captured_at: Instant::now() - Duration::from_millis(age_ms),
        })
    }

    #[test]
    fn cache_returns_shared_arc_without_copying() {
        let mut cache = WindowCache::default();
        let snap = fake_snap(1, 0);
        cache.insert(42, snap.clone());
        let got = cache.get(42).expect("cached snapshot");
        assert!(Arc::ptr_eq(&snap, &got));
    }

    #[test]
    fn cache_evicts_oldest_non_minimized_before_minimized() {
        let mut cache = WindowCache::default();
        cache.insert(1, fake_snap(1, 5000));
        cache.mark_minimized(1, true);
        cache.insert(2, fake_snap(2, 4000));
        for i in 3..=(MAX_CACHED_WINDOWS as isize + 1) {
            cache.insert(i, fake_snap(i as u64, 1000 - i as u64));
        }
        assert!(cache.get(1).is_some(), "minimized entry should be kept");
        assert!(cache.get(2).is_none(), "oldest non-minimized entry should be evicted");
    }
}
