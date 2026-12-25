//! The small switches of the control centre's row of quick buttons that have something to switch: Windows' dark mode, Night light,
//! "keep the PC awake" and the power mode. (The other buttons of that row only open a page or a panel of Windows.)
//!
//! Each write is the user's press and nothing else.
//!
//! * DARK MODE is the two values Windows' own Settings write ("Choose your mode": the apps' and the system's), followed by the
//!   broadcast that tells the running programs. One button for both, as macOS has it.
//! * NIGHT LIGHT uses the user's CloudStore record because Windows has no public system-wide switch API; an unfamiliar record is
//!   left alone (#3059).
//! * KEEP AWAKE is `SetThreadExecutionState` (the screen stays on, the PC does not go to sleep by itself), which belongs to the
//!   thread that asked: a thread of its own holds it for as long as the button is lit and gives it back when it is pressed again.
//!   It is the dock's process that holds it, so it ends with the dock; nothing is written anywhere.
//! * THE POWER MODE (Settings > System > Power: best power efficiency, balanced, best performance) is the "overlay" of the active
//!   power plan. Its two calls are exports of `powrprof.dll` that Microsoft's headers do not declare, in every Windows since 10
//!   version 1709; they are looked up when first needed, so a Windows without them only has no such button. A power plan that
//!   has no overlays (High performance, Ultimate) answers the reading with an error or an all-zero GUID over a known actual
//!   overlay, and the button is left out too.

use std::sync::Mutex;
use std::sync::mpsc::{Sender, channel};
use std::time::{SystemTime, UNIX_EPOCH};

use windows::Win32::Foundation::{HMODULE, LPARAM, WPARAM};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Power::{ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState};
use windows::Win32::UI::WindowsAndMessaging::{HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE};
use windows::core::{GUID, s, w};
use windows_registry::{CURRENT_USER, Type};

// ------------------------------------------------------------------ dark mode

const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

/// The two values of a mode, as Windows' own Settings write them (1 is light).
pub fn theme_values(dark: bool) -> [(&'static str, u32); 2] {
    let light = u32::from(!dark);
    [("AppsUseLightTheme", light), ("SystemUsesLightTheme", light)]
}

/// Whether programs are in dark mode now (no value: Windows' default, light).
pub fn is_dark() -> bool {
    windows_registry::CURRENT_USER.open(PERSONALIZE).ok().and_then(|k| k.get_u32("AppsUseLightTheme").ok()) == Some(0)
}

/// The user pressed the button: switches Windows to dark or to light, on a thread of its own (telling every program takes a
/// moment).
pub fn set_dark(dark: bool) {
    let spawned = std::thread::Builder::new().name("rf-theme".into()).spawn(move || {
        let Ok(key) = windows_registry::CURRENT_USER.create(PERSONALIZE) else {
            log::warn!("theme: the key could not be opened");
            return;
        };
        for (name, value) in theme_values(dark) {
            if let Err(e) = key.set_u32(name, value) {
                log::warn!("theme: {name} was not written: {e}");
            }
        }
        unsafe {
            // (what Windows' own Settings send; a program that does not answer is not waited for)
            let what = w!("ImmersiveColorSet");
            let _ = SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(what.as_ptr() as isize), SMTO_ABORTIFHUNG, 200, None);
        }
    });
    if let Err(e) = spawned {
        log::warn!("theme: the thread did not start: {e}");
    }
}

// ------------------------------------------------------------------ Night light

const NIGHT_LIGHT_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\CloudStore\Store\DefaultAccount\Current\default$windows.data.bluelightreduction.bluelightreductionstate\windows.data.bluelightreduction.bluelightreductionstate";
const NIGHT_LIGHT_VALUE: &str = "Data";
const NIGHT_LIGHT_TIME: usize = 10;
const NIGHT_LIGHT_LENGTH: usize = 18;
const NIGHT_LIGHT_PAYLOAD: usize = 19;
const NIGHT_LIGHT_FLAG: usize = 23;
const NIGHT_LIGHT_MAGIC: [u8; 4] = [0x43, 0x42, 0x01, 0x00];
static NIGHT_LIGHT_WRITE: Mutex<()> = Mutex::new(());

fn night_light_data() -> Option<Vec<u8>> {
    let key = CURRENT_USER.open(NIGHT_LIGHT_KEY).ok()?;
    if key.get_type(NIGHT_LIGHT_VALUE).ok()? != Type::Bytes {
        return None;
    }
    key.get_value(NIGHT_LIGHT_VALUE).ok().map(|value| value.to_vec())
}

/// Whether Windows' CloudStore record says Night light is on, or `None` if it is absent or unfamiliar.
pub fn night_light_state() -> Option<bool> {
    parse_night_light(&night_light_data()?)
}

fn parse_night_light(data: &[u8]) -> Option<bool> {
    let known = data.len() > NIGHT_LIGHT_FLAG + 2
        && data[..4] == NIGHT_LIGHT_MAGIC
        && data[8..NIGHT_LIGHT_TIME] == [0x2A, 0x06]
        && data[NIGHT_LIGHT_TIME..NIGHT_LIGHT_TIME + 4].iter().all(|byte| byte & 0x80 != 0)
        && data[NIGHT_LIGHT_TIME + 4] & 0x80 == 0
        && data[15..NIGHT_LIGHT_LENGTH] == [0x2A, 0x2B, 0x0E]
        && data[NIGHT_LIGHT_LENGTH] < 0x7E
        && data[NIGHT_LIGHT_LENGTH] >= (NIGHT_LIGHT_FLAG + 2 - NIGHT_LIGHT_PAYLOAD) as u8
        && NIGHT_LIGHT_PAYLOAD + data[NIGHT_LIGHT_LENGTH] as usize <= data.len()
        && data[NIGHT_LIGHT_PAYLOAD..NIGHT_LIGHT_FLAG] == NIGHT_LIGHT_MAGIC;
    if !known {
        return None;
    }
    match &data[NIGHT_LIGHT_FLAG..NIGHT_LIGHT_FLAG + 2] {
        [0x10, 0x00] => Some(true),
        [0xD0, 0x0A] => Some(false),
        _ => None,
    }
}

fn flipped_night_light(data: &[u8], now: u64) -> Option<(Vec<u8>, bool)> {
    let on = parse_night_light(data)?;
    let mut updated = data.to_vec();
    if on {
        if updated[NIGHT_LIGHT_LENGTH] < 2 {
            return None;
        }
        updated.drain(NIGHT_LIGHT_FLAG..NIGHT_LIGHT_FLAG + 2);
        updated[NIGHT_LIGHT_LENGTH] -= 2;
    } else {
        updated.splice(NIGHT_LIGHT_FLAG..NIGHT_LIGHT_FLAG, [0x10, 0x00]);
        updated[NIGHT_LIGHT_LENGTH] += 2;
    }

    let old = (0..5).fold(0u64, |time, i| time | ((data[NIGHT_LIGHT_TIME + i] & 0x7F) as u64) << (7 * i));
    let time = now.max(old + 1);
    for i in 0..5 {
        updated[NIGHT_LIGHT_TIME + i] = (time >> (7 * i)) as u8 & 0x7F | if i < 4 { 0x80 } else { 0 };
    }
    Some((updated, !on))
}

/// The user pressed the button. Windows has no public Night light toggle API, so this updates its
/// known CloudStore state record; unfamiliar or unavailable records are left untouched.
pub fn toggle_night_light() -> Option<bool> {
    let Ok(_write) = NIGHT_LIGHT_WRITE.lock() else {
        log::warn!("night light: the state lock is poisoned");
        return None;
    };
    let Some(data) = night_light_data() else {
        log::warn!("night light: Windows' state record is unavailable");
        return None;
    };
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs());
    let Some((updated, on)) = flipped_night_light(&data, now) else {
        log::warn!("night light: Windows' state record has an unfamiliar format");
        return None;
    };
    let key = match CURRENT_USER.create(NIGHT_LIGHT_KEY) {
        Ok(key) => key,
        Err(e) => {
            log::warn!("night light: the state key could not be opened for writing: {e}");
            return None;
        }
    };
    if let Err(e) = key.set_bytes(NIGHT_LIGHT_VALUE, Type::Bytes, &updated) {
        log::warn!("night light: Windows' state was not changed: {e}");
        return None;
    }
    Some(on)
}

// ------------------------------------------------------------------ keep awake

/// The thread that holds the PC awake is told to let go by this sender being dropped.
static AWAKE: Mutex<Option<Sender<()>>> = Mutex::new(None);

pub fn is_awake() -> bool {
    AWAKE.lock().map(|h| h.is_some()).unwrap_or(false)
}

/// The user pressed the button: holds the screen and the PC awake, or lets go.
pub fn set_awake(on: bool) {
    let Ok(mut hold) = AWAKE.lock() else { return };
    match (on, hold.is_some()) {
        (true, false) => {
            let (tx, rx) = channel::<()>();
            let spawned = std::thread::Builder::new().name("rf-awake".into()).spawn(move || unsafe {
                SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED);
                // (until the sender goes)
                let _ = rx.recv();
                SetThreadExecutionState(ES_CONTINUOUS);
            });
            match spawned {
                Ok(_) => *hold = Some(tx),
                Err(e) => log::warn!("awake: the thread did not start: {e}"),
            }
        }
        (false, true) => *hold = None,
        _ => {}
    }
}

// ------------------------------------------------------------------ the power mode

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerMode {
    Efficiency,
    Balanced,
    Performance,
}

const EFFICIENCY: GUID = GUID::from_u128(0x961cc777_2547_4f9d_8174_7d86181b8a7a);
const PERFORMANCE: GUID = GUID::from_u128(0xded574b5_45a0_4f42_8737_46345c09c238);

/// The mode an overlay is. The plan with no overlay over it is "balanced"; an overlay this does not know (older Windows had a
/// fourth between two of these) is shown as balanced too, and a press from there goes on to "performance".
pub fn mode_of(overlay: &GUID) -> PowerMode {
    if *overlay == EFFICIENCY {
        PowerMode::Efficiency
    } else if *overlay == PERFORMANCE {
        PowerMode::Performance
    } else {
        PowerMode::Balanced
    }
}

pub fn overlay_of(mode: PowerMode) -> GUID {
    match mode {
        PowerMode::Efficiency => EFFICIENCY,
        PowerMode::Balanced => GUID::zeroed(),
        PowerMode::Performance => PERFORMANCE,
    }
}

/// What a press on the button goes to: balanced, performance, efficiency, and round again.
pub fn next_mode(now: PowerMode) -> PowerMode {
    match now {
        PowerMode::Balanced => PowerMode::Performance,
        PowerMode::Performance => PowerMode::Efficiency,
        PowerMode::Efficiency => PowerMode::Balanced,
    }
}

type OverlayCall = unsafe extern "system" fn(*mut GUID) -> u32;

/// One of `powrprof.dll`'s two calls, looked up by name (see the module docs).
fn overlay_call(name: windows::core::PCSTR) -> Option<OverlayCall> {
    unsafe {
        let lib: HMODULE = LoadLibraryW(w!("powrprof.dll")).ok()?;
        let f = GetProcAddress(lib, name)?;
        // SAFETY: both exports take one pointer to a GUID and return a Win32 error code
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, OverlayCall>(f))
    }
}

/// The mode from the two readings, or `None` where there is none to show. A plan with no overlays does not always answer
/// the effective reading with an error: on Ultimate Performance it can succeed with an all-zero GUID while the actual
/// overlay is performance (#5451), and reading that zero as balanced put the button back to "balanced" seconds after a
/// press. An effective zero over a known actual overlay is that case, so the button is left out, as intended above.
pub fn mode_from(effective: &GUID, actual: &GUID) -> Option<PowerMode> {
    if *effective == GUID::zeroed() && (*actual == EFFICIENCY || *actual == PERFORMANCE) {
        None
    } else {
        Some(mode_of(effective))
    }
}

/// The power mode now; `None` where Windows has none to tell (see the module docs).
pub fn power_mode() -> Option<PowerMode> {
    let read = overlay_call(s!("PowerGetEffectiveOverlayScheme"))?;
    let mut overlay = GUID::zeroed();
    if unsafe { read(&mut overlay) } != 0 {
        return None;
    }
    // (the actual overlay only tells the overlay-less plan apart, see mode_from; without it the old reading stands)
    let mut actual = GUID::zeroed();
    if let Some(read_actual) = overlay_call(s!("PowerGetActualOverlayScheme")) {
        if unsafe { read_actual(&mut actual) } != 0 {
            actual = GUID::zeroed();
        }
    }
    mode_from(&overlay, &actual)
}

/// The user pressed the button: asks Windows for that power mode. True when Windows took it.
pub fn set_power_mode(mode: PowerMode) -> bool {
    let Some(write) = overlay_call(s!("PowerSetActiveOverlayScheme")) else { return false };
    let mut overlay = overlay_of(mode);
    let code = unsafe { write(&mut overlay) };
    if code != 0 {
        log::warn!("power mode: Windows did not take {mode:?} ({code})");
    }
    code == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    const NIGHT_LIGHT_ON: [u8; 43] = [
        0x43, 0x42, 0x01, 0x00, 0x0A, 0x02, 0x01, 0x00, 0x2A, 0x06, 0xE6, 0xA6, 0xAD, 0xD9, 0x06, 0x2A, 0x2B, 0x0E,
        0x15, 0x43, 0x42, 0x01, 0x00, 0x10, 0x00, 0xD0, 0x0A, 0x02, 0xC6, 0x14, 0xBE, 0xCE, 0xB3, 0x96, 0x95, 0xD3,
        0xE4, 0xEE, 0x01, 0x00, 0x00, 0x00, 0x00,
    ];

    #[test]
    fn night_light_state_flips_without_changing_unknown_records() {
        assert_eq!(parse_night_light(&NIGHT_LIGHT_ON), Some(true));
        let (off, state) = flipped_night_light(&NIGHT_LIGHT_ON, 0).unwrap();
        assert!(!state);
        assert_eq!(off.len(), 41);
        assert_eq!(parse_night_light(&off), Some(false));
        assert_eq!(off[NIGHT_LIGHT_TIME], NIGHT_LIGHT_ON[NIGHT_LIGHT_TIME] + 1);

        let (on, state) = flipped_night_light(&off, 0).unwrap();
        assert!(state);
        assert_eq!(parse_night_light(&on), Some(true));
        assert_eq!(&on[NIGHT_LIGHT_FLAG..], &NIGHT_LIGHT_ON[NIGHT_LIGHT_FLAG..]);

        assert_eq!(parse_night_light(&[]), None);
        assert_eq!(flipped_night_light(&NIGHT_LIGHT_ON[..24], 0), None);
        let mut unknown = NIGHT_LIGHT_ON;
        unknown[NIGHT_LIGHT_FLAG] = 0;
        assert_eq!(flipped_night_light(&unknown, 0), None);
        let mut short_payload = NIGHT_LIGHT_ON;
        short_payload[NIGHT_LIGHT_LENGTH] = 5;
        assert_eq!(flipped_night_light(&short_payload, 0), None);
    }

    #[test]
    fn dark_mode_is_the_two_values_windows_writes() {
        assert_eq!(theme_values(true), [("AppsUseLightTheme", 0), ("SystemUsesLightTheme", 0)]);
        assert_eq!(theme_values(false), [("AppsUseLightTheme", 1), ("SystemUsesLightTheme", 1)]);
    }

    #[test]
    fn the_pc_is_held_awake_while_asked_and_let_go_after() {
        assert!(!is_awake());
        set_awake(true);
        assert!(is_awake());
        // (asked again: still one hold)
        set_awake(true);
        assert!(is_awake());
        set_awake(false);
        assert!(!is_awake());
        set_awake(false);
        assert!(!is_awake());
    }

    #[test]
    fn the_power_modes_are_three_overlays_and_a_press_goes_round_them() {
        for m in [PowerMode::Efficiency, PowerMode::Balanced, PowerMode::Performance] {
            assert_eq!(mode_of(&overlay_of(m)), m);
        }
        assert_eq!(overlay_of(PowerMode::Balanced), GUID::zeroed());
        // an overlay nobody here knows is shown as balanced
        assert_eq!(mode_of(&GUID::from_u128(0x3af9b8d9_7c97_431d_ad78_34a8bfea439f)), PowerMode::Balanced);
        let mut m = PowerMode::Balanced;
        let mut seen = Vec::new();
        for _ in 0..3 {
            m = next_mode(m);
            seen.push(m);
        }
        assert_eq!(seen, [PowerMode::Performance, PowerMode::Efficiency, PowerMode::Balanced]);
    }

    #[test]
    fn an_overlay_less_plan_is_not_read_as_balanced() {
        // #5451: effective zero over an actual performance overlay (Ultimate Performance) leaves the button out
        assert_eq!(mode_from(&GUID::zeroed(), &PERFORMANCE), None);
        assert_eq!(mode_from(&GUID::zeroed(), &EFFICIENCY), None);
        // a balanced plan reads zero over zero, and a set overlay reads as itself
        assert_eq!(mode_from(&GUID::zeroed(), &GUID::zeroed()), Some(PowerMode::Balanced));
        assert_eq!(mode_from(&PERFORMANCE, &PERFORMANCE), Some(PowerMode::Performance));
        assert_eq!(mode_from(&EFFICIENCY, &PERFORMANCE), Some(PowerMode::Efficiency));
    }

    /// On the PC it is run on, by hand: what Windows says (nothing is changed).
    #[test]
    #[ignore = "reads the theme and the power mode of the PC it runs on; run by hand"]
    fn what_this_pc_says() {
        println!("dark {} power mode {:?}", is_dark(), power_mode());
    }
}
