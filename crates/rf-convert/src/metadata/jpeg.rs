//! JPEG: the segments before the picture data (APP0 to APP15, COM) hold the metadata; anything after the end-of-image marker is
//! extra data (a second picture, a motion photo's video, a gain map). Cleaning keeps the JFIF header (without its thumbnail), the
//! colour profile (APP2 ICC_PROFILE), Adobe's colour transform (APP14) and every segment the picture itself needs; the orientation
//! stays as a minimal EXIF.

use std::io::{Read, Seek, SeekFrom};

use super::{Item, Report, Section, clip, exif, icc_item, size_text, xmp};

const XMP_ID: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
const XMP_EXT_ID: &[u8] = b"http://ns.adobe.com/xmp/extension/\0";
const ICC_ID: &[u8] = b"ICC_PROFILE\0";

/// A whole file read for its metadata only up to this size; past it, the segments before the picture and the file's last bytes.
const WHOLE_MAX: u64 = 32 << 20;

/// The segments before the picture data: (marker, payload).
fn read_head<R: Read + Seek>(r: &mut R) -> anyhow::Result<(Vec<(u8, Vec<u8>)>, u64)> {
    r.seek(SeekFrom::Start(2))?;
    let mut segs = Vec::new();
    let mut total = 0usize;
    loop {
        let mut b = [0u8; 1];
        r.read_exact(&mut b)?;
        if b[0] != 0xFF {
            anyhow::bail!("not a JPEG segment");
        }
        let mut m = [0xFFu8];
        while m[0] == 0xFF {
            r.read_exact(&mut m)?;
        }
        let marker = m[0];
        if (0xD0..=0xD7).contains(&marker) || marker == 0x01 {
            continue;
        }
        if marker == 0xD9 {
            break;
        }
        let mut l = [0u8; 2];
        r.read_exact(&mut l)?;
        let len = u16::from_be_bytes(l) as usize;
        anyhow::ensure!(len >= 2, "bad JPEG segment length");
        if marker == 0xDA {
            let pos = r.stream_position()?;
            return Ok((segs, pos - 4));
        }
        total += len;
        anyhow::ensure!(total < 64 << 20, "too many JPEG segments");
        let mut data = vec![0u8; len - 2];
        r.read_exact(&mut data)?;
        segs.push((marker, data));
    }
    let pos = r.stream_position()?;
    Ok((segs, pos))
}

/// Where the picture data that starts at `sos` (a start-of-scan segment) ends: just after its end-of-image marker. Segments between
/// the scans of a progressive JPEG are stepped over. `None` when the file ends first.
fn image_end(d: &[u8], sos: usize) -> Option<usize> {
    let mut i = sos;
    // the start-of-scan segment itself
    let len = u16::from_be_bytes([*d.get(i + 2)?, *d.get(i + 3)?]) as usize;
    i += 2 + len;
    loop {
        let j = i + memchr_ff(&d[i.min(d.len())..])?;
        let m = *d.get(j + 1)?;
        match m {
            0x00 | 0xD0..=0xD7 | 0xFF => i = j + 1,
            0xD9 => return Some(j + 2),
            _ => {
                let len = u16::from_be_bytes([*d.get(j + 2)?, *d.get(j + 3)?]) as usize;
                i = j + 2 + len;
            }
        }
    }
}

fn memchr_ff(d: &[u8]) -> Option<usize> {
    d.iter().position(|&b| b == 0xFF)
}

/// The text of a segment's id ("Exif", "Ducky"): its bytes up to the first zero, when they read as a name.
fn seg_id(data: &[u8]) -> String {
    let end = data.iter().position(|&b| b == 0).unwrap_or(data.len()).min(40);
    let s = &data[..end];
    if !s.is_empty() && s.iter().all(|b| b.is_ascii_graphic() || *b == b' ') { String::from_utf8_lossy(s).into_owned() } else { String::new() }
}

pub(super) fn read<R: Read + Seek>(r: &mut R, len: u64, report: &mut Report) -> anyhow::Result<()> {
    let (segs, sos) = read_head(r)?;
    let mut icc: Vec<(u8, Vec<u8>)> = Vec::new();
    let mut ext_xmp = 0usize;
    for (marker, data) in &segs {
        match marker {
            0xE0 if data.starts_with(b"JFIF\0") => {
                if data.len() >= 14 && data[12] > 0 && data[13] > 0 {
                    report.push(Section::Other, Item::new("Küçük resim (JFIF)", format!("{}×{}", data[12], data[13]), false));
                }
            }
            0xE1 if data.starts_with(b"Exif\0\0") => exif::report(&data[6..], report, true),
            0xE1 if data.starts_with(XMP_ID) => report.extend(Section::Xmp, xmp::items(&data[XMP_ID.len()..])),
            0xE1 if data.starts_with(XMP_EXT_ID) => ext_xmp += data.len(),
            0xE2 if data.starts_with(ICC_ID) && data.len() > 14 => icc.push((data[12], data[14..].to_vec())),
            0xE2 if data.starts_with(b"MPF\0") => report.push(Section::Other, Item::new("MPF", "Multi-Picture Format".to_string(), false)),
            0xED => {
                let (iptc, others) = photoshop_iptc(data);
                report.extend(Section::Iptc, iptc);
                if others > 0 {
                    report.push(Section::Other, Item::new("Photoshop", format!("{others} resources"), false));
                }
            }
            // Adobe's colour transform: part of how the picture decodes, kept and not shown
            0xEE if data.starts_with(b"Adobe") => {}
            0xFE => {
                let text = String::from_utf8_lossy(data);
                let text = text.trim_end_matches('\0').trim();
                if !text.is_empty() {
                    report.push(Section::Comments, Item::new("Comment", clip(text, 500), true));
                }
            }
            0xE0..=0xEF => {
                let id = seg_id(data);
                let name = if id.is_empty() { format!("APP{}", marker - 0xE0) } else { format!("APP{} {id}", marker - 0xE0) };
                report.push(Section::Other, Item::new(name, size_text(data.len() as u64), false));
            }
            _ => {}
        }
    }
    if ext_xmp > 0 {
        report.push(Section::Xmp, Item::new("Extended XMP", size_text(ext_xmp as u64), false));
    }
    if !icc.is_empty() {
        icc.sort_by_key(|(n, _)| *n);
        let whole: Vec<u8> = icc.into_iter().flat_map(|(_, d)| d).collect();
        report.push(Section::Kept, icc_item(&whole));
    }
    // extra data after the picture: found exactly in a file small enough to read whole, by its last two bytes otherwise
    if len <= WHOLE_MAX {
        let mut d = Vec::new();
        r.seek(SeekFrom::Start(0))?;
        r.read_to_end(&mut d)?;
        if let Some(end) = image_end(&d, sos as usize) {
            if (end as u64) < len {
                report.push(Section::Other, Item::new("Resimden sonraki veri", size_text(len - end as u64), false));
            }
        }
    } else if len >= 2 {
        let mut tail = [0u8; 2];
        r.seek(SeekFrom::Start(len - 2))?;
        r.read_exact(&mut tail)?;
        if tail != [0xFF, 0xD9] {
            report.push(Section::Other, Item::new("Resimden sonraki veri", "?".to_string(), false));
        }
    }
    Ok(())
}

/// The IPTC items in Photoshop's APP13 (its image resource 0x0404), and how many other resources it holds.
fn photoshop_iptc(data: &[u8]) -> (Vec<Item>, usize) {
    let mut items = Vec::new();
    let mut others = 0;
    let Some(mut d) = data.strip_prefix(b"Photoshop 3.0\0") else { return (items, 0) };
    while d.len() >= 12 && &d[..4] == b"8BIM" {
        let id = u16::from_be_bytes([d[4], d[5]]);
        let name_len = d[6] as usize;
        // the name, with its length byte, padded to an even size
        let mut at = 6 + ((name_len + 2) & !1);
        let Some(size) = d.get(at..at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize) else { break };
        at += 4;
        let Some(body) = d.get(at..at.saturating_add(size)) else { break };
        if id == 0x0404 {
            items.extend(iptc_items(body));
        } else {
            others += 1;
        }
        let next = at + ((size + 1) & !1);
        d = d.get(next..).unwrap_or(&[]);
    }
    (items, others)
}

/// IPTC-IIM records (the application record's datasets, by their names).
fn iptc_items(mut d: &[u8]) -> Vec<Item> {
    let mut out = Vec::new();
    while d.len() >= 5 && d[0] == 0x1C {
        let (rec, set) = (d[1], d[2]);
        let size = u16::from_be_bytes([d[3], d[4]]) as usize;
        // (an extended size, past 32 KB: not met in metadata; stop)
        if size & 0x8000 != 0 {
            break;
        }
        let Some(v) = d.get(5..5 + size) else { break };
        if rec == 2 && set != 0 {
            let (name, sensitive) = match set {
                5 => ("ObjectName", false),
                10 => ("Urgency", false),
                15 => ("Category", false),
                20 => ("SupplementalCategories", false),
                25 => ("Keywords", false),
                40 => ("SpecialInstructions", false),
                55 => ("DateCreated", false),
                60 => ("TimeCreated", false),
                65 => ("OriginatingProgram", false),
                80 => ("By-line", true),
                85 => ("By-lineTitle", true),
                90 => ("City", true),
                92 => ("Sub-location", true),
                95 => ("Province-State", true),
                100 => ("Country-PrimaryLocationCode", true),
                101 => ("Country-PrimaryLocationName", true),
                103 => ("OriginalTransmissionReference", false),
                105 => ("Headline", false),
                110 => ("Credit", true),
                115 => ("Source", true),
                116 => ("CopyrightNotice", true),
                118 => ("Contact", true),
                120 => ("Caption-Abstract", false),
                122 => ("Writer-Editor", true),
                _ => ("", false),
            };
            let name = if name.is_empty() { format!("IPTC 2:{set}") } else { name.to_string() };
            out.push(Item::new(name, clip(&String::from_utf8_lossy(v), 300), sensitive));
        }
        d = &d[5 + size..];
    }
    out
}

fn put_segment(out: &mut Vec<u8>, marker: u8, payload: &[u8]) -> anyhow::Result<()> {
    anyhow::ensure!(payload.len() + 2 <= 0xFFFF, "segment too long");
    out.extend_from_slice(&[0xFF, marker]);
    out.extend_from_slice(&((payload.len() + 2) as u16).to_be_bytes());
    out.extend_from_slice(payload);
    Ok(())
}

/// Whether a segment before the picture stays in a cleaned file.
fn keeps(marker: u8, data: &[u8]) -> bool {
    match marker {
        0xE0 => data.starts_with(b"JFIF\0"),
        0xE2 => data.starts_with(ICC_ID),
        0xEE => data.starts_with(b"Adobe"),
        0xE1 | 0xE3..=0xED | 0xEF | 0xFE => false,
        _ => true,
    }
}

pub(super) fn clean(d: &[u8]) -> anyhow::Result<Vec<u8>> {
    anyhow::ensure!(d.starts_with(&[0xFF, 0xD8]), "not a JPEG");
    let mut out = Vec::with_capacity(d.len());
    out.extend_from_slice(&[0xFF, 0xD8]);
    let mut orientation = None;
    let mut i = 2;
    let mut wrote_exif = false;
    // the minimal EXIF goes right after the JFIF header (or first): where readers look for it
    let mut kept = Vec::new();
    let sos = loop {
        anyhow::ensure!(i + 1 < d.len(), "the JPEG ends before its picture data");
        anyhow::ensure!(d[i] == 0xFF, "not a JPEG segment at {i}");
        let mut j = i + 1;
        while d.get(j) == Some(&0xFF) {
            j += 1;
        }
        let marker = *d.get(j).ok_or_else(|| anyhow::anyhow!("the JPEG ends in a marker"))?;
        if (0xD0..=0xD7).contains(&marker) || marker == 0x01 {
            i = j + 1;
            continue;
        }
        anyhow::ensure!(marker != 0xD9, "the JPEG has no picture data");
        let len = u16::from_be_bytes([*d.get(j + 1).unwrap_or(&0), *d.get(j + 2).unwrap_or(&0)]) as usize;
        anyhow::ensure!(len >= 2 && j + 1 + len <= d.len(), "bad JPEG segment length");
        if marker == 0xDA {
            break j - 1;
        }
        let data = &d[j + 3..j + 1 + len];
        if marker == 0xE1 && data.starts_with(b"Exif\0\0") && orientation.is_none() {
            orientation = exif::kept_orientation(&data[6..]);
        }
        if keeps(marker, data) {
            if marker == 0xE0 && data.len() >= 14 {
                // the JFIF header without its thumbnail
                let mut h = data[..14].to_vec();
                h[12] = 0;
                h[13] = 0;
                kept.push((marker, h));
            } else {
                kept.push((marker, data.to_vec()));
            }
        }
        i = j + 1 + len;
    };
    for (n, (marker, data)) in kept.iter().enumerate() {
        if n == 0 && *marker == 0xE0 {
            put_segment(&mut out, *marker, data)?;
            continue;
        }
        if !wrote_exif {
            if let Some(o) = orientation {
                let mut p = b"Exif\0\0".to_vec();
                p.extend_from_slice(&exif::minimal(o));
                put_segment(&mut out, 0xE1, &p)?;
            }
            wrote_exif = true;
        }
        put_segment(&mut out, *marker, data)?;
    }
    if !wrote_exif {
        if let Some(o) = orientation {
            let mut p = b"Exif\0\0".to_vec();
            p.extend_from_slice(&exif::minimal(o));
            put_segment(&mut out, 0xE1, &p)?;
        }
    }
    // the picture data, with any APPn / COM between the scans left out, up to the end-of-image marker; what follows it is dropped
    let mut k = sos;
    let len = u16::from_be_bytes([d[k + 2], d[k + 3]]) as usize;
    let mut copy_from = k;
    k += 2 + len;
    loop {
        let Some(off) = d.get(k..).and_then(memchr_ff) else {
            // no end-of-image marker: the picture as it is, to the end
            out.extend_from_slice(&d[copy_from..]);
            break;
        };
        let j = k + off;
        let Some(&m) = d.get(j + 1) else {
            out.extend_from_slice(&d[copy_from..]);
            break;
        };
        match m {
            0x00 | 0xD0..=0xD7 | 0xFF => k = j + 1,
            0xD9 => {
                out.extend_from_slice(&d[copy_from..j + 2]);
                break;
            }
            _ => {
                let Some(l) = d.get(j + 2..j + 4).map(|b| u16::from_be_bytes([b[0], b[1]]) as usize) else {
                    out.extend_from_slice(&d[copy_from..]);
                    break;
                };
                if (0xE0..=0xEF).contains(&m) || m == 0xFE {
                    out.extend_from_slice(&d[copy_from..j]);
                    copy_from = (j + 2 + l).min(d.len());
                }
                k = j + 2 + l;
            }
        }
    }
    Ok(out)
}
