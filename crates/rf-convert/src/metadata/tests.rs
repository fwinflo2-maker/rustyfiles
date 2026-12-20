//! Tests of the metadata readers and cleaners on files made here: a JPEG with EXIF (GPS, orientation, a serial number), XMP, IPTC,
//! a comment, a colour profile and data after the picture; a PNG with text chunks, XMP, eXIf and a colour profile; an extended
//! WebP; PDFs with document info in several revisions, in an object stream, and XMP; a DOCX; an MP3 with ID3 tags.

use std::io::Write;
use std::path::{Path, PathBuf};

use super::*;

// ---------- fixtures ----------

/// A fake but well-formed colour profile whose `desc` tag names it "Test RGB".
fn icc() -> Vec<u8> {
    let mut d = vec![0u8; 128];
    d[36..40].copy_from_slice(b"acsp");
    d.extend_from_slice(&1u32.to_be_bytes());
    d.extend_from_slice(b"desc");
    d.extend_from_slice(&144u32.to_be_bytes());
    let mut tag = b"desc\0\0\0\0".to_vec();
    tag.extend_from_slice(&9u32.to_be_bytes());
    tag.extend_from_slice(b"Test RGB\0");
    tag.extend_from_slice(&[0u8; 67]);
    d.extend_from_slice(&(tag.len() as u32).to_be_bytes());
    d.extend_from_slice(&tag);
    let n = d.len() as u32;
    d[..4].copy_from_slice(&n.to_be_bytes());
    d
}

enum V {
    Ascii(&'static str),
    Short(u16),
    Long(u32),
    Rational(Vec<(u32, u32)>),
}

/// A little-endian TIFF structure: IFD0, the Exif IFD and the GPS IFD (pointers filled in).
fn exif_tiff(orientation: u16) -> Vec<u8> {
    let ifd0 = vec![
        (0x010F, V::Ascii("TestMaker")),
        (0x0110, V::Ascii("TestCam X1")),
        (0x0112, V::Short(orientation)),
        (0x0131, V::Ascii("TestSoft 2.0")),
        (0x013B, V::Ascii("Jan Jansen")),
        (0x8769, V::Long(0)),
        (0x8825, V::Long(0)),
    ];
    let exif = vec![(0x9003, V::Ascii("2024:06:01 12:34:56")), (0xA431, V::Ascii("SN-123456789"))];
    let gps = vec![
        (0x0001, V::Ascii("N")),
        (0x0002, V::Rational(vec![(52, 1), (22, 1), (1234, 100)])),
        (0x0003, V::Ascii("E")),
        (0x0004, V::Rational(vec![(4, 1), (53, 1), (0, 1)])),
    ];
    let bytes = |v: &V| -> (u16, u32, Vec<u8>) {
        match v {
            V::Ascii(s) => {
                let mut b = s.as_bytes().to_vec();
                b.push(0);
                (2, b.len() as u32, b)
            }
            V::Short(x) => (3, 1, x.to_le_bytes().to_vec()),
            V::Long(x) => (4, 1, x.to_le_bytes().to_vec()),
            V::Rational(r) => (5, r.len() as u32, r.iter().flat_map(|(n, d)| [n.to_le_bytes(), d.to_le_bytes()].concat()).collect()),
        }
    };
    let size = |ifd: &[(u16, V)]| -> usize {
        let data: usize = ifd.iter().map(|(_, v)| bytes(v).2.len()).filter(|&l| l > 4).map(|l| (l + 1) & !1).sum();
        2 + 12 * ifd.len() + 4 + data
    };
    let off0 = 8;
    let off_exif = off0 + size(&ifd0);
    let off_gps = off_exif + size(&exif);
    let mut out = b"II*\0".to_vec();
    out.extend_from_slice(&8u32.to_le_bytes());
    for (start, ifd) in [(off0, &ifd0), (off_exif, &exif), (off_gps, &gps)] {
        assert_eq!(out.len(), start);
        let mut data_at = start + 2 + 12 * ifd.len() + 4;
        let mut data = Vec::new();
        out.extend_from_slice(&(ifd.len() as u16).to_le_bytes());
        for (tag, v) in ifd.iter() {
            let (typ, count, mut b) = bytes(v);
            if *tag == 0x8769 {
                b = (off_exif as u32).to_le_bytes().to_vec();
            }
            if *tag == 0x8825 {
                b = (off_gps as u32).to_le_bytes().to_vec();
            }
            out.extend_from_slice(&tag.to_le_bytes());
            out.extend_from_slice(&typ.to_le_bytes());
            out.extend_from_slice(&count.to_le_bytes());
            if b.len() <= 4 {
                b.resize(4, 0);
                out.extend_from_slice(&b);
            } else {
                out.extend_from_slice(&(data_at as u32).to_le_bytes());
                if b.len() % 2 == 1 {
                    b.push(0);
                }
                data_at += b.len();
                data.extend_from_slice(&b);
            }
        }
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&data);
    }
    out
}

const XMP: &str = concat!(
    "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?><x:xmpmeta xmlns:x=\"adobe:ns:meta/\">",
    "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"><rdf:Description rdf:about=\"\" ",
    "xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" xmp:CreatorTool=\"TestCam 1.0\">",
    "<dc:creator><rdf:Seq><rdf:li>Jan Jansen</rdf:li></rdf:Seq></dc:creator></rdf:Description></rdf:RDF></x:xmpmeta><?xpacket end=\"w\"?>"
);

/// A non-square picture (so that a lost orientation would show) with a pattern in it.
fn pixels(w: u32, h: u32) -> Vec<u8> {
    (0..w * h).flat_map(|i| [(i % w * 255 / w) as u8, (i / w * 255 / h) as u8, ((i * 7) % 256) as u8]).collect()
}

fn segment(marker: u8, payload: &[u8]) -> Vec<u8> {
    let mut s = vec![0xFF, marker];
    s.extend_from_slice(&((payload.len() + 2) as u16).to_be_bytes());
    s.extend_from_slice(payload);
    s
}

fn jpeg_fixture() -> Vec<u8> {
    let (w, h) = (64, 40);
    let mut base = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut base, 90).encode(&pixels(w, h), w, h, image::ExtendedColorType::Rgb8).unwrap();
    assert_eq!(&base[..2], &[0xFF, 0xD8]);
    // after the JFIF header when there is one
    let at = if base[2..4] == [0xFF, 0xE0] { 4 + u16::from_be_bytes([base[4], base[5]]) as usize } else { 2 };
    let mut extra = Vec::new();
    let mut app1 = b"Exif\0\0".to_vec();
    app1.extend_from_slice(&exif_tiff(6));
    extra.extend(segment(0xE1, &app1));
    let mut xmp = b"http://ns.adobe.com/xap/1.0/\0".to_vec();
    xmp.extend_from_slice(XMP.as_bytes());
    extra.extend(segment(0xE1, &xmp));
    let mut app2 = b"ICC_PROFILE\0\x01\x01".to_vec();
    app2.extend_from_slice(&icc());
    extra.extend(segment(0xE2, &app2));
    let mut iim = vec![0x1C, 2, 80];
    iim.extend_from_slice(&(10u16).to_be_bytes());
    iim.extend_from_slice(b"Jan Jansen");
    let mut ps = b"Photoshop 3.0\08BIM\x04\x04\0\0".to_vec();
    ps.extend_from_slice(&(iim.len() as u32).to_be_bytes());
    ps.extend_from_slice(&iim);
    if iim.len() % 2 == 1 {
        ps.push(0);
    }
    extra.extend(segment(0xED, &ps));
    extra.extend(segment(0xFE, b"Made by Jan at home"));
    let mut out = base[..at].to_vec();
    out.extend_from_slice(&extra);
    out.extend_from_slice(&base[at..]);
    // data after the picture (a motion photo's video, say)
    out.extend_from_slice(b"TRAILING-SECRET-DATA");
    out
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

fn zlib(data: &[u8]) -> Vec<u8> {
    let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    e.write_all(data).unwrap();
    e.finish().unwrap()
}

fn png_fixture() -> Vec<u8> {
    use image::ImageEncoder;
    let (w, h) = (48, 30);
    let mut base = Vec::new();
    image::codecs::png::PngEncoder::new(&mut base).write_image(&pixels(w, h), w, h, image::ExtendedColorType::Rgb8).unwrap();
    let mut out = base[..8].to_vec();
    let mut i = 8;
    while i < base.len() {
        let len = u32::from_be_bytes(base[i..i + 4].try_into().unwrap()) as usize;
        let ty: [u8; 4] = base[i + 4..i + 8].try_into().unwrap();
        let chunk = &base[i..i + 12 + len];
        if &ty == b"IDAT" && !out.windows(4).any(|w| w == b"eXIf") {
            let mut iccp = b"Test RGB\0\0".to_vec();
            iccp.extend_from_slice(&zlib(&icc()));
            put_chunk(&mut out, b"iCCP", &iccp);
            put_chunk(&mut out, b"eXIf", &exif_tiff(3));
            put_chunk(&mut out, b"tEXt", b"Author\0Jan Jansen");
            let mut z = b"Comment\0\0".to_vec();
            z.extend_from_slice(&zlib(b"Secret note"));
            put_chunk(&mut out, b"zTXt", &z);
            let mut it = b"XML:com.adobe.xmp\0\0\0\0\0".to_vec();
            it.extend_from_slice(XMP.as_bytes());
            put_chunk(&mut out, b"iTXt", &it);
            put_chunk(&mut out, b"tIME", &[0x07, 0xE8, 6, 1, 12, 0, 0]);
            put_chunk(&mut out, b"prVW", b"private preview");
        }
        if &ty == b"IEND" {
            put_chunk(&mut out, b"tEXt", b"Software\0TestSoft");
        }
        out.extend_from_slice(chunk);
        i += 12 + len;
    }
    out
}

fn webp_fixture() -> Vec<u8> {
    let (w, h) = (40, 24);
    let rgba: Vec<u8> = pixels(w, h).chunks(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect();
    let mut base = Vec::new();
    image::codecs::webp::WebPEncoder::new_lossless(&mut base).encode(&rgba, w, h, image::ExtendedColorType::Rgba8).unwrap();
    assert_eq!(&base[12..16], b"VP8L");
    let chunk = |ty: &[u8; 4], d: &[u8]| {
        let mut c = ty.to_vec();
        c.extend_from_slice(&(d.len() as u32).to_le_bytes());
        c.extend_from_slice(d);
        if d.len() % 2 == 1 {
            c.push(0);
        }
        c
    };
    let mut vp8x = vec![0x20 | 0x10 | 0x08 | 0x04, 0, 0, 0];
    vp8x.extend_from_slice(&(w - 1).to_le_bytes()[..3]);
    vp8x.extend_from_slice(&(h - 1).to_le_bytes()[..3]);
    let mut body = b"WEBP".to_vec();
    body.extend(chunk(b"VP8X", &vp8x));
    body.extend(chunk(b"ICCP", &icc()));
    body.extend_from_slice(&base[12..]);
    body.extend(chunk(b"EXIF", &exif_tiff(8)));
    body.extend(chunk(b"XMP ", XMP.as_bytes()));
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(&body);
    out
}

/// A classic PDF from its objects (numbered from 1), with an xref table and a trailer that names `info` as its document info.
fn pdf_from(objects: &[Vec<u8>], info: u32) -> Vec<u8> {
    let mut out = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(o);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
    for o in &offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R /Info {info} 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1).as_bytes());
    out
}

fn stream_obj(dict: &str, data: &[u8]) -> Vec<u8> {
    let mut o = format!("<< {dict} /Length {} >>\nstream\n", data.len()).into_bytes();
    o.extend_from_slice(data);
    o.extend_from_slice(b"\nendstream");
    o
}

fn pdf_fixture() -> Vec<u8> {
    let objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R /Metadata 4 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Metadata 6 0 R >>".to_vec(),
        stream_obj("/Type /Metadata /Subtype /XML", XMP.as_bytes()),
        b"<< /Title (Geheim plan) /Author (Jan Jansen) /Creator (TestWriter) /Producer (TestPDF 1.0) /CreationDate (D:20240601123456+02'00') /Keywords <FEFF004B0045005900> >>".to_vec(),
        stream_obj("/Type /Metadata /Subtype /XML /Filter /FlateDecode", &zlib(XMP.as_bytes())),
    ];
    let mut pdf = pdf_from(&objects, 5);
    // an incremental update with newer document info: both revisions must go
    let prev = pdf.windows(9).rposition(|w| w == b"startxref").unwrap();
    let prev_xref: usize = String::from_utf8_lossy(&pdf[prev + 10..]).lines().next().unwrap().trim().parse().unwrap();
    let at = pdf.len();
    pdf.extend_from_slice(b"7 0 obj\n<< /Author (Piet Puk) /ModDate (D:20240701) >>\nendobj\n");
    let xref = pdf.len();
    pdf.extend_from_slice(format!("xref\n7 1\n{at:010} 00000 n \ntrailer\n<< /Size 8 /Root 1 0 R /Info 7 0 R /Prev {prev_xref} >>\nstartxref\n{xref}\n%%EOF\n").as_bytes());
    pdf
}

/// A PDF 1.5 whose document info sits in a compressed object stream, found through a cross-reference stream's dictionary.
fn pdf_objstm_fixture() -> Vec<u8> {
    let info = b"<< /Author (Jan Jansen) /Title (Geheim) /Producer (TestPDF) /Creator (Writer with a long name to compress) >>";
    let header = b"5 0 ";
    let mut objstm = header.to_vec();
    objstm.extend_from_slice(info);
    let packed = zlib(&objstm);
    let mut pdf = b"%PDF-1.5\n".to_vec();
    let objs: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [] /Count 0 >>".to_vec(),
        b"<< /Type /Font >>".to_vec(),
        stream_obj(&format!("/Type /ObjStm /N 1 /First {} /Filter /FlateDecode", header.len()), &packed),
    ];
    for (i, o) in objs.iter().enumerate() {
        pdf.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        pdf.extend_from_slice(o);
        pdf.extend_from_slice(b"\nendobj\n");
    }
    let xref = pdf.len();
    pdf.extend_from_slice(b"6 0 obj\n");
    pdf.extend_from_slice(&stream_obj("/Type /XRef /Size 7 /W [1 4 2] /Root 1 0 R /Info 5 0 R", &[0u8; 49]));
    pdf.extend_from_slice(format!("\nendobj\nstartxref\n{xref}\n%%EOF\n").as_bytes());
    pdf
}

fn docx_fixture() -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let parts: [(&str, &str); 6] = [
        ("[Content_Types].xml", r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/></Types>"#),
        ("_rels/.rels", r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"/>"#),
        ("word/document.xml", r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>Hallo</w:t></w:r></w:p></w:body></w:document>"#),
        ("docProps/core.xml", r#"<?xml version="1.0" encoding="UTF-8"?><cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><dc:title>Geheim</dc:title><dc:creator>Jan Jansen</dc:creator><cp:lastModifiedBy>Piet Puk</cp:lastModifiedBy><cp:revision>7</cp:revision><dcterms:created xsi:type="dcterms:W3CDTF">2024-06-01T10:00:00Z</dcterms:created></cp:coreProperties>"#),
        ("docProps/app.xml", r#"<?xml version="1.0" encoding="UTF-8"?><Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties"><Template>Normal.dotm</Template><Application>Microsoft Office Word</Application><Company>Jansen BV</Company></Properties>"#),
        ("docProps/custom.xml", r#"<?xml version="1.0" encoding="UTF-8"?><Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/custom-properties" xmlns:vt="http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes"><property fmtid="{D5CDD505-2E9C-101B-9397-08002B2CF9AE}" pid="2" name="Klant"><vt:lpwstr>Gemeente X</vt:lpwstr></property></Properties>"#),
    ];
    for (name, text) in parts {
        zip.start_file(name, opts).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// Forty frames of MPEG-1 Layer III, 128 kbit/s, 44.1 kHz (silence as far as lofty cares: it reads the headers).
fn mp3_frames() -> Vec<u8> {
    let mut out = Vec::new();
    for _ in 0..40 {
        let mut f = vec![0u8; 417];
        f[..4].copy_from_slice(&[0xFF, 0xFB, 0x90, 0x64]);
        out.extend_from_slice(&f);
    }
    out
}

fn temp_dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("rf-meta-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn keys(r: &Report, s: Section) -> Vec<String> {
    r.items(s).iter().map(|i| i.key.clone()).collect()
}

fn decoded(d: &[u8]) -> (image::DynamicImage, image::metadata::Orientation, Option<Vec<u8>>) {
    use image::ImageDecoder;
    let mut dec = image::ImageReader::new(std::io::Cursor::new(d.to_vec())).with_guessed_format().unwrap().into_decoder().unwrap();
    let o = dec.orientation().unwrap();
    let icc = dec.icc_profile().unwrap();
    let mut img = image::DynamicImage::from_decoder(dec).unwrap();
    img.apply_orientation(o);
    (img, o, icc)
}

// ---------- tests ----------

#[test]
fn kinds_come_from_the_bytes_and_the_name_only_where_the_bytes_do_not_tell() {
    assert_eq!(kind_of(Path::new("a.txt"), &[0xFF, 0xD8, 0xFF, 0xE0]), Kind::Jpeg);
    assert_eq!(kind_of(Path::new("a.jpg"), b"\x89PNG\r\n\x1a\n"), Kind::Png);
    assert_eq!(kind_of(Path::new("a.docx"), b"PK\x03\x04"), Kind::Ooxml);
    assert_eq!(kind_of(Path::new("a.zip"), b"PK\x03\x04"), Kind::Other);
    assert_eq!(kind_of(Path::new("a.pdf"), b"%PDF-1.7"), Kind::Pdf);
    assert_eq!(kind_of(Path::new("a.heic"), b"\0\0\0\x18ftypheic"), Kind::Heif);
    assert_eq!(kind_of(Path::new("a.mp3"), b"ID3\x04"), Kind::Audio);
    assert_eq!(kind_of(Path::new("a.exe"), b"MZ"), Kind::Other);
    assert!(!Kind::Heif.can_clean() && Kind::Pdf.can_clean());
}

#[test]
fn the_minimal_exif_holds_the_orientation_and_nothing_else() {
    let m = exif::minimal(6);
    assert_eq!(m.len(), 26);
    let e = exif::parse(&m).unwrap();
    assert_eq!(e.orientation, Some(6));
    assert_eq!(e.main.len(), 1);
    assert!(e.gps.is_empty());
}

#[test]
fn a_jpeg_loses_its_metadata_and_keeps_its_colour_profile_orientation_and_pixels() {
    let src = jpeg_fixture();
    let before = read_bytes(Path::new("a.jpg"), &src);
    assert_eq!(before.kind, Some(Kind::Jpeg));
    // found: the GPS position (sensitive), camera and person, XMP, IPTC, the comment, the data after the picture
    let gps = before.items(Section::Gps);
    let pos = gps.iter().find(|i| i.key == "GPS konumu").expect("a GPS position");
    assert!(pos.sensitive && pos.value.starts_with("52.37") && pos.value.contains("4.88"), "{}", pos.value);
    let exif = before.items(Section::Exif);
    assert!(exif.iter().any(|i| i.key == "Make" && i.value == "TestMaker"));
    assert!(exif.iter().any(|i| i.key == "BodySerialNumber" && i.sensitive));
    assert!(exif.iter().any(|i| i.key == "Artist" && i.value == "Jan Jansen" && i.sensitive));
    assert!(before.items(Section::Xmp).iter().any(|i| i.key == "dc:creator" && i.value == "Jan Jansen" && i.sensitive));
    assert!(before.items(Section::Iptc).iter().any(|i| i.key == "By-line" && i.value == "Jan Jansen"));
    assert!(before.items(Section::Comments).iter().any(|i| i.value.contains("Made by Jan")));
    assert!(before.items(Section::Other).iter().any(|i| i.key == "Resimden sonraki veri"));
    assert_eq!(keys(&before, Section::Kept), ["Yön", "Renk profili"]);
    assert!(before.items(Section::Kept).iter().any(|i| i.value.contains("Test RGB")));
    assert!(before.removable() && before.any_sensitive());

    let out = clean_bytes(Kind::Jpeg, &src).unwrap();
    let after = read_bytes(Path::new("a.jpg"), &out);
    assert!(after.found().is_empty(), "left: {:?}", after.sections);
    assert_eq!(after.items(Section::Kept), before.items(Section::Kept));
    for secret in [&b"Jan Jansen"[..], b"SN-123456789", b"TestMaker", b"TRAILING", b"Made by Jan", b"TestCam"] {
        assert!(!out.windows(secret.len()).any(|w| w == secret), "{} still in the file", String::from_utf8_lossy(secret));
    }
    verify_bytes(Kind::Jpeg, &src, &out).unwrap();
    // it looks the same: the same pixels after the same turn, the same colour profile
    let (a, oa, icc_a) = decoded(&src);
    let (b, ob, icc_b) = decoded(&out);
    assert_eq!(oa, image::metadata::Orientation::Rotate90);
    assert_eq!(oa, ob);
    assert_eq!(icc_a, icc_b);
    assert_eq!(icc_b.as_deref(), Some(&icc()[..]));
    assert_eq!((a.width(), a.height()), (40, 64), "turned upright");
    assert_eq!(a.to_rgb8().into_raw(), b.to_rgb8().into_raw());
    assert!(out.len() < src.len());
}

#[test]
fn a_jpeg_without_a_turn_keeps_no_exif_at_all() {
    let mut src = jpeg_fixture();
    // the orientation entry of the fixture's (little-endian) EXIF: tag 0x0112, SHORT, count 1, value 6
    let tag = [0x12u8, 0x01, 3, 0, 1, 0, 0, 0, 6, 0];
    let at = src.windows(tag.len()).position(|w| w == tag).unwrap();
    src[at + 8] = 1;
    let out = clean_bytes(Kind::Jpeg, &src).unwrap();
    assert!(!out.windows(6).any(|w| w == b"Exif\0\0"));
    assert!(read_bytes(Path::new("a.jpg"), &out).items(Section::Kept).iter().all(|i| i.key != "Yön"));
    verify_bytes(Kind::Jpeg, &src, &out).unwrap();
}

#[test]
fn a_png_loses_its_text_xmp_and_exif_and_keeps_its_profile_and_turn() {
    let src = png_fixture();
    let before = read_bytes(Path::new("a.png"), &src);
    assert!(before.items(Section::Comments).iter().any(|i| i.key == "Author" && i.value == "Jan Jansen" && i.sensitive));
    assert!(before.items(Section::Comments).iter().any(|i| i.key == "Comment" && i.value == "Secret note"));
    assert!(before.items(Section::Comments).iter().any(|i| i.key == "tIME" && i.value.starts_with("2024-06-01")));
    assert!(before.items(Section::Xmp).iter().any(|i| i.key == "dc:creator"));
    assert!(!before.items(Section::Gps).is_empty());
    assert!(before.items(Section::Other).iter().any(|i| i.key == "prVW"));
    assert_eq!(keys(&before, Section::Kept), ["Renk profili", "Yön"]);

    let out = clean_bytes(Kind::Png, &src).unwrap();
    let after = read_bytes(Path::new("a.png"), &out);
    assert!(after.found().is_empty(), "left: {:?}", after.sections);
    assert_eq!(after.items(Section::Kept), before.items(Section::Kept));
    for secret in [&b"Jan Jansen"[..], b"TestSoft", b"tEXt", b"zTXt", b"iTXt", b"tIME", b"prVW"] {
        assert!(!out.windows(secret.len()).any(|w| w == secret), "{} still in the file", String::from_utf8_lossy(secret));
    }
    verify_bytes(Kind::Png, &src, &out).unwrap();
    let (a, oa, icc_a) = decoded(&src);
    let (b, ob, icc_b) = decoded(&out);
    assert_eq!(oa, ob);
    assert_eq!(icc_a, icc_b);
    assert_eq!(a.to_rgb8().into_raw(), b.to_rgb8().into_raw());
}

#[test]
fn a_webp_loses_exif_and_xmp_and_keeps_its_profile_and_turn() {
    let src = webp_fixture();
    let before = read_bytes(Path::new("a.webp"), &src);
    assert!(!before.items(Section::Gps).is_empty() && !before.items(Section::Xmp).is_empty());
    let out = clean_bytes(Kind::Webp, &src).unwrap();
    let after = read_bytes(Path::new("a.webp"), &out);
    assert!(after.found().is_empty(), "left: {:?}", after.sections);
    assert_eq!(after.items(Section::Kept), before.items(Section::Kept));
    assert!(!out.windows(10).any(|w| w == b"Jan Jansen"));
    assert_eq!(u32::from_le_bytes(out[4..8].try_into().unwrap()) as usize, out.len() - 8);
    verify_bytes(Kind::Webp, &src, &out).unwrap();
    let (a, _, _) = decoded(&src);
    let (b, _, _) = decoded(&out);
    assert_eq!(a.to_rgba8().into_raw(), b.to_rgba8().into_raw());
}

#[test]
fn a_pdf_is_cleaned_in_place_in_every_revision() {
    let src = pdf_fixture();
    let before = read_bytes(Path::new("a.pdf"), &src);
    let doc = before.items(Section::Document);
    // the newest revision's info is shown; the older one is noted
    assert!(doc.iter().any(|i| i.key == "Author" && i.value == "Piet Puk" && i.sensitive), "{doc:?}");
    assert!(before.notes.contains(&Note::OlderRevisions));
    assert!(before.items(Section::Xmp).iter().any(|i| i.key == "dc:creator"));
    assert!(before.notes.contains(&Note::MoreXmp(1)));

    let out = clean_bytes(Kind::Pdf, &src).unwrap();
    assert_eq!(out.len(), src.len());
    pdf::verify(&src, &out).unwrap();
    let after = read_bytes(Path::new("a.pdf"), &out);
    assert!(after.found().is_empty(), "left: {:?}", after.sections);
    assert!(!after.notes.contains(&Note::OlderRevisions));
    for secret in [&b"Jan Jansen"[..], b"Piet Puk", b"Geheim", b"TestPDF", b"D:2024"] {
        assert!(!out.windows(secret.len()).any(|w| w == secret), "{} still in the file", String::from_utf8_lossy(secret));
    }
    // the compressed metadata stream's filter went with its data
    assert!(!out.windows(11).any(|w| w == b"FlateDecode"));
}

#[test]
fn document_info_in_an_object_stream_is_blanked_and_compressed_to_its_old_length() {
    let src = pdf_objstm_fixture();
    let before = read_bytes(Path::new("a.pdf"), &src);
    assert!(before.items(Section::Document).iter().any(|i| i.key == "Author" && i.value == "Jan Jansen"), "{before:?}");
    let out = clean_bytes(Kind::Pdf, &src).unwrap();
    assert_eq!(out.len(), src.len());
    pdf::verify(&src, &out).unwrap();
    let after = read_bytes(Path::new("a.pdf"), &out);
    assert!(after.found().is_empty(), "left: {:?}", after.sections);
}

#[test]
fn an_encrypted_pdf_is_shown_as_such_and_not_cleaned() {
    let mut src = pdf_fixture();
    let t = src.windows(7).rposition(|w| w == b"trailer").unwrap();
    let dict = src[t..].windows(2).position(|w| w == b"<<").unwrap() + t + 2;
    src.splice(dict..dict, b" /Encrypt 9 0 R".iter().copied());
    let r = read_bytes(Path::new("a.pdf"), &src);
    assert!(r.notes.contains(&Note::Encrypted));
    assert!(!r.removable());
    assert!(clean_bytes(Kind::Pdf, &src).is_err());
}

#[test]
fn an_office_document_loses_its_properties_and_keeps_every_part() {
    let src = docx_fixture();
    let before = read_bytes(Path::new("a.docx"), &src);
    let doc = before.items(Section::Document);
    assert!(doc.iter().any(|i| i.key == "creator" && i.value == "Jan Jansen" && i.sensitive), "{doc:?}");
    assert!(doc.iter().any(|i| i.key == "lastModifiedBy" && i.value == "Piet Puk" && i.sensitive));
    assert!(doc.iter().any(|i| i.key == "Company" && i.value == "Jansen BV" && i.sensitive));
    assert!(doc.iter().any(|i| i.key == "Template" && i.value == "Normal.dotm"));
    assert!(before.items(Section::Custom).iter().any(|i| i.key == "Klant"));

    let out = clean_bytes(Kind::Ooxml, &src).unwrap();
    office::verify(&src, &out).unwrap();
    let after = read_bytes(Path::new("a.docx"), &out);
    assert!(after.found().is_empty(), "left: {:?}", after.sections);
    // the document itself is untouched
    let body = |d: &[u8]| {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(d.to_vec())).unwrap();
        let mut s = String::new();
        std::io::Read::read_to_string(&mut z.by_name("word/document.xml").unwrap(), &mut s).unwrap();
        s
    };
    assert_eq!(body(&src), body(&out));
}

#[test]
fn an_mp3_copy_loses_its_tags_and_keeps_its_length() {
    use lofty::config::WriteOptions;
    use lofty::tag::{Accessor, Tag, TagExt, TagType};
    let dir = temp_dir("mp3");
    let src = dir.join("song.mp3");
    std::fs::write(&src, mp3_frames()).unwrap();
    let mut tag = Tag::new(TagType::Id3v2);
    tag.set_title("Geheim liedje".into());
    tag.set_artist("Jan Jansen".into());
    tag.set_comment("Opgenomen thuis".into());
    tag.save_to_path(&src, WriteOptions::default()).unwrap();
    let before = read_path(&src).unwrap();
    assert!(before.items(Section::Tags).iter().any(|i| i.value == "Jan Jansen"), "{before:?}");
    assert!(before.items(Section::Tags).iter().any(|i| i.key == "Comment" && i.sensitive));

    let dest = dir.join("song.clean.mp3");
    let done = clean_copy(&src, &dest).unwrap().expect("something removed");
    assert!(done.removed.contains(&Section::Tags));
    let after = read_path(&dest).unwrap();
    assert!(after.found().is_empty(), "left: {:?}", after.sections);
    let bytes = std::fs::read(&dest).unwrap();
    assert!(!bytes.windows(10).any(|w| w == b"Jan Jansen") && !bytes.starts_with(b"ID3"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn clean_copy_writes_a_new_file_only_and_says_when_there_is_nothing() {
    let dir = temp_dir("copy");
    let src = dir.join("photo.jpg");
    std::fs::write(&src, jpeg_fixture()).unwrap();
    // never over an existing file
    let taken = dir.join("taken.jpg");
    std::fs::write(&taken, b"keep me").unwrap();
    assert!(clean_copy(&src, &taken).is_err());
    assert_eq!(std::fs::read(&taken).unwrap(), b"keep me");
    let dest = dir.join("clean.jpg");
    let done = clean_copy(&src, &dest).unwrap().unwrap();
    assert!(done.removed.contains(&Section::Gps) && done.removed.contains(&Section::Xmp));
    assert_eq!(done.kept.len(), 2);
    // the original is untouched
    assert_eq!(std::fs::read(&src).unwrap(), jpeg_fixture());
    // a clean file has nothing more to take out: no copy is written
    let again = dir.join("again.jpg");
    assert!(clean_copy(&dest, &again).unwrap().is_none());
    assert!(!again.exists());
    // a kind that cannot be cleaned is an error, with no file left behind
    let txt = dir.join("a.txt");
    std::fs::write(&txt, b"hello").unwrap();
    assert!(clean_copy(&txt, &dir.join("b.txt")).is_err());
    assert!(!dir.join("b.txt").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_damaged_file_is_said_to_be_unreadable_and_not_cleaned() {
    let mut src = jpeg_fixture();
    src.truncate(200);
    let dir = temp_dir("damaged");
    let p = dir.join("broken.jpg");
    std::fs::write(&p, &src).unwrap();
    let r = read_path(&p).unwrap();
    assert!(r.notes.iter().any(|n| matches!(n, Note::Unreadable(_))));
    assert!(clean_copy(&p, &dir.join("out.jpg")).is_err());
    assert!(!dir.join("out.jpg").exists());
    let _ = std::fs::remove_dir_all(dir);
}

/// The files made by hand for the manual check (a folder named in RF_META_FIXTURES): each one read, cleaned into a copy in a
/// "cleaned" folder beside them and read again. Run with `--ignored --nocapture`.
#[test]
#[ignore]
fn fixtures_from_a_folder() {
    let Some(dir) = std::env::var_os("RF_META_FIXTURES") else { return };
    let out_dir = Path::new(&dir).join("cleaned");
    let _ = std::fs::create_dir_all(&out_dir);
    let mut entries: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
    entries.sort();
    for p in entries {
        let r = read_path(&p).unwrap();
        let count: usize = r.sections.iter().filter(|(s, _)| *s != Section::Kept).map(|(_, i)| i.len()).sum();
        println!("== {} ({:?}): {} items, sensitive: {}, notes: {:?}", p.display(), r.kind, count, r.any_sensitive(), r.notes);
        for (s, items) in &r.sections {
            for i in items {
                println!("   {s:?} | {} = {}{}", i.key, i.value, if i.sensitive { "  [!]" } else { "" });
            }
        }
        let dest = out_dir.join(p.file_name().unwrap());
        let _ = std::fs::remove_file(&dest);
        match clean_copy(&p, &dest) {
            Ok(Some(c)) => {
                let after = read_path(&dest).unwrap();
                println!("   -> cleaned: removed {:?}, kept {:?}; left after: {:?}", c.removed, c.kept.iter().map(|i| &i.value).collect::<Vec<_>>(), after.found());
                assert!(after.found().is_empty());
            }
            Ok(None) => println!("   -> nothing to clean"),
            Err(e) => println!("   -> not cleaned: {e:#}"),
        }
    }
}

/// The release build aborts on a panic, and the Metadata page reads whatever file the user points at: cut-off and garbled copies of
/// every fixture are read and cleaned, and none of them may panic (an error or an "unreadable" note is fine).
#[test]
fn damaged_and_garbled_files_never_panic() {
    let fixtures: Vec<(&str, Vec<u8>)> = vec![
        ("a.jpg", jpeg_fixture()),
        ("a.png", png_fixture()),
        ("a.webp", webp_fixture()),
        ("a.pdf", pdf_fixture()),
        ("b.pdf", pdf_objstm_fixture()),
        ("a.docx", docx_fixture()),
        ("a.tif", exif_tiff(6)),
    ];
    let mut seed: u64 = 0x2545_F491_4F6C_DD1D;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut tries = 0;
    for (name, data) in &fixtures {
        let name = Path::new(name);
        let kind = kind_of(name, data);
        let mut variants: Vec<Vec<u8>> = Vec::new();
        // cut off at many places
        let step = (data.len() / 97).max(1);
        for cut in (0..data.len()).step_by(step) {
            variants.push(data[..cut].to_vec());
        }
        // a few bytes changed, many times over
        // (RF_META_FUZZ_ROUNDS raises the count for a longer run by hand)
        let rounds: usize = std::env::var("RF_META_FUZZ_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(400);
        for _ in 0..rounds {
            let mut d = data.clone();
            for _ in 0..1 + next() % 4 {
                let at = (next() as usize) % d.len();
                d[at] = match next() % 4 {
                    0 => 0,
                    1 => 0xFF,
                    _ => next() as u8,
                };
            }
            variants.push(d);
        }
        for d in &variants {
            let r = read_bytes(name, d);
            let _ = r.found();
            if kind.can_clean() && kind != Kind::Audio {
                if let Ok(out) = clean_bytes(kind, d) {
                    let _ = read_bytes(name, &out);
                }
            }
            tries += 1;
        }
    }
    assert!(tries > 2000);
}

/// The app writes the cleaned copy under a temporary name beside the original (`rf_win::meta`): the copy is checked as what the
/// original is, whatever its name says (a Word file's copy was refused as "another kind of file" when its name ended in .tmp).
#[test]
fn a_copy_under_a_temporary_name_is_checked_as_what_the_original_is() {
    use lofty::config::WriteOptions;
    use lofty::tag::{Accessor, Tag, TagExt, TagType};
    let dir = temp_dir("tmpname");
    let mp3 = dir.join("song.mp3");
    std::fs::write(&mp3, mp3_frames()).unwrap();
    let mut tag = Tag::new(TagType::Id3v2);
    tag.set_artist("Jan Jansen".into());
    tag.save_to_path(&mp3, WriteOptions::default()).unwrap();
    let files: Vec<(&str, Vec<u8>)> = vec![("offerte.docx", docx_fixture()), ("photo.jpg", jpeg_fixture()), ("doc.pdf", pdf_fixture())];
    let mut sources = vec![mp3];
    for (name, data) in files {
        let p = dir.join(name);
        std::fs::write(&p, data).unwrap();
        sources.push(p);
    }
    for src in sources {
        let name = src.file_name().unwrap().to_string_lossy().into_owned();
        let dest = dir.join(format!("{name}.rf-meta-1-0.tmp"));
        let done = clean_copy(&src, &dest).unwrap_or_else(|e| panic!("{name}: {e:#}")).expect("something removed");
        assert!(!done.removed.is_empty(), "{name}");
        assert!(read_path_as(&dest, &src).unwrap().found().is_empty(), "{name}");
    }
    let _ = std::fs::remove_dir_all(dir);
}
