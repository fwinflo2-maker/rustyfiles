//! A bounded, orthographic depth buffer. Only one render can run per preview.
use super::mesh::{Mesh, Point};
use rf_win::thumbs::Bgra;

#[derive(Clone, Copy, PartialEq)]
pub struct Camera {
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
    pub wire: bool,
}

impl Default for Camera {
    fn default() -> Self { Self { yaw: -0.52, pitch: 0.32, zoom: 1., wire: false } }
}

pub fn draw(mesh: &Mesh, cam: Camera) -> Bgra {
    const W: usize = 800;
    const H: usize = 600;
    let mut data = vec![0; W*H*4];
    let mut depth = vec![f32::NEG_INFINITY; W*H];
    let (s,c) = cam.yaw.sin_cos();
    let (t,d) = cam.pitch.sin_cos();
    let scale = 420. * cam.zoom;
    let project = |[x,y,z]: Point| {
        let z1 = z*c-x*s;
        [400.+(x*c+z*s)*scale, 300.-(y*d-z1*t)*scale, (y*t+z1*d)*scale]
    };
    let mut budget: usize = 35_000_000;
    for tri in &mesh.0 {
        let [a,b,c] = tri.map(project);
        let sub = |p: Point| [p[0]-a[0],p[1]-a[1],p[2]-a[2]];
        let [x,y,z] = sub(b);
        let [u,v,w] = sub(c);
        let area = x*v-y*u;
        if area.abs() < 0.001 { continue; }
        let (nx,ny) = (y*w-z*v,z*u-x*w);
        let light = ((-0.4*nx-0.65*ny+0.63*area)*area.signum()/(nx*nx+ny*ny+area*area).sqrt()).max(0.);
        let shade = 0.27+0.73*light;
        let color = if cam.wire { [248,205,122,255] } else {
            [(252.*shade) as u8,(211.*shade) as u8,(151.*shade) as u8,255]
        };
        let span = |i:usize, max:usize| {
            let low = a[i].min(b[i]).min(c[i]).floor() as usize;
            let high = a[i].max(b[i]).max(c[i]).ceil() as usize;
            low.min(max)..high.min(max)
        };
        let xs = span(0,W);
        let ys = span(1,H);
        let Some(left) = budget.checked_sub(xs.len()*ys.len()) else { break };
        budget = left;
        for j in ys {
            let dy = j as f32+0.5-a[1];
            for i in xs.clone() {
                let dx = i as f32+0.5-a[0];
                let p = (dx*v-dy*u)/area;
                let q = (dy*x-dx*y)/area;
                if p < 0. || q < 0. || p+q > 1. { continue; }
                if cam.wire && p.min(q).min(1.-p-q) > 0.008 { continue; }
                let at = j*W+i;
                let value = a[2]+p*z+q*w;
                if value > depth[at] {
                    depth[at] = value;
                    data[at*4..at*4+4].copy_from_slice(&color);
                }
            }
        }
    }
    Bgra { width: W as u32, height: H as u32, data }
}
