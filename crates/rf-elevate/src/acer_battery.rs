//! The battery charge limit of an Acer laptop: the firmware's "battery health" mode, which stops charging at 80 % (what Acer Care
//! Center and AcerSense turn on and off). The firmware offers it through a WMI class of its own, `root\WMI:BatteryControl`
//! (GUID 79772EC5-04B1-4bfd-843C-61E7F77B6CC9): method 20 reads which functions it has and their state, method 21 turns one on or off.
//! The same two calls the Linux driver acer-wmi-battery makes; nothing of it is copied here (it is GPL), only the firmware's interface
//! as Windows describes it in the class itself.
//!
//! WHY HERE: Windows keeps that class from a normal process (even reading it is "access denied"), so it is a job for the helper. The
//! helper sends the one function (health mode, mask 1) and on or off, nothing of the caller's: the calibration (mask 2) and the
//! reserved bytes are never sent anything but what is written here.
//!
//! On a PC without the class (any other make, an Acer without the function) every call answers `Unsupported`, and nothing is written.

use windows::Win32::Foundation::{E_FAIL, E_OUTOFMEMORY};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE};
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayGetElement};
use windows::Win32::System::Variant::{VARENUM, VARIANT, VT_ARRAY, VT_BSTR, VT_I2, VT_I4, VT_UI1, VT_UI2, VariantClear};
use windows::Win32::System::Wmi::{IWbemClassObject, IWbemLocator, IWbemServices, WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_GENERIC_FLAG_TYPE, WBEM_INFINITE, WbemLocator};
use windows::core::{BSTR, HSTRING, PCWSTR, Result};

use crate::{ChargeLimit, charge_limit_from};

const CLASS: &str = "BatteryControl";
/// The firmware counts its batteries from 1; a laptop has the one.
const BATTERY: u8 = 1;
/// The function list's bit for the health mode (2 is the calibration, which is never sent).
const HEALTH_MODE: u8 = 1;

/// The class's one instance and the class itself (whose methods give the shape of the arguments).
struct Firmware {
    services: IWbemServices,
    class: IWbemClassObject,
    path: BSTR,
}

/// Connects to `root\WMI` and finds the class's instance. `Ok(None)`: the PC has no such class.
fn open() -> Result<Option<Firmware>> {
    unsafe {
        // (an apartment set up already on this thread is fine: WMI works in either)
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
        let services = locator.ConnectServer(&BSTR::from(r"ROOT\WMI"), &BSTR::new(), &BSTR::new(), &BSTR::new(), 0, &BSTR::new(), None)?;
        // (the provider acts for the caller: it has to be allowed to; 10 is RPC_C_AUTHN_WINNT, 0 RPC_C_AUTHZ_NONE)
        CoSetProxyBlanket(&services, 10, 0, PCWSTR::null(), RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE)?;
        let mut class = None;
        if services.GetObject(&BSTR::from(CLASS), WBEM_GENERIC_FLAG_TYPE(0), None, Some(&mut class), None).is_err() {
            return Ok(None);
        }
        let Some(class) = class else { return Ok(None) };
        let rows = services.ExecQuery(&BSTR::from("WQL"), &BSTR::from(format!("SELECT * FROM {CLASS}")), WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY, None)?;
        let mut one = [None];
        let mut got = 0u32;
        let _ = rows.Next(WBEM_INFINITE, &mut one, &mut got);
        let Some(instance) = one[0].take().filter(|_| got == 1) else { return Ok(None) };
        let mut p = VARIANT::default();
        instance.Get(&HSTRING::from("__PATH"), 0, &mut p, None, None)?;
        let inner = &*p.Anonymous.Anonymous;
        // (a copy of the text: the VARIANT frees its own in `VariantClear`)
        let path = (inner.vt == VT_BSTR).then(|| (*inner.Anonymous.bstrVal).clone());
        let _ = VariantClear(&mut p);
        let Some(path) = path.filter(|s| !s.is_empty()) else { return Ok(None) };
        Ok(Some(Firmware { services, class, path }))
    }
}

/// A `uint8` argument.
fn byte(b: u8) -> VARIANT {
    let mut v = VARIANT::default();
    // SAFETY: a VARIANT of type VT_UI1 holds its byte in `bVal`
    unsafe {
        let inner = &mut *v.Anonymous.Anonymous;
        inner.vt = VT_UI1;
        inner.Anonymous.bVal = b;
    }
    v
}

/// A `uint8[n]` argument of zeros (the reserved bytes).
fn zeros(n: u32) -> Result<VARIANT> {
    // SAFETY: the array is made zeroed by Windows and handed to the VARIANT, which frees it in `VariantClear`
    unsafe {
        let psa = SafeArrayCreateVector(VT_UI1, 0, n);
        if psa.is_null() {
            return Err(E_OUTOFMEMORY.into());
        }
        let mut v = VARIANT::default();
        let inner = &mut *v.Anonymous.Anonymous;
        inner.vt = VARENUM(VT_ARRAY.0 | VT_UI1.0);
        inner.Anonymous.parray = psa;
        Ok(v)
    }
}

/// Reads a number of the method's answer (WMI gives a `uint8` as VT_UI1 and a `uint16` as VT_I4 in practice; any of them is taken),
/// or, for an array, its first element.
fn number(out: &IWbemClassObject, name: &str) -> Option<u32> {
    let mut v = VARIANT::default();
    unsafe {
        out.Get(&HSTRING::from(name), 0, &mut v, None, None).ok()?;
        let inner = &*v.Anonymous.Anonymous;
        let n = match inner.vt {
            VT_UI1 => Some(u32::from(inner.Anonymous.bVal)),
            VT_UI2 => Some(u32::from(inner.Anonymous.uiVal)),
            VT_I2 => Some(inner.Anonymous.iVal as u16 as u32),
            VT_I4 => Some(inner.Anonymous.lVal as u32),
            vt if vt.0 == VT_ARRAY.0 | VT_UI1.0 && !inner.Anonymous.parray.is_null() => {
                let mut b = 0u8;
                SafeArrayGetElement(inner.Anonymous.parray, &0, (&mut b as *mut u8).cast()).ok().map(|_| u32::from(b))
            }
            _ => None,
        };
        let _ = VariantClear(&mut v);
        n
    }
}

/// Runs `method` on the instance with `args` (name, value), the rest of its arguments left as the class says.
fn call(fw: &Firmware, method: &str, args: &mut [(&str, VARIANT)]) -> Result<IWbemClassObject> {
    unsafe {
        let mut shape = None;
        fw.class.GetMethod(&HSTRING::from(method), 0, &mut shape, std::ptr::null_mut())?;
        let input = shape.ok_or_else(|| windows::core::Error::from(E_FAIL))?.SpawnInstance(0)?;
        let mut put = Ok(());
        for (name, v) in args.iter() {
            if put.is_ok() {
                put = input.Put(&HSTRING::from(*name), 0, v, 0);
            }
        }
        for (_, v) in args.iter_mut() {
            let _ = VariantClear(v);
        }
        put?;
        let mut out = None;
        fw.services.ExecMethod(&fw.path, &BSTR::from(method), WBEM_GENERIC_FLAG_TYPE(0), None, &input, Some(&mut out), None)?;
        out.ok_or_else(|| E_FAIL.into())
    }
}

fn status(fw: &Firmware) -> Result<ChargeLimit> {
    let out = call(fw, "GetBatteryHealthControlStatus", &mut [("uBatteryNo", byte(BATTERY)), ("uFunctionQuery", byte(1)), ("uReserved", zeros(2)?)])?;
    let list = number(&out, "uFunctionList").ok_or_else(|| windows::core::Error::from(E_FAIL))?;
    let state = number(&out, "uFunctionStatus").unwrap_or(0);
    Ok(charge_limit_from(list as u8, state as u8))
}

/// The charge limit as the firmware has it now.
pub fn read() -> Result<ChargeLimit> {
    match open()? {
        Some(fw) => status(&fw),
        None => Ok(ChargeLimit::Unsupported),
    }
}

/// Turns the charge limit on or off, and reads it again: the state it has now. A firmware without the function is not written to.
pub fn set(on: bool) -> Result<ChargeLimit> {
    let Some(fw) = open()? else { return Ok(ChargeLimit::Unsupported) };
    if status(&fw)? == ChargeLimit::Unsupported {
        return Ok(ChargeLimit::Unsupported);
    }
    let out = call(
        &fw,
        "SetBatteryHealthControl",
        &mut [("uBatteryNo", byte(BATTERY)), ("uFunctionMask", byte(HEALTH_MODE)), ("uFunctionStatus", byte(u8::from(on))), ("uReservedIn", zeros(5)?)],
    )?;
    // (0 is done; the firmware says nothing else of what another number means)
    if number(&out, "uReturn").is_some_and(|r| r != 0) {
        return Err(E_FAIL.into());
    }
    let now = status(&fw)?;
    if now == if on { ChargeLimit::On } else { ChargeLimit::Off } {
        keep_care_center_in_step(on);
    }
    Ok(now)
}

/// Writes the health mode just set into Acer Care Center's own settings, when it has them, so its service does not set its old
/// value again after a Windows or BIOS update ([`crate::care_center_with_health_mode`] says why). Nothing else of the file changes;
/// without Care Center there is no file and nothing is written. A failure leaves the firmware as it was set.
fn keep_care_center_in_step(on: bool) {
    let root = std::env::var_os("ProgramData").unwrap_or_else(|| "C:\\ProgramData".into());
    let path = std::path::Path::new(&root).join("Acer").join("CC").join("settings.json");
    let Ok(text) = std::fs::read_to_string(&path) else { return };
    if let Some(new) = crate::care_center_with_health_mode(&text, on) {
        let _ = std::fs::write(&path, new);
    }
}
