//! DirectLook geometry previews (#2764). Read data only, never launch a DCC or run scene scripts.
mod mesh;
mod fbx;
mod gltf;
mod raster;
mod ogawa;
#[cfg(test)]
mod tests;

use std::{io::Read, path::Path, sync::Arc};
use gpui_kit::{component::{h_flex, v_flex, Icon}, assets::IconName as L, *};
use crate::{look::viewer::{Prepared, Probe, Viewer}, t};
use rf_win::thumbs::Bgra;
use super::image::render_image_owned;
use mesh::Mesh;
use raster::Camera;

fn thumbnail(data: &[u8]) -> Option<Bgra> {
    if !data.starts_with(b"BLENDER") { return None; }
    let size = match data.get(7)? { b'_' => 20, b'-' => 24, b'1' => 32, _ => return None };
    // TEST precedes the scene blocks. Check the dimensions before allocating.
    for (at, code) in data.windows(4).take(1<<20).enumerate() {
        if code != b"TEST" { continue; }
        let start = at+size;
        let w = mesh::u32_at(data,start).ok()?;
        let h = mesh::u32_at(data,start+4).ok()?;
        if !(1..=2048).contains(&w) || !(1..=2048).contains(&h) { continue; }
        let bytes = data.get(start+8..start+8+(w*h*4) as usize)?;
        let mut pixels = Vec::with_capacity(bytes.len());
        for row in bytes.rchunks_exact(w as usize*4) {
            for p in row.chunks_exact(4) { pixels.extend_from_slice(&[p[2],p[1],p[0],p[3]]); }
        }
        return Some(Bgra { width: w, height: h, data: pixels });
    }
    None
}

enum Asset { Geometry(Mesh), Picture(Bgra) }

fn read(path: &Path, ext: &str) -> anyhow::Result<Asset> {
    use std::io::{BufRead, BufReader};
    let mut input = BufReader::new(std::fs::File::open(path)?);
    let mut bytes = Vec::new();
    if ext == "blend" {
        let head = input.fill_buf()?;
        let mut stream: Box<dyn Read> = if head.starts_with(&[0x28,0xb5,0x2f,0xfd]) {
            let mut decoder = zstd::stream::read::Decoder::with_buffer(input)?;
            decoder.window_log_max(26)?;
            Box::new(decoder)
        } else if head.starts_with(&[0x1f,0x8b]) {
            Box::new(flate2::read::GzDecoder::new(input))
        } else { Box::new(input) };
        stream.by_ref().take(18<<20).read_to_end(&mut bytes)?;
        return thumbnail(&bytes).map(Asset::Picture).ok_or_else(|| anyhow::anyhow!("TEST"));
    }
    input.take((128<<20)+1).read_to_end(&mut bytes)?;
    anyhow::ensure!(bytes.len() <= 128<<20);
    Ok(Asset::Geometry(Mesh::read(path,ext,&bytes)?))
}

#[derive(Default)]
pub struct ModelViewer(Option<Entity<Model>>);

impl Viewer for ModelViewer {
    fn name(&self) -> &'static str { "model" }
    fn priority(&self) -> i32 { 2 }
    fn can_handle(&self, f: &Probe) -> bool {
        f.is_file() && matches!(f.ext.as_str(),"obj"|"ply"|"stl"|"fbx"|"gltf"|"glb"|"usd"|"usda"|"abc"|"blend")
    }
    fn prepare(&mut self, f: &Probe, cx: &mut App) -> Prepared {
        let (path, ext) = (f.path.clone(), f.ext.clone());
        self.0 = Some(cx.new(|cx| {
            let work = cx.background_spawn(async move { read(&path,&ext) });
            cx.spawn(async move |this: WeakEntity<Model>, cx| {
                let result = work.await;
                let _ = this.update(cx, |v, cx| {
                    match result {
                        Ok(Asset::Geometry(mesh)) => {
                            v.status = format!("{} {}", mesh.0.len(), t!("üçgen"));
                            v.mesh = Some(Arc::new(mesh));
                            v.draw(cx);
                        }
                        Ok(Asset::Picture(pic)) => {
                            crate::look::trace::mark("blend thumbnail");
                            v.status = t!("Kaydedilmiş önizleme").into();
                            v.image = render_image_owned(pic);
                        }
                        Err(_) => v.status = t!("Okunabilir bir ağ veya önizleme bulunamadı").into(),
                    }
                    cx.notify();
                });
            }).detach();
            cx.on_release(|v: &mut Model, cx| {
                if let Some(image) = v.image.take() { cx.drop_image(image,None); }
            }).detach();
            Model { status: t!("Yükleniyor…").into(), ..Default::default() }
        }));
        let mut p = Prepared::new((860.,660.), super::file_name(&f.path));
        p.drag_by_body = false;
        p
    }
    fn render(&mut self, _: &mut Window, _: &mut App) -> AnyElement {
        self.0.as_ref().map_or_else(|| div().into_any_element(), |v| v.clone().into_any_element())
    }
    fn cleanup(&mut self) { self.0 = None; }
}

#[derive(Default)]
struct Model {
    status: String,
    mesh: Option<Arc<Mesh>>,
    camera: Camera,
    drag: Option<Point<Pixels>>,
    busy: bool,
    image: Option<Arc<RenderImage>>,
}

impl Model {
    fn draw(&mut self, cx: &mut Context<Self>) {
        if self.busy { return; }
        let Some(mesh) = self.mesh.clone() else { return };
        self.busy = true;
        let cam = self.camera;
        let task = cx.background_spawn(async move { render_image_owned(raster::draw(&mesh,cam)) });
        cx.spawn(async move |this, cx| {
            let image = task.await;
            let _ = this.update(cx, |v, cx| {
                if let Some(old) = v.image.take() { cx.drop_image(old,None); }
                v.image = image;
                v.busy = false;
                crate::look::trace::mark("3D");
                cx.notify();
                if cam != v.camera { v.draw(cx); }
            });
        }).detach();
    }
}

impl Render for Model {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut scene = div().id("geometry").w_full().flex_1().min_h_0().flex().items_center().justify_center()
            .on_mouse_down(MouseButton::Left, cx.listener(|v, e: &MouseDownEvent, _, cx| {
                if e.click_count == 2 { v.camera = Camera::default(); v.draw(cx); }
                v.drag = Some(e.position);
            }))
            .on_mouse_move(cx.listener(|v, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button != Some(MouseButton::Left) { v.drag = None; return; }
                if let Some(p) = v.drag.replace(e.position) {
                    v.camera.yaw += f32::from(e.position.x-p.x)*0.012;
                    v.camera.pitch += f32::from(e.position.y-p.y)*0.012;
                    v.draw(cx);
                }
            }))
            .on_scroll(cx.listener(|v, e: &ScrollEvent, _, cx| {
                let n = match e.delta { ScrollDelta::Pixels(p) => f32::from(p.y)/100., ScrollDelta::Lines(p) => p.y/3. };
                v.camera.zoom = (v.camera.zoom * 1.15f32.powf(n)).clamp(0.1,8.);
                v.draw(cx);
            }));
        if let Some(image) = &self.image {
            scene = scene.child(img(image.clone()).size_full().object_fit(ObjectFit::Contain));
        } else if self.mesh.is_none() { scene = scene.child(self.status.clone()); }
        let mut bar = h_flex().w_full().px_4().py_2().gap_3().bg(rgb(0x202833)).text_xs().child(self.status.clone());
        if self.mesh.is_some() {
            bar = bar.child(div().flex_1().text_color(rgb(0xb6c8dc)).child(t!("Döndürmek için sürükleyin • Yakınlaştırmak için kaydırın")))
                .child(h_flex().id("wire").gap_1().cursor_pointer()
                    .text_color(if self.camera.wire { rgb(0x85d6ff) } else { rgb(0xe3eaf2) })
                    .child(Icon::new(L::Box).size(px(16.))).child(t!("Tel kafes"))
                    .on_click(cx.listener(|v, _, _, cx| { v.camera.wire = !v.camera.wire; v.draw(cx); })))
                .child(div().id("reset").cursor_pointer().child(Icon::new(L::RotateCcw).size(px(16.)))
                    .on_click(cx.listener(|v, _, _, cx| { v.camera = Camera::default(); v.draw(cx); })));
        }
        v_flex().size_full().bg(rgb(0x131a24)).text_color(white()).child(scene).child(bar)
    }
}
