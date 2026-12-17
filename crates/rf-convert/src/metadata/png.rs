//! PNG: metadata lives in its text chunks (tEXt, zTXt, iTXt, XMP among them), eXIf, tIME and private chunks. Cleaning keeps every
//! chunk the picture needs or that changes how it looks (the colour profile iCCP, sRGB, gAMA, cHRM, cICP, the animation's chunks,
//! transparency, the physical size) and drops the rest; the orientation stays as a minimal eXIf.

use std::io::{Read, Seek, SeekFrom};

use super::{Item, Report, Section, clip, exif, icc_item, inflate, size_text, xmp};

const SIG: &[u8] = b"\x89PNG\r\n\x1a\n";
/// The largest chunk read for its text (a bigger one is named, not read).
const CHUNK_READ_MAX: u32 = 8 << 20;

/// Chunks a cleaned PNG keeps: the critical ones, and those that change how the picture looks or moves.
fn keeps(ty: &[u8; 4]) -> bool {
    ty[0].is_ascii_uppercase()
        || matches!(
            ty,
            b"iCCP" | b"sRGB" | b"gAMA" | b"cHRM" | b"cICP" | b"mDCv" | b"cLLi" | b"sBIT" | b"tRNS" | b"bKGD" | b"pHYs" | b"hIST" | b"sPLT" | b"acTL" | b"fcTL" | b"fdAT" | b"iDOT"
        )
}

fn latin1(b: &[u8]) -> String {
    b.iter().map(|&c| c as char).collect()
}

/// Text keywords that are usually a person's (or a generator's prompt).
fn sensitive_keyword(k: &str) -> bool {
    super::sensitive_name(k) || matches!(k.to_ascii_lowercase().as_str(), "comment" | "description" | "source" | "parameters" | "prompt" | "workflow" | "disclaimer")
}

/// The chunks of a PNG with their data for the ones that may hold metadata (`None` for the picture's data, skipped unread).
fn chunks<R: Read + Seek>(r: &mut R) -> anyhow::Result<Vec<([u8; 4], Option<Vec<u8>>, u32)>> {
    r.seek(SeekFrom::Start(8))?;
    let mut out = Vec::new();
    loop {
        let mut h = [0u8; 8];
        if r.read_exact(&mut h).is_err() {
            break;
        }
        let len = u32::from_be_bytes([h[0], h[1], h[2], h[3]]);
        let ty: [u8; 4] = [h[4], h[5], h[6], h[7]];
        anyhow::ensure!(ty.iter().all(u8::is_ascii_alphabetic), "bad PNG chunk");
        let wanted = !matches!(&ty, b"IDAT" | b"fdAT" | b"IHDR" | b"PLTE" | b"IEND") && len <= CHUNK_READ_MAX;
        if wanted {
            let mut data = vec![0u8; len as usize];
            r.read_exact(&mut data)?;
            r.seek(SeekFrom::Current(4))?;
            out.push((ty, Some(data), len));
        } else {
            r.seek(SeekFrom::Current(len as i64 + 4))?;
            out.push((ty, None, len));
        }
        if &ty == b"IEND" || out.len() > 100_000 {
            break;
        }
    }
    Ok(out)
}

pub(super) fn read<R: Read + Seek>(r: &mut R, report: &mut Report) -> anyhow::Result<()> {
    for (ty, data, len) in chunks(r)? {
        let name = latin1(&ty);
        let Some(d) = data else {
            if !keeps(&ty) {
                report.push(Section::Other, Item::new(name, size_text(len as u64), false));
            }
            continue;
        };
        match &ty {
            b"tEXt" => {
                let (k, v) = split_nul(&d);
                report.push(Section::Comments, Item::new(latin1(k), clip(&latin1(v), 500), sensitive_keyword(&latin1(k))));
            }
            b"zTXt" => {
                let (k, rest) = split_nul(&d);
                let text = rest.get(1..).and_then(|z| inflate(z, 1 << 20)).map(|t| latin1(&t)).unwrap_or_default();
                report.push(Section::Comments, Item::new(latin1(k), clip(&text, 500), sensitive_keyword(&latin1(k))));
            }
            b"iTXt" => {
                let (k, rest) = split_nul(&d);
                let key = String::from_utf8_lossy(k).into_owned();
                let (Some(&compressed), Some(_)) = (rest.first(), rest.get(1)) else { continue };
                let rest = &rest[2..];
                let (_lang, rest) = split_nul(rest);
                let (_translated, text) = split_nul(rest);
                let text = if compressed == 1 { inflate(text, 4 << 20).unwrap_or_default() } else { text.to_vec() };
                if key == "XML:com.adobe.xmp" {
                    report.extend(Section::Xmp, xmp::items(&text));
                } else {
                    report.push(Section::Comments, Item::new(key.clone(), clip(&String::from_utf8_lossy(&text), 500), sensitive_keyword(&key)));
                }
            }
            b"eXIf" => exif::report(&d, report, true),
            b"tIME" if d.len() >= 7 => {
                let y = u16::from_be_bytes([d[0], d[1]]);
                report.push(Section::Comments, Item::new("tIME", format!("{y:04}-{:02}-{:02} {:02}:{:02}:{:02}", d[2], d[3], d[4], d[5], d[6]), false));
            }
            b"iCCP" => {
                let (k, rest) = split_nul(&d);
                let name = latin1(k);
                let item = rest.get(1..).and_then(|z| inflate(z, 16 << 20)).map(|icc| icc_item(&icc));
                report.push(Section::Kept, item.unwrap_or_else(|| Item::new("Renk profili", name, false)));
            }
            b"caBX" => report.push(Section::Other, Item::new("caBX (C2PA Content Credentials)", size_text(len as u64), false)),
            t if !keeps(t) => report.push(Section::Other, Item::new(name, size_text(len as u64), false)),
            _ => {}
        }
    }
    Ok(())
}

fn split_nul(d: &[u8]) -> (&[u8], &[u8]) {
    match d.iter().position(|&b| b == 0) {
        Some(i) => (&d[..i], &d[i + 1..]),
        None => (d, &[]),
    }
}

fn put_chunk(out: &mut Vec<u8>, ty: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(ty);
    out.extend_from_slice(data);
    let mut crc = flate2::Crc::new();
    crc.update(ty);
    crc.update(data);
    out.extend_from_slice(&crc.sum().to_be_bytes());
}

pub(super) fn clean(d: &[u8]) -> anyhow::Result<Vec<u8>> {
    anyhow::ensure!(d.starts_with(SIG), "not a PNG");
    // the orientation to keep: from an eXIf anywhere in the file
    let mut orientation = None;
    let mut i = 8;
    let mut parts = Vec::new();
    while i + 12 <= d.len() {
        let len = u32::from_be_bytes([d[i], d[i + 1], d[i + 2], d[i + 3]]) as usize;
        let ty: [u8; 4] = [d[i + 4], d[i + 5], d[i + 6], d[i + 7]];
        let end = i + 12 + len;
        anyhow::ensure!(end <= d.len() && ty.iter().all(u8::is_ascii_alphabetic), "bad PNG chunk at {i}");
        if &ty == b"eXIf" && orientation.is_none() {
            orientation = exif::kept_orientation(&d[i + 8..i + 8 + len]);
        }
        parts.push((ty, i, end));
        i = end;
        if &ty == b"IEND" {
            break;
        }
    }
    anyhow::ensure!(parts.last().is_some_and(|(t, _, _)| t == b"IEND"), "the PNG has no end chunk");
    let mut out = Vec::with_capacity(d.len());
    out.extend_from_slice(SIG);
    let mut wrote_exif = orientation.is_none();
    for (ty, start, end) in parts {
        // the minimal eXIf goes before the picture's data (and after the palette, as the order rules want)
        if !wrote_exif && (&ty == b"IDAT" || &ty == b"acTL" || &ty == b"fcTL") {
            put_chunk(&mut out, b"eXIf", &exif::minimal(orientation.unwrap_or(1)));
            wrote_exif = true;
        }
        if keeps(&ty) {
            out.extend_from_slice(&d[start..end]);
        }
    }
    Ok(out)
}
