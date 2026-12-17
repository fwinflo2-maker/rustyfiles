use anyhow::{Result, ensure, bail, Context};
use std::path::Path;
use super::{fbx, gltf};

pub type Point = [f32; 3];
pub type Triangle = [Point; 3];
pub const MAX: usize = 1_000_000;

#[derive(Default)]
pub struct Mesh(pub Vec<Triangle>);

impl Mesh {
    pub fn face(&mut self, points: &[Point], ids: &[usize]) -> Result<()> {
        ensure!(self.0.len() + ids.len().saturating_sub(2) <= MAX);
        for edge in ids.get(1..).unwrap_or_default().windows(2) {
            let point = |i| points.get(i).copied().context("index");
            self.0.push([point(ids[0])?, point(edge[0])?, point(edge[1])?]);
        }
        Ok(())
    }

    pub fn read(path: &Path, ext: &str, bytes: &[u8]) -> Result<Self> {
        let mut mesh = Self::default();
        match ext {
            "abc" => super::ogawa::read(bytes,&mut mesh)?,
            "ply" => mesh.ply(std::str::from_utf8(bytes)?)?,
            "obj" => mesh.obj(std::str::from_utf8(bytes)?)?,
            "stl" => mesh.stl(bytes)?,
            "gltf" | "glb" => gltf::read(path, bytes, &mut mesh)?,
            "fbx" => fbx::read(bytes, &mut mesh)?,
            "usd" | "usda" => mesh.usda(std::str::from_utf8(bytes)?)?,
            _ => bail!("format"),
        }
        ensure!(!mesh.0.is_empty());
        let mut lo = [f32::MAX; 3];
        let mut hi = [f32::MIN; 3];
        for p in mesh.0.iter().flatten() {
            for k in 0..3 {
                ensure!(p[k].abs() < 1e25);
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let extent = (0..3).map(|i| hi[i]-lo[i]).fold(0f32, f32::max);
        ensure!(extent > 0.);
        for p in mesh.0.iter_mut().flatten() {
            for k in 0..3 { p[k] = (p[k] - (lo[k]+hi[k])*0.5) / extent; }
        }
        Ok(mesh)
    }

    fn obj(&mut self, text: &str) -> Result<()> {
        let mut pts = Vec::new();
        for line in text.lines() {
            let mut words = line.split('#').next().unwrap_or_default().split_whitespace();
            match words.next() {
                Some("v") => {
                    ensure!(pts.len() < MAX*3);
                    pts.push(point(&mut words)?);
                }
                Some("f") => {
                    let mut ids = Vec::new();
                    for token in words {
                        ensure!(ids.len() < MAX);
                        let i: i64 = token.split('/').next().context("vertex")?.parse()?;
                        ensure!(i != 0);
                        ids.push(if i < 0 { (pts.len() as i64+i) as usize } else { i as usize - 1 });
                    }
                    self.face(&pts, &ids)?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn ply(&mut self, text: &str) -> Result<()> {
        let mut lines = text.lines();
        ensure!(lines.next() == Some("ply") && lines.next() == Some("format ascii 1.0"));
        let (mut vertices, mut faces) = (0usize, 0usize);
        for line in lines.by_ref() {
            if line == "end_header" { break; }
            if let Some(n) = line.strip_prefix("element vertex ") { vertices = n.parse()?; }
            if let Some(n) = line.strip_prefix("element face ") { faces = n.parse()?; }
        }
        ensure!(vertices <= 3*MAX && faces <= MAX);
        let mut points = Vec::new();
        for _ in 0..vertices {
            points.push(point(&mut lines.next().context("vertex")?.split_whitespace())?);
        }
        for _ in 0..faces {
            let mut words = lines.next().context("face")?.split_whitespace();
            let n = words.next().context("count")?.parse::<usize>()?;
            ensure!(n <= MAX);
            let ids = words.take(n).map(str::parse::<usize>).collect::<Result<Vec<_>,_>>()?;
            ensure!(ids.len() == n);
            self.face(&points, &ids)?;
        }
        Ok(())
    }

    fn stl(&mut self, data: &[u8]) -> Result<()> {
        if data.len() >= 84 && u32_at(data,80)? as usize * 50 + 84 == data.len() {
            ensure!((data.len()-84)/50 <= MAX);
            for facet in data[84..].chunks_exact(50) {
                self.0.push([xyz(facet,12)?, xyz(facet,24)?, xyz(facet,36)?]);
            }
        } else {
            let mut tri = Vec::new();
            for line in std::str::from_utf8(data)?.lines() {
                let mut words = line.split_whitespace();
                if words.next() == Some("vertex") {
                    tri.push(point(&mut words)?);
                    if tri.len() == 3 {
                        self.face(&tri, &[0,1,2])?;
                        tri.clear();
                    }
                }
            }
        }
        Ok(())
    }

    fn usda(&mut self, text: &str) -> Result<()> {
        // Local mesh geometry only. Never resolve references or execute layer plugins.
        for part in text.split("def Mesh").skip(1) {
            let list = |key: &str| -> Result<Vec<&str>> {
                let (_, rhs) = part.split_once(key).context("attribute")?;
                let (_, rhs) = rhs.split_once('[').context("array")?;
                let (body, _) = rhs.split_once(']').context("end")?;
                let values: Vec<_> = body.split([',','(',')',' ','\r','\n','\t']).filter(|v| !v.is_empty()).take(MAX*3+1).collect();
                ensure!(values.len() <= MAX*3);
                Ok(values)
            };
            let mut pts = Vec::new();
            for v in list("point3f[] points")?.chunks_exact(3) {
                pts.push([v[0].parse()?, v[1].parse()?, v[2].parse()?]);
            }
            let ids = list("faceVertexIndices")?.into_iter().map(str::parse::<usize>).collect::<Result<Vec<_>,_>>()?;
            let mut start: usize = 0;
            for n in list("faceVertexCounts")? {
                let end = start.checked_add(n.parse()?).context("offset")?;
                self.face(&pts, ids.get(start..end).context("polygon")?)?;
                start = end;
            }
        }
        Ok(())
    }
}

fn point<'a>(it: &mut impl Iterator<Item=&'a str>) -> Result<Point> {
    let mut next = || -> Result<f32> { Ok(it.next().context("position")?.parse()?) };
    Ok([next()?, next()?, next()?])
}

pub fn u32_at(b: &[u8], i: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(b.get(i..).and_then(|b| b.get(..4)).context("truncated")?.try_into()?))
}

pub fn xyz(b: &[u8], i: usize) -> Result<Point> {
    let bytes = b.get(i..).context("position")?;
    Ok([f32::from_bits(u32_at(bytes,0)?), f32::from_bits(u32_at(bytes,4)?), f32::from_bits(u32_at(bytes,8)?)])
}
