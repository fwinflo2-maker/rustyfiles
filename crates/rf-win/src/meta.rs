//! The Metadata page's Windows side: a file's own facts (size, times, attributes, its NTFS streams, the
//! Zone.Identifier stream that says where it was downloaded from) beside what `rf_convert::metadata` reads inside it; and the
//! one-click removal.
//!
//! The removal never writes into the file. The cleaned copy is written beside it, read back and checked (`clean_copy`), then the
//! original goes to the Recycle Bin through the shell's engine (as the app's own delete does, so the bin's "Restore" brings it back
//! to where it was) and the copy takes its name. It refuses, before anything is written: a link (its target would be changed
//! without a word), a read-only or system file, a file another program holds, a file the Recycle Bin would not take (Windows would
//! delete it permanently), and a folder. The copy keeps the original's creation time and its hidden / not-indexed attributes; its
//! modified time is the time of the cleaning, as after the app's Rotate. A file with nothing inside to remove only loses its
//! Zone.Identifier stream, in place (Explorer's "Unblock"); a rewritten file has no named streams at all.
//!
//! Blocking (disk, the shell's engine): call off the interface thread.

use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub use rf_convert::metadata::{Item, Kind, Note, Report, Section, cleanable_name};

use crate::fileops::Tracker;
use crate::tr::tr;

const READONLY: u32 = 0x1;
const HIDDEN: u32 = 0x2;
const SYSTEM: u32 = 0x4;
const DIRECTORY: u32 = 0x10;
const OFFLINE: u32 = 0x1000;
const NOT_INDEXED: u32 = 0x2000;
const RECALL_ON_OPEN: u32 = 0x40000;
const RECALL_ON_DATA_ACCESS: u32 = 0x400000;

/// What the Zone.Identifier stream says: the zone (3 = Internet) and its other lines (ReferrerUrl, HostUrl...).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Zone {
    pub zone_id: Option<u32>,
    pub entries: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default)]
pub struct FileMeta {
    pub size: u64,
    pub created_ms: i64,
    pub modified_ms: i64,
    pub accessed_ms: i64,
    pub attrs: u32,
    /// A symbolic link or junction: shown, not read through, never cleaned.
    pub link: bool,
    /// A cloud file that is not on this PC: reading it would download it, so its inside is not read.
    pub cloud_only: bool,
    /// The named streams (NTFS alternate data streams): (name, bytes).
    pub streams: Vec<(String, u64)>,
    pub zone: Option<Zone>,
    pub embedded: Report,
}

impl FileMeta {
    /// Whether "Remove metadata" would change anything.
    pub fn removable(&self) -> bool {
        !self.link && (self.embedded.removable() || self.zone.is_some())
    }
}

fn ms(t: std::io::Result<std::time::SystemTime>) -> i64 {
    t.ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64)
}

fn zone_stream(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(":Zone.Identifier");
    PathBuf::from(s)
}

/// The lines of a Zone.Identifier stream (ANSI, UTF-8 or UTF-16).
pub fn parse_zone(b: &[u8]) -> Zone {
    let text = if b.starts_with(&[0xFF, 0xFE]) {
        String::from_utf16_lossy(&b[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>())
    } else {
        String::from_utf8_lossy(b).into_owned()
    };
    let mut z = Zone::default();
    for line in text.lines() {
        let Some((k, v)) = line.trim().split_once('=') else { continue };
        let (k, v) = (k.trim(), v.trim());
        if k.eq_ignore_ascii_case("ZoneId") {
            z.zone_id = v.parse().ok();
        } else if !v.is_empty() {
            z.entries.push((k.to_string(), v.to_string()));
        }
    }
    z
}

/// The file's facts and its metadata. Errors for a folder and for a file that cannot be read at all.
pub fn read(path: &Path) -> anyhow::Result<FileMeta> {
    let m = std::fs::symlink_metadata(path)?;
    let attrs = m.file_attributes();
    anyhow::ensure!(attrs & DIRECTORY == 0, "{}", tr("Klasörlerin kaldırılacak meta verisi yok"));
    // (a symbolic link or a junction; a OneDrive file is a reparse point too, and is a file like any other)
    let link = m.file_type().is_symlink();
    let cloud_only = attrs & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0;
    let mut out = FileMeta {
        size: m.len(),
        created_ms: ms(m.created()),
        modified_ms: ms(m.modified()),
        accessed_ms: ms(m.accessed()),
        attrs,
        link,
        cloud_only,
        ..Default::default()
    };
    if link {
        return Ok(out);
    }
    out.streams = crate::fileinfo::streams(path);
    if out.streams.iter().any(|(n, _)| n.eq_ignore_ascii_case("Zone.Identifier")) {
        // (a few lines; at most 64 KB is read, whatever the stream holds)
        if let Ok(f) = std::fs::File::open(zone_stream(path)) {
            let mut b = Vec::new();
            if std::io::Read::read_to_end(&mut std::io::Read::take(f, 64 * 1024), &mut b).is_ok() {
                out.zone = Some(parse_zone(&b));
            }
        }
    }
    if !cloud_only {
        out.embedded = rf_convert::metadata::read_path(path)?;
    }
    Ok(out)
}

/// What [`remove`] did.
#[derive(Clone, Debug, Default)]
pub struct Removed {
    /// The file was written anew (its embedded metadata taken out).
    pub rewritten: bool,
    pub sections: Vec<Section>,
    /// The Zone.Identifier stream is gone.
    pub zone: bool,
    /// What was kept on purpose (the colour profile, the orientation).
    pub kept: Vec<Item>,
    /// Where the original is in the Recycle Bin, when the engine said.
    pub bin: Option<PathBuf>,
}

impl Removed {
    pub fn anything(&self) -> bool {
        self.rewritten || self.zone
    }
}

/// A name beside `path` for the cleaned copy that nothing has. It keeps the original's extension ("photo.rf-meta-<pid>-0.jpg"): the
/// audio library tells some kinds of file by it, and a ZIP document is one only by its extension.
fn temp_beside(path: &Path) -> PathBuf {
    let stem = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    for i in 0..1000u32 {
        let p = path.with_file_name(format!("{stem}.rf-meta-{}-{i}{ext}", std::process::id()));
        if std::fs::symlink_metadata(&p).is_err() {
            return p;
        }
    }
    path.with_file_name(format!("{stem}.rf-meta{ext}"))
}

/// Whether the file can be moved now: nobody writes it, and everybody who has it open lets it be deleted.
fn free_to_move(path: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    const GENERIC_READ: u32 = 0x8000_0000;
    const DELETE: u32 = 0x0001_0000;
    const FILE_SHARE_READ: u32 = 0x1;
    std::fs::OpenOptions::new().access_mode(GENERIC_READ | DELETE).share_mode(FILE_SHARE_READ).open(path).is_ok()
}

/// Removes the metadata of one file (see the module notes). `tracker` is the operation's: the Recycle Bin step goes through it.
pub fn remove(path: &Path, tracker: &Arc<Tracker>) -> anyhow::Result<Removed> {
    let m = std::fs::symlink_metadata(path)?;
    let attrs = m.file_attributes();
    anyhow::ensure!(attrs & DIRECTORY == 0, "{}", tr("Klasörlerin kaldırılacak meta verisi yok"));
    anyhow::ensure!(!m.file_type().is_symlink(), "{}", tr("Bu bir bağlantı: hedefi değiştirilmez."));
    anyhow::ensure!(attrs & READONLY == 0, "{}", tr("Dosya salt okunur: hiçbir şey değiştirilmedi."));
    anyhow::ensure!(attrs & SYSTEM == 0, "{}", tr("Bu bir sistem dosyası: hiçbir şey değiştirilmedi."));
    let has_zone = crate::fileinfo::streams(path).iter().any(|(n, _)| n.eq_ignore_ascii_case("Zone.Identifier"));
    let cloud_only = attrs & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0;
    let kind = rf_convert::metadata::kind_of_path(path)?;
    let mut out = Removed::default();
    if kind.can_clean() && !cloud_only {
        // (the preview pane lets go of the file first, as before a delete: issue 1134)
        crate::preview_host::release_paths(&[path.to_path_buf()], std::time::Duration::from_secs(2));
        anyhow::ensure!(free_to_move(path), "{}", tr("Dosya başka bir programda açık: hiçbir şey değiştirilmedi."));
        anyhow::ensure!(!crate::fastrecycle::bin_refuses_any(&[path.to_path_buf()]), "{}", tr("Geri dönüşüm kutusu bu dosyayı almıyor, özgün dosya saklanamazdı: hiçbir şey değiştirilmedi."));
        let stamp = (m.len(), m.last_write_time());
        let tmp = temp_beside(path);
        let cleaned = match rf_convert::metadata::clean_copy(path, &tmp) {
            Ok(c) => c,
            Err(e) => anyhow::bail!("{}: {e:#}", tr("Temizlenen kopya denetimden geçmedi; hiçbir şey değiştirilmedi")),
        };
        if let Some(c) = cleaned {
            let swap = (|| -> anyhow::Result<Option<PathBuf>> {
                let now = std::fs::symlink_metadata(path)?;
                anyhow::ensure!((now.len(), now.last_write_time()) == stamp, "{}", tr("Dosya temizlenirken değişti: hiçbir şey değiştirilmedi."));
                anyhow::ensure!(free_to_move(path), "{}", tr("Dosya başka bir programda açık: hiçbir şey değiştirilmedi."));
                let before = tracker.results.lock().unwrap().len();
                let done = crate::fileops::delete_tracked(&[path.to_path_buf()], false, tracker.clone())?;
                anyhow::ensure!(done && std::fs::symlink_metadata(path).is_err(), "{}", tr("Özgün dosya geri dönüşüm kutusuna taşınamadı: hiçbir şey değiştirilmedi."));
                let results = tracker.results.lock().unwrap();
                Ok(results[before.min(results.len())..].iter().rev().find(|(o, _)| o == path).map(|(_, b)| b.clone()))
            })();
            let bin = match swap {
                Ok(b) => b,
                Err(e) => {
                    let _ = std::fs::remove_file(&tmp);
                    return Err(e);
                }
            };
            if let Err(e) = crate::fileops::rename_no_replace(&tmp, path) {
                // the original back where it was, when the bin says where it went; otherwise both stay, and the message says where
                let restored = bin.as_ref().is_some_and(|b| crate::recycle::restore_moved(&[(path.to_path_buf(), b.clone())], &|| false).done == 1);
                if restored {
                    let _ = std::fs::remove_file(&tmp);
                    anyhow::bail!("{} ({e})", tr("Temizlenen dosya özgün dosyanın yerine konamadı; özgün dosya geri kondu."));
                }
                anyhow::bail!("{} {}", tr("Temizlenen dosya özgün dosyanın yerine konamadı. Özgün dosya geri dönüşüm kutusunda, temizlenen kopya şurada:"), tmp.display());
            }
            // the original's creation time and its hidden / not-indexed marks (the new file has its own times otherwise)
            if let Ok(created) = m.created() {
                use std::os::windows::fs::FileTimesExt;
                if let Ok(f) = std::fs::OpenOptions::new().write(true).open(path) {
                    let _ = f.set_times(std::fs::FileTimes::new().set_created(created));
                }
            }
            let marks = attrs & (HIDDEN | NOT_INDEXED);
            if marks != 0 {
                let _ = crate::fileinfo::set_attrs(path, marks, 0);
            }
            out.rewritten = true;
            out.sections = c.removed;
            out.kept = c.kept;
            out.bin = bin;
            // (a new file: it has no Zone.Identifier stream)
            out.zone = has_zone;
            return Ok(out);
        }
    }
    if has_zone {
        crate::fileinfo::unblock(path)?;
        out.zone = true;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cleaned_copy_is_named_beside_the_original_with_its_extension() {
        let t = temp_beside(Path::new(r"C:\nowhere-rf\offerte.docx"));
        let name = t.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.starts_with("offerte.rf-meta-") && name.ends_with(".docx"), "{name}");
        assert_eq!(t.parent(), Some(Path::new(r"C:\nowhere-rf")));
        let bare = temp_beside(Path::new(r"C:\nowhere-rf\README"));
        assert!(bare.file_name().unwrap().to_string_lossy().starts_with("README.rf-meta-"));
    }

    #[test]
    fn a_zone_identifier_names_its_zone_and_where_it_came_from() {
        let z = parse_zone(b"[ZoneTransfer]\r\nZoneId=3\r\nReferrerUrl=https://example.com/\r\nHostUrl=https://example.com/a.zip\r\n");
        assert_eq!(z.zone_id, Some(3));
        assert_eq!(z.entries, vec![("ReferrerUrl".to_string(), "https://example.com/".to_string()), ("HostUrl".to_string(), "https://example.com/a.zip".to_string())]);
        let utf16: Vec<u8> = [0xFF, 0xFE].into_iter().chain("[ZoneTransfer]\r\nZoneId=2\r\n".encode_utf16().flat_map(|u| u.to_le_bytes())).collect();
        assert_eq!(parse_zone(&utf16).zone_id, Some(2));
    }

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rf-win-meta-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn quiet() -> Arc<Tracker> {
        Arc::new(Tracker::new(Box::new(|_, _, _| {}), Arc::new(std::sync::atomic::AtomicBool::new(false))))
    }

    #[test]
    fn a_plain_file_loses_only_its_download_mark_in_place() {
        let d = dir("zone");
        let p = d.join("a.txt");
        std::fs::write(&p, b"hello").unwrap();
        crate::fileinfo::mark_downloaded(&p, "https://example.com/").unwrap();
        let m = read(&p).unwrap();
        assert_eq!(m.zone.as_ref().and_then(|z| z.zone_id), Some(3));
        assert!(m.removable() && !m.embedded.removable());
        let r = remove(&p, &quiet()).unwrap();
        assert!(r.zone && !r.rewritten);
        assert!(read(&p).unwrap().zone.is_none());
        assert_eq!(std::fs::read(&p).unwrap(), b"hello");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn read_only_system_links_and_folders_are_refused_before_anything_is_written() {
        let d = dir("refuse");
        let p = d.join("ro.txt");
        std::fs::write(&p, b"x").unwrap();
        crate::fileinfo::mark_downloaded(&p, "https://example.com/").unwrap();
        crate::fileinfo::set_attrs(&p, READONLY, 0).unwrap();
        assert!(remove(&p, &quiet()).is_err());
        assert!(read(&p).unwrap().zone.is_some(), "the read-only file kept its stream");
        crate::fileinfo::set_attrs(&p, 0, READONLY).unwrap();
        assert!(remove(&d, &quiet()).is_err());
        // a symbolic link needs a privilege most accounts lack: tried when it can be made
        let link = d.join("link.txt");
        if std::os::windows::fs::symlink_file(&p, &link).is_ok() {
            assert!(remove(&link, &quiet()).is_err());
            assert!(read(&link).unwrap().link);
        }
        let _ = std::fs::remove_dir_all(d);
    }
}
