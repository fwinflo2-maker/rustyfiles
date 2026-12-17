//! Uncompressed triangle primitives. A sidecar buffer must be a sibling, never a URL.
use anyhow::{ensure, Context, Result};
use serde_json::Value;
use std::path::Path;
use super::mesh::{Mesh, MAX, xyz, u32_at};

fn base64(s: &str) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut bits = 0;
    let mut word = 0u32;
    for b in s.bytes().take_while(|&b| b != b'=') {
        let n = match b {
            b'A'..=b'Z' => b-b'A', b'a'..=b'z' => b-b'a'+26,
            b'0'..=b'9' => b-b'0'+52, b'+' => 62, b'/' => 63,
            _ => anyhow::bail!("base64"),
        };
        word = (word << 6) | n as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((word >> bits) as u8);
        }
    }
    Ok(out)
}

fn num(v: &Value) -> Result<usize> { Ok(v.as_u64().context("number")?.try_into()?) }

fn accessor<'a>(doc: &Value, data: &'a [u8], id: &Value, pos: bool) -> Result<(usize, impl Iterator<Item=&'a [u8]>)> {
    let a = &doc["accessors"][num(id)?];
    let view = &doc["bufferViews"][num(&a["bufferView"])?];
    ensure!(view["buffer"] == 0 && a["sparse"].is_null());
    let size = match num(&a["componentType"])? {
        5126 if pos && a["type"] == "VEC3" => 12,
        5121 if !pos => 1, 5123 if !pos => 2, 5125 if !pos => 4,
        _ => anyhow::bail!("type"),
    };
    let stride = num(&view["byteStride"]).unwrap_or(size);
    let count = num(&a["count"])?;
    ensure!(stride >= size && stride <= 252 && (1..=3*MAX).contains(&count));
    let b = data.get(num(&view["byteOffset"]).unwrap_or(0)..).context("offset")?
        .get(..num(&view["byteLength"])?).context("length")?
        .get(num(&a["byteOffset"]).unwrap_or(0)..).context("accessor")?;
    ensure!(b.len() >= (count-1)*stride+size);
    Ok((size, b.chunks(stride).take(count)))
}

pub fn read(path: &Path, data: &[u8], mesh: &mut Mesh) -> Result<()> {
    let (json, bin) = if data.starts_with(b"glTF") {
        ensure!(u32_at(data,4)? == 2 && u32_at(data,16)? == 0x4e4f534a);
        let end = 20+u32_at(data,12)? as usize;
        let json = data.get(20..end).context("json")?;
        ensure!(u32_at(data,end+4)? == 0x004e4942);
        (json, data.get(end+8..).context("bin")?)
    } else { (data, &[][..]) };
    ensure!(json.len() <= 32<<20);
    let doc: Value = serde_json::from_slice(json)?;
    let owned;
    let bytes = if let Some(uri) = doc["buffers"][0]["uri"].as_str() {
        owned = if uri.starts_with("data:") {
            base64(uri.split_once(";base64,").context("data uri")?.1)?
        } else {
            ensure!(!uri.contains(['/', '\\', ':']) && uri.to_ascii_lowercase().ends_with(".bin"));
            let side = path.with_file_name(uri);
            let meta = side.symlink_metadata()?;
            ensure!(meta.is_file() && meta.len() <= 128 << 20);
            use std::io::Read;
            let mut buf = Vec::new();
            std::fs::File::open(side)?.take(128 << 20).read_to_end(&mut buf)?;
            buf
        };
        owned.as_slice()
    } else { bin };
    let mut budget = 6*MAX;
    for item in doc["meshes"].as_array().context("meshes")? {
        for p in item["primitives"].as_array().context("primitives")? {
            if p["mode"].as_u64().unwrap_or(4) != 4 { continue; }
            let (_, positions) = accessor(&doc, bytes, &p["attributes"]["POSITION"], true)?;
            budget = budget.checked_sub(positions.size_hint().0).context("vertices")?;
            let points = positions.map(|b| xyz(b,0)).collect::<Result<Vec<_>>>()?;
            let ids = if p["indices"].is_null() { (0..points.len()).collect::<Vec<_>>() } else {
                let (size, indices) = accessor(&doc, bytes, &p["indices"], false)?;
                indices.map(|b| match size {
                    1 => b[0] as usize, 2 => u16::from_le_bytes([b[0],b[1]]) as usize,
                    _ => u32::from_le_bytes([b[0],b[1],b[2],b[3]]) as usize,
                }).collect()
            };
            for tri in ids.chunks_exact(3) { mesh.face(&points,tri)?; }
        }
    }
    Ok(())
}
