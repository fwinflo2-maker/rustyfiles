//! The compositor renderer: one uploaded copy of the window, thin strips whose width and position are expressions of a few
//! animated numbers.
//!
//! Ported from MacDock `GenieGpu.cs` on the experiment branch. The compositor runs the whole flight itself at the display's
//! refresh rate: nothing is redrawn or copied per frame, so a frame can neither be late because the dock is busy nor show half
//! old, half new. The strip layout and expressions follow Muelle (https://github.com/crafter-station/Muelle, MIT, © 2026
//! Muelle contributors, `apps/dock/src/flight.rs`) through MacDock's port of it; Muelle's MIT terms are the same as the
//! MacDock notice at the top of `mod.rs`.
//!
//! The C# version uses `Windows.UI.Composition`; this is the same API. The three interop interfaces windows-rs does not generate
//! are in [`super::interop`].

use std::ffi::c_void;
use std::mem::size_of;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use windows::core::{w, Interface, HSTRING, PCWSTR};
use windows::Foundation::TimeSpan;
use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
use windows::Graphics::SizeInt32;
use windows::System::DispatcherQueueController;
use windows::UI::Composition::{
    AnimationDelayBehavior, CompositionBorderMode, CompositionBrush, CompositionDrawingSurface, CompositionEasingFunction, CompositionGraphicsDevice, CompositionObject,
    CompositionPropertySet, CompositionStretch, CompositionSurfaceBrush, CompositionTarget, Compositor, ContainerVisual, ExpressionAnimation, SpriteVisual, Visual,
};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, D3D11_BOX, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dwm::{
    DWMWA_CLOAK, DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DwmSetWindowAttribute,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions, RoInitialize, RO_INIT_SINGLETHREADED,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongW, GWL_EXSTYLE, HTTRANSPARENT, MA_NOACTIVATE, RegisterClassExW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
    SetWindowPos, WINDOW_EX_STYLE, WM_MOUSEACTIVATE, WM_NCHITTEST, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};

use super::interop::{CompositorInterop, DesktopInterop, DrawingSurfaceInterop};
use super::motion::{self, Flight, Pose, Style, LEAD_MS, MAX_STRIPS, SAMPLES};
use super::snapshot::Snapshot;
use super::turn::Turn;
use crate::dock::layout::Rect;
use windows_future::AsyncActionCompletedHandler;
use windows_numerics::{Matrix3x2, Matrix4x4, Vector2, Vector3};

const CLASS: PCWSTR = w!("RustyfilesGenieGpu");

/// The "genie starting" marker in `%TEMP%`, written when the compositor side begins to be built and removed when the build
/// returns (whether it worked or failed cleanly).
const STARTING: &str = "rustyfiles-genie-starting";
/// How long a crash during the build keeps the compositor renderer off. After this the next start tries it again, so a driver
/// update can bring the compositor back without the user having to find the marker.
const STARTING_RETRY: Duration = Duration::from_secs(7 * 24 * 60 * 60);

fn starting_marker() -> PathBuf {
    std::env::temp_dir().join(STARTING)
}

/// Whether the previous start ended inside [`Gpu::new`] without returning. The release build aborts on a panic and the effect
/// runs inside the Dock's process, so a driver/DComp fault while building the compositor side would otherwise take the Dock
/// down at every start while the renderer setting stays on. A marker younger than [`STARTING_RETRY`] makes this run draw on
/// the processor instead (the effect stays on); an older one is removed so the compositor is tried again.
pub fn starting_crashed() -> bool {
    let path = starting_marker();
    let Ok(meta) = std::fs::metadata(&path) else { return false };
    let fresh = meta.modified().ok().and_then(|at| at.elapsed().ok()).is_none_or(|age| age < STARTING_RETRY);
    if fresh {
        log::warn!("genie: the last start stopped while building the compositor renderer; drawing on the processor this time");
        return true;
    }
    let _ = std::fs::remove_file(&path);
    false
}

/// Removes the starting marker on every return, graceful failure included. A crash never runs `Drop`, which is the point:
/// the marker is what the next start finds.
struct Starting(PathBuf);

impl Starting {
    fn write() -> Starting {
        let path = starting_marker();
        if let Err(e) = std::fs::write(&path, format!("{}\n", std::process::id())) {
            log::debug!("genie: the starting marker could not be written: {e}");
        }
        Starting(path)
    }
}

impl Drop for Starting {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// The compositor, its window and the strips of one flight.
pub struct Gpu {
    hwnd: HWND,
    /// Kept alive for the compositor and the drawing surfaces.
    _device: ID3D11Device,
    context: ID3D11DeviceContext,
    /// Kept for the life of the thread: composition needs a dispatcher queue on it (MacDock leaks the controller the same way).
    _queue: DispatcherQueueController,
    compositor: Compositor,
    /// Kept alive for the root visual and every strip.
    _target: CompositionTarget,
    root: ContainerVisual,
    graphics: CompositionGraphicsDevice,
    picture: Option<CompositionDrawingSurface>,
    drive: CompositionPropertySet,
    edges: CompositionPropertySet,
    strips: Vec<Strip>,
    places: Vec<ExpressionAnimation>,
    lines: Vec<ExpressionAnimation>,
    screen: Rect,
    /// The flight's window and icon in the plan, with the turn that puts them on the screen (see [`Turn`]). The strips are
    /// laid out in the plan and the root visual's transform turns the whole scene, so one set of strip expressions serves
    /// every dock edge.
    rest: Rect,
    icon: (i32, i32),
    turn: Turn,
    style: Style,
    kept: Option<u64>,
    flight: u64,
    /// The flight whose commit the compositor has taken; written from its completion callback (MacDock `committed`).
    committed: Arc<AtomicU64>,
    /// Whether the current flight uses the funnel (a click mid-flight retargets from the same style).
    f_genie: bool,
    used: usize,
}

struct Strip {
    visual: SpriteVisual,
    brush: CompositionSurfaceBrush,
}

impl Gpu {
    /// Builds the device, the compositor, the window and the strip pool. `None`: this PC cannot do it; the caller draws on the
    /// processor instead.
    pub fn new(screen: Rect) -> Option<Gpu> {
        // Before anything can fault: if the process dies in here (panic = abort in release), the marker stays in `%TEMP%`
        // and the next start avoids the compositor (see `starting_crashed`).
        let _starting = Starting::write();
        // MacDock's effect thread is STA; the compositor and its dispatcher queue expect that apartment.
        if unsafe { RoInitialize(RO_INIT_SINGLETHREADED) }.is_err() {
            log::warn!("genie: the effect thread could not be an STA; drawing on the processor");
            return None;
        }
        let queue = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_NONE,
            })
        }
        .ok()?;

        let (mut device, mut context) = (None, None);
        unsafe {
            // MacDock passes no feature-level array (count 0): the runtime picks the best level this card offers.
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                Default::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
        }
        .ok()?;
        let device = device?;
        let context = context?;

        let compositor = Compositor::new().ok()?;
        let interop = CompositorInterop::cast(&compositor)?;
        let graphics = interop.create_graphics_device(device.as_raw())?;

        let hwnd = create_window(screen)?;
        set_attribute(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, 1);
        set_attribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND.0 as i32);
        set_attribute(hwnd, DWMWA_CLOAK, 1);

        let desktop = DesktopInterop::cast(&compositor)?;
        let target = desktop.create_target(hwnd)?;
        let root = compositor.CreateContainerVisual().ok()?;
        let root_visual: Visual = root.cast().ok()?;
        let _ = target.SetRoot(&root_visual);
        let _ = root.SetIsVisible(false);
        let _ = unsafe { SetWindowPos(hwnd, Some(windows::Win32::UI::WindowsAndMessaging::HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW) };

        let drive = compositor.CreatePropertySet().ok()?;
        let edges = compositor.CreatePropertySet().ok()?;
        for name in ["bend", "shift", "clip"] {
            let _ = drive.InsertScalar(&h(name), 0.0);
        }
        let mut gpu = Gpu {
            hwnd,
            _device: device,
            context,
            _queue: queue,
            compositor,
            _target: target,
            root,
            graphics,
            picture: None,
            drive,
            edges,
            strips: Vec::new(),
            places: Vec::new(),
            lines: Vec::new(),
            screen,
            rest: Rect::default(),
            icon: (0, 0),
            turn: Turn::None,
            style: Style::Genie,
            kept: None,
            flight: 0,
            committed: Arc::new(AtomicU64::new(0)),
            f_genie: false,
            used: 0,
        };
        if !gpu.prewarm() {
            log::warn!("genie: the compositor's strips could not be made; drawing on the processor from now on");
            return None;
        }
        // The first use of the card happens now, not at the first flight (MacDock `Create` uploads a blank 64 x 64 surface).
        let blank = vec![0u32; 64 * 64];
        if !gpu.upload_pixels(&blank, 64, 64) {
            return None;
        }
        gpu.picture = None;
        Some(gpu)
    }

    pub fn hwnd(&self) -> isize {
        self.hwnd.0 as isize
    }

    /// Whether the first frame of the current flight has been composed (MacDock `Committed`). The compositor's completion
    /// callback sets it, not a flush: a flush can return before the commit it followed has been composed, and dropping the
    /// stand-in on that guess left one frame with neither the window nor its picture on screen.
    pub fn committed(&self) -> bool {
        self.committed.load(Ordering::SeqCst) == self.flight
    }

    /// Uploads a copy made ready for a likely minimize, so the flight does not pay for the upload (MacDock `Copy(hwnd, true)`
    /// calls `GenieGpu.Keep` on the finished copy). `id` is that copy's identity: a flight is handed the same id and reuses the
    /// surface only when it is still the one on the card.
    pub fn keep_ready(&mut self, snapshot: &Snapshot, id: u64) -> bool {
        if reuses_upload(Some(id), self.kept, self.picture.is_some()) {
            return true;
        }
        // MacDock's `Keep` forgets the old identity before uploading; a failed upload leaves nothing to reuse.
        self.kept = None;
        if !self.upload(snapshot) {
            return false;
        }
        self.kept = Some(id);
        true
    }

    /// Uploads `snapshot` once and starts the flight. `keep`: an identity for the copy, so a restore can fly the same upload
    /// again without sending it to the card (MacDock `Keep`). The flight's window and icon are in the plan; the root visual's
    /// transform turns them onto the screen with the strips.
    #[allow(clippy::too_many_arguments)]
    pub fn fly(
        &mut self,
        snapshot: &Snapshot,
        flight: &Flight,
        icon_size: f64,
        minimizing: bool,
        style: Style,
        ms: f64,
        under: Option<isize>,
        keep: Option<u64>,
    ) -> bool {
        // MacDock `Keep`: only a copy that names itself and is the same copy already on the card may reuse the upload. An
        // anonymous copy (`None`) never does: two `None`s are not the same picture (that bug left the first window's upload
        // on the card, and every later flight flew that window's picture instead).
        let same = reuses_upload(keep, self.kept, self.picture.is_some());
        if !same {
            if !self.upload(snapshot) {
                return false;
            }
            self.kept = keep;
        }
        self.flight += 1;
        let flight_id = self.flight;
        let rest = flight.rest;
        let icon = flight.icon;
        self.rest = rest;
        self.icon = icon;
        self.turn = flight.turn;
        self.style = style;
        self.set_turn();
        let width = rest.width() as f32;
        let height = rest.height() as f32;
        if width < 1.0 || height < 1.0 {
            return false;
        }
        let win_l = rest.left as f32;
        let win_t = rest.top as f32;
        let icon_l = (icon.0 as f64 - icon_size / 2.0) as f32;
        let icon_t = (icon.1 as f64 - icon_size / 2.0) as f32;
        let size = icon_size as f32;
        let genie = style.is_genie();
        self.used = motion::strip_count(rest.height(), style);
        if !self.grow(self.used) {
            return false;
        }
        for (i, strip) in self.strips.iter().enumerate() {
            let _ = strip.visual.SetIsVisible(i < self.used);
        }
        let Ok(linear) = self.compositor.CreateLinearEasingFunction() else { return false };
        let Ok(linear) = linear.cast::<CompositionEasingFunction>() else { return false };
        let motion_flight = *flight;
        self.f_genie = genie;

        let Some(picture) = self.picture.clone() else { return false };

        if genie {
            let Ok(bend) = self.compositor.CreateScalarKeyFrameAnimation() else { return false };
            let Ok(shift) = self.compositor.CreateScalarKeyFrameAnimation() else { return false };
            let Ok(clip) = self.compositor.CreateScalarKeyFrameAnimation() else { return false };
            for k in 0..=SAMPLES {
                let t = k as f64 / SAMPLES as f64;
                let p = if minimizing { t } else { 1.0 - t };
                let pose = Pose::at(style, p, &motion_flight);
                let b = pose.bend as f32;
                let s = pose.shift as f32;
                let c = pose.clip as f32;
                if k == 0 {
                    let _ = self.drive.InsertScalar(&h("bend"), b);
                    let _ = self.drive.InsertScalar(&h("shift"), s);
                    let _ = self.drive.InsertScalar(&h("clip"), c);
                }
                let _ = bend.InsertKeyFrameWithEasingFunction(t as f32, b, &linear);
                let _ = shift.InsertKeyFrameWithEasingFunction(t as f32, s, &linear);
                let _ = clip.InsertKeyFrameWithEasingFunction(t as f32, c, &linear);
            }
            hold_scalar(&bend, ms);
            hold_scalar(&shift, ms);
            hold_scalar(&clip, ms);

            let span = (icon_t - win_t).max(40.0);
            self.edge(0, win_t, win_t, span);
            let Ok(surface) = picture.cast::<windows::UI::Composition::ICompositionSurface>() else { return false };
            for i in 0..self.used {
                let top = (i as i64 * height as i64 / self.used as i64) as f32;
                let end = ((i as i64 + 1) * height as i64 / self.used as i64) as f32;
                let rows = end - top;
                let Some(place) = self.place_expression(i) else { return false };
                let _ = place.SetScalarParameter(&h("l"), win_l);
                let _ = place.SetScalarParameter(&h("dl"), icon_l - win_l);
                let _ = place.SetScalarParameter(&h("w"), width);
                let _ = place.SetScalarParameter(&h("dw"), size - width);
                let _ = place.SetScalarParameter(&h("y0"), win_t + top);
                let _ = place.SetScalarParameter(&h("y1"), win_t + end);
                let _ = place.SetScalarParameter(&h("rows"), rows);
                self.edge(i + 1, win_t + end, win_t, span);
                let Some(strip) = self.strips.get_mut(i) else { return false };
                let _ = strip.brush.SetSurface(&surface);
                let _ = strip.brush.SetTransformMatrix(brush_matrix(self.turn, top, (snapshot.width, snapshot.height)));
                // One row more than its share, drawn over the next strip's identical row: no seam between the two.
                let _ = strip.visual.SetSize(Vector2::new(width, rows + if i + 1 < self.used { 1.0 } else { 0.0 }));
                let _ = strip.visual.SetOffset(Vector3::zero());
                let _ = strip.visual.SetScale(Vector3::new(1.0, 1.0, 1.0));
                let _ = strip.visual.SetOpacity(1.0);
                let _ = strip.visual.StartAnimation(&h("TransformMatrix"), &place);
            }
            // MacDock starts the shared values only once every strip reads them: an earlier start could animate them for a
            // frame against the previous flight's strip matrices.
            let _ = self.drive.StartAnimation(&h("bend"), &bend);
            let _ = self.drive.StartAnimation(&h("shift"), &shift);
            let _ = self.drive.StartAnimation(&h("clip"), &clip);
        } else {
            let Some(strip) = self.strips.first() else { return false };
            let visual = strip.visual.clone();
            let brush = strip.brush.clone();
            let _ = visual.SetTransformMatrix(Matrix4x4::translation(0.0, 0.0, 0.0));
            let Ok(surface) = picture.cast::<windows::UI::Composition::ICompositionSurface>() else { return false };
            let _ = brush.SetSurface(&surface);
            let _ = brush.SetTransformMatrix(brush_matrix(self.turn, 0.0, (snapshot.width, snapshot.height)));
            let _ = visual.SetSize(Vector2::new(width, height));
            let Ok(offset) = self.compositor.CreateVector3KeyFrameAnimation() else { return false };
            let Ok(scale) = self.compositor.CreateVector3KeyFrameAnimation() else { return false };
            let Ok(fade) = self.compositor.CreateScalarKeyFrameAnimation() else { return false };
            for k in 0..=SAMPLES {
                let t = k as f64 / SAMPLES as f64;
                let p = if minimizing { t } else { 1.0 - t };
                let pose = Pose::at(style, p, &motion_flight);
                let sx = ((pose.right - pose.left) / width as f64) as f32;
                let sy = ((pose.bottom - pose.top) / height as f64) as f32;
                let x = pose.left as f32;
                let y = pose.top as f32;
                let alpha = pose.alpha as f32 / 255.0;
                let o = Vector3::new(x, y, 0.0);
                let z = Vector3::new(sx, sy, 1.0);
                if k == 0 {
                    let _ = visual.SetOffset(o);
                    let _ = visual.SetScale(z);
                    let _ = visual.SetOpacity(alpha);
                }
                let _ = offset.InsertKeyFrameWithEasingFunction(t as f32, o, &linear);
                let _ = scale.InsertKeyFrameWithEasingFunction(t as f32, z, &linear);
                let _ = fade.InsertKeyFrameWithEasingFunction(t as f32, alpha, &linear);
            }
            hold_vector(&offset, ms);
            hold_vector(&scale, ms);
            hold_scalar(&fade, ms);
            let _ = visual.StartAnimation(&h("Offset"), &offset);
            let _ = visual.StartAnimation(&h("Scale"), &scale);
            let _ = visual.StartAnimation(&h("Opacity"), &fade);
        }
        let _ = self.root.SetIsVisible(true);
        let after = under.map_or(windows::Win32::UI::WindowsAndMessaging::HWND_TOPMOST, |h| HWND(h as *mut _));
        let _ = unsafe { SetWindowPos(self.hwnd, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
        self.cloak(false);
        if !self.topmost() {
            log::warn!("genie: the compositor layer is not topmost (stacked under {after:?}); other windows may paint over the effect");
        }
        // MacDock's `committed` is set by `RequestCommitAsync().Completed`, not when the request returns: the compositor has
        // the first frame only then, and the stand-in must stay under the strips until it does. A flush here is not that
        // guarantee (it can return before this commit is composed); a DwmFlush still follows before a minimized window goes,
        // in `Flight::start_playing`, as MacDock's `Step` does.
        let Ok(commit) = self.compositor.RequestCommitAsync() else { return false };
        let committed = self.committed.clone();
        let handler = AsyncActionCompletedHandler::new(move |_, _| {
            committed.store(flight_id, Ordering::SeqCst);
            Ok(())
        });
        if let Err(e) = commit.SetCompleted(&handler) {
            // The caller's 250 ms fallback still starts moving; only the earliest possible start is lost.
            log::debug!("genie: the compositor's commit could not be watched: {e}");
        }
        true
    }

    /// Turns the running flight around from `p_now`: a new animation from where the picture is to the icon (`dir > 0`) or back
    /// into the window (`dir < 0`), over the time that is left (MacDock `Retarget`).
    pub fn retarget(&mut self, p_now: f64, dir: i32, ms: f64) -> bool {
        if self.picture.is_none() || self.used == 0 {
            return false;
        }
        let p0 = p_now.clamp(0.0, 1.0);
        let p1 = if dir > 0 { 1.0 } else { 0.0 };
        if (p1 - p0).abs() < 0.002 {
            return false;
        }
        let Ok(linear) = self.compositor.CreateLinearEasingFunction() else { return false };
        let Ok(linear) = linear.cast::<CompositionEasingFunction>() else { return false };
        let motion_flight = Flight::new(self.rest, self.icon, self.turn);
        if self.f_genie {
            let Ok(bend) = self.compositor.CreateScalarKeyFrameAnimation() else { return false };
            let Ok(shift) = self.compositor.CreateScalarKeyFrameAnimation() else { return false };
            let Ok(clip) = self.compositor.CreateScalarKeyFrameAnimation() else { return false };
            for k in 0..=SAMPLES {
                let t = k as f64 / SAMPLES as f64;
                let p = p0 + (p1 - p0) * t;
                let pose = Pose::at(self.style, p, &motion_flight);
                let _ = bend.InsertKeyFrameWithEasingFunction(t as f32, pose.bend as f32, &linear);
                let _ = shift.InsertKeyFrameWithEasingFunction(t as f32, pose.shift as f32, &linear);
                let _ = clip.InsertKeyFrameWithEasingFunction(t as f32, pose.clip as f32, &linear);
            }
            for a in [&bend, &shift, &clip] {
                let _ = a.SetDuration(ts(ms));
            }
            let _ = self.drive.StartAnimation(&h("bend"), &bend);
            let _ = self.drive.StartAnimation(&h("shift"), &shift);
            let _ = self.drive.StartAnimation(&h("clip"), &clip);
        } else {
            let Some(strip) = self.strips.first() else { return false };
            let visual = strip.visual.clone();
            let Ok(offset) = self.compositor.CreateVector3KeyFrameAnimation() else { return false };
            let Ok(scale) = self.compositor.CreateVector3KeyFrameAnimation() else { return false };
            let Ok(fade) = self.compositor.CreateScalarKeyFrameAnimation() else { return false };
            let width = self.rest.width().max(1) as f64;
            let height = self.rest.height().max(1) as f64;
            for k in 0..=SAMPLES {
                let t = k as f64 / SAMPLES as f64;
                let p = p0 + (p1 - p0) * t;
                let pose = Pose::at(self.style, p, &motion_flight);
                let sx = ((pose.right - pose.left) / width) as f32;
                let sy = ((pose.bottom - pose.top) / height) as f32;
                let o = Vector3::new(pose.left as f32, pose.top as f32, 0.0);
                let z = Vector3::new(sx, sy, 1.0);
                let a = pose.alpha as f32 / 255.0;
                let _ = offset.InsertKeyFrameWithEasingFunction(t as f32, o, &linear);
                let _ = scale.InsertKeyFrameWithEasingFunction(t as f32, z, &linear);
                let _ = fade.InsertKeyFrameWithEasingFunction(t as f32, a, &linear);
            }
            let _ = offset.SetDuration(ts(ms));
            let _ = scale.SetDuration(ts(ms));
            let _ = fade.SetDuration(ts(ms));
            let _ = visual.StartAnimation(&h("Offset"), &offset);
            let _ = visual.StartAnimation(&h("Scale"), &scale);
            let _ = visual.StartAnimation(&h("Opacity"), &fade);
        }
        let _ = self.compositor.RequestCommitAsync();
        true
    }

    /// Takes the picture off the screen and stops its animations (MacDock `Hide`).
    pub fn hide(&mut self) {
        self.cloak(true);
        let _ = self.root.SetIsVisible(false);
        for name in ["bend", "shift", "clip"] {
            let _ = self.drive.StopAnimation(&h(name));
        }
        for i in 0..=self.used {
            let _ = self.edges.StopAnimation(&h(&format!("c{i}")));
        }
        for strip in self.strips.iter().take(self.used) {
            for name in ["TransformMatrix", "Offset", "Scale", "Opacity"] {
                let _ = strip.visual.StopAnimation(&h(name));
            }
            let _ = strip.brush.SetSurface(None); // the surface of the last flight goes with it (MacDock `Hide`)
        }
        self.used = 0;
    }

    fn prewarm(&mut self) -> bool {
        // A side dock's plan height is the screen's width, so the pool must cover the longer side.
        let along = self.screen.width().max(self.screen.height());
        let used = (along / motion::STRIP_ROWS).clamp(1, MAX_STRIPS as i32) as usize;
        if !self.grow(used) {
            return false;
        }
        for i in 0..MAX_STRIPS {
            if self.place_expression(i).is_none() {
                return false;
            }
        }
        for i in 0..=MAX_STRIPS {
            if self.line_expression(i).is_none() {
                return false;
            }
        }
        for strip in &self.strips {
            let _ = strip.visual.SetIsVisible(false);
        }
        true
    }

    fn grow(&mut self, count: usize) -> bool {
        while self.strips.len() < count {
            let Ok(visual) = self.compositor.CreateSpriteVisual() else { return false };
            let Ok(brush) = self.compositor.CreateSurfaceBrush() else { return false };
            let _ = brush.SetStretch(CompositionStretch::None);
            let _ = brush.SetHorizontalAlignmentRatio(0.0);
            let _ = brush.SetVerticalAlignmentRatio(0.0);
            let Ok(brush_base) = brush.cast::<CompositionBrush>() else { return false };
            let _ = visual.SetBrush(&brush_base);
            let _ = visual.SetBorderMode(CompositionBorderMode::Soft);
            let Ok(children) = self.root.Children() else { return false };
            if children.InsertAtTop(&visual).is_err() {
                return false;
            }
            self.strips.push(Strip { visual, brush });
        }
        true
    }

    fn place_expression(&mut self, index: usize) -> Option<ExpressionAnimation> {
        while self.places.len() <= index {
            let n = self.places.len();
            let u = format!("e.c{n}");
            let v = format!("e.c{}", n + 1);
            let xt = format!("(l + dl * {u})");
            let xb = format!("(l + dl * {v})");
            let yt = "Min(y0 + d.shift, d.clip)".to_string();
            let yb = "Min(y1 + d.shift, d.clip)".to_string();
            let k = format!("((w + dw * {u}) / (w + dw * {v}))");
            let expr = format!(
                "Matrix4x4((w + dw * {u}) / w, 0, 0, 0, ({k} * {xb} - {xt}) / rows, ({k} * {yb} - {yt}) / rows, 0, ({k} - 1) / rows, 0, 0, 1, 0, {xt}, {yt}, 0, 1)"
            );
            let animation = self.compositor.CreateExpressionAnimationWithExpression(&h(&expr)).ok()?;
            let drive: CompositionObject = self.drive.cast().ok()?;
            let edges: CompositionObject = self.edges.cast().ok()?;
            animation.SetReferenceParameter(&h("d"), &drive).ok()?;
            animation.SetReferenceParameter(&h("e"), &edges).ok()?;
            self.edges.InsertScalar(&h(&format!("c{n}")), 0.0).ok()?;
            self.edges.InsertScalar(&h(&format!("c{}", n + 1)), 0.0).ok()?;
            self.drive.InsertScalar(&h("shift"), 0.0).ok()?;
            self.drive.InsertScalar(&h("clip"), 0.0).ok()?;
            self.places.push(animation);
        }
        self.places.get(index).cloned()
    }

    fn line_expression(&mut self, index: usize) -> Option<ExpressionAnimation> {
        while self.lines.len() <= index {
            let animation = self
                .compositor
                .CreateExpressionAnimationWithExpression(&h("(1 - Cos(3.14159265 * Clamp((Min(y + d.shift, d.clip) - winT) / span, 0, 1))) * 0.5 * d.bend"))
                .ok()?;
            let drive: CompositionObject = self.drive.cast().ok()?;
            animation.SetReferenceParameter(&h("d"), &drive).ok()?;
            self.lines.push(animation);
        }
        self.lines.get(index).cloned()
    }

    fn edge(&mut self, index: usize, y: f32, win_t: f32, span: f32) {
        let _ = self.edges.InsertScalar(&h(&format!("c{index}")), 0.0);
        let Some(line) = self.line_expression(index) else { return };
        let _ = line.SetScalarParameter(&h("y"), y);
        let _ = line.SetScalarParameter(&h("winT"), win_t);
        let _ = line.SetScalarParameter(&h("span"), span);
        let _ = self.edges.StartAnimation(&h(&format!("c{index}")), &line);
    }

    fn upload(&mut self, snapshot: &Snapshot) -> bool {
        let Some(pixels) = snapshot.pixels() else { return false };
        let (w, h) = (snapshot.width, snapshot.height);
        if w < 1 || h < 1 || pixels.len() < (w * h) as usize {
            return false;
        }
        self.upload_pixels(pixels, w, h)
    }

    /// Uploads premultiplied BGRA of `w` by `h` into a new drawing surface. The surface can be a region of a larger texture:
    /// `BeginDraw` says where it starts, and the update box is that region (MacDock `GenieGpu.Upload`).
    fn upload_pixels(&mut self, pixels: &[u32], w: i32, h: i32) -> bool {
        // MacDock disposes the old surface before making the new one; a failed upload therefore leaves no half-old picture.
        self.picture = None;
        let Ok(surface) = self.graphics.CreateDrawingSurface2(
            SizeInt32 { Width: w, Height: h },
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            DirectXAlphaMode::Premultiplied,
        ) else {
            return false;
        };
        let Some(interop) = DrawingSurfaceInterop::cast(&surface) else { return false };
        let iid = <ID3D11Texture2D as Interface>::IID;
        let Some((raw, at)) = interop.begin_draw(&iid) else { return false };
        let texture: ID3D11Texture2D = unsafe { Interface::from_raw(raw) };
        let bx = D3D11_BOX {
            left: at.x.max(0) as u32,
            top: at.y.max(0) as u32,
            front: 0,
            right: (at.x + w).max(0) as u32,
            bottom: (at.y + h).max(0) as u32,
            back: 1,
        };
        unsafe {
            self.context.UpdateSubresource(&texture, 0, Some(&bx), pixels.as_ptr() as *const c_void, (w as u32) * 4, 0);
        }
        drop(texture); // the interop's reference goes before EndDraw, as `Marshal.Release(texture)` does in C#
        if !interop.end_draw() {
            return false;
        }
        self.picture = Some(surface);
        true
    }

    /// Turns the whole scene from the plan onto the screen: the root visual's transform, so every strip and its brush stay
    /// written for a dock at the bottom. The translation puts the plan's point where the window is (the composition window
    /// starts at the screen's own origin).
    fn set_turn(&self) {
        let _ = self.root.SetTransformMatrix(turn_matrix(self.turn, self.screen));
    }

    fn cloak(&self, on: bool) {
        set_attribute(self.hwnd, DWMWA_CLOAK, on as i32);
    }

    fn topmost(&self) -> bool {
        unsafe { GetWindowLongW(self.hwnd, GWL_EXSTYLE) & WS_EX_TOPMOST.0 as i32 != 0 }
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        self.cloak(true);
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}

fn create_window(screen: Rect) -> Option<HWND> {
    unsafe {
        let hinst = GetModuleHandleW(None).ok()?;
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            lpszClassName: CLASS,
            ..Default::default()
        };
        let _ = RegisterClassExW(&wc);
        let style = WINDOW_EX_STYLE(
            WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0 | WS_EX_NOREDIRECTIONBITMAP.0 | WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0 | WS_EX_TOPMOST.0,
        );
        CreateWindowExW(
            style,
            CLASS,
            w!(""),
            WS_POPUP,
            screen.left,
            screen.top,
            screen.width().max(1),
            screen.height().max(1),
            None,
            None,
            Some(hinst.into()),
            None,
        )
        .ok()
    }
}

fn set_attribute(hwnd: HWND, attribute: windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE, value: i32) {
    let _ = unsafe { DwmSetWindowAttribute(hwnd, attribute, &value as *const i32 as *const c_void, size_of::<i32>() as u32) };
}

/// Whether the picture already on the card may be reused (MacDock `Keep`). Only a copy that names itself and is the same
/// copy as last time may; an anonymous copy (`None`) never does, and two `None`s are not the same picture.
fn reuses_upload(keep: Option<u64>, kept: Option<u64>, has_picture: bool) -> bool {
    keep.is_some() && keep == kept && has_picture
}

/// The root visual's matrix: the plan turned onto the screen, then moved so that the composition window (which starts at the
/// screen's own origin) holds it. The row-vector layout, as `Matrix4x4` has it.
fn turn_matrix(turn: Turn, screen: Rect) -> Matrix4x4 {
    let mut m = Matrix4x4::translation(0.0, 0.0, 0.0);
    match turn {
        Turn::None => {}
        Turn::Quarter => {
            m.M11 = 0.0;
            m.M21 = 1.0;
            m.M12 = -1.0;
            m.M22 = 0.0;
        }
        Turn::Half => {
            m.M11 = -1.0;
            m.M22 = -1.0;
        }
        Turn::ThreeQuarters => {
            m.M11 = 0.0;
            m.M21 = -1.0;
            m.M12 = 1.0;
            m.M22 = 0.0;
        }
    }
    m.M41 = -screen.left as f32;
    m.M42 = -screen.top as f32;
    m
}

/// The brush matrix that makes the strips read the screen copy as the plan's picture (see [`Turn::brush`]).
fn brush_matrix(turn: Turn, top: f32, copy: (i32, i32)) -> Matrix3x2 {
    let [m11, m12, m21, m22, m31, m32] = turn.brush(top, copy);
    Matrix3x2 { M11: m11, M12: m12, M21: m21, M22: m22, M31: m31, M32: m32 }
}

fn h(value: &str) -> HSTRING {
    HSTRING::from(value)
}

fn ts(ms: f64) -> TimeSpan {
    TimeSpan { Duration: (ms * 10_000.0) as i64 }
}

fn hold_scalar(animation: &windows::UI::Composition::ScalarKeyFrameAnimation, ms: f64) {
    let _ = animation.SetDuration(ts(ms));
    let _ = animation.SetDelayTime(ts(LEAD_MS as f64));
    let _ = animation.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay);
}

fn hold_vector(animation: &windows::UI::Composition::Vector3KeyFrameAnimation, ms: f64) {
    let _ = animation.SetDuration(ts(ms));
    let _ = animation.SetDelayTime(ts(LEAD_MS as f64));
    let _ = animation.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay);
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: windows::Win32::Foundation::WPARAM, lp: windows::Win32::Foundation::LPARAM) -> windows::Win32::Foundation::LRESULT {
    match msg {
        WM_MOUSEACTIVATE => windows::Win32::Foundation::LRESULT(MA_NOACTIVATE as isize),
        WM_NCHITTEST => windows::Win32::Foundation::LRESULT(HTTRANSPARENT as isize),
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

#[cfg(test)]
mod tests {
    use super::ts;

    #[test]
    fn the_animation_time_is_in_hundred_nanosecond_ticks() {
        assert_eq!(ts(380.0).Duration, 3_800_000);
        assert_eq!(ts(20.0).Duration, 200_000);
        assert_eq!(ts(0.0).Duration, 0);
    }

    #[test]
    fn the_root_matrix_puts_every_plan_point_where_the_turn_says() {
        use super::{Turn, turn_matrix};
        use crate::dock::layout::Rect;
        let screen = Rect::new(40, 60, 1960, 1100);
        for turn in [Turn::None, Turn::Quarter, Turn::Half, Turn::ThreeQuarters] {
            let m = turn_matrix(turn, screen);
            for (x, y) in [(100.0, 200.0), (500.5, 900.0), (-30.0, 40.0)] {
                let (px, py) = turn.plan_point((x, y));
                let out = (
                    px * m.M11 as f64 + py * m.M21 as f64 + m.M41 as f64,
                    px * m.M12 as f64 + py * m.M22 as f64 + m.M42 as f64,
                );
                let want = (x - screen.left as f64, y - screen.top as f64);
                assert!((out.0 - want.0).abs() < 1e-3 && (out.1 - want.1).abs() < 1e-3, "{turn:?} at ({x}, {y})");
            }
        }
    }

    #[test]
    fn an_anonymous_copy_never_reuses_the_previous_upload() {
        use super::reuses_upload;
        // The bug this guards: every minimize passes no identity, so a `None == None` test left the first window's
        // picture on the card and every later flight flew that window's picture.
        assert!(!reuses_upload(None, None, true));
        assert!(!reuses_upload(None, Some(1), true));
        assert!(!reuses_upload(Some(2), None, true));
        assert!(!reuses_upload(Some(2), Some(1), true));
        assert!(!reuses_upload(Some(2), Some(2), false), "no surface to reuse");
        assert!(reuses_upload(Some(2), Some(2), true), "the same copy, already uploaded");
    }
}
