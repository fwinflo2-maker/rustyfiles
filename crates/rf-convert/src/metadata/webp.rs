//! WebP: a RIFF file whose EXIF and XMP chunks hold the metadata (an extended file's VP8X header says which are there). Cleaning
//! drops them and any unknown chunk, keeps the colour profile (ICCP) and the picture's own chunks, and writes the header's flags
//! and the RIFF size again; the orientation stays as a minimal EXIF chunk.

use std::io::{Read, Seek, SeekFrom};

use super::{Item, Report, Section, exif, icc_item, size_text, xmp};

const CHUNK_READ_MAX: u32 = 16 << 20;

fn keeps(ty: &[u8; 4]) -> bool {
    matches!(ty, b"VP8X" | b"VP8 " | b"VP8L" | b"ALPH" | b"ANIM" | b"ANMF" | b"ICCP")
}

pub(super) fn read<R: Read + Seek>(r: &mut R, report: &mut Report) -> anyhow::Result<()> {
    r.seek(SeekFrom::Start(12))?;
    let mut n = 0;
    loop {
        let mut h = [0u8; 8];
        if r.read_exact(&mut h).is_err() {
            break;
        }
        let ty: [u8; 4] = [h[0], h[1], h[2], h[3]];
        let len = u32::from_le_bytes([h[4], h[5], h[6], h[7]]);
        let padded = len as i64 + (len & 1) as i64;
        let name = String::from_utf8_lossy(&ty).trim().to_string();
        match &ty {
            b"EXIF" | b"XMP " | b"ICCP" if len <= CHUNK_READ_MAX => {
                let mut d = vec![0u8; len as usize];
                r.read_exact(&mut d)?;
                r.seek(SeekFrom::Current((len & 1) as i64))?;
                match &ty {
                    b"EXIF" => exif::report(&d, report, true),
                    b"XMP " => report.extend(Section::Xmp, xmp::items(&d)),
                    _ => report.push(Section::Kept, icc_item(&d)),
                }
            }
            t => {
                if !keeps(t) {
                    report.push(Section::Other, Item::new(name, size_text(len as u64), false));
                }
                r.seek(SeekFrom::Current(padded))?;
            }
        }
        n += 1;
        if n > 100_000 {
            break;
        }
    }
    Ok(())
}

pub(super) fn clean(d: &[u8]) -> anyhow::Result<Vec<u8>> {
    anyhow::ensure!(d.len() >= 12 && &d[..4] == b"RIFF" && &d[8..12] == b"WEBP", "not a WebP");
    let riff_end = (u32::from_le_bytes([d[4], d[5], d[6], d[7]]) as usize + 8).min(d.len());
    let mut i = 12;
    let mut parts = Vec::new();
    let mut orientation = None;
    while i + 8 <= riff_end {
        let ty: [u8; 4] = [d[i], d[i + 1], d[i + 2], d[i + 3]];
        let len = u32::from_le_bytes([d[i + 4], d[i + 5], d[i + 6], d[i + 7]]) as usize;
        let end = i + 8 + len + (len & 1);
        anyhow::ensure!(i + 8 + len <= d.len(), "bad WebP chunk at {i}");
        if &ty == b"EXIF" && orientation.is_none() {
            orientation = exif::kept_orientation(&d[i + 8..i + 8 + len]);
        }
        parts.push((ty, i, (end).min(d.len())));
        i = end;
    }
    let mut out = Vec::with_capacity(d.len());
    out.extend_from_slice(b"RIFF\0\0\0\0WEBP");
    for (ty, start, end) in &parts {
        if keeps(ty) {
            let mut chunk = d[*start..*end].to_vec();
            if ty == b"VP8X" && chunk.len() >= 9 {
                // flags: ICC 0x20, alpha 0x10, EXIF 0x08, XMP 0x04, animation 0x02
                chunk[8] &= !(0x08 | 0x04);
                if orientation.is_some() {
                    chunk[8] |= 0x08;
                }
            }
            out.extend_from_slice(&chunk);
            if chunk.len() % 2 == 1 {
                out.push(0);
            }
        }
    }
    // EXIF goes at the end, after the picture (as the format says); only an extended file (VP8X) may carry it
    if let Some(o) = orientation {
        if parts.iter().any(|(t, _, _)| t == b"VP8X") {
            let e = exif::minimal(o);
            out.extend_from_slice(b"EXIF");
            out.extend_from_slice(&(e.len() as u32).to_le_bytes());
            out.extend_from_slice(&e);
            if e.len() % 2 == 1 {
                out.push(0);
            }
        }
    }
    let size = (out.len() - 8) as u32;
    out[4..8].copy_from_slice(&size.to_le_bytes());
    Ok(out)
}
