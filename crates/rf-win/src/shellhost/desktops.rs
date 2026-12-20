//! Native Windows Virtual Desktops integration via `ImmersiveShell` (issues 3343, 4151).
//!
//! Even when rustyfiles runs as the Windows shell without `explorer.exe`, Windows 11's `ShellAppRuntime.exe` hosts
//! `twinui.pcshell.dll` and the real Windows Virtual Desktop COM services (`IVirtualDesktopManagerInternal`,
//! `IApplicationViewCollection`, `IVirtualDesktopPinnedApps`, and the documented `IVirtualDesktopManager`).
//!
//! Talking to Windows' own virtual desktop manager directly means:
//! * RustyFiles operates on the real Windows desktops (preserving existing desktops, names, wallpapers, and window assignments).
//! * Switching desktops uses Windows' own DWM cloaking (`DWMWA_CLOAKED_SHELL`) rather than `SW_HIDE`, so elevated windows,
//!   Store/UWP apps, and minimized/maximized states behave natively with no orphaned hidden windows on crash.
//! * `QueryService` probes the known `IVirtualDesktopManagerInternal` IIDs from newest (Win11 24H2/25H2/26H2) to Win10 so it
//!   adapts cleanly at runtime without guessing by build number alone.
//!
//! All COM calls initialize a local STA apartment on the calling background thread (never on the GPUI UI thread) and release
//! every interface before returning, so restarts of `ShellAppRuntime.exe` or `explorer.exe` cannot leave stale proxies behind.

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::mem::MaybeUninit;
use std::sync::Arc;

use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::System::Com::{
    CLSCTX_ALL, CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize, IServiceProvider,
};
use windows::Win32::UI::Shell::Common::IObjectArray;
use windows::Win32::UI::Shell::{IVirtualDesktopManager, VirtualDesktopManager};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GA_PARENT, GW_OWNER, GWL_EXSTYLE, GetAncestor, GetDesktopWindow, GetWindow, GetWindowLongPtrW, GetWindowRect,
    GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, WS_EX_TOOLWINDOW,
};
use windows::core::{BOOL, GUID, HRESULT, HSTRING, IUnknown_Vtbl, Interface};

/// Maximum number of virtual desktops created from rustyfiles UI (prevents runaway creation from held keys).
pub const MAX_DESKTOPS: usize = 16;

/// Registry path under HKCU where Windows updates `CurrentVirtualDesktop`, `VirtualDesktopIDs`, and desktop names.
pub const REG_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\VirtualDesktops";

/// Opaque 16-byte Windows virtual desktop GUID.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct DesktopId(pub [u8; 16]);

impl DesktopId {
    pub fn from_guid(g: GUID) -> Self {
        DesktopId(g.to_u128().to_le_bytes())
    }

    pub fn to_guid(self) -> GUID {
        GUID::from_u128(u128::from_le_bytes(self.0))
    }

    pub fn is_zero(self) -> bool {
        self.0 == [0; 16]
    }
}

/// Read-only snapshot of one Windows virtual desktop for UI rendering (Task View strip, Dock menus).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopSummary {
    pub id: DesktopId,
    /// 1-based position in Windows' desktop strip.
    pub number: usize,
    /// Custom name set in Windows (if any); `None` displays `"Desktop {number}"`.
    pub name: Option<String>,
    pub active: bool,
    /// Count of live non-pinned task windows currently assigned to this desktop in Windows.
    pub window_count: usize,
}

/// Complete snapshot of Windows' native virtual desktops.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DesktopSnapshot {
    pub desktops: Vec<DesktopSummary>,
    pub active_id: DesktopId,
    /// 1-based position of the active desktop (1 when empty/unknown).
    pub active_number: usize,
    /// Top-level task windows natively pinned across all desktops in Windows (cached so UI queries never block on COM).
    pub pinned_hwnds: HashSet<isize>,
}

impl DesktopSnapshot {
    pub fn count(&self) -> usize {
        self.desktops.len()
    }
}

/// Pure helper: desktop to switch to when stepping `delta` (`-1` left, `+1` right) without wrapping.
pub fn adjacent_target(desktops: &[DesktopSummary], active: DesktopId, delta: isize) -> Option<DesktopId> {
    let pos = desktops.iter().position(|d| d.id == active)?;
    let next = pos as isize + delta;
    if next < 0 || next >= desktops.len() as isize {
        return None;
    }
    Some(desktops[next as usize].id)
}

/// Pure helper: fallback desktop Windows should migrate windows to when removing `target` (neighbor to the left, or index 1 when
/// removing desktop 1; `None` when only 1 desktop remains).
pub fn fallback_for_remove(desktops: &[DesktopSummary], target: DesktopId) -> Option<DesktopId> {
    if desktops.len() <= 1 {
        return None;
    }
    let pos = desktops.iter().position(|d| d.id == target)?;
    let fallback_pos = if pos > 0 { pos - 1 } else { 1 };
    Some(desktops[fallback_pos].id)
}

// ---------------------------------------------------------------- Windows COM interfaces

const CLSID_IMMERSIVE_SHELL: GUID = GUID::from_u128(0xc2f03a33_21f5_47fa_b4bb_156362a2f239);
const CLSID_VIRTUAL_DESKTOP_MANAGER_INTERNAL: GUID = GUID::from_u128(0xc5e0cdca_7b6e_41b2_9fc4_d93975cc467b);
const CLSID_VIRTUAL_DESKTOP_PINNED_APPS: GUID = GUID::from_u128(0xb5a399e7_1c87_46b8_88e9_fc5747b171bd);

const ADJACENT_LEFT: u32 = 3;
const ADJACENT_RIGHT: u32 = 4;

// IApplicationView (372E1D3B-38D3-42E4-A15B-8AB2B178F513) — passed opaquely between ApplicationViewCollection,
// VirtualDesktopManagerInternal, and VirtualDesktopPinnedApps.
windows_core::imp::define_interface!(IApplicationView, IApplicationView_Vtbl, 0x372e1d3b_38d3_42e4_a15b_8ab2b178f513);
#[repr(C)]
pub struct IApplicationView_Vtbl {
    base__: IUnknown_Vtbl,
}

// IApplicationViewCollection (1841C6D7-4F9D-42C0-AF41-8747538F10E5)
windows_core::imp::define_interface!(IApplicationViewCollection, IApplicationViewCollection_Vtbl, 0x1841c6d7_4f9d_42c0_af41_8747538f10e5);
#[repr(C)]
pub struct IApplicationViewCollection_Vtbl {
    base__: IUnknown_Vtbl,
    get_views: usize,
    get_views_by_z_order: usize,
    get_views_by_app_user_model_id: usize,
    get_view_for_hwnd: unsafe extern "system" fn(*mut c_void, HWND, *mut *mut c_void) -> HRESULT,
}

// IVirtualDesktopPinnedApps (4CE81583-1E4C-4632-A621-07A53543148F)
windows_core::imp::define_interface!(IVirtualDesktopPinnedApps, IVirtualDesktopPinnedApps_Vtbl, 0x4ce81583_1e4c_4632_a621_07a53543148f);
#[repr(C)]
pub struct IVirtualDesktopPinnedApps_Vtbl {
    base__: IUnknown_Vtbl,
    is_app_id_pinned: usize,
    pin_app_id: usize,
    unpin_app_id: usize,
    is_view_pinned: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut BOOL) -> HRESULT,
    pin_view: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    unpin_view: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
}

// IVirtualDesktop — Win11 23H2 / 24H2 / 25H2 / 26H2 (3F07F4BE-B107-441A-AF0F-39D82529072C)
windows_core::imp::define_interface!(IVirtualDesktop11, IVirtualDesktop11_Vtbl, 0x3f07f4be_b107_441a_af0f_39d82529072c);
#[repr(C)]
pub struct IVirtualDesktop11_Vtbl {
    base__: IUnknown_Vtbl,
    is_view_visible: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut BOOL) -> HRESULT,
    get_id: unsafe extern "system" fn(*mut c_void, *mut GUID) -> HRESULT,
    get_name: unsafe extern "system" fn(*mut c_void, *mut HSTRING) -> HRESULT,
    get_wallpaper_path: unsafe extern "system" fn(*mut c_void, *mut HSTRING) -> HRESULT,
}

// IVirtualDesktop — Win10 (FF72FFDD-BE7E-43FC-9C03-AD81681E88E4)
windows_core::imp::define_interface!(IVirtualDesktop10, IVirtualDesktop10_Vtbl, 0xff72ffdd_be7e_43fc_9c03_ad81681e88e4);
#[repr(C)]
pub struct IVirtualDesktop10_Vtbl {
    base__: IUnknown_Vtbl,
    is_view_visible: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut BOOL) -> HRESULT,
    get_id: unsafe extern "system" fn(*mut c_void, *mut GUID) -> HRESULT,
}

// IVirtualDesktopManagerInternal — Win11 24H2 / 25H2 / 26H2 (53F5CA0B-158F-4124-900C-057158060B27)
windows_core::imp::define_interface!(IVirtualDesktopManagerInternal24H2, IVirtualDesktopManagerInternal24H2_Vtbl, 0x53f5ca0b_158f_4124_900c_057158060b27);
#[repr(C)]
pub struct IVirtualDesktopManagerInternal24H2_Vtbl {
    base__: IUnknown_Vtbl,
    get_count: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    move_view_to_desktop: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void) -> HRESULT,
    can_view_move_desktops: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut BOOL) -> HRESULT,
    get_current_desktop: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    get_desktops: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    get_adjacent_desktop: unsafe extern "system" fn(*mut c_void, *mut c_void, u32, *mut *mut c_void) -> HRESULT,
    switch_desktop: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    switch_desktop_and_move_foreground_view: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    create_desktop: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    move_desktop: unsafe extern "system" fn(*mut c_void, *mut c_void, i32) -> HRESULT,
    remove_desktop: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void) -> HRESULT,
    find_desktop: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
}

// IVirtualDesktopManagerInternal — Win11 23H2 (A3175F2D-239C-4BD2-8AA0-EEBA8B0B138E)
windows_core::imp::define_interface!(IVirtualDesktopManagerInternal23H2, IVirtualDesktopManagerInternal23H2_Vtbl, 0xa3175f2d_239c_4bd2_8aa0_eeba8b0b138e);
#[repr(C)]
pub struct IVirtualDesktopManagerInternal23H2_Vtbl {
    base__: IUnknown_Vtbl,
    get_count: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    move_view_to_desktop: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void) -> HRESULT,
    can_view_move_desktops: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut BOOL) -> HRESULT,
    get_current_desktop: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    get_desktops: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    get_adjacent_desktop: unsafe extern "system" fn(*mut c_void, *mut c_void, u32, *mut *mut c_void) -> HRESULT,
    switch_desktop: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    create_desktop: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    move_desktop: unsafe extern "system" fn(*mut c_void, *mut c_void, i32) -> HRESULT,
    remove_desktop: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void) -> HRESULT,
    find_desktop: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
}

// IVirtualDesktopManagerInternal — Win10 1903..22H2 (F31574D6-B682-4CDC-BD56-1827860ABEC6)
windows_core::imp::define_interface!(IVirtualDesktopManagerInternal10, IVirtualDesktopManagerInternal10_Vtbl, 0xf31574d6_b682_4cdc_bd56_1827860abec6);
#[repr(C)]
pub struct IVirtualDesktopManagerInternal10_Vtbl {
    base__: IUnknown_Vtbl,
    get_count: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    move_view_to_desktop: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void) -> HRESULT,
    can_view_move_desktops: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut BOOL) -> HRESULT,
    get_current_desktop: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    get_desktops: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    get_adjacent_desktop: unsafe extern "system" fn(*mut c_void, *mut c_void, u32, *mut *mut c_void) -> HRESULT,
    switch_desktop: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    create_desktop: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    remove_desktop: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void) -> HRESULT,
    find_desktop: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
}

enum NativeDesktop {
    Win11(IVirtualDesktop11),
    Win10(IVirtualDesktop10),
}

impl NativeDesktop {
    fn as_raw(&self) -> *mut c_void {
        match self {
            NativeDesktop::Win11(d) => d.as_raw(),
            NativeDesktop::Win10(d) => d.as_raw(),
        }
    }

    fn id(&self) -> Option<DesktopId> {
        let mut guid = GUID::zeroed();
        let hr = unsafe {
            match self {
                NativeDesktop::Win11(d) => (d.vtable().get_id)(d.as_raw(), &mut guid),
                NativeDesktop::Win10(d) => (d.vtable().get_id)(d.as_raw(), &mut guid),
            }
        };
        hr.is_ok().then(|| DesktopId::from_guid(guid)).filter(|id| !id.is_zero())
    }

    fn name(&self) -> Option<String> {
        match self {
            NativeDesktop::Win11(d) => unsafe {
                let mut out = MaybeUninit::<HSTRING>::zeroed();
                let hr = (d.vtable().get_name)(d.as_raw(), out.as_mut_ptr());
                if hr.is_ok() {
                    let s = out.assume_init().to_string();
                    let trimmed = s.trim();
                    (!trimmed.is_empty()).then(|| trimmed.to_string())
                } else {
                    None
                }
            },
            NativeDesktop::Win10(_) => None,
        }
    }
}

enum InternalMgr {
    V24H2(IVirtualDesktopManagerInternal24H2),
    V23H2(IVirtualDesktopManagerInternal23H2),
    V10(IVirtualDesktopManagerInternal10),
}

impl InternalMgr {
    unsafe fn from_raw_desktop(&self, raw: *mut c_void) -> Option<NativeDesktop> {
        if raw.is_null() {
            return None;
        }
        unsafe {
            Some(match self {
                InternalMgr::V24H2(_) | InternalMgr::V23H2(_) => NativeDesktop::Win11(IVirtualDesktop11::from_raw(raw)),
                InternalMgr::V10(_) => NativeDesktop::Win10(IVirtualDesktop10::from_raw(raw)),
            })
        }
    }

    fn current_desktop(&self) -> Option<NativeDesktop> {
        let mut raw: *mut c_void = std::ptr::null_mut();
        let hr = unsafe {
            match self {
                InternalMgr::V24H2(m) => (m.vtable().get_current_desktop)(m.as_raw(), &mut raw),
                InternalMgr::V23H2(m) => (m.vtable().get_current_desktop)(m.as_raw(), &mut raw),
                InternalMgr::V10(m) => (m.vtable().get_current_desktop)(m.as_raw(), &mut raw),
            }
        };
        if hr.is_ok() { unsafe { self.from_raw_desktop(raw) } } else { None }
    }

    fn desktops(&self) -> Option<Vec<NativeDesktop>> {
        let mut raw: *mut c_void = std::ptr::null_mut();
        let hr = unsafe {
            match self {
                InternalMgr::V24H2(m) => (m.vtable().get_desktops)(m.as_raw(), &mut raw),
                InternalMgr::V23H2(m) => (m.vtable().get_desktops)(m.as_raw(), &mut raw),
                InternalMgr::V10(m) => (m.vtable().get_desktops)(m.as_raw(), &mut raw),
            }
        };
        if !hr.is_ok() || raw.is_null() {
            return None;
        }
        let arr: IObjectArray = unsafe { IObjectArray::from_raw(raw) };
        let count = unsafe { arr.GetCount() }.ok()?;
        let mut out = Vec::with_capacity(count as usize);
        for i in 0..count {
            let desktop = match self {
                InternalMgr::V24H2(_) | InternalMgr::V23H2(_) => unsafe { arr.GetAt::<IVirtualDesktop11>(i) }.ok().map(NativeDesktop::Win11),
                InternalMgr::V10(_) => unsafe { arr.GetAt::<IVirtualDesktop10>(i) }.ok().map(NativeDesktop::Win10),
            };
            if let Some(d) = desktop {
                out.push(d);
            }
        }
        Some(out)
    }

    fn adjacent_desktop(&self, from: &NativeDesktop, direction: u32) -> Option<NativeDesktop> {
        let mut raw: *mut c_void = std::ptr::null_mut();
        let hr = unsafe {
            match self {
                InternalMgr::V24H2(m) => (m.vtable().get_adjacent_desktop)(m.as_raw(), from.as_raw(), direction, &mut raw),
                InternalMgr::V23H2(m) => (m.vtable().get_adjacent_desktop)(m.as_raw(), from.as_raw(), direction, &mut raw),
                InternalMgr::V10(m) => (m.vtable().get_adjacent_desktop)(m.as_raw(), from.as_raw(), direction, &mut raw),
            }
        };
        if hr.is_ok() { unsafe { self.from_raw_desktop(raw) } } else { None }
    }

    fn find_desktop(&self, id: DesktopId) -> Option<NativeDesktop> {
        let guid = id.to_guid();
        let mut raw: *mut c_void = std::ptr::null_mut();
        let hr = unsafe {
            match self {
                InternalMgr::V24H2(m) => (m.vtable().find_desktop)(m.as_raw(), &guid, &mut raw),
                InternalMgr::V23H2(m) => (m.vtable().find_desktop)(m.as_raw(), &guid, &mut raw),
                InternalMgr::V10(m) => (m.vtable().find_desktop)(m.as_raw(), &guid, &mut raw),
            }
        };
        if hr.is_ok() { unsafe { self.from_raw_desktop(raw) } } else { None }
    }

    fn switch_desktop(&self, target: &NativeDesktop) -> bool {
        let hr = unsafe {
            match self {
                InternalMgr::V24H2(m) => (m.vtable().switch_desktop)(m.as_raw(), target.as_raw()),
                InternalMgr::V23H2(m) => (m.vtable().switch_desktop)(m.as_raw(), target.as_raw()),
                InternalMgr::V10(m) => (m.vtable().switch_desktop)(m.as_raw(), target.as_raw()),
            }
        };
        hr.is_ok()
    }

    fn create_desktop(&self) -> Option<NativeDesktop> {
        let mut raw: *mut c_void = std::ptr::null_mut();
        let hr = unsafe {
            match self {
                InternalMgr::V24H2(m) => (m.vtable().create_desktop)(m.as_raw(), &mut raw),
                InternalMgr::V23H2(m) => (m.vtable().create_desktop)(m.as_raw(), &mut raw),
                InternalMgr::V10(m) => (m.vtable().create_desktop)(m.as_raw(), &mut raw),
            }
        };
        if hr.is_ok() { unsafe { self.from_raw_desktop(raw) } } else { None }
    }

    fn remove_desktop(&self, target: &NativeDesktop, fallback: &NativeDesktop) -> bool {
        let hr = unsafe {
            match self {
                InternalMgr::V24H2(m) => (m.vtable().remove_desktop)(m.as_raw(), target.as_raw(), fallback.as_raw()),
                InternalMgr::V23H2(m) => (m.vtable().remove_desktop)(m.as_raw(), target.as_raw(), fallback.as_raw()),
                InternalMgr::V10(m) => (m.vtable().remove_desktop)(m.as_raw(), target.as_raw(), fallback.as_raw()),
            }
        };
        hr.is_ok()
    }

    fn move_view_to_desktop(&self, view: &IApplicationView, target: &NativeDesktop) -> bool {
        let hr = unsafe {
            match self {
                InternalMgr::V24H2(m) => (m.vtable().move_view_to_desktop)(m.as_raw(), view.as_raw(), target.as_raw()),
                InternalMgr::V23H2(m) => (m.vtable().move_view_to_desktop)(m.as_raw(), view.as_raw(), target.as_raw()),
                InternalMgr::V10(m) => (m.vtable().move_view_to_desktop)(m.as_raw(), view.as_raw(), target.as_raw()),
            }
        };
        hr.is_ok()
    }
}

struct NativeSession {
    mgr: InternalMgr,
    views: Option<IApplicationViewCollection>,
    pinned: Option<IVirtualDesktopPinnedApps>,
    public_vdm: Option<IVirtualDesktopManager>,
}

impl NativeSession {
    fn connect() -> Option<Self> {
        let shell: IServiceProvider = unsafe { CoCreateInstance(&CLSID_IMMERSIVE_SHELL, None, CLSCTX_LOCAL_SERVER) }.ok()?;
        let mgr = unsafe {
            shell
                .QueryService::<IVirtualDesktopManagerInternal24H2>(&CLSID_VIRTUAL_DESKTOP_MANAGER_INTERNAL)
                .ok()
                .map(InternalMgr::V24H2)
                .or_else(|| {
                    shell
                        .QueryService::<IVirtualDesktopManagerInternal23H2>(&CLSID_VIRTUAL_DESKTOP_MANAGER_INTERNAL)
                        .ok()
                        .map(InternalMgr::V23H2)
                })
                .or_else(|| {
                    shell
                        .QueryService::<IVirtualDesktopManagerInternal10>(&CLSID_VIRTUAL_DESKTOP_MANAGER_INTERNAL)
                        .ok()
                        .map(InternalMgr::V10)
                })
        }?;
        let views = unsafe { shell.QueryService::<IApplicationViewCollection>(&IApplicationViewCollection::IID) }.ok();
        let pinned = unsafe { shell.QueryService::<IVirtualDesktopPinnedApps>(&CLSID_VIRTUAL_DESKTOP_PINNED_APPS) }.ok();
        let public_vdm = unsafe { CoCreateInstance::<_, IVirtualDesktopManager>(&VirtualDesktopManager, None, CLSCTX_ALL) }.ok();
        Some(NativeSession { mgr, views, pinned, public_vdm })
    }

    fn view_for_hwnd(&self, hwnd: isize) -> Option<IApplicationView> {
        if hwnd == 0 {
            return None;
        }
        let views = self.views.as_ref()?;
        let mut raw: *mut c_void = std::ptr::null_mut();
        let hr = unsafe { (views.vtable().get_view_for_hwnd)(views.as_raw(), HWND(hwnd as *mut _), &mut raw) };
        if hr.is_ok() && !raw.is_null() {
            Some(unsafe { IApplicationView::from_raw(raw) })
        } else {
            None
        }
    }

    fn is_view_pinned(&self, view: &IApplicationView) -> bool {
        let Some(pinned) = self.pinned.as_ref() else { return false };
        let mut out = BOOL(0);
        unsafe { (pinned.vtable().is_view_pinned)(pinned.as_raw(), view.as_raw(), &mut out) }.is_ok() && out.as_bool()
    }

    fn pin_view(&self, view: &IApplicationView, pin: bool) -> bool {
        let Some(pinned) = self.pinned.as_ref() else { return false };
        let hr = unsafe {
            if pin {
                (pinned.vtable().pin_view)(pinned.as_raw(), view.as_raw())
            } else {
                (pinned.vtable().unpin_view)(pinned.as_raw(), view.as_raw())
            }
        };
        hr.is_ok()
    }
}

/// Runs `f` with a local STA apartment and fresh `NativeSession` (safe to call from any background thread; never touches UI).
fn with_session<R>(f: impl FnOnce(&NativeSession) -> R) -> Option<R> {
    let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let must_uninit = init.is_ok();
    let out = NativeSession::connect().map(|session| f(&session));
    if must_uninit {
        unsafe { CoUninitialize() };
    }
    out
}

/// Enumerates all top-level task windows across ALL virtual desktops (including `DWM_CLOAKED_SHELL` windows on inactive desktops)
/// so desktop pills show real window counts for every desktop and UI menus know which windows are pinned without blocking on COM.
fn scan_windows_across_desktops(session: &NativeSession) -> (HashMap<DesktopId, usize>, HashSet<isize>) {
    let Some(vdm) = session.public_vdm.as_ref() else {
        return (HashMap::new(), HashSet::new());
    };
    const DWM_CLOAKED_SHELL: u32 = 2;

    struct Walk {
        hwnds: Vec<isize>,
    }
    unsafe extern "system" fn enum_cb(h: HWND, lparam: LPARAM) -> BOOL {
        let walk = unsafe { &mut *(lparam.0 as *mut Walk) };
        let raw = h.0 as isize;
        if raw == 0 || !unsafe { IsWindowVisible(h).as_bool() } {
            return BOOL(1);
        }
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
        if pid == 0 || crate::switcher::is_shell_window(raw) {
            return BOOL(1);
        }
        // Top-level check matching tasklist.rs (Dock and Task View windows carry WS_EX_TOOLWINDOW so style_is_task excludes them
        // while keeping rustyfiles' own file-manager windows).
        let desktop = unsafe { GetDesktopWindow() };
        let parent = unsafe { GetAncestor(h, GA_PARENT) };
        if !parent.0.is_null() && parent != desktop {
            return BOOL(1);
        }
        let has_owner = unsafe { GetWindow(h, GW_OWNER) }.is_ok_and(|o| !o.0.is_null());
        let ex = unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32;
        if !crate::tasklist::style_is_task(has_owner, ex) {
            return BOOL(1);
        }
        // Keep uncloaked windows (active desktop) and shell-cloaked windows (other virtual desktops); skip app-cloaked UWP/helpers.
        let mut cloaked: u32 = 0;
        let _ = unsafe { DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut _, 4) };
        if cloaked != 0 && cloaked != DWM_CLOAKED_SHELL {
            return BOOL(1);
        }
        let mut rc = windows::Win32::Foundation::RECT::default();
        let _ = unsafe { GetWindowRect(h, &mut rc) };
        let minimized = unsafe { IsIconic(h).as_bool() };
        let title_len = unsafe { GetWindowTextLengthW(h) };
        let title = if title_len > 0 {
            let mut buf = vec![0u16; title_len as usize + 1];
            let got = unsafe { GetWindowTextW(h, &mut buf) };
            String::from_utf16_lossy(&buf[..got.max(0) as usize])
        } else {
            String::new()
        };
        if crate::tasklist::is_helper(&title, rc.right - rc.left, rc.bottom - rc.top, minimized) {
            return BOOL(1);
        }
        walk.hwnds.push(raw);
        BOOL(1)
    }

    let mut walk = Walk { hwnds: Vec::new() };
    unsafe {
        let _ = EnumWindows(Some(enum_cb), LPARAM(&mut walk as *mut Walk as isize));
    }

    let mut counts: HashMap<DesktopId, usize> = HashMap::new();
    let mut pinned: HashSet<isize> = HashSet::new();
    for hwnd in walk.hwnds {
        // Pinned windows appear on all desktops rather than belonging to one.
        if let Some(view) = session.view_for_hwnd(hwnd)
            && session.is_view_pinned(&view)
        {
            pinned.insert(hwnd);
            continue;
        }
        if let Ok(guid) = unsafe { vdm.GetWindowDesktopId(HWND(hwnd as *mut _)) } {
            let id = DesktopId::from_guid(guid);
            if !id.is_zero() {
                *counts.entry(id).or_insert(0) += 1;
            }
        }
    }
    (counts, pinned)
}

// ---------------------------------------------------------------- Public native API

/// Whether Windows' native Virtual Desktop COM service (`ImmersiveShell` -> `IVirtualDesktopManagerInternal`) answers on this PC.
pub fn is_available() -> bool {
    with_session(|s| s.mgr.current_desktop().is_some()).unwrap_or(false)
}

/// Reads Windows' current virtual desktops, active desktop, names, per-desktop window counts, and pinned windows.
pub fn snapshot() -> Option<DesktopSnapshot> {
    with_session(|s| {
        let current_id = s.mgr.current_desktop().and_then(|d| d.id()).unwrap_or_default();
        let list = s.mgr.desktops()?;
        let (counts, pinned_hwnds) = scan_windows_across_desktops(s);
        let mut active_number = 1usize;
        let desktops: Vec<DesktopSummary> = list
            .into_iter()
            .enumerate()
            .filter_map(|(i, d)| {
                let id = d.id()?;
                let active = id == current_id;
                if active {
                    active_number = i + 1;
                }
                let window_count = counts.get(&id).copied().unwrap_or(0);
                Some(DesktopSummary { id, number: i + 1, name: d.name(), active, window_count })
            })
            .collect();
        if desktops.is_empty() {
            return None;
        }
        Some(DesktopSnapshot { desktops, active_id: current_id, active_number, pinned_hwnds })
    })
    .flatten()
}

/// Switches Windows to virtual desktop `target`.
pub fn switch_to(target: DesktopId) -> bool {
    if target.is_zero() {
        return false;
    }
    with_session(|s| {
        let Some(desktop) = s.mgr.find_desktop(target) else { return false };
        s.mgr.switch_desktop(&desktop)
    })
    .unwrap_or(false)
}

/// Switches Windows to the adjacent virtual desktop (`-1` left, `+1` right) without wrapping.
pub fn switch_adjacent(delta: isize) -> bool {
    let dir = if delta < 0 { ADJACENT_LEFT } else if delta > 0 { ADJACENT_RIGHT } else { return false };
    with_session(|s| {
        let cur = s.mgr.current_desktop()?;
        let next = s.mgr.adjacent_desktop(&cur, dir)?;
        Some(s.mgr.switch_desktop(&next))
    })
    .flatten()
    .unwrap_or(false)
}

/// Creates a new native Windows virtual desktop (up to [`MAX_DESKTOPS`]) and optionally switches to it.
pub fn create_desktop(switch: bool) -> Option<DesktopId> {
    with_session(|s| {
        let existing = s.mgr.desktops()?;
        if existing.len() >= MAX_DESKTOPS {
            return None;
        }
        let created = s.mgr.create_desktop()?;
        let id = created.id()?;
        if switch {
            s.mgr.switch_desktop(&created);
        }
        Some(id)
    })
    .flatten()
}

/// Removes native Windows virtual desktop `target`, migrating its windows to the adjacent fallback desktop.
/// Refuses when only 1 desktop remains.
pub fn remove_desktop(target: DesktopId) -> bool {
    if target.is_zero() {
        return false;
    }
    with_session(|s| {
        let list = s.mgr.desktops()?;
        if list.len() <= 1 {
            return Some(false);
        }
        let pos = list.iter().position(|d| d.id() == Some(target))?;
        let fallback_pos = if pos > 0 { pos - 1 } else { 1 };
        Some(s.mgr.remove_desktop(&list[pos], &list[fallback_pos]))
    })
    .flatten()
    .unwrap_or(false)
}

/// Moves window `hwnd` to Windows virtual desktop `target`.
pub fn move_window(hwnd: isize, target: DesktopId) -> bool {
    if hwnd == 0 || target.is_zero() {
        return false;
    }
    with_session(|s| {
        if let (Some(view), Some(desktop)) = (s.view_for_hwnd(hwnd), s.mgr.find_desktop(target))
            && s.mgr.move_view_to_desktop(&view, &desktop)
        {
            return true;
        }
        // Fallback to documented public API (works for windows belonging to this process).
        if let Some(vdm) = s.public_vdm.as_ref() {
            let guid = target.to_guid();
            if unsafe { vdm.MoveWindowToDesktop(HWND(hwnd as *mut _), &guid) }.is_ok() {
                return true;
            }
        }
        false
    })
    .unwrap_or(false)
}

/// Whether `hwnd` is natively pinned across all Windows virtual desktops.
pub fn is_window_pinned(hwnd: isize) -> bool {
    if hwnd == 0 {
        return false;
    }
    with_session(|s| s.view_for_hwnd(hwnd).is_some_and(|v| s.is_view_pinned(&v))).unwrap_or(false)
}

/// Toggles Windows' native "Show this window on all desktops" pin for `hwnd`. Returns the new pinned state.
pub fn toggle_pin_window(hwnd: isize) -> Option<bool> {
    if hwnd == 0 {
        return None;
    }
    with_session(|s| {
        let view = s.view_for_hwnd(hwnd)?;
        let want = !s.is_view_pinned(&view);
        s.pin_view(&view, want).then_some(want)
    })
    .flatten()
}

/// Ensures a popup window (such as Task View) carries `WS_EX_TOOLWINDOW` so Windows keeps it visible across native virtual desktop
/// switches instead of cloaking it on the outgoing desktop.
pub fn mark_all_desktops_tool_window(hwnd: isize) {
    use windows::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW;
    if hwnd == 0 {
        return;
    }
    let h = HWND(hwnd as *mut _);
    unsafe {
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        if ex & WS_EX_TOOLWINDOW.0 == 0 {
            SetWindowLongPtrW(h, GWL_EXSTYLE, (ex | WS_EX_TOOLWINDOW.0) as isize);
        }
    }
}

/// Event-driven watch on Windows' `VirtualDesktops` registry key (0% CPU when idle; stops on drop).
pub fn watch(on_change: impl Fn() + Send + Sync + 'static) -> crate::desktop::regnotify::RegWatch {
    crate::desktop::regnotify::watch_keys(&[REG_PATH], Arc::new(move |_| on_change()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u8) -> DesktopId {
        let mut b = [0u8; 16];
        b[0] = n;
        DesktopId(b)
    }

    fn summary(n: u8, active: bool) -> DesktopSummary {
        DesktopSummary { id: id(n), number: usize::from(n), name: None, active, window_count: 0 }
    }

    #[test]
    fn adjacent_target_steps_without_wrapping() {
        let list = vec![summary(1, true), summary(2, false), summary(3, false)];
        assert_eq!(adjacent_target(&list, id(1), -1), None);
        assert_eq!(adjacent_target(&list, id(1), 1), Some(id(2)));
        assert_eq!(adjacent_target(&list, id(2), -1), Some(id(1)));
        assert_eq!(adjacent_target(&list, id(2), 1), Some(id(3)));
        assert_eq!(adjacent_target(&list, id(3), 1), None);
        assert_eq!(adjacent_target(&list, id(2), 0), Some(id(2)));
    }

    #[test]
    fn fallback_for_remove_picks_left_neighbor_or_second_when_closing_first() {
        let list = vec![summary(1, true), summary(2, false), summary(3, false)];
        assert_eq!(fallback_for_remove(&list, id(3)), Some(id(2)));
        assert_eq!(fallback_for_remove(&list, id(2)), Some(id(1)));
        assert_eq!(fallback_for_remove(&list, id(1)), Some(id(2)));
        assert_eq!(fallback_for_remove(&[summary(1, true)], id(1)), None);
    }

    #[test]
    fn desktop_id_roundtrips_through_guid() {
        let g = GUID::from_u128(0x5bf2fc13_163e_4fdb_a0d8_a7109f20fae2);
        let d = DesktopId::from_guid(g);
        assert!(!d.is_zero());
        assert_eq!(d.to_guid(), g);
        assert!(DesktopId::default().is_zero());
    }

    #[test]
    fn native_com_probe_is_read_only_and_never_panics() {
        // Read-only probe against Windows' ImmersiveShell: verifies COM binding and vtable alignment on the host OS.
        if is_available() {
            let snap = snapshot().expect("snapshot succeeds when native service is available");
            assert!(!snap.desktops.is_empty());
            assert!(snap.active_number >= 1 && snap.active_number <= snap.desktops.len());
            assert!(snap.desktops.iter().any(|d| d.active && d.id == snap.active_id));
            // Verify zero handle never crashes pin query.
            assert!(!is_window_pinned(0));
        }
    }
}
