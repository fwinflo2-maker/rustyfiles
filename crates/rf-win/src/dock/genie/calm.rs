//! The minimizing window's own DWM transition: off for the length of its flight, back afterwards.
//!
//! Ported from MacDock `Genie.cs` (`CalmWindow`, `UncalmWindow`, `UncalmAll`) on the experiment branch. Only the window being
//! flown has its transitions turned off; maximize, snap and every other window keep theirs.

use std::ffi::c_void;
use std::mem::size_of;

use windows::Win32::Foundation::{HWND, LPARAM};
use windows::core::BOOL;
use windows::Win32::Graphics::Dwm::{DWMWA_TRANSITIONS_FORCEDISABLED, DwmSetWindowAttribute};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, SPI_SETANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
};

/// Turns the source window's DWM transition off (MacDock `CalmWindow`).
pub fn calm(hwnd: isize) {
    set(hwnd, 1);
}

/// Turns it back on (MacDock `UncalmWindow`).
pub fn uncalm(hwnd: isize) {
    set(hwnd, 0);
}

/// Repairs every top-level window a helper that died left calmed (MacDock `UncalmAll`).
pub fn uncalm_all() {
    let _ = unsafe { EnumWindows(Some(uncalm_proc), LPARAM(0)) };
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

fn set(hwnd: isize, value: i32) {
    if hwnd == 0 {
        return;
    }
    let _ = unsafe {
        DwmSetWindowAttribute(
            HWND(hwnd as *mut _),
            DWMWA_TRANSITIONS_FORCEDISABLED,
            &value as *const i32 as *const c_void,
            size_of::<i32>() as u32,
        )
    };
}

unsafe extern "system" fn uncalm_proc(hwnd: HWND, _: LPARAM) -> BOOL {
    set(hwnd.0 as isize, 0);
    true.into()
}
