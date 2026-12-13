//! Bir metin dosyasını görüntülendiği yerde düzenleme: hangi dosyalar düzenlenebilir, düzenlenen
//! metin ve dosyayı tek adımda değiştiren kaydetme (aynı klasörde geçici bir dosya, sonra
//! yeniden adlandırma), böylece bir çökme ya da dolu disk yarım bir dosya bırakmaz.
//!
//! Editing a text file where it is seen: which files may be edited, the text being edited, and
//! the save that replaces the file in one step (a temporary file in the same folder, then a
//! rename), so a crash or a full disk never leaves half a file behind (issue 2205).

use std::collections::hash_map::DefaultHasher;
use std::fs::{self, File, OpenOptions};
use std::hash::Hasher;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// The largest file that is edited (bytes): a bigger text file opens in the viewer as before.
pub const MAX_EDIT_BYTES: u64 = 8 << 20;

/// The extensions the preview pane edits: Markdown and plain text (issue 2205).
pub const EDITABLE_EXTENSIONS: &[&str] = &["md", "markdown", "txt"];

/// The UTF-8 byte order mark, kept as it was found.
const BOM: &[u8] = &[0xEF, 0xBB, 0xBF];

#[derive(Debug, thiserror::Error)]
pub enum EditError {
    #[error("this is not a Markdown or plain text file")]
    NotEditable,
    #[error("the file is {0} bytes: too big to edit here")]
    TooLarge(u64),
    #[error("the file is not UTF-8 text")]
    NotUtf8,
    #[error("{0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    #[error("the file changed on disk while it was being edited")]
    ChangedOnDisk,
    #[error("{0}")]
    Io(#[from] std::io::Error),
}

/// The file's name and size, the cheap part of [`EditBuffer::open`]'s check: the preview pane
/// asks this before it offers an Edit button.
fn check_path(path: &Path) -> Result<u64, EditError> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if !EDITABLE_EXTENSIONS.contains(&ext.as_str()) {
        return Err(EditError::NotEditable);
    }
    let meta = fs::metadata(path)?;
    if !meta.is_file() {
        return Err(EditError::NotEditable);
    }
    if meta.len() > MAX_EDIT_BYTES {
        return Err(EditError::TooLarge(meta.len()));
    }
    Ok(meta.len())
}

/// Whether the path has the name of a file this edits (extension and size; the encoding is
/// checked by [`EditBuffer::open`]).
pub fn editable_path(path: &Path) -> bool {
    check_path(path).is_ok()
}

/// What Escape (or the "Done" button) does to the editor that has `dirty` unsaved text and is
/// `asking` the discard question.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LeaveEdit {
    /// Nothing to lose: the editor closes.
    Close,
    /// Unsaved text: ask before throwing it away.
    Ask,
    /// The question is on show: Escape puts it away and the editor stays.
    Dismiss,
}

/// The rule both Escape and "Done" follow: close when there is nothing to lose, ask when there
/// is, and let Escape dismiss a question it put up (the same key never answers it).
pub fn leave_edit(dirty: bool, asking: bool) -> LeaveEdit {
    if asking {
        LeaveEdit::Dismiss
    } else if dirty {
        LeaveEdit::Ask
    } else {
        LeaveEdit::Close
    }
}

/// What the file held when it was opened or last saved: its length and a hash of its bytes, so
/// that a change on disk (another program, a sync) is noticed even when the length is the same.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Snapshot {
    len: u64,
    hash: u64,
}

impl Snapshot {
    fn of_bytes(bytes: &[u8]) -> Snapshot {
        let mut h = DefaultHasher::new();
        h.write(bytes);
        Snapshot { len: bytes.len() as u64, hash: h.finish() }
    }
    fn of(path: &Path) -> Option<Snapshot> {
        fs::read(path).ok().map(|b| Snapshot::of_bytes(&b))
    }
}

/// The text being edited, and what was on disk when it was opened.
pub struct EditBuffer {
    path: PathBuf,
    /// The text as it was on disk (or as it was last saved).
    original: String,
    /// The text as the editor has it now.
    text: String,
    /// The file had a UTF-8 BOM: it is written back.
    bom: bool,
    /// The file on disk when it was opened or last saved.
    disk: Snapshot,
}

impl EditBuffer {
    /// Reads the file for editing; a file this does not edit comes back as an [`EditError`].
    pub fn open(path: &Path) -> Result<Self, EditError> {
        check_path(path)?;
        let bytes = fs::read(path)?;
        if bytes.len() as u64 > MAX_EDIT_BYTES {
            return Err(EditError::TooLarge(bytes.len() as u64));
        }
        let (bom, body) = match bytes.strip_prefix(BOM) {
            Some(rest) => (true, rest),
            None => (false, &bytes[..]),
        };
        let text = std::str::from_utf8(body).map_err(|_| EditError::NotUtf8)?.to_string();
        let disk = Snapshot::of_bytes(&bytes);
        Ok(Self { path: path.to_path_buf(), original: text.clone(), text, bom, disk })
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn text(&self) -> &str {
        &self.text
    }
    /// The new text, as the editor has it.
    pub fn set_text(&mut self, text: impl Into<String>) {
        self.text = text.into();
    }
    /// Whether the text differs from what is on disk.
    pub fn dirty(&self) -> bool {
        self.text != self.original
    }
    /// Throws the edits away: the text goes back to what was on disk.
    pub fn discard(&mut self) {
        self.text = self.original.clone();
    }
    /// Whether the file changed under the editor since it was opened or saved.
    pub fn changed_on_disk(&self) -> bool {
        Snapshot::of(&self.path) != Some(self.disk)
    }
    /// Writes the text to the file in one step. With `overwrite` false a file that changed on
    /// disk is left alone and [`SaveError::ChangedOnDisk`] comes back.
    pub fn save(&mut self, overwrite: bool) -> Result<(), SaveError> {
        if !self.dirty() {
            return Ok(());
        }
        if !overwrite && self.changed_on_disk() {
            return Err(SaveError::ChangedOnDisk);
        }
        let parent = self.path.parent().unwrap_or(Path::new("."));
        let name = self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
        static NEXT: AtomicU64 = AtomicU64::new(0);
        // (in the same folder: a rename is only one step within a filesystem)
        let tmp = parent.join(format!(".{name}.{}.{}.rftmp", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        let mut bytes = Vec::with_capacity(self.text.len() + BOM.len());
        if self.bom {
            bytes.extend_from_slice(BOM);
        }
        bytes.extend_from_slice(self.text.as_bytes());
        let write = (|| -> std::io::Result<()> {
            let mut f = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
            // the saved file is the old file's replacement: it keeps its mode (read-only, owner)
            if let Ok(meta) = fs::metadata(&self.path) {
                let _ = f.set_permissions(meta.permissions());
            }
            f.write_all(&bytes)?;
            // (on disk before the rename: a crash after it leaves the new text, never half of it)
            f.sync_all()?;
            drop(f);
            fs::rename(&tmp, &self.path)?;
            // (the rename itself durable; not on Windows, where a folder is not opened this way)
            #[cfg(unix)]
            if let Ok(dir) = File::open(parent) {
                let _ = dir.sync_all();
            }
            Ok(())
        })();
        if let Err(e) = write {
            let _ = fs::remove_file(&tmp);
            return Err(SaveError::Io(e));
        }
        self.original = self.text.clone();
        self.disk = Snapshot::of_bytes(&bytes);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct TempDir(std::path::PathBuf);

    impl TempDir {
        fn new() -> Self {
            static N: AtomicU64 = AtomicU64::new(0);
            let p = std::env::temp_dir()
                .join(format!("rf-textedit-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(&p).unwrap();
            Self(p)
        }
        fn write(&self, name: &str, bytes: impl AsRef<[u8]>) -> std::path::PathBuf {
            let p = self.0.join(name);
            fs::write(&p, bytes.as_ref()).unwrap();
            p
        }
        /// The names in the folder, sorted: a save must not leave its temporary file behind.
        fn files(&self) -> Vec<String> {
            let mut names: Vec<String> =
                fs::read_dir(&self.0).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
            names.sort();
            names
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn open_edit_save_round_trip() {
        let d = TempDir::new();
        let p = d.write("notlar.md", "# Başlık\n\nbir satır\n");
        let mut b = EditBuffer::open(&p).unwrap();
        assert_eq!(b.text(), "# Başlık\n\nbir satır\n");
        assert!(!b.dirty());
        b.set_text("# Başlık\n\niki satır\n");
        assert!(b.dirty());
        b.save(false).unwrap();
        assert!(!b.dirty());
        assert_eq!(fs::read_to_string(&p).unwrap(), "# Başlık\n\niki satır\n");
        assert_eq!(d.files(), vec!["notlar.md".to_string()], "the temporary file is gone");
    }

    #[test]
    fn save_replaces_the_file_in_one_step_and_keeps_its_mode() {
        let d = TempDir::new();
        let p = d.write("a.txt", "eski\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&p, fs::Permissions::from_mode(0o640)).unwrap();
        }
        #[cfg(unix)]
        let before = {
            use std::os::unix::fs::MetadataExt;
            fs::metadata(&p).unwrap().ino()
        };
        let mut b = EditBuffer::open(&p).unwrap();
        b.set_text("yeni\n");
        b.save(false).unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), "yeni\n");
        assert_eq!(d.files(), vec!["a.txt".to_string()]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::{MetadataExt, PermissionsExt};
            let after = fs::metadata(&p).unwrap();
            assert_ne!(before, after.ino(), "the file is a new one (a rename), not rewritten in place");
            assert_eq!(after.permissions().mode() & 0o777, 0o640, "the file's mode is kept");
        }
    }

    #[test]
    fn discard_puts_the_text_and_the_file_back() {
        let d = TempDir::new();
        let p = d.write("a.md", "bir\n");
        let mut b = EditBuffer::open(&p).unwrap();
        b.set_text("iki\n");
        b.discard();
        assert_eq!(b.text(), "bir\n");
        assert!(!b.dirty());
        assert_eq!(fs::read_to_string(&p).unwrap(), "bir\n");
    }

    #[test]
    fn a_file_changed_on_disk_is_not_overwritten_without_asking() {
        let d = TempDir::new();
        let p = d.write("a.txt", "benim\n");
        let mut b = EditBuffer::open(&p).unwrap();
        fs::write(&p, "başkası\n").unwrap();
        b.set_text("yeni\n");
        assert!(b.changed_on_disk());
        assert!(matches!(b.save(false), Err(SaveError::ChangedOnDisk)));
        assert_eq!(fs::read_to_string(&p).unwrap(), "başkası\n", "the other program's text is kept");
        b.save(true).unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), "yeni\n");
        assert!(!b.changed_on_disk());
    }

    #[test]
    fn only_markdown_and_text_are_edited() {
        let d = TempDir::new();
        for name in ["a.md", "a.markdown", "a.txt", "A.MD"] {
            let p = d.write(name, "metin\n");
            assert!(editable_path(&p), "{name}");
            assert!(EditBuffer::open(&p).is_ok(), "{name}");
        }
        for name in ["a.pdf", "a.rs", "a.docx", "a.html", "a"] {
            let p = d.write(name, "metin\n");
            assert!(!editable_path(&p), "{name}");
            assert!(matches!(EditBuffer::open(&p), Err(EditError::NotEditable)), "{name}");
        }
    }

    #[test]
    fn a_file_that_is_not_utf8_stays_read_only() {
        let d = TempDir::new();
        // "é me" in Latin-1: a text file, but not UTF-8
        let p = d.write("a.txt", &[0xE9, 0x20, 0x6D, 0x65]);
        assert!(matches!(EditBuffer::open(&p), Err(EditError::NotUtf8)));
    }

    #[test]
    fn a_big_file_stays_read_only() {
        let d = TempDir::new();
        let p = d.0.join("big.txt");
        fs::File::create(&p).unwrap().set_len(MAX_EDIT_BYTES + 1).unwrap();
        assert!(!editable_path(&p));
        assert!(matches!(EditBuffer::open(&p), Err(EditError::TooLarge(_))));
    }

    #[test]
    fn a_utf8_bom_is_kept() {
        let d = TempDir::new();
        let mut bytes = BOM.to_vec();
        bytes.extend_from_slice(b"# baslik\n");
        let p = d.write("a.md", &bytes);
        let mut b = EditBuffer::open(&p).unwrap();
        assert_eq!(b.text(), "# baslik\n", "the BOM is not part of the text");
        b.set_text("# başlık\n");
        b.save(false).unwrap();
        let after = fs::read(&p).unwrap();
        assert!(after.starts_with(BOM), "the file keeps its BOM");
        assert_eq!(&after[BOM.len()..], "# başlık\n".as_bytes());
    }

    #[test]
    fn a_save_with_nothing_to_save_leaves_the_file_alone() {
        let d = TempDir::new();
        let p = d.write("a.txt", "aynı\n");
        #[cfg(unix)]
        let before = {
            use std::os::unix::fs::MetadataExt;
            fs::metadata(&p).unwrap().ino()
        };
        let mut b = EditBuffer::open(&p).unwrap();
        b.save(false).unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), "aynı\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            assert_eq!(before, fs::metadata(&p).unwrap().ino(), "nothing was written");
        }
    }

    /// Escape and "Done" share one rule: clean text closes at once, unsaved text asks first,
    /// and Escape while the question is on show dismisses it instead of answering it.
    #[test]
    fn leaving_the_editor_asks_only_over_unsaved_text() {
        assert_eq!(leave_edit(false, false), LeaveEdit::Close);
        assert_eq!(leave_edit(true, false), LeaveEdit::Ask);
        assert_eq!(leave_edit(true, true), LeaveEdit::Dismiss);
        assert_eq!(leave_edit(false, true), LeaveEdit::Dismiss);
    }
}
