//! Audio (and, read only, MP4 / MOV video): the tags lofty reads (ID3v2 and ID3v1, APE, Vorbis comments, MP4 atoms, RIFF INFO,
//! AIFF text), cover pictures included. Cleaning copies the file and removes every tag from the copy with lofty, which also
//! takes the cover pictures out (a player shows no cover afterwards).

use std::path::Path;

use lofty::file::{AudioFile, TaggedFileExt};
use lofty::tag::{ItemValue, TagType};

use super::{Item, Report, Section, clip, sensitive_name, size_text};

fn tag_label(t: TagType) -> &'static str {
    match t {
        TagType::Ape => "APE",
        TagType::Id3v1 => "ID3v1",
        TagType::Id3v2 => "ID3v2",
        TagType::Mp4Ilst => "MP4",
        TagType::VorbisComments => "Vorbis",
        TagType::RiffInfo => "RIFF INFO",
        TagType::AiffText => "AIFF",
        _ => "Tag",
    }
}

/// Reads a file's tags, its kind told by its bytes first and by its extension where they do not tell (a cleaned copy has a temporary
/// name).
fn open(path: &Path) -> anyhow::Result<lofty::file::TaggedFile> {
    let probe = lofty::probe::Probe::open(path).map_err(|e| anyhow::anyhow!("{e}"))?.guess_file_type()?;
    probe.read().map_err(|e| anyhow::anyhow!("{e}"))
}

pub(super) fn read(path: &Path, report: &mut Report) -> anyhow::Result<()> {
    let file = open(path)?;
    let tags = file.tags();
    let several = tags.len() > 1;
    for tag in tags {
        let prefix = if several { format!("{} · ", tag_label(tag.tag_type())) } else { String::new() };
        for item in tag.items() {
            let key = format!("{:?}", item.key());
            let value = match item.value() {
                ItemValue::Text(t) | ItemValue::Locator(t) => clip(t, 300),
                ItemValue::Binary(b) => size_text(b.len() as u64),
            };
            if value.is_empty() {
                continue;
            }
            let sensitive = matches!(key.as_str(), "Comment" | "EncodedBy" | "Lyricist" | "OriginalLyricist") || sensitive_name(&key) || matches!(item.value(), ItemValue::Locator(_));
            report.push(Section::Tags, Item::new(format!("{prefix}{key}"), value, sensitive));
        }
        for pic in tag.pictures() {
            let mime = pic.mime_type().map(|m| m.as_str().to_string()).unwrap_or_default();
            report.push(Section::Tags, Item::new(format!("{prefix}Picture"), format!("{:?} {mime} ({})", pic.pic_type(), size_text(pic.data().len() as u64)), false));
        }
    }
    Ok(())
}

/// Copies `src` into `out` (the new file `dest`, just made) and removes every tag from the copy; then checks that the copy still reads
/// as the same kind of audio file, as long as before, with no tags.
pub(super) fn clean_copy(src: &Path, mut out: std::fs::File, dest: &Path) -> anyhow::Result<()> {
    let before = open(src)?;
    std::io::copy(&mut std::fs::File::open(src)?, &mut out)?;
    out.sync_all()?;
    drop(out);
    let types: Vec<TagType> = before.tags().iter().map(|t| t.tag_type()).collect();
    for t in types {
        // the kind from the copy's bytes (its name may be a temporary one); from its extension where the bytes do not tell
        let mut f = std::fs::OpenOptions::new().read(true).write(true).open(dest)?;
        let by_bytes = t.remove_from(&mut f, lofty::config::WriteOptions::default());
        drop(f);
        if by_bytes.is_err() {
            t.remove_from_path(dest, lofty::config::WriteOptions::default()).map_err(|e| anyhow::anyhow!("{e}"))?;
        }
    }
    let after = open(dest).map_err(|e| anyhow::anyhow!("the cleaned copy cannot be read: {e:#}"))?;
    anyhow::ensure!(after.file_type() == before.file_type(), "the cleaned copy reads as another kind of file");
    anyhow::ensure!(after.tags().iter().all(|t| t.items().next().is_none() && t.pictures().is_empty()), "tags are still in the cleaned copy");
    let (a, b) = (before.properties().duration(), after.properties().duration());
    anyhow::ensure!(a.as_millis().abs_diff(b.as_millis()) <= 50, "the cleaned copy has another length ({a:?} against {b:?})");
    Ok(())
}
