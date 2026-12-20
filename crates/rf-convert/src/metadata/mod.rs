//! What a file says about itself inside it: EXIF with the GPS position, XMP, IPTC, PNG text, a PDF's document info, an Office
//! document's properties, audio tags. Read for the Properties window's Metadata page, and taken out of a COPY.
//!
//! * Reading is bounded: a JPEG is read up to its picture data, a PNG and a WebP chunk by chunk (the picture data is skipped), an
//!   Office document through its ZIP directory, a PDF whole only up to [`PDF_READ_MAX`]. It is still disk work: call it off the
//!   interface thread.
//! * Removing never touches the file: [`clean_copy`] writes the cleaned file to a new path, reads it back and checks it (the
//!   metadata gone, the file still whole, a picture still decodes, its colour profile and orientation the same). Putting it in the
//!   original's place, and the original in the Recycle Bin, is the platform's (`rf_win::meta`).
//! * A picture must look the same afterwards: its colour profile (ICC) stays, and so does its orientation, as a minimal EXIF that
//!   holds that one tag and nothing else.
//!
//! The labels this module writes for things that are not a format's own tag names ("Colour profile", "GPS position") are the
//! app's Turkish source texts, translated where they are drawn (`i18n::td`), as rf-win's messages are. Tag names (EXIF's "Make",
//! XMP's "dc:creator") are shown as the formats name them.

mod audio;
mod exif;
mod heif;
mod jpeg;
mod office;
mod pdf;
mod png;
mod webp;
mod xmp;

#[cfg(test)]
mod tests;

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// A PDF bigger than this is not read for its metadata (its document info sits wherever its last writer put it).
pub const PDF_READ_MAX: u64 = 256 << 20;
/// The largest file [`clean_copy`] reads into memory to clean.
pub const CLEAN_MAX: u64 = 1 << 30;

/// The kind of file, as far as its metadata goes: from its first bytes, the name only where the bytes do not tell (ZIP, audio).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Jpeg,
    Png,
    Webp,
    /// TIFF and the camera RAW files built on it (DNG, NEF, CR2, ARW...): read, not cleaned.
    Tiff,
    /// HEIC / HEIF / AVIF: read, not cleaned.
    Heif,
    Pdf,
    /// Word, Excel, PowerPoint (docx, xlsx, pptx and their macro / template forms).
    Ooxml,
    /// OpenDocument (odt, ods, odp, odg).
    Odf,
    /// MP3, FLAC, M4A, Ogg, Opus, WAV, AIFF...: through lofty.
    Audio,
    /// MP4 / MOV: the tags lofty reads are shown, nothing is cleaned.
    Video,
    Other,
}

impl Kind {
    /// Whether [`clean_copy`] can take the metadata out of this kind of file.
    pub fn can_clean(self) -> bool {
        matches!(self, Kind::Jpeg | Kind::Png | Kind::Webp | Kind::Pdf | Kind::Ooxml | Kind::Odf | Kind::Audio)
    }

    /// The format's short name, shown as it is ("JPEG", "PDF").
    pub fn label(self) -> &'static str {
        match self {
            Kind::Jpeg => "JPEG",
            Kind::Png => "PNG",
            Kind::Webp => "WebP",
            Kind::Tiff => "TIFF",
            Kind::Heif => "HEIF",
            Kind::Pdf => "PDF",
            Kind::Ooxml => "Office Open XML",
            Kind::Odf => "OpenDocument",
            Kind::Audio => "Audio",
            Kind::Video => "Video",
            Kind::Other => "",
        }
    }
}

/// A part of the metadata, shown as one card.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Section {
    Exif,
    Gps,
    Xmp,
    Iptc,
    /// JPEG comments, PNG text chunks.
    Comments,
    /// A PDF's document info, an Office document's core and app properties, an OpenDocument's meta.xml.
    Document,
    /// An Office document's custom properties.
    Custom,
    /// Audio tags (ID3, Vorbis comments, MP4 atoms...).
    Tags,
    /// Thumbnails, extra pictures after a JPEG, Photoshop data, private chunks: removed, but not metadata a person reads.
    Other,
    /// What is kept on purpose: the colour profile, the orientation.
    Kept,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub key: String,
    pub value: String,
    /// Tells something about a person or a place: a GPS position, a name, a device's serial number, where it came from.
    pub sensitive: bool,
}

impl Item {
    pub(crate) fn new(key: impl Into<String>, value: impl Into<String>, sensitive: bool) -> Self {
        Item { key: key.into(), value: value.into(), sensitive }
    }
}

/// Something the reader wants said beside the items.
#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    /// The file is bigger than what is read for its metadata: only part of it was looked at.
    PartlyRead,
    /// An encrypted PDF: its info cannot be cleaned.
    Encrypted,
    /// The file could not be read as what it says it is (the reason, as the parser gave it).
    Unreadable(String),
    /// Older versions of a PDF's document info are in the file too (they are cleaned as well).
    OlderRevisions,
    /// Comments or tracked changes with names in them are part of an Office document's content: they stay.
    AuthorsInContent,
    /// A PDF's own pictures or pages carry XMP of their own (counted); they are cleaned too.
    MoreXmp(usize),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub kind: Option<Kind>,
    pub sections: Vec<(Section, Vec<Item>)>,
    pub notes: Vec<Note>,
}

impl Report {
    pub(crate) fn push(&mut self, section: Section, item: Item) {
        match self.sections.iter_mut().find(|(s, _)| *s == section) {
            Some((_, items)) => items.push(item),
            None => self.sections.push((section, vec![item])),
        }
    }

    pub(crate) fn extend(&mut self, section: Section, items: Vec<Item>) {
        for i in items {
            self.push(section, i);
        }
    }

    /// The items of one section (empty when it has none).
    pub fn items(&self, section: Section) -> &[Item] {
        self.sections.iter().find(|(s, _)| *s == section).map_or(&[], |(_, i)| i.as_slice())
    }

    /// Whether there is anything [`clean_copy`] would take out (all but [`Section::Kept`]), in a kind of file it can clean.
    pub fn removable(&self) -> bool {
        self.kind.is_some_and(Kind::can_clean) && !self.notes.contains(&Note::Encrypted) && self.sections.iter().any(|(s, i)| *s != Section::Kept && !i.is_empty())
    }

    /// The sections there is something in, but for [`Section::Kept`].
    pub fn found(&self) -> Vec<Section> {
        self.sections.iter().filter(|(s, i)| *s != Section::Kept && !i.is_empty()).map(|(s, _)| *s).collect()
    }

    /// Whether any item is a sensitive one.
    pub fn any_sensitive(&self) -> bool {
        self.sections.iter().any(|(s, i)| *s != Section::Kept && i.iter().any(|i| i.sensitive))
    }

    fn sort(&mut self) {
        let order = |s: &Section| match s {
            Section::Gps => 0,
            Section::Document => 1,
            Section::Exif => 2,
            Section::Tags => 3,
            Section::Custom => 4,
            Section::Iptc => 5,
            Section::Xmp => 6,
            Section::Comments => 7,
            Section::Other => 8,
            Section::Kept => 9,
        };
        self.sections.retain(|(_, i)| !i.is_empty());
        self.sections.sort_by_key(|(s, _)| order(s));
    }
}

/// What [`clean_copy`] did.
#[derive(Clone, Debug, PartialEq)]
pub struct Cleaned {
    pub kind: Kind,
    /// The sections that were in the file and are not in the copy.
    pub removed: Vec<Section>,
    /// What was kept on purpose ([`Section::Kept`]'s items: the colour profile, the orientation).
    pub kept: Vec<Item>,
}

/// The extension, lower case.
fn ext_of(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

fn is_audio_ext(ext: &str) -> bool {
    matches!(ext, "mp3" | "flac" | "m4a" | "m4b" | "aac" | "ogg" | "oga" | "opus" | "wav" | "aif" | "aiff" | "aifc" | "wv" | "ape" | "mpc" | "spx" | "dsf")
}

fn is_video_ext(ext: &str) -> bool {
    matches!(ext, "mp4" | "m4v" | "mov" | "3gp")
}

/// Whether a file of this name is of a kind whose embedded metadata can be taken out, from the name alone (for a menu, which must
/// not read the disk). The file's own bytes decide later; this only says whether offering it makes sense.
pub fn cleanable_name(name: &Path) -> bool {
    let ext = ext_of(name);
    matches!(
        ext.as_str(),
        "jpg" | "jpeg" | "jpe" | "jfif" | "png" | "webp" | "pdf"
            | "docx" | "docm" | "dotx" | "dotm" | "xlsx" | "xlsm" | "xltx" | "xltm" | "pptx" | "pptm" | "potx" | "potm" | "ppsx" | "ppsm"
            | "odt" | "ods" | "odp" | "odg" | "ott" | "ots" | "otp" | "otg"
    ) || is_audio_ext(&ext)
}

/// The kind of a file from its first bytes (`head`, 32 are enough) and its name.
pub fn kind_of(name: &Path, head: &[u8]) -> Kind {
    let ext = ext_of(name);
    if head.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Kind::Jpeg;
    }
    if head.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Kind::Png;
    }
    if head.len() >= 12 && &head[..4] == b"RIFF" && &head[8..12] == b"WEBP" {
        return Kind::Webp;
    }
    if head.starts_with(b"II*\0") || head.starts_with(b"MM\0*") {
        return Kind::Tiff;
    }
    if head.len() >= 12 && &head[4..8] == b"ftyp" {
        let brand = &head[8..12];
        if [&b"heic"[..], b"heix", b"heim", b"heis", b"hevc", b"hevx", b"mif1", b"msf1", b"avif", b"avis"].contains(&brand) && !is_video_ext(&ext) {
            return Kind::Heif;
        }
        if is_audio_ext(&ext) {
            return Kind::Audio;
        }
        return Kind::Video;
    }
    if head.windows(5).any(|w| w == b"%PDF-") {
        return Kind::Pdf;
    }
    if head.starts_with(b"PK\x03\x04") {
        return match ext.as_str() {
            "docx" | "docm" | "dotx" | "dotm" | "xlsx" | "xlsm" | "xltx" | "xltm" | "pptx" | "pptm" | "potx" | "potm" | "ppsx" | "ppsm" => Kind::Ooxml,
            "odt" | "ods" | "odp" | "odg" | "ott" | "ots" | "otp" | "otg" => Kind::Odf,
            _ => Kind::Other,
        };
    }
    if is_audio_ext(&ext) {
        return Kind::Audio;
    }
    if is_video_ext(&ext) {
        return Kind::Video;
    }
    Kind::Other
}

/// The kind of the file at `path` (reads its first bytes).
pub fn kind_of_path(path: &Path) -> std::io::Result<Kind> {
    let mut f = std::fs::File::open(path)?;
    let mut head = [0u8; 1024];
    let n = read_up_to(&mut f, &mut head)?;
    Ok(kind_of(path, &head[..n]))
}

fn read_up_to(r: &mut impl Read, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match r.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(n)
}

/// Reads at most `max` bytes from the start of `r`.
fn read_prefix(r: &mut (impl Read + Seek), max: u64) -> std::io::Result<Vec<u8>> {
    r.seek(SeekFrom::Start(0))?;
    let mut out = Vec::new();
    r.take(max).read_to_end(&mut out)?;
    Ok(out)
}

/// The metadata of the file at `path`. Errors are for a file that cannot be opened; a file that is not what its bytes said comes
/// back with a [`Note::Unreadable`].
pub fn read_path(path: &Path) -> std::io::Result<Report> {
    read_path_as(path, path)
}

/// [`read_path`] with the kind told by `name` where the bytes do not tell (ZIP documents): a cleaned copy has a temporary name.
fn read_path_as(path: &Path, name: &Path) -> std::io::Result<Report> {
    let mut f = std::fs::File::open(path)?;
    let len = f.metadata()?.len();
    let mut head = [0u8; 1024];
    let n = read_up_to(&mut f, &mut head)?;
    let kind = kind_of(name, &head[..n]);
    let mut report = Report { kind: Some(kind), ..Default::default() };
    let res: anyhow::Result<()> = (|| {
        match kind {
            Kind::Jpeg => jpeg::read(&mut f, len, &mut report)?,
            Kind::Png => png::read(&mut f, &mut report)?,
            Kind::Webp => webp::read(&mut f, &mut report)?,
            Kind::Tiff => {
                const MAX: u64 = 64 << 20;
                let data = read_prefix(&mut f, MAX)?;
                if len > MAX {
                    report.notes.push(Note::PartlyRead);
                }
                exif::report(&data, &mut report, false);
            }
            Kind::Heif => heif::read(&mut f, len, &mut report)?,
            Kind::Pdf => {
                if len > PDF_READ_MAX {
                    report.notes.push(Note::PartlyRead);
                } else {
                    let data = read_prefix(&mut f, PDF_READ_MAX)?;
                    pdf::report(&data, &mut report)?;
                }
            }
            Kind::Ooxml => office::read_ooxml(f.try_clone()?, &mut report)?,
            Kind::Odf => office::read_odf(f.try_clone()?, &mut report)?,
            Kind::Audio | Kind::Video => audio::read(path, &mut report)?,
            Kind::Other => {}
        }
        Ok(())
    })();
    if let Err(e) = res {
        report.notes.push(Note::Unreadable(format!("{e:#}")));
    }
    report.sort();
    Ok(report)
}

/// The metadata of a file held in memory (`name` gives its kind where the bytes do not). For tests and for checking a cleaned copy.
pub fn read_bytes(name: &Path, data: &[u8]) -> Report {
    let kind = kind_of(name, &data[..data.len().min(1024)]);
    let mut report = Report { kind: Some(kind), ..Default::default() };
    let res: anyhow::Result<()> = (|| {
        let mut cur = std::io::Cursor::new(data);
        match kind {
            Kind::Jpeg => jpeg::read(&mut cur, data.len() as u64, &mut report)?,
            Kind::Png => png::read(&mut cur, &mut report)?,
            Kind::Webp => webp::read(&mut cur, &mut report)?,
            Kind::Tiff => exif::report(data, &mut report, false),
            Kind::Heif => heif::read(&mut cur, data.len() as u64, &mut report)?,
            Kind::Pdf => pdf::report(data, &mut report)?,
            Kind::Ooxml => office::read_ooxml(cur, &mut report)?,
            Kind::Odf => office::read_odf(cur, &mut report)?,
            // (lofty reads files; audio is read through `read_path`)
            Kind::Audio | Kind::Video | Kind::Other => {}
        }
        Ok(())
    })();
    if let Err(e) = res {
        report.notes.push(Note::Unreadable(format!("{e:#}")));
    }
    report.sort();
    report
}

/// The cleaned bytes of a file held in memory (the same bytes when there was nothing to take out). Audio is cleaned
/// through files (see [`clean_copy`]).
pub fn clean_bytes(kind: Kind, data: &[u8]) -> anyhow::Result<Vec<u8>> {
    match kind {
        Kind::Jpeg => jpeg::clean(data),
        Kind::Png => png::clean(data),
        Kind::Webp => webp::clean(data),
        Kind::Pdf => pdf::clean(data),
        Kind::Ooxml => office::clean_ooxml(data),
        Kind::Odf => office::clean_odf(data),
        _ => anyhow::bail!("{} files cannot be cleaned", kind.label()),
    }
}

/// Writes a copy of `src` without its metadata to `dest` (a new file: an existing one is an error), reads the copy back and checks
/// it, and says what was taken out. `Ok(None)`: there is nothing to take out, and no copy was written. On any error `dest` is gone.
///
/// The checks: the copy reads as the same kind of file, holds none of the sections that were removed, keeps the colour profile and
/// the orientation the original had, and a picture decodes whole; an Office document holds every part the original held, each read
/// to its end (which checks its CRC); a PDF is as long as before (it is cleaned in place: every object stays where it was).
pub fn clean_copy(src: &Path, dest: &Path) -> anyhow::Result<Option<Cleaned>> {
    let before = read_path(src)?;
    let kind = before.kind.unwrap_or(Kind::Other);
    anyhow::ensure!(kind.can_clean(), "{} files cannot be cleaned", kind.label());
    if before.notes.contains(&Note::Encrypted) {
        anyhow::bail!("encrypted PDF");
    }
    if let Some(Note::Unreadable(why)) = before.notes.iter().find(|n| matches!(n, Note::Unreadable(_))) {
        anyhow::bail!("{why}");
    }
    if !before.removable() {
        return Ok(None);
    }
    // The copy's file is made first, as a new one: when that fails (it is there already) nothing is removed below. From here on,
    // any error removes it: it is ours.
    let file = std::fs::OpenOptions::new().write(true).create_new(true).open(dest)?;
    let res = (|| -> anyhow::Result<Cleaned> {
        if kind == Kind::Audio {
            audio::clean_copy(src, file, dest)?;
        } else {
            let len = std::fs::metadata(src)?.len();
            anyhow::ensure!(len <= CLEAN_MAX, "the file is too large to clean ({} MB)", len >> 20);
            let data = std::fs::read(src)?;
            let out = clean_bytes(kind, &data)?;
            let mut file = file;
            std::io::Write::write_all(&mut file, &out)?;
            file.sync_all()?;
            drop(file);
            // read back from the disk, not from memory: what is checked is what was written
            let back = std::fs::read(dest)?;
            anyhow::ensure!(back == out, "the copy reads back different from what was written");
            verify_bytes(kind, &data, &back)?;
        }
        // (read as what the original is: the copy's name may be a temporary one, and a ZIP document is told by its extension)
        let after = read_path_as(dest, src)?;
        verify_reports(&before, &after)?;
        Ok(Cleaned { kind, removed: before.found(), kept: after.items(Section::Kept).to_vec() })
    })();
    match res {
        Ok(c) => Ok(Some(c)),
        Err(e) => {
            let _ = std::fs::remove_file(dest);
            Err(e)
        }
    }
}

/// The checks of a cleaned copy against its original that need the bytes (see [`clean_copy`]).
pub fn verify_bytes(kind: Kind, original: &[u8], cleaned: &[u8]) -> anyhow::Result<()> {
    match kind {
        Kind::Jpeg | Kind::Png | Kind::Webp => verify_picture(original, cleaned),
        Kind::Pdf => pdf::verify(original, cleaned),
        Kind::Ooxml | Kind::Odf => office::verify(original, cleaned),
        _ => Ok(()),
    }
}

/// A cleaned picture decodes whole, at the original's size, with its colour profile and its orientation.
fn verify_picture(original: &[u8], cleaned: &[u8]) -> anyhow::Result<()> {
    use image::ImageDecoder;
    let open = |d: &[u8]| -> anyhow::Result<_> {
        let r = image::ImageReader::new(std::io::Cursor::new(d.to_vec())).with_guessed_format()?;
        Ok(r.into_decoder()?)
    };
    let mut a = open(original)?;
    let mut b = open(cleaned)?;
    anyhow::ensure!(a.dimensions() == b.dimensions(), "the cleaned picture has another size");
    anyhow::ensure!(a.icc_profile().ok().flatten() == b.icc_profile().ok().flatten(), "the cleaned picture lost its colour profile");
    let (oa, ob) = (a.orientation().ok(), b.orientation().ok());
    anyhow::ensure!(oa == ob, "the cleaned picture has another orientation");
    // the whole picture, decoded: a cut or broken copy fails here
    image::DynamicImage::from_decoder(b)?;
    Ok(())
}

/// The checks of a cleaned copy against its original that compare what was read (see [`clean_copy`]).
fn verify_reports(before: &Report, after: &Report) -> anyhow::Result<()> {
    anyhow::ensure!(after.kind == before.kind, "the cleaned copy reads as another kind of file");
    if let Some(Note::Unreadable(why)) = after.notes.iter().find(|n| matches!(n, Note::Unreadable(_))) {
        anyhow::bail!("the cleaned copy cannot be read: {why}");
    }
    let left = after.found();
    anyhow::ensure!(left.is_empty(), "metadata is still in the cleaned copy: {left:?}");
    let kept = |r: &Report| r.items(Section::Kept).to_vec();
    anyhow::ensure!(kept(before) == kept(after), "the cleaned copy lost what had to stay (colour profile, orientation)");
    Ok(())
}

// ---------- small shared helpers ----------

/// `s` cut to `max` characters, with an ellipsis.
pub(crate) fn clip(s: &str, max: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max).collect();
    out.push('…');
    out
}

/// "12 KB", "3.4 MB": a size in the formats' own terms (the items' values are data, not interface text).
pub(crate) fn size_text(n: u64) -> String {
    if n < 1024 {
        format!("{n} B")
    } else if n < 1024 * 1024 {
        format!("{:.1} KB", n as f64 / 1024.)
    } else {
        format!("{:.1} MB", n as f64 / (1024. * 1024.))
    }
}

/// The name in a colour profile (its `desc` tag): "sRGB IEC61966-2.1", "Display P3".
pub(crate) fn icc_name(icc: &[u8]) -> Option<String> {
    let be32 = |at: usize| icc.get(at..at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let count = be32(128)?.min(100);
    for i in 0..count {
        let e = 132 + i * 12;
        if icc.get(e..e + 4)? != b"desc" {
            continue;
        }
        let (off, len) = (be32(e + 4)?, be32(e + 8)?);
        let tag = icc.get(off..off.checked_add(len)?)?;
        return match tag.get(..4)? {
            b"desc" => {
                let n = u32::from_be_bytes(tag.get(8..12)?.try_into().ok()?) as usize;
                let s = tag.get(12..12 + n.min(tag.len().saturating_sub(12)))?;
                Some(String::from_utf8_lossy(s).trim_end_matches('\0').trim().to_string()).filter(|s| !s.is_empty())
            }
            b"mluc" => {
                let at = u32::from_be_bytes(tag.get(24..28)?.try_into().ok()?) as usize;
                let n = u32::from_be_bytes(tag.get(20..24)?.try_into().ok()?) as usize;
                let s = tag.get(at..at.checked_add(n)?)?;
                let units: Vec<u16> = s.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
                Some(String::from_utf16_lossy(&units).trim_end_matches('\0').trim().to_string()).filter(|s| !s.is_empty())
            }
            _ => None,
        };
    }
    None
}

/// The [`Section::Kept`] item of a colour profile.
pub(crate) fn icc_item(icc: &[u8]) -> Item {
    let name = icc_name(icc).unwrap_or_else(|| "ICC".to_string());
    Item::new("Renk profili", format!("{name} ({})", size_text(icc.len() as u64)), false)
}

/// zlib data inflated, at most `max` bytes of it.
pub(crate) fn inflate(data: &[u8], max: usize) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    flate2::read::ZlibDecoder::new(data).take(max as u64).read_to_end(&mut out).ok()?;
    Some(out)
}

/// Text that names a person, a place, a device or where something came from, by its name: GPS, serial numbers, authors, owners.
pub(crate) fn sensitive_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    // the program that made it, not a person (XMP's CreatorTool; a PDF's Creator is handled where it is read: an Office
    // document's "creator" is its author)
    if n.contains("creatortool") || n.ends_with("producer") {
        return false;
    }
    [
        "gps", "serial", "creator", "author", "owner", "artist", "by-line", "byline", "person", "contact", "email", "e-mail", "city",
        "country", "location", "sublocation", "state", "province", "lastmodifiedby", "manager", "company", "printed-by", "printedby",
        "usercomment", "hostcomputer", "regions", "latitude", "longitude", "address", "phone", "user", "account", "copyright",
    ]
    .iter()
    .any(|k| n.contains(k))
}
