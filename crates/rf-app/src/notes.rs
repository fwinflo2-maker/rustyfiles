//! The notes of the folders on show (`rf_core::notes`) as a GPUI global, and the box a note is written in.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::*;
use rf_core::notes::{self as store, FolderNotes, Note};

use crate::prompt::{Button, Kind};
use crate::t;

/// When the notes file was written and how big it is, as the folder's listing has it: another pair is another file.
type Stamp = (i64, u64);

#[derive(Default)]
pub struct Notes(HashMap<PathBuf, (Option<Stamp>, Arc<FolderNotes>)>);
impl Global for Notes {}

pub fn hide(p: &Path) {
    let _ = rf_win::fileinfo::set_flags(p, None, Some(true));
}

/// The notes of `dir` as far as they are read; `None` when it has none.
pub fn of(dir: &Path, cx: &App) -> Option<Arc<FolderNotes>> {
    cx.try_global::<Notes>()?.0.get(dir).map(|(_, n)| n.clone()).filter(|n| !n.is_empty())
}

/// The listing of `dir` has a notes file with this `stamp`, or none: what is kept follows it, read on a background thread. A folder
/// without notes costs no disk access at all, and a note somebody else wrote shows as soon as the listing sees the file change.
pub fn follow_listing(dir: &Path, stamp: Option<Stamp>, cx: &mut App) {
    let known = cx.try_global::<Notes>().and_then(|n| n.0.get(dir)).map(|(s, _)| *s);
    match stamp {
        None if known.is_some() => {
            cx.default_global::<Notes>().0.remove(dir);
        }
        Some(_) if known != Some(stamp) => read(dir.to_path_buf(), stamp, cx),
        _ => {}
    }
}

fn read(dir: PathBuf, stamp: Option<Stamp>, cx: &mut App) {
    cx.spawn(async move |cx| {
        let from = dir.clone();
        let read = cx.background_spawn(async move { FolderNotes::load(&from) }).await;
        let _ = cx.update(|cx| match read {
            Ok(n) => put(dir, stamp, n, cx),
            Err(e) => log::warn!("notes of {}: {e}", dir.display()),
        });
    })
    .detach();
}

fn put(dir: PathBuf, stamp: Option<Stamp>, notes: FolderNotes, cx: &mut App) {
    cx.default_global::<Notes>().0.insert(dir, (stamp, Arc::new(notes)));
    cx.refresh_windows();
}

/// Reads the folders of `paths` again if they are kept: their notes were changed by a rename, a move, a copy or a delete.
pub fn changed(paths: &[PathBuf], cx: &mut App) {
    let mut dirs: Vec<&Path> = paths.iter().filter_map(|p| p.parent()).collect();
    dirs.sort_unstable();
    dirs.dedup();
    for d in dirs {
        read(d.to_path_buf(), None, cx);
    }
}

/// The notes of renamed items go to their new names, in the background.
pub fn renamed(from: &Path, to: &Path, cx: &mut App) {
    if rf_win::ftp::is_remote(from) {
        return;
    }
    let pair = (from.to_path_buf(), to.to_path_buf());
    cx.spawn(async move |cx| {
        let done = cx
            .background_spawn(async move {
                let had = !store::noted(std::slice::from_ref(&pair.0)).is_empty();
                (had.then(|| store::carry(std::slice::from_ref(&pair), false, &hide)), pair)
            })
            .await;
        if let (Some(r), (_, to)) = done {
            if let Err(e) = r {
                log::warn!("notes: a rename could not take its note along: {e}");
            }
            let _ = cx.update(|cx| changed(&[to], cx));
        }
    })
    .detach();
}

/// Whether `path` can have a note: an item in a real folder (not a drive, not on a server or a phone).
pub fn can_have(path: &Path) -> bool {
    path.parent().is_some() && path.file_name().is_some_and(|n| n != store::FILE) && !path.to_string_lossy().starts_with("::") && !rf_win::ftp::is_remote(path)
}

/// Who wrote a note and when, on one line.
fn signature(n: &Note) -> String {
    let when = if n.at > 0 { rf_core::format::datetime(n.at) } else { String::new() };
    [n.by.as_str(), when.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")
}

/// The whole note, for the tooltip.
pub fn tip(n: &Note) -> String {
    let by = signature(n);
    if by.is_empty() { n.text.clone() } else { format!("{}\n{by}", n.text) }
}

/// Reads the note of `path` from the disk (what is kept may be old) and opens the box to write it in.
pub fn edit(path: PathBuf, handle: AnyWindowHandle, cx: &mut App) {
    cx.spawn(async move |cx| {
        let p = path.clone();
        let read = cx.background_spawn(async move { current(&p) }).await;
        let _ = handle.update(cx, |_, window, cx| match read {
            Ok(note) => {
                let (text, message) = note.as_ref().map(|n| (n.text.clone(), signature(n))).unwrap_or_default();
                ask(path, text, note, Some(message).filter(|m| !m.is_empty()), window, cx)
            }
            Err(e) => crate::prompt::notice(t!("Not"), format!("{}\n\n{e}", t!("Bu klasörün notları okunamadı.")), window, cx),
        });
    })
    .detach();
}

fn current(path: &Path) -> std::io::Result<Option<Note>> {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else { return Ok(None) };
    Ok(FolderNotes::load(dir)?.get(&name.to_string_lossy()).cloned())
}

/// The box. `seen` is the note it was opened on: if another person changed it in the meantime theirs is not overwritten unseen.
fn ask(path: PathBuf, text: String, seen: Option<Note>, message: Option<String>, window: &mut Window, cx: &mut App) {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let save = Button::new(t!("Kaydet"), Kind::Primary, move |typed, window, cx| {
        write(path.clone(), typed.unwrap_or_default(), seen.clone(), window.window_handle(), cx);
        Ok(())
    });
    let hint = t!("Notu silmek için kutuyu boşaltın").to_string();
    crate::prompt::show_multiline(format!("{}: {name}", t!("Not")), message, Some((text, hint)), vec![save, Button::cancel()], window, cx);
}

enum Wrote {
    Done(FolderNotes),
    /// Somebody else's note, written after the box was opened.
    Theirs(Option<Note>),
}

fn write(path: PathBuf, text: String, seen: Option<Note>, handle: AnyWindowHandle, cx: &mut App) {
    cx.spawn(async move |cx| {
        let (p, typed, was) = (path.clone(), text.clone(), seen.clone());
        let done = cx
            .background_spawn(async move {
                let (Some(dir), Some(name)) = (p.parent(), p.file_name()) else { return Err(std::io::Error::from(std::io::ErrorKind::InvalidInput)) };
                let name = name.to_string_lossy();
                let by = std::env::var(if cfg!(windows) { "USERNAME" } else { "USER" }).unwrap_or_default();
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
                let mut theirs = None;
                let notes = store::edit(dir, &hide, |n| {
                    let there = n.get(&name).cloned();
                    if there != was {
                        theirs = Some(there);
                    } else if there.as_ref().map_or("", |t| t.text.as_str()) != typed.trim() {
                        n.set(&name, &typed, &by, now);
                    }
                })?;
                Ok(theirs.map_or(Wrote::Done(notes), Wrote::Theirs))
            })
            .await;
        let _ = handle.update(cx, |_, window, cx| match done {
            Ok(Wrote::Done(notes)) => {
                if let Some(dir) = path.parent() {
                    put(dir.to_path_buf(), None, notes, cx);
                }
            }
            // what was typed is never lost: the box comes back with it and says what happened
            Ok(Wrote::Theirs(there)) => {
                let theirs = there.as_ref().map(tip).unwrap_or_else(|| "—".into());
                let message = format!("{}\n\n{theirs}", t!("Bu not siz yazarken değişti. Kaydederseniz şimdiki hâlinin yerine sizinki geçer:"));
                ask(path, text, there, Some(message), window, cx)
            }
            Err(e) => ask(path, text, seen, Some(format!("{}\n{e}", t!("Not kaydedilemedi."))), window, cx),
        });
    })
    .detach();
}
