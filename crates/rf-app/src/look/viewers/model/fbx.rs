//! FBX geometry arrays, without loading materials, scripts or linked resources.
use super::mesh::{MAX, Mesh, Point, u32_at};
use anyhow::{Result, Context, ensure};
use std::io::Read;

fn polygon_mesh(mesh: &mut Mesh, pts: &[Point], indices: impl Iterator<Item=i32>) -> Result<()> {
    let mut face = Vec::new();
    for i in indices {
        ensure!(face.len() < MAX);
        face.push(if i < 0 { !i } else { i } as usize);
        if i < 0 {
            mesh.face(pts, &face)?;
            face.clear();
        }
    }
    Ok(())
}

fn array(bytes: &[u8], kind: u8, width: usize) -> Result<Vec<u8>> {
    ensure!(bytes.first() == Some(&kind));
    let count = u32_at(bytes,1)? as usize;
    ensure!(count <= MAX*9);
    let len = u32_at(bytes,9)? as usize;
    let data = bytes.get(13..).and_then(|v| v.get(..len)).context("array")?;
    let expected = count*width;
    let mut raw = Vec::new();
    if u32_at(bytes,5)? == 1 {
        flate2::read::ZlibDecoder::new(data).take(expected as u64+1).read_to_end(&mut raw)?;
    } else {
        ensure!(len == expected);
        raw.extend_from_slice(data);
    }
    ensure!(raw.len() == expected);
    Ok(raw)
}

fn node<'a>(b: &'a [u8], name: &[u8]) -> Option<&'a [u8]> {
    let i = b.windows(name.len()+1).position(|w| w[0] as usize == name.len() && &w[1..] == name)?;
    Some(&b[i+1+name.len()..])
}

pub fn read(bytes: &[u8], mesh: &mut Mesh) -> Result<()> {
    if bytes.starts_with(b"Kaydara FBX Binary") {
        let mut rest = bytes;
        while let Some(v) = node(rest,b"Vertices") {
            let raw = array(v,b'd',8)?;
            let pts = raw.chunks_exact(24).map(|p| {
                let f = |i:usize| f64::from_le_bytes(p[i..i+8].try_into().unwrap()) as f32;
                [f(0),f(8),f(16)]
            }).collect::<Vec<_>>();
            let p = node(v.get(13+u32_at(v,9)? as usize..).context("vertices")?,b"PolygonVertexIndex").context("polygons")?;
            let indices = array(p,b'i',4)?;
            polygon_mesh(mesh,&pts,indices.chunks_exact(4).map(|b| i32::from_le_bytes(b.try_into().unwrap())))?;
            rest = &p[13+u32_at(p,9)? as usize..];
        }
    } else {
        let text = std::str::from_utf8(bytes)?;
        for part in text.split("Vertices:").skip(1) {
            let Some((v, p)) = part.split_once("PolygonVertexIndex:") else { continue };
            let values = |s| -> Result<Vec<&str>> {
                let (s, _) = str::split_once(s,'}').context("array")?;
                let data = s.split_once("a:").context("values")?.1;
                Ok(data.split(',').map(str::trim).take(MAX*9).collect())
            };
            let mut pts = Vec::new();
            for p in values(v)?.chunks_exact(3) { pts.push([p[0].parse()?,p[1].parse()?,p[2].parse()?]); }
            let ids = values(p)?.into_iter().map(str::parse::<i32>).collect::<Result<Vec<_>,_>>()?;
            polygon_mesh(mesh,&pts,ids.into_iter())?;
        }
    }
    Ok(())
}
