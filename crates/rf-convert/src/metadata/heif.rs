//! HEIC / HEIF / AVIF: read only. The Exif item's TIFF structure and the XMP packet are found in the first megabytes, where the
//! cameras that write these files put them (an iPhone's Exif item starts "Exif\0\0MM\0*"); nothing is cleaned.

use std::io::{Read, Seek};

use super::{Note, Report, Section, exif, xmp};

const READ_MAX: u64 = 8 << 20;

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    hay.get(from..)?.windows(needle.len()).position(|w| w == needle).map(|p| p + from)
}

pub(super) fn read<R: Read + Seek>(r: &mut R, len: u64, report: &mut Report) -> anyhow::Result<()> {
    let d = super::read_prefix(r, READ_MAX)?;
    if len > READ_MAX {
        report.notes.push(Note::PartlyRead);
    }
    // the TIFF header right after "Exif\0\0", in either byte order
    let mut from = 0;
    while let Some(at) = find(&d, b"Exif\0\0", from) {
        let t = &d[at + 6..];
        if t.starts_with(b"MM\0*") || t.starts_with(b"II*\0") {
            exif::report(t, report, false);
            break;
        }
        from = at + 6;
    }
    if let Some(s) = find(&d, b"<x:xmpmeta", 0) {
        if let Some(e) = find(&d, b"</x:xmpmeta>", s) {
            report.extend(Section::Xmp, xmp::items(&d[s..e + 12]));
        }
    }
    Ok(())
}
