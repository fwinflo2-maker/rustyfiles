//! The battery charge limit of a Lenovo laptop (Legion, IdeaPad, Yoga, LOQ): the firmware's "conservation mode", which Lenovo Vantage
//! turns on and off. It stops charging at 60 to 80 %, depending on the model; the firmware does not say where, and the level cannot
//! be set. No model is named or looked for here: whichever laptop's driver answers has the limit.
//!
//! The firmware is reached through Lenovo's power driver (`\\.\EnergyDrv`, AcpiVpc.sys, installed with the laptop's own drivers): one
//! request takes a number and gives the state back. The numbers and the state's bits are those the Linux driver ideapad-laptop
//! names for the same firmware (GBMD and SBMC); nothing of it is copied here (it is GPL), only the interface.
//!
//! WHY NOT THROUGH THE ADMINISTRATOR HELPER, as Acer's is: this driver answers a normal process, for reading and for writing.
//!
//! A PC without the driver (any other make; ThinkPads have an interface of their own) answers `None`, and nothing is written.

use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
use windows::Win32::System::IO::DeviceIoControl;
use windows::core::{PCWSTR, w};

/// Lenovo's power driver.
const DEVICE: PCWSTR = w!(r"\\.\EnergyDrv");

/// The driver's request about the charge mode (its code asks for no access rights, so the device is opened without any).
const CHARGE_MODE: u32 = 0x8310_20F8;

/// What is asked of the firmware.
const READ: u32 = 0xFF;
const LIMIT_ON: u32 = 3;
const LIMIT_OFF: u32 = 5;
const RAPID_OFF: u32 = 8;

/// The state's bits.
const RAPID_IS_ON: u32 = 1 << 2;
const LIMIT_IS_ON: u32 = 1 << 5;

/// Whether the limit is on in the firmware's `state`; `None` for an empty answer, which says nothing of the battery. Pure.
fn limit_from(state: u32) -> Option<bool> {
    (state != 0).then_some(state & LIMIT_IS_ON != 0)
}

/// What to send, in order, to turn the limit `on` from `state`. Rapid charge and the limit exclude each other in the firmware, so
/// rapid charge goes off first; turning the limit off leaves the ordinary charging. Nothing when it is already as asked. Pure.
fn requests(state: u32, on: bool) -> &'static [u32] {
    match (limit_from(state), on) {
        (Some(false), true) if state & RAPID_IS_ON != 0 => &[RAPID_OFF, LIMIT_ON],
        (Some(false), true) => &[LIMIT_ON],
        (Some(true), false) => &[LIMIT_OFF],
        _ => &[],
    }
}

/// The open driver.
struct Driver(HANDLE);

impl Drop for Driver {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by `open` and is closed once
        let _ = unsafe { CloseHandle(self.0) };
    }
}

impl Driver {
    fn open(device: PCWSTR) -> Option<Driver> {
        // SAFETY: a constant name; the handle is owned by the `Driver`
        unsafe { CreateFileW(device, 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) }.ok().map(Driver)
    }

    /// Asks for the state. `None`: refused, or not the four bytes of a state.
    fn state(&self) -> Option<u32> {
        let (state, got) = self.send(READ)?;
        (got == 4).then_some(state)
    }

    /// Sends one number; what the driver gave back and how many bytes of it (a write need not give any). `None`: refused.
    fn send(&self, number: u32) -> Option<(u32, u32)> {
        let (mut state, mut got) = (0u32, 0u32);
        // SAFETY: both buffers are four bytes, live through the call, and the call is told their size
        unsafe { DeviceIoControl(self.0, CHARGE_MODE, Some((&raw const number).cast()), 4, Some((&raw mut state).cast()), 4, Some(&mut got), None) }.ok()?;
        Some((state, got))
    }
}

/// Whether the charge limit is on. `None`: this PC has no such limit. Blocking (the firmware answers): not on the interface's thread.
pub fn read() -> Option<bool> {
    read_at(DEVICE)
}

fn read_at(device: PCWSTR) -> Option<bool> {
    limit_from(Driver::open(device)?.state()?)
}

/// Turns the charge limit on or off; the state the firmware has afterwards, which is not `on` when it did not take it. `None`: this
/// PC has no such limit (nothing is written then). Blocking, up to half a second: not on the interface's thread.
pub fn set(on: bool) -> Option<bool> {
    set_at(DEVICE, on)
}

fn set_at(device: PCWSTR, on: bool) -> Option<bool> {
    let driver = Driver::open(device)?;
    let state = driver.state()?;
    limit_from(state)?;
    for &number in requests(state, on) {
        if driver.send(number).is_none() {
            log::warn!("charge limit: Lenovo's driver refused request {number}");
        }
    }
    // (the firmware may take a moment to say the new state)
    let mut now = limit_from(driver.state()?)?;
    for _ in 0..10 {
        if now == on {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
        now = limit_from(driver.state()?)?;
    }
    if now == on {
        keep_vantage_in_step(on);
    }
    Some(now)
}

/// Writes the mode just set into Lenovo Vantage's own settings, when it has them: Vantage keeps the mode there for the signed-in user,
/// and would go on with its old one. Only values that exist are changed; without Vantage nothing is written.
fn keep_vantage_in_step(on: bool) {
    let Ok(key) = windows_registry::CURRENT_USER.options().read().write().open(r"Software\Lenovo\VantageService\AddinData\IdeaNotebookAddin") else { return };
    for (name, value) in vantage_values(on) {
        if key.get_string(name).is_ok_and(|old| old != value) {
            let _ = key.set_string(name, value);
        }
    }
}

/// Vantage's words for the mode. (Rapid charge is off either way: the limit excludes it, and turning the limit off does not bring it.)
fn vantage_values(on: bool) -> [(&'static str, &'static str); 3] {
    [("BatteryChargeMode", if on { "Storage" } else { "Normal" }), ("ConservationMode", if on { "On" } else { "Off" }), ("RapidChargeMode", "Off")]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a firmware may say beside the limit and rapid charge: other bits, which differ by the model and are not looked at.
    const OTHER_BITS: [u32; 4] = [1 << 9, 1 << 17, 0x1086_0000, !(LIMIT_IS_ON | RAPID_IS_ON)];

    #[test]
    fn the_limit_is_read_from_its_own_bit_whatever_else_the_firmware_says() {
        for other in OTHER_BITS {
            assert_eq!(limit_from(other | LIMIT_IS_ON), Some(true), "{other:08x}");
            assert_eq!(limit_from(other), Some(false), "{other:08x}");
            assert_eq!(limit_from(other | RAPID_IS_ON), Some(false), "{other:08x}: rapid charge is not the limit");
        }
        assert_eq!(limit_from(0), None, "an empty answer says nothing");
    }

    #[test]
    fn rapid_charge_goes_off_before_the_limit_goes_on() {
        for other in OTHER_BITS {
            assert_eq!(requests(other, true), [LIMIT_ON]);
            assert_eq!(requests(other | RAPID_IS_ON, true), [RAPID_OFF, LIMIT_ON]);
            assert_eq!(requests(other | LIMIT_IS_ON, false), [LIMIT_OFF]);
        }
    }

    #[test]
    fn nothing_is_sent_when_it_is_as_asked_or_not_known() {
        for other in OTHER_BITS {
            assert!(requests(other | LIMIT_IS_ON, true).is_empty());
            assert!(requests(other, false).is_empty());
        }
        assert!(requests(0, true).is_empty() && requests(0, false).is_empty());
    }

    #[test]
    fn a_pc_without_lenovos_driver_has_no_limit() {
        let missing = w!(r"\\.\RustyfilesNoSuchDriver");
        assert_eq!((read_at(missing), set_at(missing, true), set_at(missing, false)), (None, None, None));
    }

    /// Turns the limit of the laptop it runs on and puts it back. By hand only (`--ignored`), as it changes the firmware for a
    /// moment; on a PC without the limit it does nothing and passes.
    #[test]
    #[ignore]
    fn a_lenovos_limit_turns_and_comes_back() {
        let Some(was) = read() else {
            println!("skipped: this PC has no Lenovo charge limit");
            return;
        };
        let turned = set(!was);
        let back = set(was);
        println!("was {was}, turned {turned:?}, back {back:?}");
        assert_eq!((turned, back, read()), (Some(!was), Some(was), Some(was)));
    }
}
