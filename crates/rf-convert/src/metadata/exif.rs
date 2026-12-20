//! EXIF: the TIFF structure inside a JPEG's APP1, a PNG's eXIf, a WebP's EXIF chunk, a HEIC's Exif item, or a whole TIFF / RAW
//! file. Read into items (the main IFD, the Exif IFD, the GPS IFD, the thumbnail's IFD); and the minimal EXIF that a cleaned
//! picture keeps, which holds its orientation and nothing else.

use std::collections::HashSet;

use super::{Item, Report, Section, clip, size_text};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Ifd {
    Main,
    Exif,
    Gps,
    Thumb,
}

struct Tiff<'a> {
    d: &'a [u8],
    le: bool,
}

impl Tiff<'_> {
    fn u16(&self, at: usize) -> Option<u16> {
        let b: [u8; 2] = self.d.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if self.le { u16::from_le_bytes(b) } else { u16::from_be_bytes(b) })
    }
    fn u32(&self, at: usize) -> Option<u32> {
        let b: [u8; 4] = self.d.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(if self.le { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) })
    }
}

/// (tag, name, sensitive) of the main and Exif IFDs.
const TAGS: &[(u16, &str, bool)] = &[
    (0x010E, "ImageDescription", true),
    (0x010F, "Make", false),
    (0x0110, "Model", false),
    (0x0112, "Orientation", false),
    (0x011A, "XResolution", false),
    (0x011B, "YResolution", false),
    (0x0128, "ResolutionUnit", false),
    (0x0131, "Software", false),
    (0x0132, "DateTime", false),
    (0x013B, "Artist", true),
    (0x013C, "HostComputer", true),
    (0x8298, "Copyright", true),
    (0x829A, "ExposureTime", false),
    (0x829D, "FNumber", false),
    (0x8822, "ExposureProgram", false),
    (0x8827, "ISO", false),
    (0x8830, "SensitivityType", false),
    (0x9000, "ExifVersion", false),
    (0x9003, "DateTimeOriginal", false),
    (0x9004, "DateTimeDigitized", false),
    (0x9010, "OffsetTime", false),
    (0x9011, "OffsetTimeOriginal", false),
    (0x9012, "OffsetTimeDigitized", false),
    (0x9201, "ShutterSpeedValue", false),
    (0x9202, "ApertureValue", false),
    (0x9203, "BrightnessValue", false),
    (0x9204, "ExposureBiasValue", false),
    (0x9205, "MaxApertureValue", false),
    (0x9206, "SubjectDistance", false),
    (0x9207, "MeteringMode", false),
    (0x9208, "LightSource", false),
    (0x9209, "Flash", false),
    (0x920A, "FocalLength", false),
    (0x9214, "SubjectArea", false),
    (0x927C, "MakerNote", true),
    (0x9286, "UserComment", true),
    (0x9290, "SubSecTime", false),
    (0x9291, "SubSecTimeOriginal", false),
    (0x9292, "SubSecTimeDigitized", false),
    (0x9C9B, "XPTitle", false),
    (0x9C9C, "XPComment", true),
    (0x9C9D, "XPAuthor", true),
    (0x9C9E, "XPKeywords", false),
    (0x9C9F, "XPSubject", false),
    (0x4746, "Rating", false),
    (0xA000, "FlashpixVersion", false),
    (0xA001, "ColorSpace", false),
    (0xA002, "PixelXDimension", false),
    (0xA003, "PixelYDimension", false),
    (0xA20E, "FocalPlaneXResolution", false),
    (0xA20F, "FocalPlaneYResolution", false),
    (0xA210, "FocalPlaneResolutionUnit", false),
    (0xA217, "SensingMethod", false),
    (0xA300, "FileSource", false),
    (0xA301, "SceneType", false),
    (0xA401, "CustomRendered", false),
    (0xA402, "ExposureMode", false),
    (0xA403, "WhiteBalance", false),
    (0xA404, "DigitalZoomRatio", false),
    (0xA405, "FocalLengthIn35mmFilm", false),
    (0xA406, "SceneCaptureType", false),
    (0xA407, "GainControl", false),
    (0xA408, "Contrast", false),
    (0xA409, "Saturation", false),
    (0xA40A, "Sharpness", false),
    (0xA40C, "SubjectDistanceRange", false),
    (0xA420, "ImageUniqueID", true),
    (0xA430, "CameraOwnerName", true),
    (0xA431, "BodySerialNumber", true),
    (0xA432, "LensSpecification", false),
    (0xA433, "LensMake", false),
    (0xA434, "LensModel", false),
    (0xA435, "LensSerialNumber", true),
    (0xC614, "UniqueCameraModel", false),
    (0xC621, "ColorMatrix1", false),
];

/// (tag, name) of the GPS IFD: all of it says where.
const GPS_TAGS: &[(u16, &str)] = &[
    (0x00, "GPSVersionID"),
    (0x01, "GPSLatitudeRef"),
    (0x02, "GPSLatitude"),
    (0x03, "GPSLongitudeRef"),
    (0x04, "GPSLongitude"),
    (0x05, "GPSAltitudeRef"),
    (0x06, "GPSAltitude"),
    (0x07, "GPSTimeStamp"),
    (0x08, "GPSSatellites"),
    (0x09, "GPSStatus"),
    (0x0A, "GPSMeasureMode"),
    (0x0B, "GPSDOP"),
    (0x0C, "GPSSpeedRef"),
    (0x0D, "GPSSpeed"),
    (0x0E, "GPSTrackRef"),
    (0x0F, "GPSTrack"),
    (0x10, "GPSImgDirectionRef"),
    (0x11, "GPSImgDirection"),
    (0x12, "GPSMapDatum"),
    (0x13, "GPSDestLatitudeRef"),
    (0x14, "GPSDestLatitude"),
    (0x15, "GPSDestLongitudeRef"),
    (0x16, "GPSDestLongitude"),
    (0x17, "GPSDestBearingRef"),
    (0x18, "GPSDestBearing"),
    (0x1B, "GPSProcessingMethod"),
    (0x1C, "GPSAreaInformation"),
    (0x1D, "GPSDateStamp"),
    (0x1E, "GPSDifferential"),
    (0x1F, "GPSHPositioningError"),
];

/// Pointers and the TIFF picture's own structure (strips, tiles, bits): not metadata, not shown.
fn structural(tag: u16) -> bool {
    matches!(tag, 0x8769 | 0x8825 | 0xA005 | 0x00FE..=0x0109 | 0x0111 | 0x0115..=0x0119 | 0x011C | 0x0140..=0x0153 | 0x0201 | 0x0202 | 0x0211..=0x0214 | 0x02BC | 0x83BB | 0x8649 | 0x8773 | 0x935C | 0xC612 | 0xC613 | 0xC615..=0xC620 | 0xC622..=0xC7FF)
}

fn unit(typ: u16) -> usize {
    match typ {
        1 | 2 | 6 | 7 => 1,
        3 | 8 => 2,
        4 | 9 | 11 | 13 => 4,
        5 | 10 | 12 => 8,
        _ => 0,
    }
}

/// What was found in one TIFF structure.
#[derive(Default)]
pub(super) struct Exif {
    pub main: Vec<Item>,
    pub gps: Vec<Item>,
    pub orientation: Option<u16>,
    pub thumbnail: Option<usize>,
    lat: Option<(f64, String)>,
    lon: Option<(f64, String)>,
}

/// The orientation tag of a TIFF structure (with or without the "Exif\0\0" in front), when it has one.
pub(super) fn orientation(data: &[u8]) -> Option<u16> {
    parse(data).and_then(|e| e.orientation)
}

pub(super) fn parse(data: &[u8]) -> Option<Exif> {
    let d = data.strip_prefix(b"Exif\0\0").unwrap_or(data);
    let le = match d.get(..4)? {
        [b'I', b'I', 42, 0] => true,
        [b'M', b'M', 0, 42] => false,
        _ => return None,
    };
    let t = Tiff { d, le };
    let mut out = Exif::default();
    let mut seen = HashSet::new();
    let ifd0 = t.u32(4)? as usize;
    walk(&t, ifd0, Ifd::Main, &mut out, &mut seen);
    // the thumbnail's IFD follows the first one
    if let Some(n) = t.u16(ifd0) {
        if let Some(next) = t.u32(ifd0 + 2 + n as usize * 12).filter(|&n| n != 0) {
            walk(&t, next as usize, Ifd::Thumb, &mut out, &mut seen);
        }
    }
    if let (Some((lat, lr)), Some((lon, or))) = (&out.lat, &out.lon) {
        let lat = if lr.eq_ignore_ascii_case("S") { -lat } else { *lat };
        let lon = if or.eq_ignore_ascii_case("W") { -lon } else { *lon };
        out.gps.insert(0, Item::new("GPS konumu", format!("{lat:.6}, {lon:.6}"), true));
    }
    Some(out)
}

fn walk(t: &Tiff, off: usize, ifd: Ifd, out: &mut Exif, seen: &mut HashSet<usize>) {
    if !seen.insert(off) || seen.len() > 16 {
        return;
    }
    let Some(n) = t.u16(off) else { return };
    let mut thumb_len = None;
    for i in 0..(n as usize).min(1000) {
        let e = off + 2 + i * 12;
        let (Some(tag), Some(typ), Some(count)) = (t.u16(e), t.u16(e + 2), t.u32(e + 4)) else { break };
        let size = unit(typ).saturating_mul(count as usize);
        let at = if size <= 4 { Some(e + 8) } else { t.u32(e + 8).map(|p| p as usize) };
        let Some(raw) = at.and_then(|a| t.d.get(a..a.checked_add(size)?)) else { continue };
        match (ifd, tag) {
            (Ifd::Main, 0x8769) => {
                if let Some(p) = value_u32(t, typ, raw) {
                    walk(t, p as usize, Ifd::Exif, out, seen);
                }
                continue;
            }
            (Ifd::Main, 0x8825) => {
                if let Some(p) = value_u32(t, typ, raw) {
                    walk(t, p as usize, Ifd::Gps, out, seen);
                }
                continue;
            }
            (Ifd::Thumb, 0x0202) => thumb_len = value_u32(t, typ, raw).map(|v| v as usize),
            _ => {}
        }
        if ifd == Ifd::Thumb {
            continue;
        }
        if ifd == Ifd::Gps {
            let name = GPS_TAGS.iter().find(|(g, _)| *g == tag).map_or_else(|| format!("GPS 0x{tag:04X}"), |(_, n)| n.to_string());
            let v = value_text(t, tag, typ, raw, true);
            match tag {
                0x02 | 0x04 => {
                    if let Some(deg) = dms(t, typ, raw) {
                        let slot = if tag == 0x02 { &mut out.lat } else { &mut out.lon };
                        let r = slot.take().map(|(_, r)| r).unwrap_or_default();
                        *slot = Some((deg, r));
                    }
                }
                0x01 | 0x03 => {
                    let slot = if tag == 0x01 { &mut out.lat } else { &mut out.lon };
                    let deg = slot.take().map_or(0., |(d, _)| d);
                    *slot = Some((deg, v.clone()));
                }
                _ => {}
            }
            out.gps.push(Item::new(name, v, true));
            continue;
        }
        if tag == 0x0112 && ifd == Ifd::Main {
            out.orientation = value_u32(t, typ, raw).map(|v| v as u16);
        }
        if structural(tag) {
            continue;
        }
        let (name, sensitive) = TAGS.iter().find(|(g, _, _)| *g == tag).map_or_else(|| (format!("0x{tag:04X}"), false), |(_, n, s)| (n.to_string(), *s));
        let v = if tag == 0x0112 { orientation_text(value_u32(t, typ, raw).unwrap_or(0) as u16) } else { value_text(t, tag, typ, raw, false) };
        if v.is_empty() {
            continue;
        }
        out.main.push(Item::new(name, v, sensitive));
    }
    // (a TIFF's second IFD is its next page, not a thumbnail: only one with a JPEG thumbnail's length is counted)
    if ifd == Ifd::Thumb && thumb_len.is_some() {
        out.thumbnail = thumb_len;
    }
}

fn value_u32(t: &Tiff, typ: u16, raw: &[u8]) -> Option<u32> {
    match typ {
        3 | 8 => t.u16_in(raw, 0).map(u32::from),
        4 | 9 | 13 => t.u32_in(raw, 0),
        1 | 7 => raw.first().map(|&b| u32::from(b)),
        _ => None,
    }
}

impl Tiff<'_> {
    fn u16_in(&self, raw: &[u8], at: usize) -> Option<u16> {
        let b: [u8; 2] = raw.get(at..at + 2)?.try_into().ok()?;
        Some(if self.le { u16::from_le_bytes(b) } else { u16::from_be_bytes(b) })
    }
    fn u32_in(&self, raw: &[u8], at: usize) -> Option<u32> {
        let b: [u8; 4] = raw.get(at..at + 4)?.try_into().ok()?;
        Some(if self.le { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) })
    }
    fn rational(&self, raw: &[u8], i: usize, signed: bool) -> Option<(f64, i64, i64)> {
        let (n, d) = (self.u32_in(raw, i * 8)?, self.u32_in(raw, i * 8 + 4)?);
        let (n, d) = if signed { (n as i32 as i64, d as i32 as i64) } else { (n as i64, d as i64) };
        Some((if d == 0 { 0. } else { n as f64 / d as f64 }, n, d))
    }
}

/// Degrees, minutes and seconds (three rationals) as degrees.
fn dms(t: &Tiff, typ: u16, raw: &[u8]) -> Option<f64> {
    if typ != 5 {
        return None;
    }
    let d = t.rational(raw, 0, false)?.0;
    let m = t.rational(raw, 1, false).map_or(0., |r| r.0);
    let s = t.rational(raw, 2, false).map_or(0., |r| r.0);
    Some(d + m / 60. + s / 3600.)
}

fn orientation_text(v: u16) -> String {
    let what = match v {
        1 => "normal",
        2 => "mirrored",
        3 => "rotated 180°",
        4 => "mirrored vertically",
        5 => "mirrored, rotated 270°",
        6 => "rotated 90° clockwise",
        7 => "mirrored, rotated 90°",
        8 => "rotated 270° clockwise",
        _ => "?",
    };
    format!("{v} ({what})")
}

fn number(v: f64) -> String {
    if v.fract() == 0. && v.abs() < 1e12 {
        format!("{}", v as i64)
    } else {
        let s = format!("{v:.4}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// A value as text: ASCII as it is, numbers listed (at most 8), rationals as a fraction where that reads best, the rest by size.
fn value_text(t: &Tiff, tag: u16, typ: u16, raw: &[u8], gps: bool) -> String {
    let count = if unit(typ) == 0 { 0 } else { raw.len() / unit(typ) };
    match typ {
        2 => clip(&String::from_utf8_lossy(raw).trim_end_matches('\0').replace('\0', " "), 300),
        // Windows' XP* tags: UTF-16 in bytes
        1 if (0x9C9B..=0x9C9F).contains(&tag) => {
            let units: Vec<u16> = raw.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            clip(String::from_utf16_lossy(&units).trim_end_matches('\0'), 300)
        }
        7 => match tag {
            0x9000 | 0xA000 | 0x0000 if raw.len() <= 8 => String::from_utf8_lossy(raw).trim_end_matches('\0').to_string(),
            0x9286 | 0x001B | 0x001C => user_comment(raw),
            0x0000 if gps => raw.iter().map(u8::to_string).collect::<Vec<_>>().join("."),
            _ if raw.len() <= 4 => raw.iter().map(u8::to_string).collect::<Vec<_>>().join(" "),
            _ => size_text(raw.len() as u64),
        },
        1 | 6 if gps && tag == 0x00 => raw.iter().map(u8::to_string).collect::<Vec<_>>().join("."),
        1 | 6 if count > 8 => size_text(raw.len() as u64),
        1 => raw.iter().map(u8::to_string).collect::<Vec<_>>().join(" "),
        6 => raw.iter().map(|&b| (b as i8).to_string()).collect::<Vec<_>>().join(" "),
        3 | 8 | 4 | 9 => {
            let vals: Vec<String> = (0..count.min(8))
                .filter_map(|i| match typ {
                    3 => t.u16_in(raw, i * 2).map(|v| v.to_string()),
                    8 => t.u16_in(raw, i * 2).map(|v| (v as i16).to_string()),
                    4 => t.u32_in(raw, i * 4).map(|v| v.to_string()),
                    _ => t.u32_in(raw, i * 4).map(|v| (v as i32).to_string()),
                })
                .collect();
            let mut s = vals.join(" ");
            if count > 8 {
                s.push_str(" …");
            }
            s
        }
        5 | 10 => {
            let signed = typ == 10;
            let vals: Vec<String> = (0..count.min(8))
                .filter_map(|i| t.rational(raw, i, signed))
                .map(|(v, n, d)| {
                    // an exposure reads as a fraction ("1/250"), everything else as a number
                    if tag == 0x829A && n == 1 && d > 1 { format!("1/{d}") } else if tag == 0x829A && v > 0. && v < 1. { format!("1/{}", (1. / v).round()) } else { number(v) }
                })
                .collect();
            vals.join(" ")
        }
        11 | 12 => {
            let vals: Vec<String> = (0..count.min(8))
                .filter_map(|i| {
                    if typ == 11 {
                        t.u32_in(raw, i * 4).map(|b| number(f32::from_bits(b) as f64))
                    } else {
                        let b: [u8; 8] = raw.get(i * 8..i * 8 + 8)?.try_into().ok()?;
                        Some(number(if t.le { f64::from_le_bytes(b) } else { f64::from_be_bytes(b) }))
                    }
                })
                .collect();
            vals.join(" ")
        }
        _ => size_text(raw.len() as u64),
    }
}

/// An EXIF user comment: eight bytes naming the character set, then the text.
fn user_comment(raw: &[u8]) -> String {
    let (code, text) = raw.split_at(raw.len().min(8));
    let s = if code.starts_with(b"UNICODE") {
        let units: Vec<u16> = text.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
        let be = String::from_utf16_lossy(&units);
        // (many writers put it little-endian whatever the spec says: the one with fewer odd characters wins)
        let units_le: Vec<u16> = text.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        let le = String::from_utf16_lossy(&units_le);
        let odd = |s: &str| s.chars().filter(|c| !c.is_ascii()).count();
        if odd(&le) < odd(&be) { le } else { be }
    } else {
        String::from_utf8_lossy(text).into_owned()
    };
    clip(s.trim_end_matches(['\0', ' ']), 300)
}

/// Adds a TIFF structure's items to `report`: EXIF and GPS, the thumbnail as "other", the orientation as kept when `keeps_orientation`
/// (a picture that is cleaned keeps it; a TIFF file, which is not cleaned, shows it with the rest).
pub(super) fn report(data: &[u8], report: &mut Report, keeps_orientation: bool) {
    let Some(e) = parse(data) else { return };
    for item in e.main {
        if keeps_orientation && item.key == "Orientation" && e.orientation.is_some_and(|o| o != 1) {
            report.push(Section::Kept, Item::new("Yön", item.value, false));
        } else {
            report.push(Section::Exif, item);
        }
    }
    report.extend(Section::Gps, e.gps);
    if let Some(n) = e.thumbnail {
        report.push(Section::Other, Item::new("Küçük resim (EXIF)", if n > 0 { size_text(n as u64) } else { String::new() }, false));
    }
}

/// The minimal EXIF a cleaned picture keeps: a big-endian TIFF structure with one IFD holding only the orientation (26 bytes).
pub(super) fn minimal(orientation: u16) -> Vec<u8> {
    let mut d = Vec::with_capacity(26);
    d.extend_from_slice(b"MM\0*");
    d.extend_from_slice(&8u32.to_be_bytes());
    d.extend_from_slice(&1u16.to_be_bytes());
    d.extend_from_slice(&0x0112u16.to_be_bytes());
    d.extend_from_slice(&3u16.to_be_bytes());
    d.extend_from_slice(&1u32.to_be_bytes());
    d.extend_from_slice(&orientation.to_be_bytes());
    d.extend_from_slice(&[0, 0]);
    d.extend_from_slice(&0u32.to_be_bytes());
    d
}

/// The orientation a cleaned picture must keep: the one it has, when it is not the plain one.
pub(super) fn kept_orientation(data: &[u8]) -> Option<u16> {
    orientation(data).filter(|&o| (2..=8).contains(&o))
}
