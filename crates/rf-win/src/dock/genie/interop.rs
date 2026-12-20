//! The three composition interop interfaces the `windows` crate does not generate.
//!
//! MacDock's `GenieGpu.cs` declares the same interfaces by hand (its `ComImport` definitions); the GUIDs and method order
//! are copied from it. They are the only way to put a `Compositor` tree on a plain Win32 window, to make a
//! `CompositionGraphicsDevice` from a D3D11 device, and to write pixels into a `CompositionDrawingSurface`.
//!
//! `windows-interface` makes the methods of a public interface private to the module that defines it, so each interface is
//! wrapped in a small public type here and `gpu.rs` calls the wrapper.

// (the COM methods keep the names and spelling of the Windows headers)
#![allow(non_snake_case)]

use std::ffi::c_void;
use std::ptr::null_mut;

use windows::UI::Composition::{CompositionDrawingSurface, CompositionGraphicsDevice, CompositionTarget, Compositor};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows_core::{interface, BOOL, GUID, HRESULT, IUnknown, IUnknown_Vtbl, Interface};

/// `Windows.UI.Composition.Interop.h` `ICompositorInterop` (MacDock `GenieGpu.cs:26-32`).
#[interface("25297D5C-3AD4-4C9C-B5CF-E36A38512330")]
unsafe trait ICompositorInterop: IUnknown {
    fn CreateCompositionSurfaceForHandle(&self, handle: *mut c_void, surface: *mut *mut c_void) -> HRESULT;
    fn CreateCompositionSurfaceForSwapChain(&self, swap_chain: *mut c_void, surface: *mut *mut c_void) -> HRESULT;
    fn CreateGraphicsDevice(&self, rendering_device: *mut c_void, device: *mut *mut c_void) -> HRESULT;
}

/// `ICompositorDesktopInterop` (MacDock `GenieGpu.cs:23-24`).
#[interface("29E691FA-4567-4DCA-B319-D0F207EB6807")]
unsafe trait ICompositorDesktopInterop: IUnknown {
    fn CreateDesktopWindowTarget(&self, hwnd: HWND, topmost: BOOL, target: *mut *mut c_void) -> HRESULT;
}

/// `ICompositionDrawingSurfaceInterop` (MacDock `GenieGpu.cs:34-39`): `BeginDraw` hands out the D3D11 texture behind a
/// drawing surface, which is then filled with `UpdateSubresource`.
#[interface("FD04E6E3-FE0C-4C3C-AB19-A07601A576EE")]
unsafe trait ICompositionDrawingSurfaceInterop: IUnknown {
    fn BeginDraw(&self, update_rect: *const RECT, iid: *const GUID, update_object: *mut *mut c_void, update_offset: *mut POINT) -> HRESULT;
    fn EndDraw(&self) -> HRESULT;
}

/// The compositor's desktop-window and graphics-device interop.
pub struct CompositorInterop(ICompositorInterop);

impl CompositorInterop {
    pub fn cast(compositor: &Compositor) -> Option<CompositorInterop> {
        compositor.cast::<ICompositorInterop>().ok().map(CompositorInterop)
    }

    pub fn create_graphics_device(&self, device: *mut c_void) -> Option<CompositionGraphicsDevice> {
        let mut raw = null_mut();
        unsafe { self.0.CreateGraphicsDevice(device, &mut raw) }.ok().ok()?;
        if raw.is_null() {
            return None;
        }
        let unknown = unsafe { IUnknown::from_raw(raw) };
        unknown.cast().ok()
    }
}

/// The compositor's interop for a plain Win32 window.
pub struct DesktopInterop(ICompositorDesktopInterop);

impl DesktopInterop {
    pub fn cast(compositor: &Compositor) -> Option<DesktopInterop> {
        compositor.cast::<ICompositorDesktopInterop>().ok().map(DesktopInterop)
    }

    /// The interop method returns an `IDesktopWindowTarget`, which is NOT an `ICompositionTarget`: the two are separate
    /// interfaces on the same object (the C# helper's `Marshal.GetObjectForIUnknown` does the same query implicitly). Wrapping
    /// the raw pointer as a `CompositionTarget` would read `SetRoot` from `IDesktopWindowTarget`'s one-method vtable and
    /// crash in dcomp.dll, so the pointer is queried for the target interface first.
    pub fn create_target(&self, hwnd: HWND) -> Option<CompositionTarget> {
        let mut raw = null_mut();
        unsafe { self.0.CreateDesktopWindowTarget(hwnd, false.into(), &mut raw) }.ok().ok()?;
        if raw.is_null() {
            return None;
        }
        let unknown = unsafe { IUnknown::from_raw(raw) };
        unknown.cast().ok()
    }
}

/// The D3D11 texture behind a drawing surface.
pub struct DrawingSurfaceInterop(ICompositionDrawingSurfaceInterop);

impl DrawingSurfaceInterop {
    pub fn cast(surface: &CompositionDrawingSurface) -> Option<DrawingSurfaceInterop> {
        surface.cast::<ICompositionDrawingSurfaceInterop>().ok().map(DrawingSurfaceInterop)
    }

    /// Begins a draw and returns the texture for `iid`, with the surface's offset inside that texture.
    pub fn begin_draw(&self, iid: &GUID) -> Option<(*mut c_void, POINT)> {
        let mut raw = null_mut();
        let mut offset = POINT::default();
        unsafe { self.0.BeginDraw(std::ptr::null(), iid, &mut raw, &mut offset) }.ok().ok()?;
        (!raw.is_null()).then_some((raw, offset))
    }

    pub fn end_draw(&self) -> bool {
        unsafe { self.0.EndDraw() }.is_ok()
    }
}
