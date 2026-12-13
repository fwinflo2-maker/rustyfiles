//! Shell icon overlays: the marks sync and version-control programs put on icons in Explorer (Google Drive's tick, OneDrive's
//! cloud, TortoiseGit's states, Dropbox, ...). A user on Discord, 2026-11-20: "Enable overlay/status icons (from Google Drive,
//! TortoiseGit, etc.) so they appear as in Windows Explorer."
//!
//! Each program registers an overlay handler (`IShellIconOverlayIdentifier`) under
//! `HKLM\...\Explorer\ShellIconOverlayIdentifiers`. Explorer asks the folder (`IShellIconOverlay` of its `IShellFolder`), which asks the
//! shell's overlay manager: it loads the handlers, keeps Windows' limit of 15 in the registry's order, and answers with the index of
//! the overlay's picture in the system image list. That picture is icon-sized with the mark in its corner: it is drawn over the item's
//! icon at the same size. The folder's answer has the shortcut arrow too, which rustyfiles draws itself (links are not asked).
//!
//! The UAC shield is not a handler: the shell stamps it on a program that asks for administrator rights, and on a shortcut to one
//! (issue 2189). It is decided here from the program's manifest and the shortcut's flags (`rf_core::shield`), and drawn from the
//! stock shield icon ([`SHIELD`]).
//!
//! The handlers are the programs' own DLLs, loaded into this process as Explorer loads them into its own. They are asked on one
//! thread of their own (an STA, as in Explorer), never the UI thread: a handler that asks its service over a pipe can take a while,
//! and one folder's questions wait for the previous folder's to stop (`cancel`).

use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, OnceLock};

use parking_lot::Mutex;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree};
use windows::Win32::UI::Controls::{IImageList, ILD_TRANSPARENT};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    IShellFolder, IShellIconOverlay, OI_DEFAULT, SHBindToObject, SHGetImageList, SHIL_EXTRALARGE, SHIL_JUMBO, SHIL_LARGE, SHIL_SMALL,
    SHParseDisplayName,
};
use windows::Win32::UI::WindowsAndMessaging::DestroyIcon;
use windows::core::{Interface, PCWSTR};

use crate::thumbs::Bgra;

type Job = Box<dyn FnOnce() + Send>;

/// The mark the shield is kept under in [`indexes`]' answer: not an index of the system image list, [`picture`] draws it from the
/// stock shield icon instead (issue 2189).
pub const SHIELD: i32 = i32::MAX;

fn worker() -> &'static Mutex<mpsc::Sender<Job>> {
    static WORKER: OnceLock<Mutex<mpsc::Sender<Job>>> = OnceLock::new();
    WORKER.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Job>();
        let _ = std::thread::Builder::new().name("overlays".into()).spawn(move || {
            // SAFETY: COM is set up once for this thread, which lives as long as the process.
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            }
            for job in rx {
                job();
            }
        });
        Mutex::new(tx)
    })
}

/// Runs `f` on the overlay thread and waits for its answer (`None` when the thread is gone).
fn on_worker<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> Option<R> {
    let (tx, rx) = mpsc::sync_channel(1);
    worker()
        .lock()
        .send(Box::new(move || {
            let _ = tx.send(f());
        }))
        .ok()?;
    rx.recv().ok()
}

fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

/// A shell item id list from the shell's allocator, freed on drop.
struct Pidl(*mut ITEMIDLIST);

impl Drop for Pidl {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the list came from the shell's task allocator and is freed once.
            unsafe { CoTaskMemFree(Some(self.0 as *const _)) }
        }
    }
}

/// The folder `dir` and its overlay interface (`None` for a folder that has none, like a phone's).
fn overlay_folder(dir: &Path) -> Option<(IShellFolder, IShellIconOverlay)> {
    let w = wide(dir.as_os_str());
    let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
    // SAFETY: `w` is NUL-terminated; the list is owned by `Pidl` from here.
    unsafe { SHParseDisplayName(PCWSTR(w.as_ptr()), None, &mut pidl, 0, None).ok()? };
    let pidl = Pidl(pidl);
    // SAFETY: `pidl` is a valid absolute list for the call.
    let folder: IShellFolder = unsafe { SHBindToObject(None, pidl.0, None).ok()? };
    let overlay = folder.cast::<IShellIconOverlay>().ok()?;
    Some((folder, overlay))
}

/// The system image list index of the shell overlay of `name` (a sync program's mark, ...), as the folder answers it.
fn overlay_index(folder: &IShellFolder, overlay: &IShellIconOverlay, name: &str) -> Option<i32> {
    let mut w = wide(std::ffi::OsStr::new(name));
    let mut child: *mut ITEMIDLIST = std::ptr::null_mut();
    // SAFETY: `w` is NUL-terminated and writable as the call wants; the child list is owned by `Pidl` from here.
    if unsafe { folder.ParseDisplayName(windows::Win32::Foundation::HWND::default(), None, windows::core::PWSTR(w.as_mut_ptr()), None, &mut child, std::ptr::null_mut()) }.is_err() {
        return None;
    }
    let child = Pidl(child);
    let mut index = OI_DEFAULT as i32;
    // SAFETY: `child` is a list relative to `folder`; `index` is a valid in/out pointer.
    (unsafe { overlay.GetOverlayIconIndex(child.0, &mut index) }.is_ok() && index > 0).then_some(index)
}

/// Whether Explorer would stamp the icon of `path` with the shield: the decision is `rf_core::shield`'s, the facts are read here
/// (a program's manifest, a shortcut's flags and its target's manifest). Only types that can ask are opened.
fn shield_index(path: &Path) -> bool {
    let ext = path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).unwrap_or_default();
    let facts = match ext.as_str() {
        "exe" => rf_core::shield::ShieldFacts { program: crate::pe::exec_level(path), ..Default::default() },
        "lnk" => crate::shortcut::shield_facts(path),
        _ => return false,
    };
    rf_core::shield::needs_shield(facts)
}

/// The overlays of the items `names` of `dir`: (name, picture index) for each item that has one, the shield being [`SHIELD`]. Stops
/// early when `cancel` is set. Blocking: call off the UI thread.
pub fn indexes(dir: &Path, names: Vec<String>, cancel: Arc<AtomicBool>) -> Vec<(String, i32)> {
    let dir = dir.to_path_buf();
    on_worker(move || {
        let folder = overlay_folder(&dir);
        let mut out: Vec<(String, i32)> = Vec::new();
        for name in names {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            // (a link's overlay is its arrow, which rustyfiles draws itself: only the shield below is asked of it)
            if !name.to_ascii_lowercase().ends_with(".lnk")
                && let Some((folder, overlay)) = &folder
                && let Some(index) = overlay_index(folder, overlay, &name)
            {
                out.push((name.clone(), index));
            }
            if shield_index(&dir.join(&name)) {
                out.retain(|(n, _)| n != &name);
                out.push((name, SHIELD));
            }
        }
        out
    })
    .unwrap_or_default()
}

/// The overlay picture `index` (from [`indexes`]) at about `px` pixels: the system image list's size at or above it, or the shield.
pub fn picture(index: i32, px: u32) -> Option<Bgra> {
    if index == SHIELD {
        return shield_picture(px);
    }
    let list = match px {
        0..=16 => SHIL_SMALL,
        17..=32 => SHIL_LARGE,
        33..=48 => SHIL_EXTRALARGE,
        _ => SHIL_JUMBO,
    };
    on_worker(move || {
        // SAFETY: the image list is the process's system one; the icon it hands out is ours to destroy.
        unsafe {
            let il: IImageList = SHGetImageList(list as i32).ok()?;
            let icon = il.GetIcon(index, ILD_TRANSPARENT.0).ok()?;
            let b = crate::dock::icons::hicon_to_bgra(icon);
            let _ = DestroyIcon(icon);
            b
        }
    })
    .flatten()
}

/// The shield as an overlay picture: the stock shield icon at half of a transparent `px` square, in its lower left corner, the way
/// the shell's overlay pictures have their mark in the corner of an icon-sized one (issue 2189).
fn shield_picture(px: u32) -> Option<Bgra> {
    use windows::Win32::UI::Shell::{SHGSI_ICON, SHGSI_LARGEICON, SHGSI_SMALLICON, SHGetStockIconInfo, SHSTOCKICONINFO, SIID_SHIELD};
    let px = px.clamp(8, 256);
    // (on the overlay thread, where COM is set up, as the image list's pictures are)
    let mark = on_worker(move || {
        let mut info = SHSTOCKICONINFO { cbSize: std::mem::size_of::<SHSTOCKICONINFO>() as u32, ..Default::default() };
        // SAFETY: the struct is ours and sized as the call wants; the icon it hands out is destroyed below.
        unsafe {
            let size = if px <= 20 { SHGSI_SMALLICON } else { SHGSI_LARGEICON };
            SHGetStockIconInfo(SIID_SHIELD, SHGSI_ICON | size, &mut info).ok()?;
            let b = crate::dock::icons::hicon_to_bgra(info.hIcon);
            let _ = DestroyIcon(info.hIcon);
            b
        }
    })??;
    Some(stamp(px, &mark))
}

/// `mark` (BGRA) at half of a transparent `px` square, in its lower left corner.
fn stamp(px: u32, mark: &Bgra) -> Bgra {
    let side = (px / 2).max(8).min(px);
    let mut out = Bgra { width: px, height: px, data: vec![0u8; (px * px * 4) as usize] };
    if mark.width == 0 || mark.height == 0 {
        return out;
    }
    for y in 0..side {
        for x in 0..side {
            // nearest sample of the mark
            let sx = (x as u64 * mark.width as u64 / side as u64).min(mark.width as u64 - 1) as u32;
            let sy = (y as u64 * mark.height as u64 / side as u64).min(mark.height as u64 - 1) as u32;
            let s = ((sy * mark.width + sx) * 4) as usize;
            let d = (((px - side + y) * px + x) * 4) as usize;
            out.data[d..d + 4].copy_from_slice(&mark.data[s..s + 4]);
        }
    }
    out
}
