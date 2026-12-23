//! Notes on files and folders ("version received on the 15th, the foundations still to be checked"), kept in one small hidden file
//! in the folder the items are in.
//!
//! WHY a file in the folder and not our own settings, where the tags are: a note is often for somebody else. In the folder it goes
//! wherever the folder goes (a share, a synced folder, a USB drive), and the items themselves are not touched, so a drawing or a
//! PDF keeps its date and its hash, and file types that have no comment field of their own can have a note too.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The file the notes of a folder's items are kept in.
pub const FILE: &str = ".rustyfiles-notes.json";

/// The newest format this program writes. A file with a higher number is read as far as it goes and never written.
const VERSION: u32 = 1;

/// A bigger file is not ours: it comes from a folder others can write to, and reading it must not cost memory.
const MAX_BYTES: u64 = 8 << 20;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    /// The item's name, in its own letter case.
    pub name: String,
    pub text: String,
    /// Who wrote it last (the Windows user name) and when (Unix time in milliseconds).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub by: String,
    #[serde(default)]
    pub at: i64,
}

impl Note {
    /// The first line with something in it: what a list shows.
    pub fn first_line(&self) -> &str {
        self.text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("")
    }
}

#[derive(Serialize, Deserialize)]
struct OnDisk {
    version: u32,
    #[serde(default)]
    notes: Vec<Note>,
}

/// The notes of one folder's items.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FolderNotes {
    /// Key: the name in lower case (Windows' names are the same in any case).
    items: BTreeMap<String, Note>,
    newer: bool,
}

fn key(name: &str) -> String {
    name.to_lowercase()
}

impl FolderNotes {
    fn parse(text: &str) -> io::Result<Self> {
        let disk: OnDisk = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let items = disk.notes.into_iter().filter(|n| !n.text.trim().is_empty()).map(|n| (key(&n.name), n)).collect();
        Ok(Self { items, newer: disk.version > VERSION })
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn get(&self, name: &str) -> Option<&Note> {
        if self.items.is_empty() { None } else { self.items.get(&key(name)) }
    }

    /// Gives `name` a note; an empty text takes it away.
    pub fn set(&mut self, name: &str, text: &str, by: &str, at: i64) {
        let text = text.trim();
        if text.is_empty() {
            self.items.remove(&key(name));
        } else {
            self.put(Note { name: name.into(), text: text.into(), by: by.into(), at });
        }
    }

    fn put(&mut self, n: Note) {
        self.items.insert(key(&n.name), n);
    }

    /// The notes of the folder `dir`; none when it has no notes file. An error is a file that is there but cannot be read.
    pub fn load(dir: &Path) -> io::Result<Self> {
        let path = dir.join(FILE);
        match std::fs::metadata(&path) {
            Ok(m) if m.len() > MAX_BYTES => return Err(io::Error::new(io::ErrorKind::InvalidData, "the notes file is too big")),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            _ => {}
        }
        match crate::read_config(&path) {
            Ok(t) => Self::parse(&t),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }

    fn save(&self, dir: &Path, hide: &dyn Fn(&Path)) -> io::Result<()> {
        let path = dir.join(FILE);
        if self.items.is_empty() {
            return match std::fs::remove_file(&path) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        let bytes = serde_json::to_vec_pretty(&OnDisk { version: VERSION, notes: self.items.values().cloned().collect() }).map_err(io::Error::other)?;
        // written beside it and renamed over it, so nobody on a share reads half a file; hidden before it gets the real name
        let tmp = dir.join(format!("{FILE}.{}.tmp", std::process::id()));
        let done = std::fs::write(&tmp, bytes).and_then(|()| {
            hide(&tmp);
            std::fs::rename(&tmp, &path)
        });
        if done.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        done
    }
}

/// Changes the notes of the folder `dir` and gives back what they are now. The file is read again right before it is written, so a
/// note another person wrote in the meantime stays. A file that cannot be read is an error and is left as it is. `hide` marks a
/// file as hidden (it is the system's business, and this crate has none). Blocking: off the interface thread.
pub fn edit(dir: &Path, hide: &dyn Fn(&Path), f: impl FnOnce(&mut FolderNotes)) -> io::Result<FolderNotes> {
    static LOCK: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
    let _one = LOCK.lock();
    let mut notes = FolderNotes::load(dir)?;
    let before = notes.clone();
    f(&mut notes);
    if notes != before {
        if notes.newer {
            return Err(io::Error::new(io::ErrorKind::Unsupported, "the notes file was written by a newer rustyfiles"));
        }
        notes.save(dir, hide)?;
    }
    Ok(notes)
}

fn split(p: &Path) -> Option<(PathBuf, String)> {
    Some((p.parent()?.to_path_buf(), p.file_name()?.to_string_lossy().into_owned()))
}

/// Of `paths`, those that have a note. One read per folder; a folder without a notes file costs one look.
pub fn noted(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut read: BTreeMap<PathBuf, FolderNotes> = BTreeMap::new();
    let mut out = Vec::new();
    for p in paths {
        let Some((dir, name)) = split(p) else { continue };
        let notes = read.entry(dir).or_insert_with_key(|d| FolderNotes::load(d).unwrap_or_default());
        if notes.get(&name).is_some() {
            out.push(p.clone());
        }
    }
    out
}

/// The notes go where their items went: `pairs` are (old path, new path). A copy (`keep`) leaves the old one its note. Only the
/// items themselves: what is inside a folder has its notes in that folder, and they went along with it. The new place is written
/// first, so a failure in between leaves a note twice and never loses it.
pub fn carry(pairs: &[(PathBuf, PathBuf)], keep: bool, hide: &dyn Fn(&Path)) -> io::Result<()> {
    for (from, to) in pairs {
        let (Some((from_dir, from_name)), Some((to_dir, to_name))) = (split(from), split(to)) else { continue };
        if from == to {
            continue;
        }
        let Some(note) = FolderNotes::load(&from_dir)?.get(&from_name).cloned() else { continue };
        edit(&to_dir, hide, |n| n.put(Note { name: to_name.clone(), ..note }))?;
        // (a rename that only changes the letter case has replaced the note already)
        if !keep && !(from_dir == to_dir && key(&from_name) == key(&to_name)) {
            edit(&from_dir, hide, |n| n.set(&from_name, "", "", 0))?;
        }
    }
    Ok(())
}

/// Items deleted for good take their notes with them. (What went to the recycle bin keeps its note, for when it is restored.)
pub fn forget(paths: &[PathBuf], hide: &dyn Fn(&Path)) -> io::Result<()> {
    for p in noted(paths) {
        if let Some((dir, name)) = split(&p).filter(|_| std::fs::symlink_metadata(&p).is_err_and(|e| e.kind() == io::ErrorKind::NotFound)) {
            edit(&dir, hide, |n| n.set(&name, "", "", 0))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rf-notes-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("sub")).unwrap();
        d
    }

    fn text(d: &Path, name: &str) -> Option<String> {
        FolderNotes::load(d).unwrap().get(name).map(|n| n.text.clone())
    }

    fn hide(_: &Path) {}

    #[test]
    fn a_note_is_written_read_and_taken_away() {
        let d = dir("basic");
        assert!(FolderNotes::load(&d).unwrap().is_empty());
        edit(&d, &hide, |n| n.set("Plano Ñ.pdf", "\n Versión recibida\nfalta la firma ", "ana", 5)).unwrap();
        let n = FolderNotes::load(&d).unwrap();
        let note = n.get("plano ñ.PDF").expect("any letter case");
        assert_eq!((note.name.as_str(), note.text.as_str(), note.by.as_str(), note.at), ("Plano Ñ.pdf", "Versión recibida\nfalta la firma", "ana", 5));
        assert_eq!(note.first_line(), "Versión recibida");
        edit(&d, &hide, |n| n.set("Plano Ñ.pdf", "  ", "ana", 6)).unwrap();
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1, "no notes, no file and no leftovers");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_file_that_cannot_be_read_or_is_newer_is_never_overwritten() {
        let d = dir("broken");
        for bad in ["{ not json", r#"{"version":9,"notes":[{"name":"a","text":"x"}]}"#] {
            std::fs::write(d.join(FILE), bad).unwrap();
            assert!(edit(&d, &hide, |n| n.set("b", "y", "", 0)).is_err());
            assert_eq!(std::fs::read_to_string(d.join(FILE)).unwrap(), bad);
        }
        assert_eq!(text(&d, "a").as_deref(), Some("x"), "a newer file is still shown");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn notes_follow_renames_moves_and_copies() {
        let d = dir("carry");
        let sub = d.join("sub");
        edit(&d, &hide, |n| {
            n.set("a.dwg", "one", "", 1);
            n.set("other.txt", "stays", "", 1);
        })
        .unwrap();
        carry(&[(d.join("a.dwg"), d.join("A.dwg"))], false, &hide).unwrap();
        assert_eq!(text(&d, "a.dwg").as_deref(), Some("one"), "only the letter case changed");
        carry(&[(d.join("A.dwg"), d.join("b.dwg"))], false, &hide).unwrap();
        assert_eq!((text(&d, "a.dwg"), text(&d, "b.dwg").as_deref()), (None, Some("one")));
        carry(&[(d.join("b.dwg"), sub.join("b.dwg"))], true, &hide).unwrap();
        assert_eq!((text(&d, "b.dwg").as_deref(), text(&sub, "b.dwg").as_deref()), (Some("one"), Some("one")), "a copy has it too");
        carry(&[(d.join("b.dwg"), sub.join("c.dwg"))], false, &hide).unwrap();
        assert_eq!((text(&d, "b.dwg"), text(&sub, "c.dwg").as_deref()), (None, Some("one")));
        assert_eq!(text(&d, "other.txt").as_deref(), Some("stays"));
        assert_eq!(noted(&[d.join("b.dwg"), d.join("other.txt"), sub.join("c.dwg")]), vec![d.join("other.txt"), sub.join("c.dwg")]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn only_what_is_really_gone_loses_its_note() {
        let d = dir("forget");
        std::fs::write(d.join("here.txt"), b"x").unwrap();
        edit(&d, &hide, |n| {
            n.set("here.txt", "1", "", 0);
            n.set("gone.txt", "2", "", 0);
        })
        .unwrap();
        forget(&[d.join("here.txt"), d.join("gone.txt")], &hide).unwrap();
        assert_eq!((text(&d, "here.txt").as_deref(), text(&d, "gone.txt")), (Some("1"), None));
        let _ = std::fs::remove_dir_all(&d);
    }
}
