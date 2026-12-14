//! Two files side by side (Space on two selected files): text and code line by line with their
//! differences, other files as bytes from the first byte that differs. Everything is read and
//! compared off the UI thread.

use std::cell::Cell;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::assets::IconName as L;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_core::filediff::{self, LineDiff, RowKind};

use crate::look::config::LookSettings;
use crate::look::viewer::{Prepared, Probe, Viewer, looks_like_text};
use crate::t;
use crate::theme::{self, Palette};

/// Texts are compared line by line up to this size each; bigger files are compared as bytes.
const TEXT_MAX: u64 = 16 << 20;
/// A line is drawn up to this many characters.
const LINE_CUT: usize = 4000;
/// Bytes rows shown around a difference.
const BYTE_ROWS: u64 = 64;
/// Rows above the difference in that window.
const ROWS_BEFORE: u64 = 4;
const ROW: usize = 16;

pub struct CompareViewer {
    left: PathBuf,
    right: PathBuf,
    view: Option<Entity<CompareView>>,
}

/// The viewer for two files and what the window needs to show it.
pub(crate) fn open(left: &Path, right: &Path, cx: &mut App) -> (Box<dyn Viewer>, Prepared) {
    let mut v = CompareViewer { left: left.to_path_buf(), right: right.to_path_buf(), view: None };
    let prepared = v.prepare_pair(cx);
    (Box::new(v), prepared)
}

impl CompareViewer {
    fn prepare_pair(&mut self, cx: &mut App) -> Prepared {
        self.cleanup();
        let (left, right) = (self.left.clone(), self.right.clone());
        let title = format!("{}  ↔  {}", super::file_name(&left), super::file_name(&right));
        self.view = Some(cx.new(|cx| CompareView::new(left, right, cx)));
        let mut p = Prepared::new((1200.0, 760.0), title);
        p.fit_ratio = 0.9;
        // two files: a drag does not take one of them out of the window
        p.drag_by_body = false;
        p
    }
}

impl Viewer for CompareViewer {
    fn name(&self) -> &'static str {
        "compare"
    }
    fn priority(&self) -> i32 {
        i32::MIN
    }
    /// Never picked for one file: the window makes it for two (`LookWindow::set_pair`).
    fn can_handle(&self, _f: &Probe) -> bool {
        false
    }
    fn prepare(&mut self, _f: &Probe, cx: &mut App) -> Prepared {
        self.prepare_pair(cx)
    }
    fn render(&mut self, _window: &mut Window, _cx: &mut App) -> AnyElement {
        self.view.as_ref().map_or_else(|| div().into_any_element(), |v| v.clone().into_any_element())
    }
    fn on_key(&mut self, key: &str, mods: &Modifiers, window: &mut Window, cx: &mut App) -> bool {
        // Ctrl+S saves the copied blocks, Ctrl+Z takes the last one back (issue 1914)
        if mods.control && !mods.alt && !mods.shift && !mods.platform && matches!(key, "s" | "z") {
            return self.view.as_ref().is_some_and(|v| {
                v.update(cx, |v, cx| {
                    if key == "s" {
                        v.save(false, window, cx);
                    } else {
                        v.undo_copy(cx);
                    }
                    true
                })
            });
        }
        if mods.control || mods.alt || mods.shift || mods.platform {
            return false;
        }
        self.view.as_ref().is_some_and(|v| v.update(cx, |v, cx| v.key(key, cx)))
    }
    fn cleanup(&mut self) {
        self.view = None;
    }
    fn unsaved(&self, cx: &App) -> bool {
        self.view.as_ref().is_some_and(|v| v.read(cx).unsaved())
    }
    fn ask_before_closing(&mut self, cx: &mut App) -> bool {
        self.view.as_ref().is_some_and(|v| {
            v.update(cx, |v, cx| {
                let ask = v.unsaved();
                if ask {
                    v.asking = true;
                    cx.notify();
                }
                ask
            })
        })
    }
}

/// One side of a text comparison: the text and where each line is in it.
struct Side {
    text: String,
    lines: Vec<Range<usize>>,
    encoding: &'static str,
}

impl Side {
    fn read(path: &Path) -> std::io::Result<Side> {
        let bytes = std::fs::read(path)?;
        let (text, encoding) = rf_core::textload::detect_and_decode(&bytes);
        Ok(Side::new(text, encoding))
    }

    fn new(text: String, encoding: &'static str) -> Side {
        let base = text.as_ptr() as usize;
        let lines = filediff::split_lines(&text)
            .iter()
            .map(|l| {
                let start = l.as_ptr() as usize - base;
                start..start + l.len()
            })
            .collect();
        Side { text, lines, encoding }
    }

    fn all(&self) -> Vec<&str> {
        self.lines.iter().map(|r| &self.text[r.clone()]).collect()
    }

    fn line(&self, i: u32) -> &str {
        self.lines.get(i as usize).map_or("", |r| &self.text[r.clone()])
    }
}

struct Texts {
    left: Side,
    right: Side,
    diff: LineDiff,
    /// The two files hold the same bytes.
    identical: bool,
    /// The longest line (characters, as drawn): how far the view scrolls sideways.
    cols: usize,
}

/// Two files as bytes, around the difference being looked at.
struct Bytes {
    sizes: (u64, u64),
    /// The difference shown; `None`: the files are the same.
    at: Option<u64>,
    /// The first byte of the rows shown, and those rows of each file.
    start: u64,
    left: Vec<u8>,
    right: Vec<u8>,
    /// The next difference is being looked for.
    busy: bool,
    /// Nothing differs after the one shown.
    last: bool,
}

enum State {
    Loading,
    Failed(String),
    Text(Box<Texts>),
    Bytes(Box<Bytes>),
}

/// What the background work hands back.
enum Loaded {
    Failed(String),
    Text(Box<Texts>),
    Bytes(Box<Bytes>),
}

pub struct CompareView {
    left: PathBuf,
    right: PathBuf,
    state: State,
    /// Tells the background work that its result is no longer wanted (the window moved on).
    cancelled: Arc<AtomicBool>,
    _task: Option<Task<()>>,
    /// Blocks copied from one file to the other (issue 1914) stay here until saved. What the files hold on the disk (as read,
    /// or as last saved), left and right: a side whose text is not that has changes not saved.
    disk: Option<(String, String)>,
    /// Which sides have changes not saved, left and right.
    dirty: (bool, bool),
    /// The texts before each copy, the last one last: Undo goes back to them.
    undo: Vec<(String, String)>,
    /// A copy is being compared, or the files saved: the buttons wait, as a second copy made from the comparison before it
    /// would put its lines in the wrong place.
    busy: bool,
    /// Why the last save was not made, shown in the bar.
    note: Option<String>,
    /// The window was to close (or show other files) with changes not saved: the bar asks what to do with them.
    asking: bool,
    /// The changes were saved or dropped on the way out: the window closes without asking again.
    leaving: bool,
    // text
    scroll: UniformListScrollHandle,
    byte_scroll: UniformListScrollHandle,
    hunk: Option<usize>,
    hoff: f32,
    view_w: Rc<Cell<f32>>,
}

impl CompareView {
    fn new(left: PathBuf, right: PathBuf, cx: &mut Context<Self>) -> Self {
        let cancelled = Arc::new(AtomicBool::new(false));
        cx.on_release(|v: &mut Self, _| v.cancelled.store(true, Ordering::Relaxed)).detach();
        let (l, r, c) = (left.clone(), right.clone(), cancelled.clone());
        let work = cx.background_spawn(async move { load(&l, &r, &c) });
        let task = cx.spawn(async move |this, cx| {
            let loaded = work.await;
            let _ = this.update(cx, |v, cx| v.loaded(loaded, 0, cx));
        });
        Self {
            left,
            right,
            state: State::Loading,
            cancelled,
            _task: Some(task),
            disk: None,
            dirty: (false, false),
            undo: Vec::new(),
            busy: false,
            note: None,
            asking: false,
            leaving: false,
            scroll: UniformListScrollHandle::new(),
            byte_scroll: UniformListScrollHandle::new(),
            hunk: None,
            hoff: 0.0,
            view_w: Rc::new(Cell::new(0.0)),
        }
    }

    /// `at`: the change to show, the first one when the files are opened; after a copy, the one that was there (issue 1914).
    fn loaded(&mut self, loaded: Option<Loaded>, at: usize, cx: &mut Context<Self>) {
        let Some(loaded) = loaded else { return };
        self.state = match loaded {
            Loaded::Failed(e) => State::Failed(e),
            Loaded::Text(t) => {
                let disk = self.disk.get_or_insert_with(|| (t.left.text.clone(), t.right.text.clone()));
                self.dirty = (t.left.text != disk.0, t.right.text != disk.1);
                self.hunk = t.diff.hunks.len().checked_sub(1).map(|last| at.min(last));
                if let Some(h) = self.hunk {
                    self.scroll.scroll_to_item(t.diff.hunks[h], ScrollStrategy::Center);
                }
                State::Text(t)
            }
            Loaded::Bytes(b) => State::Bytes(b),
        };
        cx.notify();
    }

    /// An arrow key. Every arrow is taken: in rustyfiles it would move the list's selection, and
    /// the window would leave the comparison for that one file.
    fn key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        if !matches!(key, "up" | "down" | "left" | "right") {
            return false;
        }
        if let State::Text(t) = &self.state {
            let n = t.diff.hunks.len();
            if n > 0 {
                let next = match (self.hunk, key) {
                    (None, _) => 0,
                    (Some(h), "down") => (h + 1).min(n - 1),
                    (Some(h), "up") => h.saturating_sub(1),
                    (Some(h), _) => h,
                };
                self.hunk = Some(next);
                self.scroll.scroll_to_item(t.diff.hunks[next], ScrollStrategy::Center);
            }
        } else if matches!(self.state, State::Bytes(_)) {
            match key {
                "down" => self.next_difference(cx),
                "up" => self.first_difference(cx),
                _ => {}
            }
        }
        cx.notify();
        true
    }

    /// Changes not saved, unless they were just saved or dropped on the way out (issue 1914).
    fn unsaved(&self) -> bool {
        !self.leaving && (self.dirty.0 || self.dirty.1)
    }

    /// The change the arrows went to, copied over the other side's lines (issue 1914): `to_right`, the left file's lines go to
    /// the right one. Only here: the files are written by Save.
    fn copy_block(&mut self, to_right: bool, cx: &mut Context<Self>) {
        let (State::Text(t), Some(h)) = (&self.state, self.hunk) else { return };
        if self.busy {
            return;
        }
        let Some(text) = filediff::copy_block(&t.left.text, &t.right.text, &t.diff, h, if to_right { filediff::Side::Left } else { filediff::Side::Right }) else { return };
        let before = (t.left.text.clone(), t.right.text.clone());
        let after = if to_right { (before.0.clone(), text) } else { (text, before.1.clone()) };
        self.undo.push(before);
        self.compare_texts(after, h, cx);
    }

    /// The texts as they were before the last copy (issue 1914).
    fn undo_copy(&mut self, cx: &mut Context<Self>) {
        if self.busy || !matches!(self.state, State::Text(_)) {
            return;
        }
        let Some(before) = self.undo.pop() else { return };
        let at = self.hunk.unwrap_or(0);
        self.compare_texts(before, at, cx);
    }

    /// The texts after a copy or an undo, compared again off the UI thread. They take the place of the ones shown together with
    /// their comparison, never one without the other: the rows of a comparison point into its texts.
    fn compare_texts(&mut self, (left, right): (String, String), at: usize, cx: &mut Context<Self>) {
        let State::Text(t) = &self.state else { return };
        let (le, re) = (t.left.encoding, t.right.encoding);
        self.busy = true;
        self.note = None;
        let c = self.cancelled.clone();
        let work = cx.background_spawn(async move {
            texts(Side::new(left, le), Side::new(right, re), |_, l, r| l.text == r.text && l.encoding == r.encoding, &c)
        });
        self._task = Some(cx.spawn(async move |this, cx| {
            let t = work.await;
            let _ = this.update(cx, |v, cx| {
                v.busy = false;
                v.loaded(t.map(Loaded::Text), at, cx);
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// The files with changes written (Save, Ctrl+S), each in its own encoding and line breaks (issue 1914). A file changed on the
    /// disk since it was read, or whose encoding cannot be kept, is not written, and the bar says why. `then_close`: the window
    /// closes once every file is saved.
    fn save(&mut self, then_close: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (State::Text(t), Some(disk)) = (&self.state, &self.disk) else { return };
        if self.busy {
            return;
        }
        let mut jobs = Vec::new();
        if self.dirty.0 {
            jobs.push((false, self.left.clone(), disk.0.clone(), t.left.text.clone()));
        }
        if self.dirty.1 {
            jobs.push((true, self.right.clone(), disk.1.clone(), t.right.text.clone()));
        }
        self.busy = true;
        self.note = None;
        let work = cx.background_spawn(async move {
            jobs.into_iter().map(|(right, path, read, text)| (right, write_text(&path, &read, &text).map(|()| text))).collect::<Vec<_>>()
        });
        self._task = Some(cx.spawn_in(window, async move |this, cx| {
            let done = work.await;
            let _ = this.update_in(cx, |v, window, cx| {
                v.busy = false;
                let mut failed = Vec::new();
                for (right, r) in done {
                    match (r, &mut v.disk) {
                        (Ok(text), Some(d)) if right => d.1 = text,
                        (Ok(text), Some(d)) => d.0 = text,
                        (Ok(_), None) => {}
                        (Err(e), _) => failed.push(e),
                    }
                }
                if let (State::Text(t), Some(d)) = (&v.state, &v.disk) {
                    v.dirty = (t.left.text != d.0, t.right.text != d.1);
                }
                if !failed.is_empty() {
                    v.note = Some(failed.join(" · "));
                } else if then_close {
                    v.leaving = true;
                    window.remove_window();
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// The window closes and the changes not saved go (issue 1914).
    fn drop_and_close(&mut self, window: &mut Window) {
        self.leaving = true;
        window.remove_window();
    }

    fn next_difference(&mut self, cx: &mut Context<Self>) {
        let State::Bytes(b) = &mut self.state else { return };
        let Some(at) = b.at else { return };
        if b.busy || b.last {
            return;
        }
        b.busy = true;
        let (l, r, c) = (self.left.clone(), self.right.clone(), self.cancelled.clone());
        let work = cx.background_spawn(async move { next_window(&l, &r, at, &c) });
        self._task = Some(cx.spawn(async move |this, cx| {
            let r = work.await;
            let _ = this.update(cx, |v, cx| {
                if let State::Bytes(b) = &mut v.state {
                    b.busy = false;
                    match r {
                        Ok(Some((start, left, right, at))) => {
                            (b.start, b.left, b.right, b.at) = (start, left, right, Some(at));
                            v.byte_scroll.scroll_to_item(0, ScrollStrategy::Top);
                        }
                        Ok(None) => b.last = true,
                        Err(e) => log::warn!("look compare: next difference: {e}"),
                    }
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    fn first_difference(&mut self, cx: &mut Context<Self>) {
        let State::Bytes(b) = &mut self.state else { return };
        if b.busy || b.at.is_none() {
            return;
        }
        b.busy = true;
        let (l, r, c) = (self.left.clone(), self.right.clone(), self.cancelled.clone());
        let work = cx.background_spawn(async move { load_bytes(&l, &r, &c) });
        self._task = Some(cx.spawn(async move |this, cx| {
            let loaded = work.await;
            let _ = this.update(cx, |v, cx| {
                if let Some(Loaded::Bytes(b)) = loaded {
                    v.state = State::Bytes(b);
                    v.byte_scroll.scroll_to_item(0, ScrollStrategy::Top);
                } else if let State::Bytes(b) = &mut v.state {
                    b.busy = false;
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Text,
    Bytes,
}

fn kind_of(probe: &Probe) -> Kind {
    let size = std::fs::metadata(&probe.path).map_or(u64::MAX, |m| m.len());
    if size <= TEXT_MAX && looks_like_text(&probe.head) { Kind::Text } else { Kind::Bytes }
}

/// Writes `text` (blocks copied in, issue 1914) over `path`, which was read (or last saved) as `read`. Nothing is written when
/// the file no longer holds that, or when its encoding would not give exactly its bytes back or cannot hold `text`.
fn write_text(path: &Path, read: &str, text: &str) -> Result<(), String> {
    let name = super::file_name(path);
    let before = std::fs::read(path).map_err(|e| format!("{name}: {e}"))?;
    if rf_core::textload::detect_and_decode(&before).0 != read {
        return Err(format!("{name}: {}", t!("açıldıktan sonra değişti; kaydedilmedi")));
    }
    let after = match (rf_core::textload::encode_like(read, &before), rf_core::textload::encode_like(text, &before)) {
        (Some(same), Some(after)) if same == before => after,
        _ => return Err(format!("{name}: {}", t!("kodlaması korunamıyor; kaydedilmedi"))),
    };
    std::fs::write(path, &after).map_err(|e| format!("{name}: {e}"))
}

/// Reads and compares the two files (the background executor). `None` when given up.
fn load(left: &Path, right: &Path, cancelled: &AtomicBool) -> Option<Loaded> {
    let (pl, pr) = (Probe::read(left), Probe::read(right));
    if pl.is_dir || pr.is_dir {
        return Some(Loaded::Failed(t!("Klasörler burada karşılaştırılmaz").into()));
    }
    for p in [&pl, &pr] {
        if !p.exists {
            return Some(Loaded::Failed(format!("{}: {}", super::file_name(&p.path), t!("dosya yok"))));
        }
    }
    let r = match (kind_of(&pl), kind_of(&pr)) {
        (Kind::Text, Kind::Text) => load_text(left, right, cancelled),
        _ => load_bytes(left, right, cancelled),
    };
    if cancelled.load(Ordering::Relaxed) { None } else { r }
}

fn failed(e: impl std::fmt::Display) -> Loaded {
    Loaded::Failed(format!("{}: {e}", t!("Bu dosyalar karşılaştırılamadı")))
}

fn load_text(left: &Path, right: &Path, cancelled: &AtomicBool) -> Option<Loaded> {
    let (l, r) = match (Side::read(left), Side::read(right)) {
        (Ok(l), Ok(r)) => (l, r),
        (Err(e), _) | (_, Err(e)) => return Some(failed(e)),
    };
    let same = |diff: &LineDiff, _: &Side, _: &Side| diff.is_same() && same_bytes(left, right, cancelled).unwrap_or(false);
    texts(l, r, same, cancelled).map(Loaded::Text)
}

/// Two texts compared; `identical`: whether they are the same file content, once their lines are the same.
fn texts(l: Side, r: Side, identical: impl FnOnce(&LineDiff, &Side, &Side) -> bool, cancelled: &AtomicBool) -> Option<Box<Texts>> {
    let diff = filediff::diff_lines(&l.all(), &r.all(), &|| cancelled.load(Ordering::Relaxed))?;
    let identical = identical(&diff, &l, &r);
    let width = |s: &Side| s.lines.iter().map(|r| s.text[r.clone()].chars().count()).max().unwrap_or(0);
    let cols = width(&l).max(width(&r)).min(LINE_CUT);
    Some(Box::new(Texts { left: l, right: r, diff, identical, cols }))
}

fn text_button(id: &'static str, label: SharedString, p: &Palette) -> Stateful<Div> {
    div()
        .id(id)
        .flex_shrink_0()
        .px_2()
        .py_1()
        .rounded(theme::RADIUS_SM)
        .border_1()
        .border_color(p.border)
        .hover(|s| s.bg(p.hover))
        .active(|s| s.bg(p.pressed))
        .child(label)
}

fn same_bytes(left: &Path, right: &Path, cancelled: &AtomicBool) -> std::io::Result<bool> {
    if std::fs::metadata(left)?.len() != std::fs::metadata(right)?.len() {
        return Ok(false);
    }
    let first = filediff::first_difference(&mut File::open(left)?, &mut File::open(right)?, &|| cancelled.load(Ordering::Relaxed))?;
    Ok(first.is_none())
}

type ByteWindow = (u64, Vec<u8>, Vec<u8>, u64);

/// The difference after the one at `at`, with the rows around it.
fn next_window(left: &Path, right: &Path, at: u64, cancelled: &AtomicBool) -> std::io::Result<Option<ByteWindow>> {
    let next = filediff::next_difference(&mut File::open(left)?, &mut File::open(right)?, at, &|| cancelled.load(Ordering::Relaxed))?;
    next.map(|n| window_at(left, right, n)).transpose()
}

/// The rows of each file around the difference at `at`: (first byte shown, left, right, `at`).
fn window_at(left: &Path, right: &Path, at: u64) -> std::io::Result<ByteWindow> {
    let start = (at / ROW as u64).saturating_sub(ROWS_BEFORE) * ROW as u64;
    let read = |p: &Path| -> std::io::Result<Vec<u8>> {
        let mut f = File::open(p)?;
        f.seek(SeekFrom::Start(start))?;
        let mut buf = Vec::new();
        f.take(BYTE_ROWS * ROW as u64).read_to_end(&mut buf)?;
        Ok(buf)
    };
    Ok((start, read(left)?, read(right)?, at))
}

fn load_bytes(left: &Path, right: &Path, cancelled: &AtomicBool) -> Option<Loaded> {
    let work = || -> std::io::Result<Loaded> {
        let sizes = (std::fs::metadata(left)?.len(), std::fs::metadata(right)?.len());
        let first = filediff::first_difference(&mut File::open(left)?, &mut File::open(right)?, &|| cancelled.load(Ordering::Relaxed))?;
        let (start, l, r) = match first {
            Some(at) => {
                let (s, l, r, _) = window_at(left, right, at)?;
                (s, l, r)
            }
            None => (0, Vec::new(), Vec::new()),
        };
        Ok(Loaded::Bytes(Box::new(Bytes { sizes, at: first, start, left: l, right: r, busy: false, last: false })))
    };
    match work() {
        Ok(l) => Some(l),
        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => None,
        Err(e) => Some(failed(e)),
    }
}

/// One row of bytes as hex ("00 01 … 07  08 … 0F") and as characters, each with the ranges of
/// the bytes that differ from `other` (a byte past `other`'s end differs). Pure.
pub(crate) fn hex_row(bytes: &[u8], other: &[u8]) -> (String, Vec<Range<usize>>, String, Vec<Range<usize>>) {
    let mut hex = String::with_capacity(ROW * 3 + 1);
    let (mut hex_marks, mut text_marks) = (Vec::new(), Vec::new());
    let mut text = String::with_capacity(ROW * 2);
    for i in 0..ROW {
        if i == 8 {
            hex.push(' ');
        }
        let Some(&b) = bytes.get(i) else {
            hex.push_str("   ");
            continue;
        };
        let differs = other.get(i) != Some(&b);
        let at = hex.len();
        hex.push_str(&format!("{b:02X} "));
        let t = text.len();
        text.push(if (0x20..0x7f).contains(&b) { b as char } else { '·' });
        if differs {
            hex_marks.push(at..at + 2);
            text_marks.push(t..text.len());
        }
    }
    let trimmed = hex.trim_end().len();
    hex.truncate(trimmed);
    (hex, hex_marks, text, text_marks)
}

fn mark(color: Hsla) -> HighlightStyle {
    HighlightStyle { background_color: Some(color), ..Default::default() }
}

/// Red-ish and green-ish washes for what one side has and the other has not, a stronger one for
/// the part of a changed line that changed.
#[derive(Clone, Copy)]
struct Washes {
    removed: Hsla,
    added: Hsla,
    removed_strong: Hsla,
    added_strong: Hsla,
    empty: Hsla,
}

impl Washes {
    fn of(p: &Palette) -> Washes {
        let a = if p.dark { 0.22 } else { 0.16 };
        Washes {
            removed: hsla(0.0, 0.75, 0.55, a),
            added: hsla(0.36, 0.6, 0.45, a),
            removed_strong: hsla(0.0, 0.85, 0.55, a * 2.4),
            added_strong: hsla(0.36, 0.7, 0.45, a * 2.4),
            empty: p.hover,
        }
    }
}

/// A line as drawn: tabs as four spaces, cut when very long; `span` follows.
fn shown_line(line: &str, span: Option<Range<usize>>) -> (String, Option<Range<usize>>) {
    let mut line = line;
    if line.chars().count() > LINE_CUT {
        let cut = line.char_indices().nth(LINE_CUT).map_or(line.len(), |(i, _)| i);
        line = &line[..cut];
    }
    let span = span.map(|r| r.start.min(line.len())..r.end.min(line.len()));
    let (text, spans) = super::text::expand_tabs(line, &span.into_iter().map(|r| (r, 0)).collect::<Vec<_>>());
    (text, spans.into_iter().next().map(|(r, _)| r))
}

fn tool_button(id: &'static str, icon: L, tip: SharedString, enabled: bool, p: &Palette) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(28.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(theme::RADIUS_SM)
        .when(enabled, |d| d.hover(|s| s.bg(p.hover)).active(|s| s.bg(p.pressed)))
        .when(!enabled, |d| d.opacity(0.4))
        .child(Icon::new(icon).size(px(15.)))
        .tooltip(move |w, cx| gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(w, cx))
}

fn bar(p: &Palette) -> Div {
    h_flex().px_3().h(px(38.)).flex_shrink_0().gap_3().items_center().border_b_1().border_color(p.divider).text_sm()
}

impl CompareView {
    fn render_text(&mut self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let State::Text(t) = &self.state else { return div().into_any_element() };
        let s = cx.global::<LookSettings>();
        let font_size = s.look_text_font_size.clamp(6.0, 72.0);
        let font: SharedString = if s.look_text_font.trim().is_empty() { "Cascadia Mono".into() } else { s.look_text_font.clone().into() };
        let row_h = px((font_size * 1.45).round());
        let lines = t.left.lines.len().max(t.right.lines.len()).max(1);
        let digits = (lines as f64).log10().floor() as usize + 1;
        let gutter = font_size * 0.62 * digits.max(3) as f32 + 14.0;
        let char_w = font_size * 0.6;
        let half_w = (self.view_w.get() - 1.0) / 2.0;
        let max_off = (t.cols as f32 * char_w + gutter + 24.0 - half_w).max(0.0);
        self.hoff = self.hoff.clamp(0.0, max_off);
        let hunks = t.diff.hunks.len();
        let summary = if t.identical {
            t!("Dosyalar aynı").to_string()
        } else if t.diff.is_same() {
            t!("Metin aynı; dosyalar yalnız satır sonlarında ya da kodlamada ayrılıyor").to_string()
        } else {
            t!("{n} değişiklik · +{added} −{removed} satır")
                .replace("{n}", &hunks.to_string())
                .replace("{added}", &t.diff.added.to_string())
                .replace("{removed}", &t.diff.removed.to_string())
        };
        let at = self.hunk.map(|h| format!("{} / {hunks}", h + 1));
        let coarse = t.diff.coarse;
        let (can_copy, can_undo) = (self.hunk.is_some() && !self.busy, !self.undo.is_empty() && !self.busy);
        let can_save = (self.dirty.0 || self.dirty.1) && !self.busy;
        let names = |path: &Path, side: &Side, dirty: bool| {
            h_flex()
                .flex_1()
                .min_w_0()
                .gap_2()
                .px_3()
                .child(div().min_w_0().truncate().child(super::file_name(path)))
                .child(div().flex_shrink_0().text_color(p.text_tertiary).child(side.encoding))
                // changes not saved (issue 1914)
                .when(dirty, |d| d.child(div().flex_shrink_0().text_color(p.accent).child(t!("değiştirildi, kaydedilmedi"))))
        };
        let head = h_flex()
            .h(px(28.))
            .flex_shrink_0()
            .items_center()
            .border_b_1()
            .border_color(p.divider)
            .text_xs()
            .text_color(p.text_secondary)
            .child(names(&self.left, &t.left, self.dirty.0))
            .child(div().w(px(1.)).h_full().bg(p.divider))
            .child(names(&self.right, &t.right, self.dirty.1));
        // the window was to close with changes not saved (issue 1914)
        let ask = self.asking.then(|| {
            bar(p)
                .child(div().flex_1().min_w_0().truncate().child(t!("Bu dosyalarda kaydedilmemiş değişiklikler var")))
                .child(text_button("cmp-save-close", t!("Kaydet ve kapat").into(), p).on_click(cx.listener(|v, _, window, cx| {
                    v.asking = false;
                    v.save(true, window, cx);
                })))
                .child(text_button("cmp-drop-close", t!("Kaydetmeden kapat").into(), p).on_click(cx.listener(|v, _, window, _| v.drop_and_close(window))))
                .child(text_button("cmp-ask-cancel", t!("İptal").into(), p).on_click(cx.listener(|v, _, _, cx| {
                    v.asking = false;
                    cx.notify();
                })))
        });
        let top = bar(p)
            .child(div().flex_1().min_w_0().truncate().text_color(p.text_secondary).child(summary))
            .when(coarse, |d| {
                d.child(
                    div()
                        .flex_shrink_0()
                        .text_xs()
                        .text_color(p.text_tertiary)
                        .child(t!("Çok fazla fark var: ortadaki bölüm satır satır eşlenmedi")),
                )
            })
            .when_some(at, |d, at| d.child(div().flex_shrink_0().text_xs().text_color(p.text_tertiary).child(at)))
            .child(tool_button("cmp-prev", L::ChevronUp, t!("Önceki değişiklik (↑)").into(), hunks > 0, p).on_click(cx.listener(|v, _, _, cx| {
                v.key("up", cx);
            })))
            .child(tool_button("cmp-next", L::ChevronDown, t!("Sonraki değişiklik (↓)").into(), hunks > 0, p).on_click(cx.listener(|v, _, _, cx| {
                v.key("down", cx);
            })))
            // the change the arrows went to, copied into one side or the other, then saved (issue 1914)
            .when_some(self.note.clone(), |d, note| d.child(div().flex_shrink_0().text_xs().text_color(p.danger).child(note)))
            .child(
                tool_button("cmp-to-left", L::ArrowLeft, t!("Bu değişikliği şuraya kopyala: {name}").replace("{name}", &super::file_name(&self.left)).into(), can_copy, p)
                    .on_click(cx.listener(|v, _, _, cx| v.copy_block(false, cx))),
            )
            .child(
                tool_button("cmp-to-right", L::ArrowRight, t!("Bu değişikliği şuraya kopyala: {name}").replace("{name}", &super::file_name(&self.right)).into(), can_copy, p)
                    .on_click(cx.listener(|v, _, _, cx| v.copy_block(true, cx))),
            )
            .child(tool_button("cmp-undo", L::Undo2, t!("Son kopyalamayı geri al (Ctrl+Z)").into(), can_undo, p).on_click(cx.listener(|v, _, _, cx| v.undo_copy(cx))))
            .child(tool_button("cmp-save", L::Save, t!("Kaydet (Ctrl+S)").into(), can_save, p).on_click(cx.listener(|v, _, window, cx| v.save(false, window, cx))));
        let rows = t.diff.rows.len();
        let w = Washes::of(p);
        let (text_c, num_c, accent) = (p.text, p.text_tertiary, p.accent);
        let vw = self.view_w.clone();
        let hoff = self.hoff;
        let list = uniform_list("compare-rows", rows, cx.processor(move |this, range: Range<usize>, _window, _cx| {
            let State::Text(t) = &this.state else { return Vec::new() };
            // the rows of the change the arrows went to, marked at the edge
            let current = this.hunk.and_then(|h| {
                let start = *t.diff.hunks.get(h)?;
                let end = t.diff.rows[start..].iter().position(|r| r.kind == RowKind::Same).map_or(t.diff.rows.len(), |n| start + n);
                Some(start..end)
            });
            range
                .map(|i| {
                    let row = t.diff.rows[i];
                    let (lt, rt) = (row.left.map(|n| t.left.line(n)), row.right.map(|n| t.right.line(n)));
                    let spans = match (row.kind, lt, rt) {
                        (RowKind::Changed, Some(a), Some(b)) => {
                            let (x, y) = filediff::changed_span(a, b);
                            (Some(x), Some(y))
                        }
                        _ => (None, None),
                    };
                    let (bg_l, bg_r, strong_l, strong_r) = match row.kind {
                        RowKind::Same => (None, None, None, None),
                        RowKind::Changed => (Some(w.removed), Some(w.added), Some(w.removed_strong), Some(w.added_strong)),
                        RowKind::Removed => (Some(w.removed), Some(w.empty), None, None),
                        RowKind::Added => (Some(w.empty), Some(w.added), None, None),
                    };
                    let half = |number: Option<u32>, line: Option<&str>, span: Option<Range<usize>>, bg: Option<Hsla>, strong: Option<Hsla>| {
                        let (text, span) = shown_line(line.unwrap_or(""), span);
                        let highlights: Vec<(Range<usize>, HighlightStyle)> = match (span, strong) {
                            (Some(r), Some(c)) if !r.is_empty() => vec![(r, mark(c))],
                            _ => Vec::new(),
                        };
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_hidden()
                            .when_some(bg, |d, bg| d.bg(bg))
                            .child(
                                div()
                                    .w(px(gutter))
                                    .flex_shrink_0()
                                    .pr_3()
                                    .text_right()
                                    .text_color(num_c)
                                    .child(number.map(|n| (n + 1).to_string()).unwrap_or_default()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_color(text_c)
                                    .child(div().whitespace_nowrap().ml(px(-hoff)).child(StyledText::new(text).with_highlights(highlights))),
                            )
                    };
                    let marked = current.as_ref().is_some_and(|r| r.contains(&i));
                    h_flex()
                        .w_full()
                        .h(row_h)
                        .child(div().w(px(3.)).h_full().flex_shrink_0().when(marked, |d| d.bg(accent)))
                        .child(half(row.left, lt, spans.0, bg_l, strong_l))
                        .child(div().w(px(1.)).h_full().flex_shrink_0().bg(num_c).opacity(0.35))
                        .child(half(row.right, rt, spans.1, bg_r, strong_r))
                        .into_any_element()
                })
                .collect()
        }))
        .track_scroll(&self.scroll)
        .flex_1();
        v_flex()
            .size_full()
            .bg(p.content_bg)
            .child(top)
            .children(ask)
            .child(head)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .font_family(font)
                    .text_size(px(font_size))
                    .line_height(row_h)
                    // Shift+wheel or a sideways swipe scrolls long lines on both sides together
                    .on_scroll(cx.listener(move |this, ev: &ScrollEvent, _, cx| {
                        let d = ev.delta.pixel_delta(row_h);
                        let sideways = if ev.modifiers.shift { f32::from(d.y) } else { f32::from(d.x) };
                        if sideways != 0.0 {
                            this.hoff = (this.hoff - sideways).clamp(0.0, max_off);
                            cx.notify();
                            cx.stop_propagation();
                        }
                    }))
                    .child(canvas(move |b, _, _| vw.set(f32::from(b.size.width)), |_, _, _, _| {}).absolute().top_0().left_0().size_full())
                    .child(v_flex().size_full().child(list)),
            )
            .into_any_element()
    }

    fn render_bytes(&mut self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let State::Bytes(b) = &self.state else { return div().into_any_element() };
        let sizes = format!("{}  ↔  {}", rf_core::format::size(b.sizes.0), rf_core::format::size(b.sizes.1));
        let status = match b.at {
            None => format!("{} · {}", t!("Dosyalar aynı"), rf_core::format::size(b.sizes.0)),
            Some(at) => format!("{} · {sizes}", t!("Fark: {at}. bayt (0x{hex})").replace("{at}", &at.to_string()).replace("{hex}", &format!("{at:X}"))),
        };
        let has = b.at.is_some();
        let top = bar(p)
            .child(div().flex_1().min_w_0().truncate().text_color(p.text_secondary).child(status))
            .when(b.busy, |d| d.child(Icon::new(L::LoaderCircle).size(px(14.)).text_color(p.text_tertiary)))
            .when(b.last, |d| d.child(div().flex_shrink_0().text_xs().text_color(p.text_tertiary).child(t!("Başka fark yok"))))
            .child(tool_button("cmp-first", L::ChevronsUp, t!("İlk fark (↑)").into(), has, p).on_click(cx.listener(|v, _, _, cx| v.first_difference(cx))))
            .child(
                tool_button("cmp-next-byte", L::ChevronDown, t!("Sonraki fark (↓)").into(), has && !b.last, p)
                    .on_click(cx.listener(|v, _, _, cx| v.next_difference(cx))),
            );
        let mono = || div().font_family("Cascadia Mono").text_size(px(13.));
        let (text_c, dim_c, faint_c) = (p.text, p.text_secondary, p.text_tertiary);
        let w = Washes::of(p);
        let names = h_flex()
            .px_4()
            .h(px(28.))
            .flex_shrink_0()
            .gap_6()
            .items_center()
            .border_b_1()
            .border_color(p.divider)
            .text_xs()
            .text_color(dim_c)
            .child(mono().w(px(76.)).text_color(faint_c).child(t!("Ofset")))
            .child(div().w(px(540.)).truncate().child(super::file_name(&self.left)))
            .child(div().flex_1().min_w_0().truncate().child(super::file_name(&self.right)));
        let rows = b.left.len().max(b.right.len()).div_ceil(ROW);
        let list = uniform_list("compare-bytes", rows, cx.processor(move |this, range: Range<usize>, _window, _cx| {
            let State::Bytes(b) = &this.state else { return Vec::new() };
            range
                .map(|r| {
                    let slice = |v: &[u8]| v[(r * ROW).min(v.len())..((r + 1) * ROW).min(v.len())].to_vec();
                    let (l, rr) = (slice(&b.left), slice(&b.right));
                    let side = |mine: &[u8], other: &[u8], wash: Hsla| {
                        let (hex, hm, text, tm) = hex_row(mine, other);
                        let hl = hm.into_iter().map(|r| (r, mark(wash))).collect::<Vec<_>>();
                        let tl = tm.into_iter().map(|r| (r, mark(wash))).collect::<Vec<_>>();
                        h_flex()
                            .gap_4()
                            .child(mono().w(px(400.)).text_color(text_c).child(StyledText::new(hex).with_highlights(hl)))
                            .child(mono().w(px(124.)).text_color(dim_c).child(StyledText::new(text).with_highlights(tl)))
                    };
                    h_flex()
                        .px_4()
                        .h(px(22.))
                        .gap_6()
                        .items_center()
                        .child(mono().w(px(76.)).text_color(faint_c).child(format!("{:08X}", b.start + (r * ROW) as u64)))
                        .child(side(&l, &rr, w.removed_strong))
                        .child(side(&rr, &l, w.added_strong))
                        .into_any_element()
                })
                .collect()
        }))
        .track_scroll(&self.byte_scroll)
        .flex_1();
        v_flex().size_full().bg(p.content_bg).child(top).when(has, |d| d.child(names).child(list)).into_any_element()
    }
}

impl Render for CompareView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window);
        match &self.state {
            State::Loading => v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap_2()
                .bg(p.content_bg)
                .child(Icon::new(L::LoaderCircle).size(px(20.)).text_color(p.text_secondary))
                .child(div().text_sm().text_color(p.text_secondary).child(t!("Karşılaştırılıyor…")))
                .into_any_element(),
            State::Failed(e) => div().size_full().p_4().bg(p.content_bg).text_color(p.danger).child(e.clone()).into_any_element(),
            State::Text(_) => self.render_text(&p, cx),
            State::Bytes(_) => self.render_bytes(&p, cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{hex_row, shown_line};

    #[test]
    fn hex_rows_mark_the_bytes_that_differ() {
        let (hex, marks, text, text_marks) = hex_row(b"abcdefghij", b"abXdefghiJ");
        assert_eq!(hex, "61 62 63 64 65 66 67 68  69 6A");
        assert_eq!(marks.iter().map(|r| &hex[r.clone()]).collect::<Vec<_>>(), ["63", "6A"]);
        assert_eq!(text, "abcdefghij");
        assert_eq!(text_marks.iter().map(|r| &text[r.clone()]).collect::<Vec<_>>(), ["c", "j"]);
        // past the other file's end every byte differs; a control byte is a dot
        let (hex, marks, text, _) = hex_row(&[0x41, 0x00], &[0x41]);
        assert_eq!(hex, "41 00");
        assert_eq!(marks, [3..5]);
        assert_eq!(text, "A·");
        assert!(hex_row(&[], &[1, 2]).1.is_empty());
    }

    #[test]
    fn a_shown_line_keeps_its_changed_part_after_tabs() {
        let (line, span) = shown_line("\tx = 1", Some(5..6));
        assert_eq!(line, "    x = 1");
        assert_eq!(&line[span.unwrap()], "1");
        let long = "é".repeat(super::LINE_CUT + 10);
        let (line, span) = shown_line(&long, Some(0..long.len()));
        assert_eq!(line.chars().count(), super::LINE_CUT);
        assert_eq!(span.unwrap(), 0..line.len());
    }
}
