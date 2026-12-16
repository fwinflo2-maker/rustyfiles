//! Alembic Ogawa polygon meshes, first sample in object space.
use anyhow::{ensure, Context, Result};
use super::mesh::{Mesh, MAX, u32_at, xyz};

const DATA: u64 = 1 << 63;
fn word(b: &[u8]) -> Option<u64> { Some(u64::from_le_bytes(b.get(..8)?.try_into().ok()?)) }

fn block(file: &[u8], addr: u64, data: bool) -> Option<&[u8]> {
    if (addr & DATA != 0) != data || addr & !DATA == 0 { return None; }
    let b = file.get(usize::try_from(addr & !DATA).ok()?..)?;
    let n = usize::try_from(word(b)?).ok()?;
    b.get(8..)?.get(..n.checked_mul(if data { 1 } else { 8 })?)
}

fn property<'a>(file: &'a [u8], group: &[u8], mut names: &[u8], key: &[u8]) -> Option<&'a [u8]> {
    for addr in group.chunks_exact(8) {
        let flags = u32_at(names,0).ok()?;
        names = names.get(4..)?;
        let size = 1 << ((flags >> 2) & 3);
        if size > 4 { return None; }
        if flags & 3 != 0 {
            let count = 1 + ((flags >> 8) & 1) + 2*((flags >> 9) & 1);
            names = names.get(size*count as usize..)?;
        }
        let field = |s: &mut &[u8]| -> Option<usize> {
            let mut n = [0u8;4];
            n[..size].copy_from_slice(s.get(..size)?);
            *s = s.get(size..)?;
            Some(u32::from_le_bytes(n) as usize)
        };
        let n = field(&mut names)?;
        if names.get(..n)? == key {
            let samples = block(file,word(addr)?,false)?;
            // Array samples begin with a 16-byte digest.
            return block(file,word(samples)?,true)?.get(16..);
        }
        names = names.get(n..)?;
        if (flags >> 20) & 255 == 255 {
            let n = field(&mut names)?;
            names = names.get(n..)?;
        }
    }
    None
}

pub fn read(file: &[u8], mesh: &mut Mesh) -> Result<()> {
    ensure!(file.starts_with(b"Ogawa\xff\x00\x01"));
    let mut stack = vec![word(&file[8..]).context("root")?];
    let mut seen = std::collections::HashSet::new();
    let mut budget = MAX*4;
    while let Some(at) = stack.pop() {
        if !seen.insert(at) { continue; }
        let Some(group) = block(file,at,false) else { continue };
        budget = budget.checked_sub(group.len()/8).context("groups")?;
        for child in group.chunks_exact(8).filter_map(word).filter(|&x| x != 0 && x & DATA == 0) {
            stack.push(child);
        }
        let Some(headers) = group.rchunks_exact(8).next().and_then(word).and_then(|a| block(file,a,true)) else { continue };
        budget = budget.checked_sub(headers.len()/64).context("headers")?;
        if headers.len() > 1<<20 || !headers.windows(11).any(|s| s == b".faceCounts") { continue; }
        let sample = |name: &[u8]| property(file,group,headers,name).context("mesh property");
        let coords = sample(b"P")?;
        let indices = sample(b".faceIndices")?;
        let counts = sample(b".faceCounts")?;
        ensure!(coords.len() <= MAX*36 && indices.len() <= MAX*12);
        let pts = coords.chunks_exact(12).map(|p| xyz(p,0)).collect::<Result<Vec<_>>>()?;
        let ids = indices.chunks_exact(4).map(|b| u32_at(b,0).map(|i| i as usize)).collect::<Result<Vec<_>>>()?;
        let mut start = 0usize;
        for n in counts.chunks_exact(4) {
            let end = start.checked_add(u32_at(n,0)? as usize).context("face")?;
            mesh.face(&pts, ids.get(start..end).context("indices")?)?;
            start = end;
        }
    }
    Ok(())
}
