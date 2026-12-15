//! Direct3D 11 + DirectComposition per-monitor overlay for Genie and Scale minimize/restore animations.

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, HANDLE, HMODULE, HWND, LPARAM, LRESULT, RECT, TRUE, WPARAM};
use windows::Win32::Graphics::Direct3D::Fxc::{D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCompile};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
    ID3DBlob,
};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::{DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R32G32_FLOAT, DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_PRESENT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice, IDXGIFactory2, IDXGISwapChain1,
};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{CreateEventW, INFINITE, SetEvent};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, HWND_TOPMOST, MSG, MsgWaitForMultipleObjects, PM_REMOVE,
    PeekMessageW, QS_ALLINPUT, RegisterClassExW, SW_HIDE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetWindowPos,
    ShowWindow, TranslateMessage, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{Interface, PCSTR, PCWSTR, w};

use crate::dock::layout::DockEdge;

use super::capture::Snapshot;
use super::math::{Direction, GENIE_MAX_VERTICES, RectF, Style, Vertex, build_mesh, duration_ms};

const SHADER_SRC: &str = r#"
cbuffer Params : register(b0) {
    float4 win_params; // x=win_w, y=win_h, z=corner_radius, w=alpha
};

Texture2D tex : register(t0);
SamplerState samp : register(s0);

struct VSIn {
    float2 pos : POSITION;
    float2 uv  : TEXCOORD0;
};

struct VSOut {
    float4 pos : SV_POSITION;
    float2 uv  : TEXCOORD0;
};

VSOut vs_main(VSIn v) {
    VSOut o;
    o.pos = float4(v.pos, 0.0, 1.0);
    o.uv = v.uv;
    return o;
}

float4 ps_main(VSOut i) : SV_TARGET {
    float4 c = tex.Sample(samp, i.uv);
    float2 sz = win_params.xy;
    float r = win_params.z;
    float mask = 1.0;
    if (r > 0.5) {
        float2 p = abs((i.uv - 0.5) * sz) - (0.5 * sz - r);
        float d = length(max(p, 0.0)) + min(max(p.x, p.y), 0.0) - r;
        mask = saturate(0.5 - d);
    }
    float a = saturate(win_params.w * mask);
    return float4(c.rgb * a, a);
}
"#;

const INSTANT_FLUSH: Duration = Duration::from_micros(500);
const INSTANT_FLUSHES_BEFORE_WAIT: u32 = 3;

pub struct WakeEvent(HANDLE);

unsafe impl Send for WakeEvent {}
unsafe impl Sync for WakeEvent {}

impl WakeEvent {
    pub fn new() -> anyhow::Result<Arc<Self>> {
        let h = unsafe { CreateEventW(None, false, false, PCWSTR::null()) }?;
        Ok(Arc::new(Self(h)))
    }

    pub fn signal(&self) {
        unsafe {
            let _ = SetEvent(self.0);
        }
    }

    pub fn handle(&self) -> HANDLE {
        self.0
    }
}

impl Drop for WakeEvent {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

#[derive(Clone)]
pub struct RenderSender {
    tx: Sender<RenderCmd>,
    wake: Arc<WakeEvent>,
}

impl RenderSender {
    pub fn new(tx: Sender<RenderCmd>, wake: Arc<WakeEvent>) -> Self {
        Self { tx, wake }
    }

    pub fn send(&self, cmd: RenderCmd) -> bool {
        let ok = self.tx.send(cmd).is_ok();
        if ok {
            self.wake.signal();
        }
        ok
    }
}

pub enum RenderCmd {
    Start(FlightRequest),
    Preload(isize, Arc<Snapshot>),
    DropPreload(isize),
    Shutdown,
}

pub struct FlightRequest {
    pub hwnd: isize,
    pub style: Style,
    pub edge: DockEdge,
    pub direction: Direction,
    pub snapshot: Arc<Snapshot>,
    pub target_rect: [i32; 4],
    pub monitor_hmon: isize,
    pub monitor_rect: [i32; 4],
    /// For `Direction::Restore`: signaled when the final full-size frame is on screen so the caller can show the real window beneath it.
    pub restore_ready: Option<Sender<()>>,
    /// For `Direction::Restore`: caller signals once the real window is visible so the overlay can clear cleanly.
    pub restore_shown: Option<Receiver<()>>,
}

struct ActiveFlight {
    hwnd: isize,
    style: Style,
    edge: DockEdge,
    direction: Direction,
    src: RectF,
    dst: RectF,
    win_w: f32,
    win_h: f32,
    corner_radius: f32,
    monitor_hmon: isize,
    monitor_rect: RectF,
    started: Option<Instant>,
    duration_ms: f32,
    srv: ID3D11ShaderResourceView,
    restore_ready: Option<Sender<()>>,
    restore_shown: Option<Receiver<()>>,
    held_for_restore: bool,
}

struct MonitorOverlay {
    hwnd: HWND,
    rect: [i32; 4],
    sc: IDXGISwapChain1,
    _visual: IDCompositionVisual,
    target: IDCompositionTarget,
    visible: bool,
}

struct GpuState {
    dev: ID3D11Device,
    ctx: ID3D11DeviceContext,
    factory: IDXGIFactory2,
    dcomp: IDCompositionDevice,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    layout: ID3D11InputLayout,
    vb: ID3D11Buffer,
    cb: ID3D11Buffer,
    sampler: ID3D11SamplerState,
    blend: ID3D11BlendState,
    raster: ID3D11RasterizerState,
    overlays: HashMap<isize, MonitorOverlay>,
    preloaded: Option<(isize, u64, ID3D11ShaderResourceView)>,
}

impl Drop for GpuState {
    fn drop(&mut self) {
        for (_, ov) in self.overlays.drain() {
            unsafe {
                let _ = ov.target.SetRoot(None::<&IDCompositionVisual>);
                let _ = self.dcomp.Commit();
                let _ = DestroyWindow(ov.hwnd);
            }
        }
    }
}

unsafe fn compile_shader(entry: &str, target: &str) -> Result<Vec<u8>, String> {
    let (mut blob, mut err): (Option<ID3DBlob>, Option<ID3DBlob>) = (None, None);
    let (n, e, t) = ("min_anim.hlsl\0", format!("{entry}\0"), format!("{target}\0"));
    let r = unsafe {
        D3DCompile(
            SHADER_SRC.as_ptr() as *const c_void,
            SHADER_SRC.len(),
            PCSTR(n.as_ptr()),
            None,
            None,
            PCSTR(e.as_ptr()),
            PCSTR(t.as_ptr()),
            D3DCOMPILE_OPTIMIZATION_LEVEL3,
            0,
            &mut blob,
            Some(&mut err),
        )
    };
    if let Err(er) = r {
        let msg = err
            .map(|b| unsafe { String::from_utf8_lossy(std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize())).into_owned() })
            .unwrap_or_default();
        return Err(format!("min_anim shader {entry}: {er}: {msg}"));
    }
    let b = blob.ok_or_else(|| format!("min_anim shader {entry}: no bytecode"))?;
    Ok(unsafe { std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()).to_vec() })
}

fn ensure_overlay_class() -> bool {
    static CLASS_ONCE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *CLASS_ONCE.get_or_init(|| unsafe {
        let Ok(hinst) = GetModuleHandleW(None) else { return false };
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(overlay_wndproc),
            hInstance: hinst.into(),
            lpszClassName: w!("RustyfilesMinAnimOverlay"),
            ..Default::default()
        };
        RegisterClassExW(&wc) != 0
    })
}

unsafe extern "system" fn overlay_wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

impl GpuState {
    unsafe fn new() -> Result<Self, String> {
        let (mut dev, mut ctx) = (None, None);
        let hr = unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&[D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&mut dev),
                None,
                Some(&mut ctx),
            )
        };
        if hr.is_err() {
            unsafe {
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_WARP,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    Some(&[D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0]),
                    D3D11_SDK_VERSION,
                    Some(&mut dev),
                    None,
                    Some(&mut ctx),
                )
            }
            .map_err(|e| format!("D3D11CreateDevice: {e}"))?;
        }
        let (Some(dev), Some(ctx)) = (dev, ctx) else {
            return Err("D3D11CreateDevice returned None".into());
        };
        let dxgi_dev: IDXGIDevice = dev.cast().map_err(|e| format!("IDXGIDevice: {e}"))?;
        let factory: IDXGIFactory2 = unsafe { CreateDXGIFactory1() }.map_err(|e| format!("CreateDXGIFactory1: {e}"))?;
        let dcomp: IDCompositionDevice = unsafe { DCompositionCreateDevice(&dxgi_dev) }.map_err(|e| format!("DCompositionCreateDevice: {e}"))?;

        let vs_bytes = unsafe { compile_shader("vs_main", "vs_5_0")? };
        let ps_bytes = unsafe { compile_shader("ps_main", "ps_5_0")? };
        let mut vs = None;
        unsafe { dev.CreateVertexShader(&vs_bytes, None::<&ID3D11ClassLinkage>, Some(&mut vs)) }
            .map_err(|e| format!("CreateVertexShader: {e}"))?;
        let mut ps = None;
        unsafe { dev.CreatePixelShader(&ps_bytes, None::<&ID3D11ClassLinkage>, Some(&mut ps)) }
            .map_err(|e| format!("CreatePixelShader: {e}"))?;

        let pos_name = b"POSITION\0";
        let uv_name = b"TEXCOORD\0";
        let ied = [
            D3D11_INPUT_ELEMENT_DESC {
                SemanticName: PCSTR(pos_name.as_ptr()),
                SemanticIndex: 0,
                Format: DXGI_FORMAT_R32G32_FLOAT,
                InputSlot: 0,
                AlignedByteOffset: 0,
                InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
                InstanceDataStepRate: 0,
            },
            D3D11_INPUT_ELEMENT_DESC {
                SemanticName: PCSTR(uv_name.as_ptr()),
                SemanticIndex: 0,
                Format: DXGI_FORMAT_R32G32_FLOAT,
                InputSlot: 0,
                AlignedByteOffset: 8,
                InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
                InstanceDataStepRate: 0,
            },
        ];
        let mut layout = None;
        unsafe { dev.CreateInputLayout(&ied, &vs_bytes, Some(&mut layout)) }.map_err(|e| format!("CreateInputLayout: {e}"))?;

        let mut vb = None;
        unsafe {
            dev.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: (GENIE_MAX_VERTICES * size_of::<Vertex>()) as u32,
                    Usage: D3D11_USAGE_DYNAMIC,
                    BindFlags: D3D11_BIND_VERTEX_BUFFER.0 as u32,
                    CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                    ..Default::default()
                },
                None,
                Some(&mut vb),
            )
        }
        .map_err(|e| format!("CreateBuffer(VB): {e}"))?;

        let mut cb = None;
        unsafe {
            dev.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: 16,
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                    ..Default::default()
                },
                None,
                Some(&mut cb),
            )
        }
        .map_err(|e| format!("CreateBuffer(CB): {e}"))?;

        let mut sampler = None;
        unsafe {
            dev.CreateSamplerState(
                &D3D11_SAMPLER_DESC {
                    Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                    AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                    ComparisonFunc: D3D11_COMPARISON_NEVER,
                    MaxLOD: f32::MAX,
                    ..Default::default()
                },
                Some(&mut sampler),
            )
        }
        .map_err(|e| format!("CreateSamplerState: {e}"))?;

        let mut blend_desc = D3D11_BLEND_DESC::default();
        blend_desc.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
            BlendEnable: true.into(),
            SrcBlend: D3D11_BLEND_ONE,
            DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
            BlendOp: D3D11_BLEND_OP_ADD,
            SrcBlendAlpha: D3D11_BLEND_ONE,
            DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
            BlendOpAlpha: D3D11_BLEND_OP_ADD,
            RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
        };
        let mut blend = None;
        unsafe { dev.CreateBlendState(&blend_desc, Some(&mut blend)) }.map_err(|e| format!("CreateBlendState: {e}"))?;

        let mut raster = None;
        unsafe {
            dev.CreateRasterizerState(
                &D3D11_RASTERIZER_DESC {
                    FillMode: D3D11_FILL_SOLID,
                    CullMode: D3D11_CULL_NONE,
                    DepthClipEnable: true.into(),
                    ..Default::default()
                },
                Some(&mut raster),
            )
        }
        .map_err(|e| format!("CreateRasterizerState: {e}"))?;

        Ok(Self {
            dev,
            ctx,
            factory,
            dcomp,
            vs: vs.ok_or("vs")?,
            ps: ps.ok_or("ps")?,
            layout: layout.ok_or("layout")?,
            vb: vb.ok_or("vb")?,
            cb: cb.ok_or("cb")?,
            sampler: sampler.ok_or("sampler")?,
            blend: blend.ok_or("blend")?,
            raster: raster.ok_or("raster")?,
            overlays: HashMap::new(),
            preloaded: None,
        })
    }

    unsafe fn upload_snapshot(&self, snap: &Snapshot) -> Result<ID3D11ShaderResourceView, String> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: snap.width,
            Height: snap.height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_IMMUTABLE,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            ..Default::default()
        };
        let init = D3D11_SUBRESOURCE_DATA {
            pSysMem: snap.bgra.as_ptr() as *const c_void,
            SysMemPitch: snap.width * 4,
            SysMemSlicePitch: snap.width * snap.height * 4,
        };
        let mut tex = None;
        unsafe { self.dev.CreateTexture2D(&desc, Some(&init), Some(&mut tex)) }.map_err(|e| format!("CreateTexture2D: {e}"))?;
        let tex = tex.ok_or("CreateTexture2D returned None")?;
        let mut srv = None;
        unsafe { self.dev.CreateShaderResourceView(&tex, None, Some(&mut srv)) }.map_err(|e| format!("CreateSRV: {e}"))?;
        srv.ok_or_else(|| "CreateSRV returned None".into())
    }

    unsafe fn ensure_overlay_hidden(&mut self, hmon: isize, rect: [i32; 4]) -> Result<(), String> {
        let w = (rect[2] - rect[0]).max(1) as u32;
        let h = (rect[3] - rect[1]).max(1) as u32;
        if let Some(ov) = self.overlays.get_mut(&hmon) {
            if ov.rect != rect {
                unsafe {
                    self.ctx.ClearState();
                    self.ctx.Flush();
                    ov.sc.ResizeBuffers(0, w, h, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))
                        .map_err(|e| format!("ResizeBuffers: {e}"))?;
                    let _ = SetWindowPos(ov.hwnd, Some(HWND_TOPMOST), rect[0], rect[1], w as i32, h as i32, SWP_NOACTIVATE);
                }
                ov.rect = rect;
            }
            return Ok(());
        }

        if !ensure_overlay_class() {
            return Err("RegisterClassExW(RustyfilesMinAnimOverlay) failed".into());
        }
        let hinst = unsafe { GetModuleHandleW(None) }.map_err(|e| format!("GetModuleHandleW: {e}"))?;
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP,
                w!("RustyfilesMinAnimOverlay"),
                w!(""),
                WS_POPUP,
                rect[0],
                rect[1],
                w as i32,
                h as i32,
                None,
                None,
                Some(hinst.into()),
                None,
            )
        }
        .map_err(|e| format!("CreateWindowExW: {e}"))?;

        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: w,
            Height: h,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            ..Default::default()
        };
        let sc = unsafe { self.factory.CreateSwapChainForComposition(&self.dev, &desc, None) }
            .map_err(|e| format!("CreateSwapChainForComposition: {e}"))?;
        let visual = unsafe { self.dcomp.CreateVisual() }.map_err(|e| format!("CreateVisual: {e}"))?;
        unsafe { visual.SetContent(&sc) }.map_err(|e| format!("SetContent: {e}"))?;
        let target = unsafe { self.dcomp.CreateTargetForHwnd(hwnd, true) }.map_err(|e| format!("CreateTargetForHwnd: {e}"))?;
        unsafe { target.SetRoot(&visual) }.map_err(|e| format!("SetRoot: {e}"))?;
        unsafe { self.dcomp.Commit() }.map_err(|e| format!("Commit: {e}"))?;

        let ov = MonitorOverlay { hwnd, rect, sc, _visual: visual, target, visible: false };
        unsafe { clear_overlay(&self.dev, &self.ctx, &ov) }?;
        self.overlays.insert(hmon, ov);
        Ok(())
    }

    unsafe fn show_overlay(&mut self, hmon: isize) {
        if let Some(ov) = self.overlays.get_mut(&hmon)
            && !ov.visible
        {
            unsafe {
                let _ = SetWindowPos(
                    ov.hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
            ov.visible = true;
        }
    }
}

unsafe fn clear_overlay(dev: &ID3D11Device, ctx: &ID3D11DeviceContext, ov: &MonitorOverlay) -> Result<(), String> {
    for _ in 0..2 {
        let back: ID3D11Texture2D = unsafe { ov.sc.GetBuffer(0) }.map_err(|e| format!("GetBuffer: {e}"))?;
        let mut rtv = None;
        unsafe { dev.CreateRenderTargetView(&back, None, Some(&mut rtv)) }.map_err(|e| format!("CreateRTV: {e}"))?;
        if let Some(rtv) = rtv {
            unsafe { ctx.ClearRenderTargetView(&rtv, &[0.0; 4]) };
        }
        unsafe { ov.sc.Present(0, DXGI_PRESENT(0)) }.ok().map_err(|e| format!("Present(clear): {e}"))?;
    }
    Ok(())
}

fn pump_overlay_messages() {
    let mut msg = MSG::default();
    unsafe {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn enumerate_monitors() -> Vec<(isize, [i32; 4])> {
    unsafe extern "system" fn each(hmon: HMONITOR, _hdc: HDC, _rc: *mut RECT, lp: LPARAM) -> windows::core::BOOL {
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if unsafe { GetMonitorInfoW(hmon, &mut mi).as_bool() } {
            let out = unsafe { &mut *(lp.0 as *mut Vec<(isize, [i32; 4])>) };
            out.push((hmon.0 as isize, [mi.rcMonitor.left, mi.rcMonitor.top, mi.rcMonitor.right, mi.rcMonitor.bottom]));
        }
        TRUE
    }
    let mut list = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut list as *mut Vec<(isize, [i32; 4])> as isize));
    }
    list
}

fn prewarm_gpu(gpu: &mut Option<GpuState>) {
    if gpu.is_none() {
        match unsafe { GpuState::new() } {
            Ok(g) => *gpu = Some(g),
            Err(e) => {
                log::warn!("min_anim: D3D11 prewarm failed: {e}");
                return;
            }
        }
    }
    if let Some(g) = gpu.as_mut() {
        for (hmon, rect) in enumerate_monitors() {
            if let Err(e) = unsafe { g.ensure_overlay_hidden(hmon, rect) } {
                log::warn!("min_anim: overlay prewarm failed for monitor {hmon:#x}: {e}");
            }
        }
    }
}

pub fn run_renderer(rx: Receiver<RenderCmd>, wake: Arc<WakeEvent>) {
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let mut gpu: Option<GpuState> = None;
    prewarm_gpu(&mut gpu);
    let mut flights: Vec<ActiveFlight> = Vec::new();
    let mut verts: Vec<Vertex> = Vec::with_capacity(GENIE_MAX_VERTICES);
    let mut instant_flushes = 0u32;
    let mut pending_preload: Option<(isize, Arc<Snapshot>)> = None;

    let apply_cmd = |cmd: RenderCmd, gpu: &mut Option<GpuState>, flights: &mut Vec<ActiveFlight>, pending_preload: &mut Option<(isize, Arc<Snapshot>)>| -> bool {
        match cmd {
            RenderCmd::Start(req) => {
                if pending_preload.as_ref().is_some_and(|(h, _)| *h == req.hwnd) {
                    *pending_preload = None;
                }
                start_flight(req, gpu, flights);
                true
            }
            RenderCmd::Preload(hwnd, snap) => {
                *pending_preload = Some((hwnd, snap));
                true
            }
            RenderCmd::DropPreload(hwnd) => {
                if pending_preload.as_ref().is_some_and(|(h, _)| *h == hwnd) {
                    *pending_preload = None;
                }
                if let Some(g) = gpu.as_mut()
                    && g.preloaded.as_ref().is_some_and(|(h, _, _)| *h == hwnd)
                {
                    g.preloaded = None;
                }
                true
            }
            RenderCmd::Shutdown => false,
        }
    };

    loop {
        loop {
            match rx.try_recv() {
                Ok(cmd) => {
                    if !apply_cmd(cmd, &mut gpu, &mut flights, &mut pending_preload) {
                        return;
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }

        if flights.is_empty() {
            if let Some((hwnd, snap)) = pending_preload.take() {
                if gpu.is_none() {
                    prewarm_gpu(&mut gpu);
                }
                if let Some(g) = gpu.as_mut()
                    && g.preloaded.as_ref().is_none_or(|(h, id, _)| *h != hwnd || *id != snap.id)
                {
                    match unsafe { g.upload_snapshot(&snap) } {
                        Ok(srv) => g.preloaded = Some((hwnd, snap.id, srv)),
                        Err(e) => log::warn!("min_anim: preload failed: {e}"),
                    }
                }
            }
            pump_overlay_messages();
            match rx.try_recv() {
                Ok(cmd) => {
                    if !apply_cmd(cmd, &mut gpu, &mut flights, &mut pending_preload) {
                        return;
                    }
                    continue;
                }
                Err(TryRecvError::Disconnected) => return,
                Err(TryRecvError::Empty) => {}
            }
            let handles = [wake.handle()];
            unsafe {
                let _ = MsgWaitForMultipleObjects(Some(&handles), false, INFINITE, QS_ALLINPUT);
            }
            pump_overlay_messages();
            continue;
        }
        pump_overlay_messages();

        let Some(g) = gpu.as_mut() else {
            flights.clear();
            continue;
        };

        let now = Instant::now();
        let mut drawn_mons: Vec<isize> = Vec::new();
        for f in &flights {
            if !drawn_mons.contains(&f.monitor_hmon) {
                drawn_mons.push(f.monitor_hmon);
            }
        }

        let mut device_lost = false;
        let mut mon_idx = 0;
        while mon_idx < drawn_mons.len() {
            let hmon = drawn_mons[mon_idx];
            mon_idx += 1;
            let mon_rect = flights.iter().find(|f| f.monitor_hmon == hmon).map(|f| f.monitor_rect).unwrap();
            let mon_i32 = [mon_rect.left as i32, mon_rect.top as i32, mon_rect.right as i32, mon_rect.bottom as i32];
            let res = unsafe { render_monitor(g, hmon, mon_i32, &mut flights, now, &mut verts) };
            if let Err(e) = res {
                log::warn!("min_anim: render failed ({e}); resetting D3D device");
                device_lost = true;
                break;
            }
        }
        if device_lost {
            gpu = None;
            flights.clear();
            continue;
        }

        // Handle Restore hand-off synchronously once its final full-size frame has been presented.
        let mut i = 0;
        while i < flights.len() {
            let started = flights[i].started.unwrap_or(now);
            let elapsed = now.saturating_duration_since(started).as_secs_f32() * 1000.0;
            let t = (elapsed / flights[i].duration_ms).clamp(0.0, 1.0);
            if flights[i].direction == Direction::Restore && t >= 1.0 {
                if !flights[i].held_for_restore {
                    flights[i].held_for_restore = true;
                    if let Some(tx) = flights[i].restore_ready.take() {
                        let _ = tx.send(());
                    }
                    if let Some(shown_rx) = flights[i].restore_shown.take() {
                        let _ = shown_rx.recv_timeout(Duration::from_millis(350));
                        pace(&mut instant_flushes);
                    }
                }
                flights.remove(i);
            } else if flights[i].direction == Direction::Minimize && t >= 1.0 {
                flights.remove(i);
            } else {
                i += 1;
            }
        }

        // Hide and clear overlays that no longer have active flights.
        let active_mons: Vec<isize> = flights.iter().map(|f| f.monitor_hmon).collect();
        for (&hmon, ov) in &mut g.overlays {
            if ov.visible && !active_mons.contains(&hmon) {
                let _ = unsafe { clear_overlay(&g.dev, &g.ctx, ov) };
                unsafe { let _ = ShowWindow(ov.hwnd, SW_HIDE); }
                ov.visible = false;
            }
        }

        if !flights.is_empty() {
            pace(&mut instant_flushes);
        }
    }
}

fn pace(instant_flushes: &mut u32) {
    let t0 = Instant::now();
    let ok = unsafe { DwmFlush().is_ok() };
    if ok && t0.elapsed() >= INSTANT_FLUSH {
        *instant_flushes = 0;
    } else {
        *instant_flushes = instant_flushes.saturating_add(1);
        if !ok || *instant_flushes >= INSTANT_FLUSHES_BEFORE_WAIT {
            std::thread::sleep(Duration::from_millis(8));
        }
    }
}

fn start_flight(req: FlightRequest, gpu: &mut Option<GpuState>, flights: &mut Vec<ActiveFlight>) {
    if req.style == Style::Off {
        if let Some(tx) = req.restore_ready {
            let _ = tx.send(());
        }
        return;
    }
    if gpu.is_none() {
        match unsafe { GpuState::new() } {
            Ok(g) => *gpu = Some(g),
            Err(e) => {
                log::warn!("min_anim: D3D11 init failed: {e}");
                if let Some(tx) = req.restore_ready {
                    let _ = tx.send(());
                }
                return;
            }
        }
    }
    let g = gpu.as_mut().unwrap();
    let srv = match g.preloaded.take() {
        Some((h, id, s)) if h == req.hwnd && id == req.snapshot.id => s,
        other => {
            g.preloaded = other;
            match unsafe { g.upload_snapshot(&req.snapshot) } {
                Ok(s) => s,
                Err(e) => {
                    log::warn!("min_anim: texture upload failed: {e}");
                    if let Some(tx) = req.restore_ready {
                        let _ = tx.send(());
                    }
                    return;
                }
            }
        }
    };

    // Query fresh monitor bounds in case monitor layout shifted.
    let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let mon_rect = if unsafe { GetMonitorInfoW(HMONITOR(req.monitor_hmon as *mut _), &mut mi).as_bool() } {
        RectF::from_i32([mi.rcMonitor.left, mi.rcMonitor.top, mi.rcMonitor.right, mi.rcMonitor.bottom])
    } else {
        RectF::from_i32(req.monitor_rect)
    };

    // Replace any older flight for the same window.
    flights.retain(|f| f.hwnd != req.hwnd);
    flights.push(ActiveFlight {
        hwnd: req.hwnd,
        style: req.style,
        edge: req.edge,
        direction: req.direction,
        src: RectF::from_i32(req.snapshot.rect),
        dst: RectF::from_i32(req.target_rect),
        win_w: req.snapshot.width as f32,
        win_h: req.snapshot.height as f32,
        corner_radius: req.snapshot.corner_radius,
        monitor_hmon: req.monitor_hmon,
        monitor_rect: mon_rect,
        started: None,
        duration_ms: duration_ms(req.style, req.direction).max(1.0),
        srv,
        restore_ready: req.restore_ready,
        restore_shown: req.restore_shown,
        held_for_restore: false,
    });
}

unsafe fn render_monitor(
    g: &mut GpuState,
    hmon: isize,
    mon_i32: [i32; 4],
    flights: &mut [ActiveFlight],
    now: Instant,
    verts: &mut Vec<Vertex>,
) -> Result<(), String> {
    let w = (mon_i32[2] - mon_i32[0]).max(1) as f32;
    let h = (mon_i32[3] - mon_i32[1]).max(1) as f32;
    unsafe { g.ensure_overlay_hidden(hmon, mon_i32)? };
    let (sc, back_rtv) = {
        let sc = g.overlays.get(&hmon).ok_or("overlay")?.sc.clone();
        let back: ID3D11Texture2D = unsafe { sc.GetBuffer(0) }.map_err(|e| format!("GetBuffer: {e}"))?;
        let mut rtv = None;
        unsafe { g.dev.CreateRenderTargetView(&back, None, Some(&mut rtv)) }.map_err(|e| format!("CreateRTV: {e}"))?;
        (sc, rtv.ok_or("rtv")?)
    };

    let ctx = &g.ctx;
    unsafe {
        ctx.ClearRenderTargetView(&back_rtv, &[0.0; 4]);
        let rtvs = [Some(back_rtv)];
        ctx.OMSetRenderTargets(Some(&rtvs), None);
        ctx.OMSetBlendState(&g.blend, None, 0xFFFF_FFFF);
        ctx.RSSetState(&g.raster);
        let vp = [D3D11_VIEWPORT { TopLeftX: 0.0, TopLeftY: 0.0, Width: w, Height: h, MinDepth: 0.0, MaxDepth: 1.0 }];
        ctx.RSSetViewports(Some(&vp));
        ctx.IASetInputLayout(&g.layout);
        ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        ctx.VSSetShader(&g.vs, None);
        ctx.PSSetShader(&g.ps, None);
        let smps = [Some(g.sampler.clone())];
        ctx.PSSetSamplers(0, Some(&smps));
    }

    for f in flights.iter_mut().filter(|f| f.monitor_hmon == hmon) {
        let started = *f.started.get_or_insert(now);
        let elapsed = now.saturating_duration_since(started).as_secs_f32() * 1000.0;
        let t = (elapsed / f.duration_ms).clamp(0.0, 1.0);
        let progress = match f.direction {
            Direction::Minimize => t,
            Direction::Restore => 1.0 - t,
        };
        let alpha = build_mesh(f.style, f.edge, f.src, f.dst, f.monitor_rect, progress, verts);
        if verts.is_empty() || alpha <= 0.0 {
            continue;
        }
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe { ctx.Map(&g.vb, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped)) }.map_err(|e| format!("Map(VB): {e}"))?;
        let copy_count = verts.len().min(GENIE_MAX_VERTICES);
        unsafe {
            std::ptr::copy_nonoverlapping(verts.as_ptr(), mapped.pData as *mut Vertex, copy_count);
            ctx.Unmap(&g.vb, 0);
        }
        let cb_data: [f32; 4] = [f.win_w, f.win_h, f.corner_radius, alpha];
        unsafe {
            ctx.UpdateSubresource(&g.cb, 0, None, cb_data.as_ptr() as *const c_void, 0, 0);
            let stride = size_of::<Vertex>() as u32;
            let offset = 0u32;
            ctx.IASetVertexBuffers(0, 1, Some(&Some(g.vb.clone())), Some(&stride), Some(&offset));
            ctx.PSSetConstantBuffers(0, Some(&[Some(g.cb.clone())]));
            ctx.PSSetShaderResources(0, Some(&[Some(f.srv.clone())]));
            ctx.Draw(copy_count as u32, 0);
        }
    }

    unsafe { sc.Present(0, DXGI_PRESENT(0)) }.ok().map_err(|e| format!("Present: {e}"))?;
    unsafe { g.show_overlay(hmon) };
    Ok(())
}
