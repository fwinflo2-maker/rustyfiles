//! The minimizing window's own DWM transition: off for the length of its flight, back afterwards.
//!
//! Ported from MacDock `Genie.cs` (`CalmWindow`, `UncalmWindow`, `UncalmAll`) on the experiment branch. Only the window being
//! flown has its transitions turned off; maximize, snap and every other window keep theirs. `UncalmAll` in MacDock walked
//! every top-level window; this keeps the set of windows it calmed instead and turns only those back on, so a window that
//! another program (or rustyfiles itself: the stand-in and the compositor overlays are calmed the same way) set the flag on
//! keeps it.

use std::ffi::c_void;
use std::mem::size_of;
use std::sync::Mutex;

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{DWMWA_TRANSITIONS_FORCEDISABLED, DwmSetWindowAttribute};
use windows::Win32::UI::WindowsAndMessaging::{SPI_SETANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW};

/// The windows this process has calmed and not yet turned back on.
static CALMED: Mutex<Vec<isize>> = Mutex::new(Vec::new());

/// Turns the source window's DWM transition off (MacDock `CalmWindow`).
pub fn calm(hwnd: isize) {
    if hwnd != 0 && set(hwnd, 1) {
        track(&mut CALMED.lock().unwrap_or_else(|p| p.into_inner()), hwnd);
    }
}

/// Turns it back on (MacDock `UncalmWindow`). Only a window this process calmed is touched: a window whose
/// `DWMWA_TRANSITIONS_FORCEDISABLED` was set by someone else keeps it.
pub fn uncalm(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    let mut calmed = CALMED.lock().unwrap_or_else(|p| p.into_inner());
    if untrack(&mut calmed, hwnd) {
        set(hwnd, 0);
    }
}

/// Turns back on only the windows this process calmed (the engine is ending, or a helper died). Windows that were already
/// calmed when the effect first saw them, and the effect's own overlays, are not touched: `calm` records only what it set.
pub fn uncalm_calmed() {
    let windows = {
        let mut calmed = CALMED.lock().unwrap_or_else(|p| p.into_inner());
        std::mem::take(&mut *calmed)
    };
    for hwnd in windows {
        set(hwnd, 0);
    }
}

fn track(calmed: &mut Vec<isize>, hwnd: isize) {
    if !calmed.contains(&hwnd) {
        calmed.push(hwnd);
    }
}

fn untrack(calmed: &mut Vec<isize>, hwnd: isize) -> bool {
    let before = calmed.len();
    calmed.retain(|h| *h != hwnd);
    calmed.len() != before
}

/// An older helper (the C# build) may have switched this session's own animation setting off to keep Windows' minimize
/// transition out of the effect, and left a marker in `%TEMP%`. That stopped maximize and every other animation too. Put the
/// session setting back once, as the C# helper did (`RestoreSystemAnimation`); the new implementation never turns it off.
pub fn restore_session_animation() {
    let marker = std::env::temp_dir().join("rustyfiles-genie-anim-suppressed");
    if !marker.exists() {
        return;
    }
    #[repr(C)]
    struct AnimationInfo {
        cb_size: u32,
        min_animate: i32,
    }
    let mut info = AnimationInfo { cb_size: size_of::<AnimationInfo>() as u32, min_animate: 1 };
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_SETANIMATION,
            info.cb_size,
            Some(&mut info as *mut AnimationInfo as *mut c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    if ok.is_ok() {
        let _ = std::fs::remove_file(marker);
        log::info!("genie: restored the session animation setting an older helper had turned off");
    }
}

/// True when DWM took the attribute.
fn set(hwnd: isize, value: i32) -> bool {
    if hwnd == 0 {
        return false;
    }
    unsafe {
        DwmSetWindowAttribute(
            HWND(hwnd as *mut _),
            DWMWA_TRANSITIONS_FORCEDISABLED,
            &value as *const i32 as *const c_void,
            size_of::<i32>() as u32,
        )
    }
    .is_ok()
}

#[cfg(test)]
mod tests {
    use super::{track, untrack};

    #[test]
    fn a_window_is_remembered_once_and_forgotten_when_uncalmed() {
        let mut calmed = Vec::new();
        track(&mut calmed, 7);
        track(&mut calmed, 9);
        track(&mut calmed, 7);
        assert_eq!(calmed, vec![7, 9]);
        assert!(untrack(&mut calmed, 7));
        assert_eq!(calmed, vec![9], "a window that was not tracked is left alone");
        assert!(!untrack(&mut calmed, 11));
        assert_eq!(calmed, vec![9]);
    }
}