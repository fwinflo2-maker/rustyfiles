use std::io::{self, Read, Seek, SeekFrom};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Nclx {
    primaries: u16,
    transfer: u16,
    matrix: u16,
    full_range: bool,
}

impl Nclx {
    fn is_bt2020_pq(self) -> bool {
        // WHY (issue 5334): HDR10 can be carried as RGB or YUV and with either range flag.
        // Primaries and transfer are the two values that determine whether WIC's BGRA needs PQ tone mapping.
        self.primaries == 9 && self.transfer == 16
    }
}

const MAX_BOXES: usize = 100_000;
const MAX_DEPTH: u8 = 16;

pub(super) fn is_bt2020_pq_avif(path: &std::path::Path) -> bool {
    if !path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case("avif")) {
        return false;
    }

    let Ok(mut file) = std::fs::File::open(path) else { return false };
    let Ok(length) = file.metadata().map(|metadata| metadata.len()) else { return false };
    find_nclx(&mut file, 0, length).is_some_and(Nclx::is_bt2020_pq)
}

fn find_nclx<R: Read + Seek>(reader: &mut R, start: u64, end: u64) -> Option<Nclx> {
    let mut budget = MAX_BOXES;
    scan_boxes(reader, start, end, 0, &mut budget).ok().flatten()
}

fn scan_boxes<R: Read + Seek>(
    reader: &mut R,
    mut offset: u64,
    end: u64,
    depth: u8,
    budget: &mut usize,
) -> io::Result<Option<Nclx>> {
    if depth > MAX_DEPTH {
        return Ok(None);
    }

    while end.saturating_sub(offset) >= 8 {
        if *budget == 0 {
            return Ok(None);
        }
        *budget -= 1;

        reader.seek(SeekFrom::Start(offset))?;
        let mut header = [0u8; 16];
        reader.read_exact(&mut header[..8])?;
        let size32 = u32::from_be_bytes(header[..4].try_into().unwrap());
        let kind: [u8; 4] = header[4..8].try_into().unwrap();
        let (size, header_size) = if size32 == 1 {
            reader.read_exact(&mut header[8..16])?;
            (u64::from_be_bytes(header[8..16].try_into().unwrap()), 16)
        } else if size32 == 0 {
            (end - offset, 8)
        } else {
            (u64::from(size32), 8)
        };
        if size < header_size {
            return Ok(None);
        }
        let Some(box_end) = offset.checked_add(size) else { return Ok(None) };
        if box_end > end {
            return Ok(None);
        }
        let payload = offset + header_size;
        let payload_len = box_end - payload;

        if kind == *b"colr" && payload_len >= 11 {
            reader.seek(SeekFrom::Start(payload))?;
            let mut data = [0u8; 11];
            reader.read_exact(&mut data)?;
            if &data[..4] == b"nclx" {
                return Ok(Some(Nclx {
                    primaries: u16::from_be_bytes([data[4], data[5]]),
                    transfer: u16::from_be_bytes([data[6], data[7]]),
                    matrix: u16::from_be_bytes([data[8], data[9]]),
                    full_range: data[10] & 0x80 != 0,
                }));
            }
        } else if matches!(&kind, b"meta" | b"iprp" | b"ipco" | b"moov" | b"trak" | b"mdia" | b"minf" | b"stbl") {
            let child_start = if kind == *b"meta" { payload.checked_add(4) } else { Some(payload) };
            if let Some(child_start) = child_start.filter(|start| *start <= box_end)
                && let Some(nclx) = scan_boxes(reader, child_start, box_end, depth + 1, budget)?
            {
                return Ok(Some(nclx));
            }
        }

        offset = box_end;
    }
    Ok(None)
}

// WHY (issue 5334): WIC supplies PQ-coded AVIF channels as BGRA8 without converting them for an SDR preview.
/// Apply the video decoder's 1000-nit-to-203-nit PQ EETF, then convert BT.2020 to BT.709/sRGB.
pub(super) fn tone_map_bt2020_pq(data: &mut [u8]) {
    const M1: f32 = 0.1593017578125;
    let white = pq_oetf(0.1, M1);
    let max_luminance = pq_oetf(203.0 / 10_000.0, M1) / white;
    let knee = 1.5 * max_luminance - 0.5;
    for pixel in data.chunks_exact_mut(4) {
        let r = tone_map_channel(pixel[2] as f32 / 255.0, white, max_luminance, knee);
        let g = tone_map_channel(pixel[1] as f32 / 255.0, white, max_luminance, knee);
        let b = tone_map_channel(pixel[0] as f32 / 255.0, white, max_luminance, knee);

        let r709 = 1.6605 * r - 0.5876 * g - 0.0728 * b;
        let g709 = -0.1246 * r + 1.1329 * g - 0.0083 * b;
        let b709 = -0.0182 * r - 0.1006 * g + 1.1187 * b;
        pixel[2] = srgb_oetf(r709);
        pixel[1] = srgb_oetf(g709);
        pixel[0] = srgb_oetf(b709);
    }
}

fn pq_oetf(linear: f32, m1: f32) -> f32 {
    const M2: f32 = 78.84375;
    const C1: f32 = 0.8359375;
    const C2: f32 = 18.8515625;
    const C3: f32 = 18.6875;
    let p = linear.max(0.0).powf(m1);
    ((C1 + C2 * p) / (1.0 + C3 * p)).powf(M2)
}

fn tone_map_channel(pq: f32, white: f32, max_luminance: f32, knee: f32) -> f32 {
    const M1: f32 = 0.1593017578125;
    const M2: f32 = 78.84375;
    const C1: f32 = 0.8359375;
    const C2: f32 = 18.8515625;
    const C3: f32 = 18.6875;

    let pq_eotf = |encoded: f32| {
        let p = encoded.max(0.0).powf(1.0 / M2);
        ((p - C1).max(0.0) / (C2 - C3 * p)).powf(1.0 / M1)
    };

    let encoded_white = (pq / white).min(1.0);
    let t = (encoded_white - knee) / (1.0 - knee);
    let t2 = t * t;
    let t3 = t2 * t;
    let mapped = if encoded_white < knee {
        encoded_white
    } else {
        (2.0 * t3 - 3.0 * t2 + 1.0) * knee
            + (t3 - 2.0 * t2 + t) * (1.0 - knee)
            + (-2.0 * t3 + 3.0 * t2) * max_luminance
    } * white;
    pq_eotf(mapped) * (10_000.0 / 203.0)
}

fn srgb_oetf(linear: f32) -> u8 {
    let linear = linear.clamp(0.0, 1.0);
    let encoded = if linear <= 0.0031308 { linear * 12.92 } else { 1.055 * linear.powf(1.0 / 2.4) - 0.055 };
    (encoded * 255.0).round() as u8
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    fn box_bytes(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(payload.len() + 8);
        bytes.extend_from_slice(&((payload.len() + 8) as u32).to_be_bytes());
        bytes.extend_from_slice(kind);
        bytes.extend_from_slice(payload);
        bytes
    }

    fn nclx_file(primaries: u16, transfer: u16, matrix: u16, full_range: bool) -> Vec<u8> {
        let mut color = b"nclx".to_vec();
        color.extend_from_slice(&primaries.to_be_bytes());
        color.extend_from_slice(&transfer.to_be_bytes());
        color.extend_from_slice(&matrix.to_be_bytes());
        color.push(if full_range { 0x80 } else { 0 });
        let colr = box_bytes(b"colr", &color);
        let ipco = box_bytes(b"ipco", &colr);
        let iprp = box_bytes(b"iprp", &ipco);
        let mut meta_payload = [0, 0, 0, 0].to_vec();
        meta_payload.extend_from_slice(&iprp);
        box_bytes(b"meta", &meta_payload)
    }

    #[test]
    fn reads_avif_cicp_from_the_property_container() {
        for (matrix, full_range) in [(0, true), (0, false), (9, true), (9, false)] {
            let bytes = nclx_file(9, 16, matrix, full_range);
            let nclx = find_nclx(&mut Cursor::new(&bytes), 0, bytes.len() as u64).unwrap();
            assert_eq!(
                nclx,
                Nclx { primaries: 9, transfer: 16, matrix, full_range }
            );
            assert!(nclx.is_bt2020_pq());
        }
    }

    #[test]
    fn only_bt2020_pq_is_tone_mapped() {
        for info in [
            Nclx { primaries: 1, transfer: 16, matrix: 0, full_range: true },
            Nclx { primaries: 9, transfer: 1, matrix: 0, full_range: true },
            Nclx { primaries: 1, transfer: 16, matrix: 9, full_range: false },
        ] {
            assert!(!info.is_bt2020_pq());
        }
    }

    #[test]
    fn maps_1000_nit_white_and_preserves_alpha() {
        const M1: f32 = 0.1593017578125;
        let linear = 0.1f32;
        let pq_white = pq_oetf(linear, M1);
        let mut pixel = vec![(pq_white * 255.0).round() as u8; 3];
        pixel.push(127);
        tone_map_bt2020_pq(&mut pixel);
        assert!(pixel[0] >= 254 && pixel[1] >= 254 && pixel[2] >= 254, "{pixel:?}");
        assert_eq!(pixel[3], 127);
    }
}
