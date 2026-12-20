use anyhow::{Context, Result};
use gpui_util::ResultExt;
use itertools::Itertools;
use windows::Win32::{
    Foundation::HMODULE,
    Graphics::{
        Direct3D::{
            D3D_DRIVER_TYPE_UNKNOWN, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL,
            D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
        },
        Direct3D11::{
            D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_DEBUG,
            D3D11_FEATURE_D3D10_X_HARDWARE_OPTIONS, D3D11_FEATURE_DATA_D3D10_X_HARDWARE_OPTIONS,
            D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext,
        },
        Dxgi::{
            CreateDXGIFactory2, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_CREATE_FACTORY_DEBUG,
            DXGI_CREATE_FACTORY_FLAGS, IDXGIAdapter, IDXGIAdapter1, IDXGIDevice, IDXGIFactory6,
        },
    },
};
use windows::core::Interface;

use std::sync::atomic::{AtomicU8, AtomicU32, Ordering};

/// What the devices adopted last are: 0 none yet, 1 hardware, 2 software.
static IN_USE: AtomicU8 = AtomicU8::new(0);

/// How long the first hardware device took to make in this process, in ms (0: none made).
static GPU_DEVICE_MS: AtomicU32 = AtomicU32::new(0);

pub(crate) fn software_rendering_requested() -> bool {
    crate::hybrid::wanted_software()
}

/// 0 when no devices were taken into use yet, 1 for the card's, 2 for WARP's.
pub(crate) fn devices_in_use() -> u8 {
    IN_USE.load(Ordering::Relaxed)
}

/// Whether the interface draws in software: the devices in use are WARP, asked for or because no
/// graphics adapter could make a Direct3D 11 device. Before any device exists, what was asked for.
pub fn software_rendering() -> bool {
    software_in_use(
        IN_USE.load(Ordering::Relaxed),
        crate::hybrid::wanted_software(),
    )
}

/// What `IN_USE` and the request say together: the devices in use win, the request answers
/// before there are any.
fn software_in_use(in_use: u8, requested: bool) -> bool {
    match in_use {
        1 => false,
        2 => true,
        _ => requested,
    }
}

/// How long the graphics card's device took to make at this start, in ms, for an application that
/// wants to remember it. `None` until a hardware device was made, and where none can be.
pub fn gpu_device_ms() -> Option<u32> {
    Some(GPU_DEVICE_MS.load(Ordering::Relaxed)).filter(|ms| *ms > 0)
}

pub(crate) fn try_to_recover_from_device_lost<T>(mut f: impl FnMut() -> Result<T>) -> Result<T> {
    (0..5)
        .map(|i| {
            if i > 0 {
                // Add a small delay before retrying
                std::thread::sleep(std::time::Duration::from_millis(100 + i * 10));
            }
            f()
        })
        .find_or_last(Result::is_ok)
        .unwrap()
        .context("Failed to recover from lost DirectX device after multiple attempts")
}

#[derive(Clone)]
pub(crate) struct DirectXDevices {
    pub(crate) adapter: IDXGIAdapter1,
    pub(crate) dxgi_factory: IDXGIFactory6,
    pub(crate) device: ID3D11Device,
    pub(crate) device_context: ID3D11DeviceContext,
    /// Whether these are WARP's, Microsoft's software rasterizer.
    pub(crate) software: bool,
}

type CreatedDevice = (
    IDXGIAdapter1,
    ID3D11Device,
    ID3D11DeviceContext,
    D3D_FEATURE_LEVEL,
);

impl DirectXDevices {
    /// These devices are the ones the interface draws with from now on (what `software_rendering`
    /// and the backend label answer). Not done when they are made: a switch makes the next ones
    /// beside the ones in use.
    pub(crate) fn note_in_use(&self) {
        IN_USE.store(if self.software { 2 } else { 1 }, Ordering::Relaxed);
    }

    /// Devices on the graphics card, or on WARP when the application asked for software
    /// rendering (`set_software_rendering`) or no graphics adapter can make a Direct3D 11 device.
    pub(crate) fn new() -> Result<Self> {
        Self::create(software_rendering_requested())
    }

    pub(crate) fn create(software_wanted: bool) -> Result<Self> {
        let debug_layer_available = check_debug_layer_available();
        let dxgi_factory =
            get_dxgi_factory(debug_layer_available).context("Creating DXGI factory")?;
        crate::start_trace::mark("DXGI factory made");

        let mut created = None;
        if !software_wanted {
            let started = std::time::Instant::now();
            match get_adapter(&dxgi_factory, debug_layer_available) {
                Ok(hardware) => {
                    // (first one only: what an application remembers is the start's)
                    let took = (started.elapsed().as_millis() as u32).max(1);
                    _ = GPU_DEVICE_MS.compare_exchange(
                        0,
                        took,
                        Ordering::Relaxed,
                        Ordering::Relaxed,
                    );
                    created = Some((false, hardware));
                }
                Err(err) => {
                    log::warn!(
                        "No usable graphics adapter ({err:#}); using WARP, the software rasterizer"
                    );
                }
            }
        }
        let (software, (adapter, device, device_context, feature_level)) = match created {
            Some(created) => created,
            None => (
                true,
                get_warp_adapter(&dxgi_factory, debug_layer_available)
                    .context("Creating WARP device")?,
            ),
        };
        let kind = if software { "WARP" } else { "hardware" };
        match feature_level {
            D3D_FEATURE_LEVEL_11_1 => {
                log::info!("Created {kind} device with Direct3D 11.1 feature level.")
            }
            D3D_FEATURE_LEVEL_11_0 => {
                log::info!("Created {kind} device with Direct3D 11.0 feature level.")
            }
            D3D_FEATURE_LEVEL_10_1 => {
                log::info!("Created {kind} device with Direct3D 10.1 feature level.")
            }
            other => log::info!("Created {kind} device with feature level {other:?}."),
        }
        if crate::start_trace::enabled() {
            trace_destruction(&device, software);
        }
        Ok(Self {
            adapter,
            dxgi_factory,
            device,
            device_context,
            software,
        })
    }
}

/// With the start trace on, a mark when `device` is destroyed (its last reference let go), to see
/// when the devices an interface moved away from really end.
fn trace_destruction(device: &ID3D11Device, software: bool) {
    use std::ffi::c_void;
    use windows::Win32::Graphics::Direct3D::ID3DDestructionNotifier;
    unsafe extern "system" fn destroyed(software: *mut c_void) {
        crate::start_trace::mark(if software.is_null() {
            "card device destroyed"
        } else {
            "WARP device destroyed"
        });
    }
    if let Ok(notifier) = device.cast::<ID3DDestructionNotifier>() {
        let marker = if software { 1 } else { 0 } as *const c_void;
        unsafe { notifier.RegisterDestructionCallback(Some(destroyed), marker) }.ok();
    }
}

#[inline]
fn check_debug_layer_available() -> bool {
    #[cfg(debug_assertions)]
    {
        use windows::Win32::Graphics::Dxgi::{DXGIGetDebugInterface1, IDXGIInfoQueue};

        // (missing unless Windows' optional Graphics Tools are installed: DXGI_ERROR_SDK_COMPONENT_MISSING, 0x887A002D, is the usual
        // answer, and the message below says it once; logging it as an error put an error line in every debug start)
        unsafe { DXGIGetDebugInterface1::<IDXGIInfoQueue>(0) }.is_ok()
    }
    #[cfg(not(debug_assertions))]
    {
        false
    }
}

#[inline]
fn get_dxgi_factory(debug_layer_available: bool) -> Result<IDXGIFactory6> {
    let factory_flag = if debug_layer_available {
        DXGI_CREATE_FACTORY_DEBUG
    } else {
        #[cfg(debug_assertions)]
        log::info!(
            "No DXGI debug interface (Windows' Graphics Tools are not installed): DirectX debugging features are off."
        );
        DXGI_CREATE_FACTORY_FLAGS::default()
    };
    unsafe { Ok(CreateDXGIFactory2(factory_flag)?) }
}

/// What the user chose for this program in Windows' graphics settings (Settings > System > Display > Graphics): 1 power saving,
/// 2 high performance, 0 when nothing was chosen (Windows decides). Windows keeps it per program path.
fn user_gpu_preference() -> u32 {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    use windows::core::{HSTRING, w};
    let Ok(exe) = std::env::current_exe() else {
        return 0;
    };
    let name = HSTRING::from(exe.as_os_str());
    let mut buf = [0u16; 256];
    let mut len = (buf.len() * 2) as u32;
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\DirectX\\UserGpuPreferences"),
            &name,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut len),
        )
    };
    if read.is_err() {
        return 0;
    }
    let text = String::from_utf16_lossy(&buf[..(len as usize / 2).min(buf.len())]);
    gpu_preference_of(&text)
}

/// The number in a value like "SwapEffectUpgradeEnable=1;GpuPreference=2;" (0 when it has none).
fn gpu_preference_of(text: &str) -> u32 {
    text.trim_end_matches('\0')
        .split(';')
        .find_map(|part| part.trim().strip_prefix("GpuPreference="))
        .and_then(|n| n.trim().parse().ok())
        .unwrap_or(0)
}

/// The adapters in the order they are tried. A choice the user made for this program in Windows' graphics settings is
/// followed: Windows then lists that adapter first. Otherwise the adapter the primary monitor is connected to comes first. On a
/// laptop with two graphics chips that is the one built into the processor: it draws this interface easily, saves the battery,
/// spares a copy of every frame to the other chip, and only from it does Desktop Duplication work (a laptop with an RTX 3050 had
/// no HyperGlass in rustyfiles while Windows listed the RTX first, Discord 2026-12-14). With the monitors on a graphics card, as
/// on most desktops, that card comes first as before.
fn adapters_in_order(dxgi_factory: &IDXGIFactory6) -> Vec<IDXGIAdapter1> {
    let mut all = Vec::new();
    for adapter_index in 0.. {
        let Ok(adapter) = (unsafe { dxgi_factory.EnumAdapters(adapter_index) }) else {
            break;
        };
        if let Ok(adapter) = adapter.cast::<IDXGIAdapter1>() {
            all.push(adapter);
        }
    }
    crate::start_trace::mark("adapters listed");
    let preference = user_gpu_preference();
    if preference != 0 {
        log::info!(
            "GPU: this program is set to {} in Windows' graphics settings",
            if preference == 1 {
                "power saving"
            } else {
                "high performance"
            }
        );
        return all;
    }
    let primary = unsafe {
        windows::Win32::Graphics::Gdi::MonitorFromPoint(
            windows::Win32::Foundation::POINT { x: 0, y: 0 },
            windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTOPRIMARY,
        )
    };
    let drives_primary = |adapter: &IDXGIAdapter1| {
        (0..)
            .map_while(|o| unsafe { adapter.EnumOutputs(o) }.ok())
            .any(|output| unsafe { output.GetDesc() }.is_ok_and(|d| d.Monitor == primary))
    };
    if let Some(i) = all.iter().position(drives_primary) {
        if i != 0 {
            let first = all.remove(i);
            all.insert(0, first);
            log::info!("GPU: the adapter the primary monitor is connected to goes first");
        }
    }
    crate::start_trace::mark("adapters ordered");
    all
}

/// The first hardware (not software) adapter, in `adapters_in_order`, that can make a usable
/// Direct3D 11 device.
#[inline]
fn get_adapter(dxgi_factory: &IDXGIFactory6, debug_layer_available: bool) -> Result<CreatedDevice> {
    for adapter in adapters_in_order(dxgi_factory) {
        if let Ok(desc) = unsafe { adapter.GetDesc1() } {
            let gpu_name = String::from_utf16_lossy(&desc.Description)
                .trim_matches(char::from(0))
                .to_string();
            // (Windows' Basic Render Driver is listed as an adapter on some systems: it is
            // software too, and WARP below is the one place that answers for software)
            if desc.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
                log::info!("Skipping software adapter: {}", gpu_name);
                continue;
            }
            log::info!("Using GPU: {}", gpu_name);
        }
        // Check to see whether the adapter supports Direct3D 11 and create
        // the device if it does.
        let mut context: Option<ID3D11DeviceContext> = None;
        let mut feature_level = D3D_FEATURE_LEVEL::default();
        if let Some(device) = get_device(
            &adapter,
            Some(&mut context),
            Some(&mut feature_level),
            debug_layer_available,
        )
        .log_err()
        {
            crate::start_trace::mark("D3D11 device made");
            return Ok((adapter, device, context.unwrap(), feature_level));
        }
    }

    anyhow::bail!("no hardware adapter can create a Direct3D 11 device")
}

/// Makes the device on Microsoft's WARP software rasterizer: on the explicit WARP adapter of DXGI
/// when that works, else `D3D11CreateDevice` with the WARP driver type, asking the device for its
/// adapter. With no graphics adapter (a virtual machine, a remote session, a broken driver) this
/// is what the interface draws with, in place of an error.
fn get_warp_adapter(
    dxgi_factory: &IDXGIFactory6,
    debug_layer_available: bool,
) -> Result<CreatedDevice> {
    if let Ok(adapter) = unsafe { dxgi_factory.EnumWarpAdapter::<IDXGIAdapter1>() } {
        let mut context: Option<ID3D11DeviceContext> = None;
        let mut feature_level = D3D_FEATURE_LEVEL::default();
        match get_device(
            &adapter,
            Some(&mut context),
            Some(&mut feature_level),
            debug_layer_available,
        ) {
            Ok(device) => {
                crate::start_trace::mark("WARP device made");
                log::info!("Using the WARP software rasterizer (the DXGI WARP adapter)");
                return Ok((adapter, device, context.unwrap(), feature_level));
            }
            Err(err) => log::warn!("The WARP adapter could not make a device: {err:#}"),
        }
    }

    let mut device: Option<ID3D11Device> = None;
    let mut context: Option<ID3D11DeviceContext> = None;
    let mut feature_level = D3D_FEATURE_LEVEL::default();
    unsafe {
        D3D11CreateDevice(
            None::<&IDXGIAdapter>,
            D3D_DRIVER_TYPE_WARP,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&[
                D3D_FEATURE_LEVEL_11_1,
                D3D_FEATURE_LEVEL_11_0,
                D3D_FEATURE_LEVEL_10_1,
            ]),
            D3D11_SDK_VERSION,
            Some(&mut device),
            Some(&mut feature_level),
            Some(&mut context),
        )
        .context("D3D11CreateDevice with the WARP driver")?;
    }
    let device = device.context("no WARP device")?;
    let adapter: IDXGIAdapter1 = unsafe { device.cast::<IDXGIDevice>()?.GetAdapter()?.cast()? };
    log::info!("Using the WARP software rasterizer (the WARP driver type)");
    Ok((
        adapter,
        device,
        context.context("no WARP device context")?,
        feature_level,
    ))
}

#[inline]
fn get_device(
    adapter: &IDXGIAdapter1,
    context: Option<*mut Option<ID3D11DeviceContext>>,
    feature_level: Option<*mut D3D_FEATURE_LEVEL>,
    debug_layer_available: bool,
) -> Result<ID3D11Device> {
    let mut device: Option<ID3D11Device> = None;
    let device_flags = if debug_layer_available {
        D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_DEBUG
    } else {
        D3D11_CREATE_DEVICE_BGRA_SUPPORT
    };
    unsafe {
        D3D11CreateDevice(
            adapter,
            D3D_DRIVER_TYPE_UNKNOWN,
            HMODULE::default(),
            device_flags,
            // 4x MSAA is required for Direct3D Feature Level 10.1 or better
            Some(&[
                D3D_FEATURE_LEVEL_11_1,
                D3D_FEATURE_LEVEL_11_0,
                D3D_FEATURE_LEVEL_10_1,
            ]),
            D3D11_SDK_VERSION,
            Some(&mut device),
            feature_level,
            context,
        )?;
    }
    let device = device.unwrap();
    let mut data = D3D11_FEATURE_DATA_D3D10_X_HARDWARE_OPTIONS::default();
    unsafe {
        device
            .CheckFeatureSupport(
                D3D11_FEATURE_D3D10_X_HARDWARE_OPTIONS,
                &mut data as *mut _ as _,
                std::mem::size_of::<D3D11_FEATURE_DATA_D3D10_X_HARDWARE_OPTIONS>() as u32,
            )
            .context("Checking GPU device feature support")?;
    }
    if data
        .ComputeShaders_Plus_RawAndStructuredBuffers_Via_Shader_4_x
        .as_bool()
    {
        Ok(device)
    } else {
        Err(anyhow::anyhow!(
            "Required feature StructuredBuffer is not supported by GPU/driver"
        ))
    }
}

#[cfg(test)]
mod gpu_preference_tests {
    use super::{DirectXDevices, gpu_preference_of};

    #[test]
    fn warp_devices_can_be_made_and_work() -> anyhow::Result<()> {
        let devices = DirectXDevices::create(true)?;
        assert!(devices.software);
        unsafe { devices.device.GetDeviceRemovedReason() }?;
        Ok(())
    }

    #[test]
    fn hardware_devices_are_not_software_and_their_time_is_noted() -> anyhow::Result<()> {
        // (a machine with no usable adapter falls back to WARP: nothing to see then)
        let devices = DirectXDevices::create(false)?;
        if !devices.software {
            assert!(super::gpu_device_ms().is_some());
        }
        Ok(())
    }

    #[test]
    fn the_devices_in_use_decide_whether_it_is_software() {
        // Nothing made yet: what was asked for.
        assert!(!super::software_in_use(0, false));
        assert!(super::software_in_use(0, true));
        // Hardware devices stay hardware, whatever is asked for later; WARP stays WARP when no
        // adapter could make a device, though nobody asked for it.
        assert!(!super::software_in_use(1, true));
        assert!(super::software_in_use(2, false));
    }

    #[test]
    fn hardware_devices_note_the_time_they_took() -> anyhow::Result<()> {
        // (a machine with no usable adapter falls back to WARP: nothing to see then)
        let devices = DirectXDevices::create(false)?;
        if !devices.software {
            assert!(super::gpu_device_ms().is_some());
        }
        Ok(())
    }

    #[test]
    fn the_preference_is_read_from_windows_value() {
        assert_eq!(gpu_preference_of("GpuPreference=2;"), 2);
        assert_eq!(
            gpu_preference_of("SwapEffectUpgradeEnable=1;GpuPreference=1;"),
            1
        );
        assert_eq!(gpu_preference_of("GpuPreference=0;\0"), 0);
        assert_eq!(gpu_preference_of("SwapEffectUpgradeEnable=1;"), 0);
        assert_eq!(gpu_preference_of(""), 0);
    }
}
