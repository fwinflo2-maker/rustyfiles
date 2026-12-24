//! The text rustyfiles reads from a Word, Excel or PowerPoint file (`rf_win::docs`), drawn for the preview pane and Quick Look.
//!
//! Its prose is laid out paragraph by paragraph and each table as a grid of its own. A workbook shows one sheet at a time, under
//! tabs. Every paragraph and every cell takes part in the window's text selection, so text can be selected and copied across them.
//! A find box at the top right marks every match and goes from one to the next, switching sheets on the way. The text can be zoomed
//! with the buttons beside it, with Ctrl and the wheel (a touchpad's pinch arrives as that), or with Ctrl and + / - / 0.
//!
//! The view keeps its own scrolling: a workbook's sheet scrolls both ways at once (a touchpad can move it diagonally), and a Word
//! text scrolls down, each of its tables sideways under a bar of its own. The pictures of a Word text are read from the file after it. The caller gives it a box of a fixed height.

use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::*;
use rf_ui::input::{InputEvent, InputState};
use rf_ui::scrollbar::{Scrollbar, ScrollbarMode};
use rf_ui::selection::SelectableText;
use rf_ui::{FluentBuilder as _, Icon, IconName as L, h_flex, v_flex};

use crate::t;
use crate::theme::{self, Palette};

mod page;
mod slide;

use page::Paper;

/// The zoom steps, as a browser has them.
pub(crate) const ZOOMS: [f32; 13] = [0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0];
pub(crate) const ZOOM_100: usize = 5;
/// The room left and right of a cell's text, together.
const CELL_PAD: f32 = 20.0;
/// How far Ctrl and the wheel must turn for one zoom step: a mouse's notch is about this much.
pub(crate) const ZOOM_TURN_PX: f32 = 40.0;
/// How far two fingers must spread (12 %) for one zoom step, as the file list's pinch (`folder_view`).
pub(crate) const PINCH_STEP: f32 = 0.12;
/// More matches than this are not marked (a single letter in a big sheet): the count says so.
const MAX_HITS: usize = 2000;
/// A longer Office text than this is taken apart off the interface thread.
const OFF_THREAD: usize = 256 << 10;
/// The memory the pictures of one Word text may take together. They are kept at twice their size on the page (for zooming and sharp
/// screens); a text with so many that this is not enough has them all, less sharp.
const PICTURES_MAX: f32 = (128 << 20) as f32;
/// The size of ordinary text in a Word file (11 pt) in pixels: pictures are drawn as much smaller as the text is.
const WORD_PX: f32 = 14.67;

/// The text of one Office file (`file`, for its pictures), drawn by an `OfficeView` kept under `id` (one per place it is shown), at
/// `base_px` for 100 %.
#[allow(clippy::too_many_arguments)]
pub fn office_view(id: &'static str, file: &Path, text: &SharedString, sheet: bool, p: &Palette, base_px: f32, window: &mut Window, cx: &mut App) -> AnyElement {
    office_view_entity(id, file, text, sheet, p, base_px, window, cx).into_any_element()
}

/// [`office_view`] as the view itself, for a window that has to know whether its find box has the keyboard
/// ([`OfficeView::has_keys`]).
#[allow(clippy::too_many_arguments)]
pub(crate) fn office_view_entity(id: &'static str, file: &Path, text: &SharedString, sheet: bool, p: &Palette, base_px: f32, window: &mut Window, cx: &mut App) -> Entity<OfficeView> {
    let view = window.use_keyed_state(id, cx, |window, cx| OfficeView::new(id, window, cx));
    view.update(cx, |v, cx| v.set(file, text, sheet, *p, base_px, cx));
    view
}

/// A CSV or TSV file (its extension `ext`) drawn as one sheet of a workbook: the same grid, find box, selection and zoom as an Excel
/// file. It had a small table of its own that could not be searched, selected or zoomed (the user: "does this cover CSVs too?").
/// `cut`: the text is only the start of the file. Its separator is guessed and its cells are split off the interface thread: a file
/// of many megabytes takes a moment.
#[allow(clippy::too_many_arguments)]
pub fn csv_view(id: &'static str, text: &SharedString, ext: &str, cut: bool, p: &Palette, base_px: f32, window: &mut Window, cx: &mut App) -> AnyElement {
    csv_view_entity(id, text, ext, cut, p, base_px, window, cx).into_any_element()
}

/// [`csv_view`] as the view itself (see [`office_view_entity`]).
#[allow(clippy::too_many_arguments)]
pub(crate) fn csv_view_entity(id: &'static str, text: &SharedString, ext: &str, cut: bool, p: &Palette, base_px: f32, window: &mut Window, cx: &mut App) -> Entity<OfficeView> {
    let view = window.use_keyed_state(id, cx, |window, cx| OfficeView::new(id, window, cx));
    view.update(cx, |v, cx| v.set_csv(text, ext, cut, *p, base_px, cx));
    view
}

/// The most rows of a CSV file drawn: Excel's own limit. Only the rows in view are built; what bounds a file is how much of it is
/// read (`csv::READ_MAX`).
const CSV_ROWS: usize = 1_048_576;
/// The most columns, Excel's own limit too. Only the ones in view are built ([`cols_in_view`]).
const CSV_COLS: usize = 16_384;
/// A sheet of no more columns than this has them all drawn, so that text selected over whole rows is copied whole; of a wider one
/// only those in view are.
const WHOLE_COLS: usize = 64;

/// A CSV file as a sheet: the first row its head, `cut` when the text is only the start of the file or has more than [`CSV_ROWS`]
/// rows or [`CSV_COLS`] columns. A field in quotes may hold a line break; a sheet's row is one line high, so it shows as a space.
pub(crate) fn csv_sheet(text: &str, sep: char, cut: bool) -> OfficeSheet {
    let (rows, more, wide) = crate::look::viewers::csv::parse(text.trim_start_matches('\u{feff}'), sep, CSV_ROWS, CSV_COLS);
    let one_line = |f: String| if f.contains(['\n', '\r']) { f.replace("\r\n", " ").replace(['\n', '\r'], " ") } else { f };
    let rows = rows.into_iter().map(|r| r.into_iter().map(one_line).collect()).collect();
    OfficeSheet { name: String::new(), rows, cut: cut || more > 0 || wide, frozen: (1, 0) }
}

/// One sheet of a workbook read by rustyfiles: its name (from the `## name` heading `rf_win::docs` writes over it), its rows, and
/// whether the reader stopped before its end (the `*…*` line after it).
#[derive(Debug, PartialEq)]
pub(crate) struct OfficeSheet {
    pub name: String,
    pub rows: Vec<Vec<String>>,
    pub cut: bool,
    /// The rows and columns that stay in view when it scrolls
    pub frozen: (usize, usize),
}

/// Bold, italic and struck-through stretches of a paragraph (the `**`, `*` and `~~` of `rf_win::docs`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Emph {
    bold: bool,
    italic: bool,
    strike: bool,
    /// Only in a Word text drawn as pages.
    underline: bool,
    color: Option<Hsla>,
    back: Option<Hsla>,
}

#[derive(Debug, PartialEq)]
enum ParaKind {
    Heading(usize),
    /// A list item: how deep it stands, and its number as Word shows it (empty: a bullet).
    Item(usize, String),
    Body,
}

/// A paragraph of prose, its Markdown taken off: the plain text (what is found and copied) and where it is emphasized.
#[derive(Debug, PartialEq)]
struct Para {
    kind: ParaKind,
    text: String,
    emph: Vec<(Range<usize>, Emph)>,
}

enum Piece {
    Para(Para),
    Table(Vec<Vec<String>>),
    Picture(Picture),
}

/// A picture of a Word text, as `rf_win::docs` tells of it: the file in the document, its size on the page in pixels, and what is
/// cropped off its left, top, right and bottom (in 1/100000).
#[derive(Clone, Debug, PartialEq)]
struct Picture {
    part: String,
    size: (f32, f32),
    crop: [u32; 4],
}

/// Decodes a picture, `scale` times its size on the page (never larger than it is). None for a kind that is not
/// decoded here, a drawing of Windows' own (EMF, WMF) mostly.
fn decode_picture(bytes: &[u8], pic: &Picture, scale: f32) -> Option<Arc<RenderImage>> {
    let mut buf = decode(bytes, pic.size, pic.crop, scale)?;
    crate::icon_theme::to_bgra(buf.as_mut());
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buf)])))
}

fn decode(bytes: &[u8], size: (f32, f32), crop: [u32; 4], scale: f32) -> Option<image::RgbaImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    reader.limits(limits);
    let img = reader.decode().ok()?;
    let (w, h) = (img.width() as u64, img.height() as u64);
    let [l, t, r, b] = crop.map(u64::from);
    let part = |side: u64, from: u64, to: u64| ((side * from / 100_000) as u32, (side * (100_000 - from - to) / 100_000).max(1) as u32);
    let ((x, cw), (y, ch)) = (part(w, l, r), part(h, t, b));
    let img = if crop == [0; 4] { img } else { img.crop_imm(x, y, cw, ch) };
    // (no more pixels than the file has, but always in the shape it has on the page: GPUI draws a picture in its own shape, and one cut
    // down side by side ran over the text under it)
    let scale = scale.min((img.width() as f32 / size.0).max(img.height() as f32 / size.1));
    let want = |side: f32| ((side * scale).round() as u32).max(1);
    let (tw, th) = (want(size.0), want(size.1));
    Some(if (tw, th) == (img.width(), img.height()) { img } else { img.resize_exact(tw, th, image::imageops::FilterType::Triangle) }.to_rgba8())
}

/// How much larger than on the page the pictures are kept: twice, or less when they are too many for [`PICTURES_MAX`].
fn picture_scale(sizes: impl Iterator<Item = (f32, f32)>) -> f32 {
    let once: f32 = sizes.map(|s| s.0 * s.1 * 4.0).sum();
    (PICTURES_MAX / once.max(1.0)).sqrt().min(2.0)
}

/// Where a match is: the sheet (0 for a Word text), the piece of the text, the row and column of a table cell (0 and 0 for a
/// paragraph), and the bytes in that text.
#[derive(Clone, Debug, PartialEq)]
struct Hit {
    sheet: usize,
    piece: usize,
    row: usize,
    col: usize,
    range: Range<usize>,
}

/// Room along the right and the bottom edge of a sheet for its two bars.
const BAR: f32 = 12.0;

/// What stands still around the cells of a sheet that scroll: the row numbers (`numbers` wide), the column letters (`letters` high),
/// and the frozen rows and columns with the room they take (0 without any).
#[derive(Clone, Copy)]
struct Frame {
    numbers: f32,
    letters: f32,
    rows: usize,
    cols: usize,
    rows_h: f32,
    cols_w: f32,
}

/// Where a match can be scrolled into view: past what stands still on the left and at the top, and not along a side its cell is
/// frozen on.
#[derive(Clone, Copy)]
struct Reveal {
    left: f32,
    top: f32,
    x: bool,
    y: bool,
}

impl Reveal {
    const ALL: Reveal = Reveal { left: 0.0, top: 0.0, x: true, y: true };
}

/// The part of a sheet one grid draws: the frozen rows and columns are grids of their own, beside the one that scrolls.
struct Part {
    rows: Range<usize>,
    cols: Range<usize>,
    /// Of `rows`, those in view; the others are left as empty room
    shown: Range<usize>,
    /// Of `cols`, the same ([`cols_in_view`])
    across: Range<usize>,
    reveal: Reveal,
}

pub struct OfficeView {
    id: &'static str,
    /// The Markdown drawn (the same text, not merely equal: it is compared at every frame, and a workbook's can be megabytes).
    text: SharedString,
    sheet: bool,
    /// A CSV file's text (the same text, not merely equal: it is compared at every frame) and its extension; `text` is then empty.
    csv: Option<(SharedString, String)>,
    /// The CSV file's text being split into cells.
    parse: Option<Task<()>>,
    p: Palette,
    base: f32,
    sheets: Vec<OfficeSheet>,
    /// For each sheet, the characters in the longest cell of each column (counted once, not at every frame)
    sheet_cols: Vec<Vec<usize>>,
    pieces: Vec<Piece>,
    /// The file the text is of.
    file: PathBuf,
    /// Its pictures, by their piece, as far as they are read; None for one that cannot be shown.
    pictures: HashMap<usize, Option<Arc<RenderImage>>>,
    /// The pictures being read, one after the other.
    reading: Option<Task<()>>,
    /// A Word or PowerPoint file is drawn as pages: what the button says, before the setting (`preview_word_pages`).
    as_pages: Option<bool>,
    /// What the text was last read as, to see that the setting changed.
    paged: bool,
    /// Its pages or slides, once they are read.
    paper: Option<Paper>,
    heights: page::Heights,
    /// The slides of a presentation are shown one at a time, and which one that is.
    one: bool,
    slide: usize,
    wheel: slide::Wheel,
    chosen: usize,
    zoom: usize,
    zoom_turn: f32,
    /// A pinch's spread not yet turned into a zoom step.
    pinch_turn: f32,
    query: Entity<InputState>,
    needle: String,
    hits: Vec<Hit>,
    at: usize,
    /// Counts the moves to a match: the text holding the current match gets a new element each time, so it scrolls into view again
    /// (a text reveals a range once).
    moves: u64,
    scroll: ScrollHandle,
    table_scrolls: Vec<ScrollHandle>,
    /// Drawn again once its box has a size: how many frozen rows fit depends on it.
    sized: bool,
    focus: FocusHandle,
    _subs: Vec<Subscription>,
}

impl OfficeView {
    /// The find box has the keyboard: a key typed is the search's, not a shortcut of the window around it (Space closed the
    /// Space window while a search was typed).
    pub(crate) fn has_keys(&self, window: &Window, cx: &App) -> bool {
        self.query.read(cx).focus_handle(cx).is_focused(window)
    }

    fn new(id: &'static str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Metinde ara")));
        let sub = cx.subscribe_in(&query, window, |this: &mut Self, q, ev: &InputEvent, _window, cx| match ev {
            InputEvent::Change => {
                this.needle = q.read(cx).value().trim().to_string();
                this.search();
                this.at = this.hits.iter().position(|h| h.sheet == this.chosen).unwrap_or(0);
                this.go(cx);
            }
            InputEvent::PressEnter { shift, .. } => this.step(if *shift { -1 } else { 1 }, cx),
            // the box shows whether it has the keys
            InputEvent::Focus | InputEvent::Blur => cx.notify(),
        });
        cx.on_release(|v: &mut Self, cx| {
            for img in v.pictures.drain().filter_map(|(_, img)| img) {
                cx.drop_image(img, None);
            }
        })
        .detach();
        OfficeView {
            id,
            text: SharedString::default(),
            sheet: false,
            csv: None,
            parse: None,
            p: Palette::dark(),
            base: 12.0,
            sheets: Vec::new(),
            sheet_cols: Vec::new(),
            pieces: Vec::new(),
            file: PathBuf::new(),
            pictures: HashMap::new(),
            reading: None,
            as_pages: None,
            paged: false,
            paper: None,
            heights: page::Heights::default(),
            one: false,
            slide: 0,
            wheel: slide::Wheel::default(),
            chosen: 0,
            zoom: ZOOM_100,
            zoom_turn: 0.0,
            pinch_turn: 0.0,
            query,
            needle: String::new(),
            hits: Vec::new(),
            at: 0,
            moves: 0,
            scroll: ScrollHandle::default(),
            table_scrolls: Vec::new(),
            sized: false,
            focus: cx.focus_handle(),
            _subs: vec![sub],
        }
    }

    /// The text and look to draw; a new text opens on its first sheet, at the top, its matches found again. The zoom stays, as one
    /// goes from file to file.
    /// A workbook's text is read whole now (16 MB, it was 500 rows a sheet): it is compared by where it is, not letter by letter, and a
    /// long one is taken apart off the interface thread, as a CSV file's.
    fn set(&mut self, file: &Path, text: &SharedString, sheet: bool, p: Palette, base: f32, cx: &mut Context<Self>) {
        let look = self.sheet != sheet || self.base != base || self.p.content_bg != p.content_bg || self.p.text != p.text || self.p.accent != p.accent;
        self.p = p;
        self.base = base;
        let same = self.csv.is_none() && self.sheet == sheet && self.text.len() == text.len() && self.text.as_str().as_ptr() == text.as_str().as_ptr() && self.paged == self.shows_pages(cx);
        if same && !look {
            return;
        }
        if !same {
            self.text = text.clone();
            self.file = file.to_path_buf();
            self.forget_pictures(cx);
            self.paper = None;
            self.sheet = sheet;
            self.csv = None;
            self.parse = None;
            self.chosen = 0;
            self.scroll.set_offset(point(px(0.), px(0.)));
            self.at = 0;
            self.paged = self.shows_pages(cx);
            if self.paged {
                self.read_pages(cx);
                cx.notify();
                return;
            }
            let parse = move |t: &str| {
                let sheets = if sheet { office_sheets(t) } else { Vec::new() };
                let cols: Vec<_> = sheets.iter().map(|s| col_chars(&s.rows)).collect();
                let pieces = if sheet { Vec::new() } else { office_pieces(t) };
                (sheets, cols, pieces)
            };
            // (a short text at once: a file read in a moment would otherwise show an empty page for a frame)
            if text.len() <= OFF_THREAD {
                let parts = parse(text);
                self.show(parts, cx);
            } else {
                self.sheets.clear();
                self.sheet_cols.clear();
                self.pieces.clear();
                self.table_scrolls.clear();
                self.hits.clear();
                let t = text.clone();
                let split = cx.background_spawn(async move { parse(&t) });
                self.parse = Some(cx.spawn(async move |this, cx| {
                    let parts = split.await;
                    let _ = this.update(cx, |v, cx| {
                        v.show(parts, cx);
                        cx.notify();
                    });
                }));
            }
        }
        cx.notify();
    }

    /// What [`OfficeView::set`] took apart, shown, and searched for what the find box holds.
    fn show(&mut self, (sheets, cols, pieces): (Vec<OfficeSheet>, Vec<Vec<usize>>, Vec<Piece>), cx: &mut Context<Self>) {
        self.sheets = sheets;
        self.sheet_cols = cols;
        self.table_scrolls = pieces.iter().map(|_| ScrollHandle::default()).collect();
        self.pieces = pieces;
        self.search();
        self.at = 0;
        self.read_pictures(cx);
    }

    fn is_a(&self, kinds: &[&str]) -> bool {
        self.file.extension().is_some_and(|e| kinds.iter().any(|w| e.eq_ignore_ascii_case(w)))
    }

    fn has_slides(&self) -> bool {
        self.is_a(&["pptx", "pptm", "ppsx", "potx"])
    }

    /// A Word or PowerPoint file, which can be drawn as pages.
    fn has_pages(&self) -> bool {
        self.has_slides() || self.is_a(&["docx", "docm", "dotx"])
    }

    fn shows_pages(&self, cx: &App) -> bool {
        self.has_pages() && self.as_pages.unwrap_or_else(|| cx.global::<crate::settings::Settings>().preview_word_pages)
    }

    /// Reads the file as pages, off the interface thread. One that cannot be read so is drawn as text.
    fn read_pages(&mut self, cx: &mut Context<Self>) {
        self.pieces.clear();
        self.table_scrolls.clear();
        self.sheets.clear();
        self.sheet_cols.clear();
        self.hits.clear();
        self.heights.borrow_mut().clear();
        self.slide = 0;
        let file = self.file.clone();
        let slides = self.has_slides();
        let read = cx.background_spawn(async move { if slides { rf_win::docs::slides::slides(&file).map(Paper::Slides) } else { rf_win::docs::word_page::pages(&file).map(Paper::Pages) } });
        self.parse = Some(cx.spawn(async move |this, cx| {
            let paper = read.await;
            let _ = this.update(cx, |v, cx| {
                match paper {
                    Some(mut paper) => {
                        paper.use_fonts(cx.text_system());
                        v.paper = Some(paper);
                        v.search();
                        v.at = 0;
                        v.read_pictures(cx);
                    }
                    None => {
                        let pieces = office_pieces(&v.text);
                        v.show((Vec::new(), Vec::new(), pieces), cx);
                    }
                }
                cx.notify();
            });
        }));
    }

    /// From pages to text and back, at the top.
    fn turn_pages(&mut self, cx: &mut Context<Self>) {
        self.paged = !self.shows_pages(cx);
        self.as_pages = Some(self.paged);
        self.forget_pictures(cx);
        self.paper = None;
        self.scroll.set_offset(point(px(0.), px(0.)));
        if self.paged {
            self.read_pages(cx);
        } else {
            self.parse = None;
            let pieces = office_pieces(&self.text);
            self.show((Vec::new(), Vec::new(), pieces), cx);
        }
        cx.notify();
    }

    /// Reads the pictures of the text one after the other, off the interface thread; each is drawn as it comes, in the room that was
    /// kept for it.
    fn read_pictures(&mut self, cx: &mut Context<Self>) {
        let pics: Vec<(usize, Picture)> = match &self.paper {
            Some(Paper::Slides(s)) => return self.read_slide_pictures(s.pictures.clone(), slide::places(s), cx),
            Some(Paper::Pages(p)) => page::pictures(p),
            None => self.pieces.iter().enumerate().filter_map(|(i, p)| if let Piece::Picture(pic) = p { Some((i, pic.clone())) } else { None }).collect(),
        };
        if pics.is_empty() {
            return;
        }
        let (file, scale) = (self.file.clone(), picture_scale(pics.iter().map(|(_, p)| p.size)));
        self.reading = Some(cx.spawn(async move |this, cx| {
            for (i, pic) in pics {
                let file = file.clone();
                let img = cx.background_spawn(async move { decode_picture(&rf_win::docs::part(&file, &pic.part)?, &pic, scale) }).await;
                let shown = this.update(cx, |v, cx| {
                    v.pictures.insert(i, img);
                    cx.notify();
                });
                if shown.is_err() {
                    return;
                }
            }
        }));
    }

    /// [`OfficeView::read_pictures`] for slides: those in view first, whichever slide that is by then.
    fn read_slide_pictures(&mut self, pics: Vec<rf_win::docs::slides::Picture>, on: Vec<Vec<usize>>, cx: &mut Context<Self>) {
        let (file, scale) = (self.file.clone(), picture_scale(pics.iter().map(|p| p.size)));
        let mut left: Vec<usize> = (0..pics.len()).collect();
        self.reading = Some(cx.spawn(async move |this, cx| {
            while !left.is_empty() {
                let Ok(slide) = this.update(cx, |v, _| if let Some(Paper::Slides(s)) = &v.paper { v.slide_in_view(s) } else { 0 }) else { return };
                let Some(next) = slide::nearest(&left, &on, slide) else { return };
                let i = left.remove(next);
                let (file, pic) = (file.clone(), pics[i].clone());
                let img = cx.background_spawn(async move { slide::picture(&file, &pic, scale) }).await;
                let shown = this.update(cx, |v, cx| {
                    v.pictures.insert(i, img);
                    cx.notify();
                });
                if shown.is_err() {
                    return;
                }
            }
        }));
    }

    /// The pictures of the text before go. Letting go of them is not enough: GPUI keeps them until `drop_image`, which misses a window
    /// that is being drawn (see `image_cache::release_evicted`).
    fn forget_pictures(&mut self, cx: &mut Context<Self>) {
        self.reading = None;
        let old: Vec<_> = self.pictures.drain().filter_map(|(_, img)| img).collect();
        if !old.is_empty() {
            cx.defer(move |cx| old.into_iter().for_each(|img| cx.drop_image(img, None)));
        }
    }

    /// A CSV file's text to draw as one sheet (see [`csv_view`]). Its cells are split off the interface thread; the sheet is empty
    /// until they are.
    fn set_csv(&mut self, text: &SharedString, ext: &str, cut: bool, p: Palette, base: f32, cx: &mut Context<Self>) {
        let look = !self.sheet || self.base != base || self.p.content_bg != p.content_bg || self.p.text != p.text || self.p.accent != p.accent;
        self.p = p;
        self.base = base;
        // (the very same text: comparing megabytes at every frame would cost more than drawing the rows in view)
        let same = self.csv.as_ref().is_some_and(|(t, x)| x == ext && t.len() == text.len() && t.as_str().as_ptr() == text.as_str().as_ptr());
        if same && !look {
            return;
        }
        if !same {
            self.text = SharedString::default();
            self.sheet = true;
            self.csv = Some((text.clone(), ext.to_string()));
            self.file = PathBuf::new();
            self.forget_pictures(cx);
            self.paper = None;
            self.sheets.clear();
            self.sheet_cols.clear();
            self.pieces.clear();
            self.table_scrolls.clear();
            self.chosen = 0;
            self.scroll.set_offset(point(px(0.), px(0.)));
            self.hits.clear();
            self.at = 0;
            let (t, ext) = (text.clone(), ext.to_string());
            let split = cx.background_spawn(async move {
                let t = t.trim_start_matches('\u{feff}');
                let sep = crate::look::viewers::csv::separator(t, &ext);
                let sheet = csv_sheet(t, sep, cut);
                let cols = col_chars(&sheet.rows);
                (sheet, cols)
            });
            self.parse = Some(cx.spawn(async move |this, cx| {
                let (sheet, cols) = split.await;
                let _ = this.update(cx, |v, cx| {
                    v.sheets = vec![sheet];
                    v.sheet_cols = vec![cols];
                    v.search();
                    v.at = 0;
                    cx.notify();
                });
            }));
        }
        cx.notify();
    }

    fn search(&mut self) {
        self.hits.clear();
        if self.needle.is_empty() {
            return;
        }
        let needle = self.needle.clone();
        let add = |hits: &mut Vec<Hit>, sheet, piece, row, col, text: &str| {
            for range in find(text, &needle) {
                if hits.len() < MAX_HITS {
                    hits.push(Hit { sheet, piece, row, col, range });
                }
            }
        };
        let mut hits = Vec::new();
        // (it stops at the most matches marked: a single letter in a CSV file of a million rows was searched to its end at every
        // letter typed)
        'sheets: for (s, sheet) in self.sheets.iter().enumerate() {
            for (r, row) in sheet.rows.iter().enumerate() {
                if hits.len() >= MAX_HITS {
                    break 'sheets;
                }
                for (c, cell) in row.iter().enumerate() {
                    add(&mut hits, s, 0, r, c, cell);
                }
            }
        }
        for (i, text) in self.paper.iter().flat_map(Paper::texts) {
            add(&mut hits, 0, i, 0, 0, text);
        }
        for (i, piece) in self.pieces.iter().enumerate() {
            match piece {
                Piece::Picture(_) => {}
                Piece::Para(para) => add(&mut hits, 0, i, 0, 0, &para.text),
                Piece::Table(rows) => {
                    for (r, row) in rows.iter().enumerate() {
                        for (c, cell) in row.iter().enumerate() {
                            add(&mut hits, 0, i, r, c, cell);
                        }
                    }
                }
            }
        }
        self.hits = hits;
    }

    /// To the next (`1`) or the previous (`-1`) match, round the end.
    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        if self.hits.is_empty() {
            return;
        }
        let n = self.hits.len() as isize;
        self.at = ((self.at as isize + by).rem_euclid(n)) as usize;
        self.go(cx);
    }

    /// Show the current match: its sheet, and (by `moves`) scrolled into view.
    fn go(&mut self, cx: &mut Context<Self>) {
        if let Some(hit) = self.hits.get(self.at) {
            if let Some(s) = self.one_slide() {
                self.slide = slide::slide_of(s, hit.piece);
            }
            if self.sheet && hit.sheet != self.chosen {
                self.chosen = hit.sheet;
                self.scroll.set_offset(point(px(0.), px(0.)));
            }
            // a sheet draws only the rows in view: the match's row is scrolled in first, so its cell is there to show the match
            if let Some((sheet, chars)) = self.sheets.get(hit.sheet).zip(self.sheet_cols.get(hit.sheet)).filter(|_| self.sheet) {
                let widths = self.col_widths(chars);
                let (h, f) = (self.sheet_row_h(), self.frame(sheet, &widths));
                let mut off = self.scroll.offset();
                // (a frozen row is always in view)
                if hit.row >= f.rows {
                    let top = (hit.row - f.rows) as f32 * h;
                    let view = (self.view().1 - f.letters - f.rows_h - BAR).max(h);
                    let y = -f32::from(off.y);
                    if top < y || top + h > y + view {
                        off.y = px(-(top - (view - h) / 2.0).max(0.0));
                        self.scroll.set_offset(off);
                    }
                }
                // and so is its column, in a sheet too wide to have them all drawn
                if hit.col >= f.cols {
                    let view = self.view().0 - f.numbers - f.cols_w - BAR;
                    if !cols_in_view(&widths[f.cols..], -f32::from(off.x), view).contains(&(hit.col - f.cols)) {
                        let left = widths[f.cols..hit.col].iter().sum::<f32>();
                        off.x = px(-(left - view / 3.0).max(0.0));
                        self.scroll.set_offset(off);
                    }
                }
            }
        }
        self.moves += 1;
        cx.notify();
    }

    fn zoom_by(&mut self, steps: isize, cx: &mut Context<Self>) {
        self.zoom_to((self.zoom as isize + steps).clamp(0, ZOOMS.len() as isize - 1) as usize, cx);
    }

    fn zoom_reset(&mut self, cx: &mut Context<Self>) {
        self.zoom_to(ZOOM_100, cx);
    }

    /// To a zoom step, with the middle of the view kept in place.
    fn zoom_to(&mut self, zoom: usize, cx: &mut Context<Self>) {
        if zoom == self.zoom {
            return;
        }
        // what stands still over the left and the top of a sheet, and the height of its rows (a Word text has neither)
        let still = |v: &Self| {
            v.sheets.get(v.chosen).zip(v.sheet_cols.get(v.chosen)).filter(|_| v.sheet).map_or((0.0, 0.0, ZOOMS[v.zoom]), |(sheet, chars)| {
                let f = v.frame(sheet, &v.col_widths(chars));
                (f.numbers + f.cols_w, f.letters + f.rows_h, v.sheet_row_h())
            })
        };
        let (old, z) = (still(self), ZOOMS[self.zoom]);
        self.zoom = zoom;
        let new = still(self);
        let (view, off) = (self.view(), self.scroll.offset());
        let from = ZOOMS.iter().position(|s| *s == z).unwrap_or(ZOOM_100);
        let x = if self.paper.is_some() { self.paper_offset(f32::from(off.x), from, zoom) } else { zoomed_offset(f32::from(off.x), view.0, (old.0, new.0), ZOOMS[zoom] / z) };
        self.scroll.set_offset(point(
            px(x),
            px(zoomed_offset(f32::from(off.y), view.1, (old.1, new.1), new.2 / old.2)),
        ));
        cx.notify();
    }

    /// The height of a sheet row at the current zoom: one line of text, the cell's padding and the line under it. Every row has it
    /// (a sheet's cells do not wrap), so the rows in view follow from the scroll offset.
    fn sheet_row_h(&self) -> f32 {
        let z = ZOOMS[self.zoom];
        (self.base * z * 1.618 + 8.0 * z).ceil() + 1.0
    }

    /// The marks of the matches, by where they are: (range, is the current one).
    fn marks(&self) -> HashMap<(usize, usize, usize, usize), Vec<(Range<usize>, bool)>> {
        let mut marks: HashMap<_, Vec<_>> = HashMap::new();
        for (i, h) in self.hits.iter().enumerate() {
            marks.entry((h.sheet, h.piece, h.row, h.col)).or_default().push((h.range.clone(), i == self.at));
        }
        marks
    }

    /// One paragraph or cell: selectable, its emphasis and its matches marked, scrolled into view when it holds the current match.
    fn text_el(&self, n: usize, text: &str, emph: &[(Range<usize>, Emph)], marks: Option<&Vec<(Range<usize>, bool)>>, inner: Option<&ScrollHandle>, reveal: Reveal, after: &'static str) -> AnyElement {
        let current = marks.and_then(|m| m.iter().find(|(_, cur)| *cur)).map(|(r, _)| r.clone());
        let runs = style_runs(text.len(), emph, marks.map(|m| m.as_slice()).unwrap_or(&[]), &self.p);
        let id: ElementId = match current {
            // a new element for each move, so the current match scrolls into view again
            Some(_) => ElementId::NamedInteger(format!("{}-hit-{}", self.id, self.moves).into(), n as u64),
            None => (self.id, n).into(),
        };
        // (numbered, as a sheet's fixed parts are not laid out in reading order; the cells of a row paste as columns)
        let mut el = SelectableText::new(id, text.to_string()).reading_order(n as u64).after(after).highlights(runs);
        if let Some(range) = current {
            let (outer, inner) = (self.scroll.clone(), inner.cloned());
            el = el.reveal(range, move |line, window, _| {
                bring_into_view(&outer, line, reveal.y, inner.is_none() && reveal.x, point(px(reveal.left), px(reveal.top)));
                if let Some(inner) = &inner {
                    bring_into_view(inner, line, false, true, point(px(0.), px(0.)));
                }
                window.refresh();
            });
        }
        el.into_any_element()
    }

    /// The width of each column at the current zoom: its longest cell's, a Word column at most `WORD_COL` (its text wraps inside).
    fn col_widths(&self, chars: &[usize]) -> Vec<f32> {
        const CHAR_PX: f32 = 8.0;
        const SHEET_COL: f32 = 320.0;
        const WORD_COL: f32 = 260.0;
        let most = if self.sheet { SHEET_COL } else { WORD_COL };
        chars.iter().map(|c| ((*c).max(4) as f32 * CHAR_PX + CELL_PAD).min(most) * ZOOMS[self.zoom]).collect()
    }

    /// What stands still around the scrolling cells of `sheet`, whose columns are `widths` wide.
    fn frame(&self, sheet: &OfficeSheet, widths: &[f32]) -> Frame {
        let (z, h, view) = (ZOOMS[self.zoom], self.sheet_row_h(), self.view());
        let digits = sheet.rows.len().to_string().len().max(2);
        let numbers = ((digits as f32 * 0.62 * self.base + 12.0) * z).ceil();
        let rows = frozen_fit((0..sheet.frozen.0.min(sheet.rows.len())).map(|_| h), view.1 - h);
        let cols = frozen_fit(widths.iter().take(sheet.frozen.1).copied(), view.0 - numbers);
        // (with the two border pixels of their own grid)
        let rows_h = if rows > 0 { rows as f32 * h + 2.0 } else { 0.0 };
        let cols_w = if cols > 0 { widths[..cols].iter().sum::<f32>() + 2.0 } else { 0.0 };
        Frame { numbers, letters: h, rows, cols, rows_h, cols_w }
    }

    /// The size of the box a sheet is shown in; a guess until it was drawn once.
    fn view(&self) -> (f32, f32) {
        let b = self.scroll.bounds().size;
        if b.height > px(0.) { (f32::from(b.width), f32::from(b.height)) } else { (1200.0, 1200.0) }
    }

    /// A table: a head row on the accent's tint, the rows striped, lines between the columns as in a sheet. `n` numbers its cells in
    /// reading order. `part` (a sheet) draws only that part of it.
    #[allow(clippy::too_many_arguments)]
    fn grid(&self, rows: &[Vec<String>], widths: &[f32], part: Option<Part>, sheet_ix: usize, piece: usize, n: &mut usize, marks: &HashMap<(usize, usize, usize, usize), Vec<(Range<usize>, bool)>>, inner: Option<&ScrollHandle>) -> Div {
        let (p, z, sheet) = (&self.p, ZOOMS[self.zoom], self.sheet);
        let whole = Part { rows: 0..rows.len(), cols: 0..widths.len(), shown: 0..rows.len(), across: 0..widths.len(), reveal: Reveal::ALL };
        let Part { rows: part, cols, shown, across, reveal } = part.unwrap_or(whole);
        let head_bg = p.accent.opacity(if p.dark { 0.22 } else { 0.14 });
        // as wide as its columns (and the frame's two border pixels): a grid that took the pane's width let its rows run over the
        // edge unseen by the scroll area around it, which then had nothing to scroll and showed no bar
        let total = widths[cols.clone()].iter().sum::<f32>() + 2.0;
        let mut grid = v_flex().flex_none().w(px(total)).border_1().border_color(p.border).rounded(theme::RADIUS_SM).overflow_hidden();
        let before = widths[cols.start..across.start].iter().sum::<f32>();
        let row_h = self.sheet_row_h();
        if shown.start > part.start {
            grid = grid.child(div().flex_none().h(px((shown.start - part.start) as f32 * row_h)));
        }
        // numbered in reading order whichever cells are drawn, so a cell keeps its element (and its selection) as rows come and go
        let base = *n;
        *n += rows.len() * widths.len();
        // the head is the first row with text: a sheet's empty rows above it are kept, so its rows keep Excel's numbers
        let head_row = if sheet { rows.iter().position(|r| r.iter().any(|c| !c.is_empty())).unwrap_or(0) } else { 0 };
        for (ri, row) in rows.iter().enumerate().take(shown.end).skip(shown.start) {
            let head = ri == head_row;
            let mut line = h_flex()
                .items_stretch()
                .when(sheet, |d| d.flex_none().h(px(row_h)).overflow_hidden())
                .when(head, |d| d.bg(head_bg).font_weight(FontWeight::SEMIBOLD))
                .when(!head && ri % 2 == 0, |d| d.bg(p.hover))
                .when(ri > part.start, |d| d.border_t_1().border_color(p.divider))
                .when(before > 0.0, |d| d.child(div().flex_none().w(px(before))));
            for c in across.clone() {
                let text = row.get(c).map(String::as_str).unwrap_or("");
                line = line.child(
                    div()
                        .w(px(widths[c]))
                        .flex_none()
                        .px(px(CELL_PAD / 2.0 * z))
                        .py(px(4. * z))
                        .text_color(p.text)
                        .when(c > cols.start, |d| d.border_l_1().border_color(p.divider))
                        .when(sheet, |d| d.whitespace_nowrap().overflow_hidden())
                        .child(self.text_el(base + ri * widths.len() + c + 1, text, &[], marks.get(&(sheet_ix, piece, ri, c)), inner, reveal, if c > 0 { "\t" } else { "\n" })),
                );
            }
            grid = grid.child(line);
        }
        if shown.end < part.end {
            grid = grid.child(div().flex_none().h(px((part.end - shown.end) as f32 * row_h)));
        }
        grid
    }

    /// A workbook's sheet, or a CSV file. Around its cells stand the row numbers and the column letters, which stay in view as in
    /// Excel (the user: "a row number in front everywhere"), and so do the rows and columns frozen in the file.
    ///
    /// The scroll area holds only empty room of the sheet's size and lies under everything, so the wheel works wherever the pointer
    /// is. The cells, letters and numbers are drawn over it, each part in a box of its own that cuts it off: a head laid over the
    /// cells would let them shine through in a theme whose background is glass.
    fn sheet_body(&self, sheet: &OfficeSheet, widths: &[f32], marks: &HashMap<(usize, usize, usize, usize), Vec<(Range<usize>, bool)>>) -> Div {
        let (p, z, h) = (&self.p, ZOOMS[self.zoom], self.sheet_row_h());
        let f = self.frame(sheet, widths);
        let (left, top) = (f.numbers + f.cols_w, f.letters + f.rows_h);
        let rest_w = widths[f.cols..].iter().sum::<f32>() + 2.0;
        let rest_h = (sheet.rows.len() - f.rows) as f32 * h + 2.0;
        let (all_w, all_h) = (left + rest_w + BAR, top + rest_h + BAR);
        // (held to the sheet: after zooming out the scroll area corrects its own offset only while it is drawn)
        let (view_w, view_h) = self.view();
        let off = self.scroll.offset();
        let x = f32::from(off.x).max(view_w - all_w).min(0.0);
        let y = f32::from(off.y).max(view_h - all_h).min(0.0);
        // only the rows in view and a few around them: a sheet of thousands of cells, each a selectable text, made every frame of
        // a scroll slow
        let first = (f.rows + (-y / h) as usize).saturating_sub(8).clamp(f.rows, sheet.rows.len());
        let last = (f.rows + ((view_h - top - y).max(0.0) / h).ceil() as usize + 8).clamp(first, sheet.rows.len());
        // (and of a very wide sheet only the columns in view)
        let near = cols_in_view(&widths[f.cols..], -x, view_w - left);
        let near = near.start + f.cols..near.end + f.cols;
        let (cols, rows) = (widths.len(), sheet.rows.len());
        let part = |rows: Range<usize>, cols: Range<usize>, shown: Range<usize>| {
            let across = if cols.start >= f.cols { near.clone() } else { cols.clone() };
            let reveal = Reveal { left, top, x: cols.start >= f.cols, y: rows.start >= f.rows };
            let mut n = 0;
            self.grid(&sheet.rows, widths, Some(Part { rows, cols, shown, across, reveal }), self.chosen, 0, &mut n, marks, None)
        };
        let clip = || div().absolute().overflow_hidden();
        let letters = |cols: Range<usize>, before: f32| {
            let mut line = h_flex().absolute().top_0().h_full().pl(px(1. + before));
            for c in cols {
                line = line.child(div().flex_none().w(px(widths[c])).text_center().whitespace_nowrap().child(column_name(c)));
            }
            line
        };
        // (counted as Excel counts them: an empty row of a workbook is kept by `rf_win::docs` for it, and a CSV file's first line is
        // row 1)
        let numbers = |rows: Range<usize>| {
            let mut col = v_flex().absolute().left_0().w_full();
            for r in rows {
                col = col.child(div().flex_none().h(px(h)).flex().items_center().justify_end().pr(px(6. * z)).child((r + 1).to_string()));
            }
            col
        };
        let mut area = div()
            .id("office-sheet")
            .size_full()
            .overflow_scroll()
            .track_scroll(&self.scroll)
            .child(div().w(px(all_w)).h(px(all_h)));
        // both ways at once, so a touchpad moves the sheet diagonally (the user asked for it: one axis at a time felt stiff)
        area.style().allow_concurrent_scroll = Some(true);
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(area)
            .when(f.rows > 0 && f.cols > 0, |d| {
                d.child(clip().left(px(f.numbers)).top(px(f.letters)).w(px(f.cols_w)).h(px(f.rows_h)).child(part(0..f.rows, 0..f.cols, 0..f.rows)))
            })
            .when(f.rows > 0, |d| {
                let grid = part(0..f.rows, f.cols..cols, 0..f.rows).absolute().top_0().left(px(x));
                d.child(clip().left(px(left)).top(px(f.letters)).right(px(BAR)).h(px(f.rows_h)).child(grid))
            })
            .when(f.cols > 0, |d| {
                let grid = part(f.rows..rows, 0..f.cols, first..last).absolute().left_0().top(px(y));
                d.child(clip().left(px(f.numbers)).top(px(top)).w(px(f.cols_w)).bottom(px(BAR)).child(grid))
            })
            .child(clip().left(px(left)).top(px(top)).right(px(BAR)).bottom(px(BAR)).child(part(f.rows..rows, f.cols..cols, first..last).absolute().left(px(x)).top(px(y))))
            .child({
                let strip = || clip().top_0().h(px(f.letters)).border_b_1().border_color(p.border).text_color(p.text_secondary);
                let fixed = (f.cols > 0).then(|| strip().left(px(f.numbers)).w(px(f.cols_w)).child(letters(0..f.cols, 0.0).left_0()));
                div().absolute().top_0().left_0().size_full().children(fixed).child(strip().left(px(left)).right(px(BAR)).child(letters(near.clone(), widths[f.cols..near.start].iter().sum()).left(px(x))))
            })
            .child({
                let strip = || clip().left_0().w(px(f.numbers)).border_r_1().border_color(p.border).text_color(p.text_secondary);
                // (below the 1-pixel top border of the grid beside them)
                let fixed = (f.rows > 0).then(|| strip().top(px(f.letters)).h(px(f.rows_h)).child(numbers(0..f.rows).top(px(1.))));
                let moving = numbers(first..last).top(px(y + 1.0 + (first - f.rows) as f32 * h));
                div().absolute().top_0().left_0().size_full().children(fixed).child(strip().top(px(top)).bottom(px(BAR)).child(moving))
            })
            .child(Scrollbar::horizontal("office-sheet-x", &self.scroll, ScrollbarMode::Always).ink(p.text_secondary))
            .child(Scrollbar::vertical("office-sheet-y", &self.scroll, ScrollbarMode::Always).ink(p.text_secondary))
    }

    fn tool(&self, id: &'static str, icon: L, on: bool, cx: &mut Context<Self>, f: impl Fn(&mut Self, &mut Context<Self>) + 'static) -> Stateful<Div> {
        tool_button(id, icon, on, &self.p)
            .on_click(cx.listener(move |v, _, _, cx| f(v, cx)))
    }

    /// The find box, the count of matches with the buttons to go through them, and the zoom.
    fn tools(&self, active: bool, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let (slides, setting) = (matches!(self.paper, Some(Paper::Slides(_))), cx.global::<crate::settings::Settings>().preview_word_pages);
        let found = !self.hits.is_empty();
        let count = if self.needle.is_empty() {
            None
        } else if found {
            Some(format!("{}/{}{}", self.at + 1, self.hits.len(), if self.hits.len() >= MAX_HITS { "+" } else { "" }))
        } else {
            Some(t!("Bulunamadı").to_string())
        };
        h_flex()
            .flex_none()
            .gap_1()
            .items_center()
            .child(find_box(&self.query, active, &p))
            .when_some(count, |d, c| {
                d.child(div().flex_none().px_1().text_color(if found { p.text_secondary } else { p.danger }).child(c))
                    .child(self.tool("office-prev", L::ChevronUp, found, cx, |v, cx| v.step(-1, cx)))
                    .child(self.tool("office-next", L::ChevronDown, found, cx, |v, cx| v.step(1, cx)))
            })
            .child(div().flex_none().w(px(1.)).h(px(16.)).mx_1().bg(p.divider))
            // a Word or PowerPoint file as pages, or as text that fills the pane. Slides are that already with the setting on: there
            // is a button only to see them one at a time (the text of a presentation without its slides says little)
            .when(self.has_pages() && !(slides && setting), |d| d.child(self.tool("office-as-pages", L::FileText, true, cx, |v, cx| v.turn_pages(cx)).when(self.paper.is_some(), |d| d.bg(p.hover))))
            .when(slides, |d| d.child(self.tool("office-one-slide", L::Presentation, true, cx, |v, cx| v.turn_one(cx)).when(self.one, |d| d.bg(p.hover))))
            .child(self.tool("office-zoom-out", L::ZoomOut, self.zoom > 0, cx, |v, cx| v.zoom_by(-1, cx)))
            .child(
                div()
                    .id("office-zoom")
                    .flex_none()
                    .w(px(46.))
                    .whitespace_nowrap()
                    .text_center()
                    .rounded(theme::RADIUS_SM)
                    .cursor_pointer()
                    .hover(|s| s.bg(p.hover))
                    .text_color(p.text_secondary)
                    .child(format!("{} %", (ZOOMS[self.zoom] * 100.0).round() as i32))
                    .on_click(cx.listener(|v, _, _, cx| v.zoom_reset(cx))),
            )
            .child(self.tool("office-zoom-in", L::ZoomIn, self.zoom + 1 < ZOOMS.len(), cx, |v, cx| v.zoom_by(1, cx)))
    }

    fn sheet_tabs(&self, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let mut tabs = h_flex().flex_1().min_w_0().flex_wrap().gap_1();
        for (i, sheet) in self.sheets.iter().enumerate() {
            let on = i == self.chosen;
            let name = if sheet.name.is_empty() { format!("{}", i + 1) } else { sheet.name.clone() };
            tabs = tabs.child(
                div()
                    .id(("office-tab", i))
                    .px_3()
                    .py_1()
                    .rounded(theme::RADIUS_SM)
                    .text_color(if on { p.text } else { p.text_secondary })
                    .when(on, |d| d.bg(p.accent.opacity(if p.dark { 0.22 } else { 0.14 })).font_weight(FontWeight::SEMIBOLD))
                    .when(!on, |d| d.hover(|s| s.bg(p.hover)).cursor_pointer())
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if v.chosen != i {
                            v.chosen = i;
                            v.scroll.set_offset(point(px(0.), px(0.)));
                            cx.notify();
                        }
                    }))
                    .child(name),
            );
        }
        tabs
    }

    /// A picture in the room that is kept for it, so the text does not move when the picture comes: `width` wide, but never wider than
    /// what it stands in.
    fn picture_el(&self, i: usize, size: (f32, f32), width: f32) -> Div {
        let p = &self.p;
        let room = div().w(px(width)).max_w_full().aspect_ratio(size.0 / size.1).flex_none();
        match self.pictures.get(&i) {
            Some(Some(image)) => room.child(img(image.clone()).size_full()),
            // (not read yet)
            None => room.rounded(theme::RADIUS_SM).bg(p.hover),
            // (a kind that is not shown here)
            Some(None) => room.rounded(theme::RADIUS_SM).border_1().border_color(p.border).flex().items_center().justify_center().child(Icon::new(L::Image).text_color(p.text_secondary)),
        }
    }

    fn body(&self, cx: &mut Context<Self>) -> AnyElement {
        if let Some(paper) = &self.paper {
            return self.paper_body(paper, cx);
        }
        let (p, z) = (&self.p, ZOOMS[self.zoom]);
        let marks = self.marks();
        let mut n = 0usize;
        if self.sheet {
            let at = self.chosen.min(self.sheets.len().saturating_sub(1));
            return match (self.sheets.get(at).filter(|s| !s.rows.is_empty()), self.sheet_cols.get(at)) {
                (Some(sheet), Some(chars)) => self.sheet_body(sheet, &self.col_widths(chars), &marks).into_any_element(),
                _ => div().flex_1().into_any_element(),
            };
        }
        // (under the id of a document, all of which Ctrl+A selects)
        let mut col = v_flex().id(rf_ui::text::DOCUMENT).w_full().gap(px(10. * z)).pr_3();
        for (i, piece) in self.pieces.iter().enumerate() {
            col = match piece {
                Piece::Picture(pic) => {
                    col.child(self.picture_el(i, pic.size, pic.size.0 * z * self.base / WORD_PX))
                }
                Piece::Para(para) => {
                    n += 1;
                    let size = match &para.kind {
                        ParaKind::Heading(1) => 1.5,
                        ParaKind::Heading(2) => 1.3,
                        ParaKind::Heading(_) => 1.15,
                        _ => 1.0,
                    };
                    let text = self.text_el(n, &para.text, &para.emph, marks.get(&(0, i, 0, 0)), None, Reveal::ALL, "\n");
                    col.child(
                        h_flex()
                            .w_full()
                            .items_start()
                            .text_size(px(self.base * z * size))
                            .when(matches!(para.kind, ParaKind::Heading(_)), |d| d.font_weight(FontWeight::BOLD).pt(px(4. * z)))
                            .map(|d| match &para.kind {
                                ParaKind::Item(level, label) => {
                                    let mark = div().flex_none().ml(px(20. * z * *level as f32));
                                    // (a number can be long, "2.1.3.": the text starts after it)
                                    d.child(if label.is_empty() { mark.w(px(14. * z)).child("•") } else { mark.min_w(px(22. * z)).pr(px(6. * z)).child(label.clone()) })
                                }
                                _ => d,
                            })
                            .child(div().flex_1().min_w_0().child(text)),
                    )
                }
                Piece::Table(rows) => {
                    let scroll = &self.table_scrolls[i];
                    let grid = self.grid(rows, &self.col_widths(&col_chars(rows)), None, 0, i, &mut n, &marks, Some(scroll));
                    col.child(
                        div()
                            .relative()
                            .w_full()
                            .child(
                                div()
                                    .id(("office-table", i))
                                    .w_full()
                                    // room under the grid for the bar, which lies along the scroll area's own bottom edge
                                    .pb_3()
                                    .overflow_x_scroll()
                                    .restrict_scroll_to_axis()
                                    .track_scroll(scroll)
                                    .child(grid),
                            )
                            .child(Scrollbar::horizontal(("office-table-x", i), scroll, ScrollbarMode::Always).ink(p.text_secondary)),
                    )
                }
            };
        }
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(
                div()
                    .id("office-text")
                    .size_full()
                    .overflow_y_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(&self.scroll)
                    .text_color(p.text)
                    .child(col),
            )
            .child(Scrollbar::vertical("office-text-y", &self.scroll, ScrollbarMode::Always).ink(p.text_secondary))
            .into_any_element()
    }
}

impl Render for OfficeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (p, z) = (self.p, ZOOMS[self.zoom]);
        let cut = self.sheet && self.sheets.get(self.chosen).is_some_and(|s| s.cut);
        if !std::mem::replace(&mut self.sized, true) {
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
        let me = cx.entity().downgrade();
        v_flex()
            .relative()
            .size_full()
            .min_w_0()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|v, ev: &KeyDownEvent, window, cx| {
                let k = &ev.keystroke;
                // (not while typing in the find box, where they are the text's)
                if v.one_slide().is_some() && !k.modifiers.modified() && v.focus.is_focused(window) {
                    match k.key.as_str() {
                        "left" | "up" | "pageup" => v.step_slide(-1, cx),
                        "right" | "down" | "pagedown" => v.step_slide(1, cx),
                        "home" => v.to_slide(0, cx),
                        "end" => v.to_slide(isize::MAX, cx),
                        _ => return,
                    }
                    cx.stop_propagation();
                    return;
                }
                if !(k.modifiers.control || k.modifiers.platform) || k.modifiers.alt {
                    return;
                }
                match k.key.as_str() {
                    "f" => v.query.update(cx, |q, cx| q.focus(window, cx)),
                    "=" | "+" => v.zoom_by(1, cx),
                    "-" => v.zoom_by(-1, cx),
                    "0" => v.zoom_reset(cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            // Ctrl and the wheel zoom (caught before the scroll areas inside take the turn as a scroll)
            .child(
                canvas(|_, _, _| (), move |bounds, _, window, _| {
                    let (me, pinch) = (me.clone(), me.clone());
                    window.on_mouse_event(move |ev: &ScrollEvent, phase, window, cx| {
                        if phase != DispatchPhase::Capture || !bounds.contains(&ev.position) {
                            return;
                        }
                        let dy = f32::from(ev.delta.pixel_delta(window.line_height()).y);
                        if !ev.modifiers.control {
                            let touchpad = matches!(ev.delta, ScrollDelta::Pixels(_));
                            if me.update(cx, |v, cx| v.wheel_slide(dy, touchpad, cx)).unwrap_or(false) {
                                cx.stop_propagation();
                            }
                            return;
                        }
                        let _ = me.update(cx, |v, cx| {
                            v.zoom_turn += dy;
                            while v.zoom_turn.abs() >= ZOOM_TURN_PX {
                                let up = v.zoom_turn > 0.0;
                                v.zoom_turn -= if up { ZOOM_TURN_PX } else { -ZOOM_TURN_PX };
                                v.zoom_by(if up { 1 } else { -1 }, cx);
                            }
                        });
                        cx.stop_propagation();
                    });
                    // Two fingers spread or pinched on a touchpad zoom too. Windows reports that gesture as a pinch of its own
                    // (Direct Manipulation), not as Ctrl and the wheel, so the zoom above never saw it (the user: "zooming does not
                    // work yet with my touchpad and two fingers").
                    window.on_mouse_event(move |ev: &PinchEvent, phase, _, cx| {
                        if phase != DispatchPhase::Capture || !bounds.contains(&ev.position) {
                            return;
                        }
                        let _ = pinch.update(cx, |v, cx| {
                            v.pinch_turn += ev.delta;
                            while v.pinch_turn.abs() >= PINCH_STEP {
                                let up = v.pinch_turn > 0.0;
                                v.pinch_turn -= if up { PINCH_STEP } else { -PINCH_STEP };
                                v.zoom_by(if up { 1 } else { -1 }, cx);
                            }
                        });
                        cx.stop_propagation();
                    });
                })
                .absolute()
                .size_full(),
            )
            .child(
                h_flex()
                    .flex_none()
                    .w_full()
                    .gap_2()
                    .items_start()
                    .pb_2()
                    // (at the size of the text at 100 %: the zoom is for the text)
                    .text_size(px(self.base))
                    .child(if self.sheet && self.sheets.len() > 1 { self.sheet_tabs(cx) } else { h_flex().flex_1() })
                    .child(self.tools(self.query.read(cx).focus_handle(cx).is_focused(window), cx)),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .text_size(px(self.base * z))
                    // a click in the text takes the keys (Ctrl+F, the zoom keys) to this view
                    .on_mouse_down(MouseButton::Left, cx.listener(|v, _, window, cx| window.focus(&v.focus, cx)))
                    .child(self.body(cx)),
            )
            .when_some(self.one_slide().map(|s| self.slide_bar(s, cx)), |d, bar| d.child(bar))
            .when(cut, |d| d.child(div().flex_none().pt_1().text_xs().text_color(p.text_secondary).child(t!("Önizleme sayfanın yalnızca başını gösteriyor"))))
    }
}

/// The characters in the longest cell of each column.
fn col_chars(rows: &[Vec<String>]) -> Vec<usize> {
    let mut chars = vec![0; rows.iter().map(Vec::len).max().unwrap_or(0)];
    for row in rows {
        for (c, cell) in row.iter().enumerate() {
            chars[c] = chars[c].max(cell.chars().count());
        }
    }
    chars
}

/// The columns to draw of a sheet scrolled `x` to the side in a view this wide: all of them, or of a sheet of more than
/// [`WHOLE_COLS`] those in view and a few around them. Every cell is a selectable text, and a file can have thousands in a row.
fn cols_in_view(widths: &[f32], x: f32, view: f32) -> Range<usize> {
    if widths.len() <= WHOLE_COLS {
        return 0..widths.len();
    }
    let ends = || widths.iter().scan(0.0, |end, w| { *end += w; Some(*end) });
    let first = ends().take_while(|end| *end <= x).count();
    let last = ends().take_while(|end| *end < x + view).count() + 1;
    let last = (last + 2).min(widths.len());
    first.saturating_sub(2).min(last)..last
}

/// A column's letters in Excel: 0 is A, 27 is AB.
fn column_name(col: usize) -> String {
    let mut name = Vec::new();
    let mut n = col + 1;
    while n > 0 {
        name.push((b'A' + ((n - 1) % 26) as u8) as char);
        n = (n - 1) / 26;
    }
    name.iter().rev().collect()
}

/// How many of the frozen rows or columns (`sizes`, in their order) stay in view: as many as fit in half of it. The panes were
/// frozen for Excel's window; in a narrow preview they could leave no room for the cells that scroll.
fn frozen_fit(sizes: impl Iterator<Item = f32>, view: f32) -> usize {
    let mut used = 0.0;
    sizes
        .take_while(|s| {
            used += s;
            used <= view / 2.0
        })
        .count()
}

/// The scroll offset (0 or less) that keeps the middle of a view in place when what it shows becomes `ratio` times as large.
/// `cover`: what stands still at the start of the view, before and after.
fn zoomed_offset(off: f32, view: f32, cover: (f32, f32), ratio: f32) -> f32 {
    // (the start stays the start)
    if off >= 0.0 {
        return 0.0;
    }
    let middle = |cover: f32| (view - cover) / 2.0;
    (middle(cover.1) - (middle(cover.0) - off) * ratio).min(0.0)
}

/// Scroll `scroll` so that `line` (window coordinates) is inside its view, with a margin: down (`y`) and/or sideways (`x`).
/// `cover`: what stands still over its left and top edge.
fn bring_into_view(scroll: &ScrollHandle, line: Bounds<Pixels>, y: bool, x: bool, cover: Point<Pixels>) {
    const MARGIN: Pixels = px(24.);
    let view = scroll.bounds();
    let (left, top) = (view.left() + cover.x, view.top() + cover.y);
    let mut off = scroll.offset();
    if y {
        if line.top() < top + MARGIN {
            off.y += top + MARGIN - line.top();
        } else if line.bottom() > view.bottom() - MARGIN {
            off.y -= line.bottom() - (view.bottom() - MARGIN);
        }
    }
    if x {
        if line.left() < left + MARGIN {
            off.x += left + MARGIN - line.left();
        } else if line.right() > view.right() - MARGIN {
            off.x -= (line.right() - (view.right() - MARGIN)).min(line.left() - (left + MARGIN));
        }
    }
    let max = scroll.max_offset();
    off.x = off.x.clamp(-max.x, px(0.));
    off.y = off.y.clamp(-max.y, px(0.));
    scroll.set_offset(off);
}

/// The box to type a search in; `active`: it has the keyboard. The text viewer has the same (`look::viewers::text`).
pub(crate) fn find_box(query: &Entity<InputState>, active: bool, p: &Palette) -> Div {
    h_flex()
        .h(px(26.))
        .w(px(170.))
        .px_2()
        .gap_1()
        .items_center()
        .rounded(theme::RADIUS_SM)
        // while it has the keys: on the page's own colour, outlined in the accent (without, nothing showed that a click
        // had put the caret in it)
        .bg(if active { p.content_bg } else { p.hover })
        .border_1()
        .border_color(if active { p.accent } else { p.border })
        .when(active, |d| d.shadow(vec![BoxShadow { color: p.accent.opacity(0.25), offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(2.), inset: false }]))
        .child(Icon::new(L::Search).size(px(12.)).text_color(p.text_secondary))
        // (in the text's own colours: on the white page the theme's light text could not be seen)
        .child(crate::text_menu::input(query).appearance(false).h_full().p_0().clear_button(t!("Temizle")).text_color(p.text))
}

/// A button beside the find box; `on`: it can be pressed.
pub(crate) fn tool_button(id: &'static str, icon: L, on: bool, p: &Palette) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(24.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(theme::RADIUS_SM)
        .text_color(if on { p.text } else { p.text_secondary.opacity(0.5) })
        .when(on, |d| d.cursor_pointer().hover(|s| s.bg(p.hover)))
        .child(Icon::new(icon).size(px(14.)))
}

/// The places `needle` stands in `hay`, case ignored (and the Turkish dotless ı taken as i), as byte ranges of `hay`.
pub(crate) fn find(hay: &str, needle: &str) -> Vec<Range<usize>> {
    // (Turkish has a dotless ı whose capital is I, and a dotted İ whose small letter is i: the two i's count as one, as a word
    // written in capitals is lowercased by Rust's rules, which know only the dotted pair)
    let fold = |c: char| match c.to_lowercase().next().unwrap_or(c) {
        'ı' => 'i',
        l => l,
    };
    // Plain ASCII on both sides, the usual cell: compared byte by byte, without building the folded text first (a big sheet is
    // searched at every letter typed, and that was most of the time it took). The same matches: an ASCII letter folds to itself
    // or its small letter, and ı and İ are not ASCII.
    if hay.is_ascii() && needle.is_ascii() {
        let (h, n) = (hay.as_bytes(), needle.as_bytes());
        let mut out = Vec::new();
        if n.is_empty() {
            return out;
        }
        let mut i = 0;
        while i + n.len() <= h.len() {
            if h[i..i + n.len()].eq_ignore_ascii_case(n) {
                out.push(i..i + n.len());
                i += n.len();
            } else {
                i += 1;
            }
        }
        return out;
    }
    let n: Vec<char> = needle.chars().map(fold).collect();
    if n.is_empty() {
        return Vec::new();
    }
    let h: Vec<(usize, char)> = hay.char_indices().map(|(i, c)| (i, fold(c))).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i + n.len() <= h.len() {
        if (0..n.len()).all(|k| h[i + k].1 == n[k]) {
            let end = h.get(i + n.len()).map_or(hay.len(), |x| x.0);
            out.push(h[i].0..end);
            i += n.len();
        } else {
            i += 1;
        }
    }
    out
}

/// The styles of a text of `len` bytes: its emphasis and its matches (the current one stronger), as the ordered, separate ranges
/// `SelectableText::highlights` takes.
fn style_runs(len: usize, emph: &[(Range<usize>, Emph)], marks: &[(Range<usize>, bool)], p: &Palette) -> Vec<(Range<usize>, HighlightStyle)> {
    let mut cuts: Vec<usize> = vec![0, len];
    cuts.extend(emph.iter().flat_map(|(r, _)| [r.start, r.end]));
    cuts.extend(marks.iter().flat_map(|(r, _)| [r.start, r.end]));
    cuts.retain(|&c| c <= len);
    cuts.sort_unstable();
    cuts.dedup();
    let mut out = Vec::new();
    for w in cuts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let mut st = HighlightStyle::default();
        let mut any = false;
        if let Some((_, e)) = emph.iter().find(|(r, _)| r.start <= a && b <= r.end) {
            if e.bold {
                st.font_weight = Some(FontWeight::BOLD);
            }
            if e.italic {
                st.font_style = Some(FontStyle::Italic);
            }
            if e.strike {
                st.strikethrough = Some(StrikethroughStyle { thickness: px(1.), color: None });
            }
            if e.underline {
                st.underline = Some(UnderlineStyle { thickness: px(1.), ..UnderlineStyle::default() });
            }
            st.color = e.color;
            st.background_color = e.back;
            any = true;
        }
        if let Some((_, cur)) = marks.iter().find(|(r, _)| r.start <= a && b <= r.end) {
            st.background_color = Some(p.accent.opacity(if *cur { 0.6 } else { 0.25 }));
            any = true;
        }
        if any {
            out.push((a..b, st));
        }
    }
    out
}

/// A line of prose as `rf_win::docs` writes it: its Markdown emphasis (`***`, `**`, `*`, `~~`) and escapes taken off.
fn parse_inline(s: &str) -> (String, Vec<(Range<usize>, Emph)>) {
    let mut out = String::new();
    let mut runs = Vec::new();
    let mut cur = Emph::default();
    let mut start = 0;
    let mut i = 0;
    while i < s.len() {
        let rest = &s[i..];
        if let Some(esc) = rest.strip_prefix('\\') {
            if let Some(c) = esc.chars().next() {
                out.push(c);
                i += 1 + c.len_utf8();
                continue;
            }
        }
        let (len, next) = if rest.starts_with("***") {
            (3, Emph { bold: !cur.bold, italic: !cur.italic, ..cur })
        } else if rest.starts_with("**") {
            (2, Emph { bold: !cur.bold, ..cur })
        } else if rest.starts_with("~~") {
            (2, Emph { strike: !cur.strike, ..cur })
        } else if rest.starts_with('*') {
            (1, Emph { italic: !cur.italic, ..cur })
        } else {
            let c = rest.chars().next().unwrap();
            out.push(c);
            i += c.len_utf8();
            continue;
        };
        if out.len() > start && cur != Emph::default() {
            runs.push((start..out.len(), cur));
        }
        start = out.len();
        cur = next;
        i += len;
    }
    if out.len() > start && cur != Emph::default() {
        runs.push((start..out.len(), cur));
    }
    (out, runs)
}

/// `<!-- picture width height left top right bottom file -->` (`rf_win::docs::word`).
fn picture_line(line: &str) -> Option<Picture> {
    let mut parts = line.strip_prefix("<!-- picture ")?.strip_suffix(" -->")?.splitn(7, ' ');
    let mut number = || parts.next()?.parse::<u32>().ok();
    let size = (number()? as f32, number()? as f32);
    let crop = [number()?, number()?, number()?, number()?];
    let part = parts.next()?.to_string();
    (size.0 >= 1.0 && size.1 >= 1.0).then_some(Picture { part, size, crop })
}

/// A Word or PowerPoint text as paragraphs, tables and pictures.
fn office_pieces(md: &str) -> Vec<Piece> {
    let mut out = Vec::new();
    for block in office_blocks(md) {
        match block {
            OfficeBlock::Text(text) => {
                for raw in text.lines().filter(|l| !l.trim().is_empty()) {
                    let line = raw.trim();
                    if let Some(pic) = picture_line(line) {
                        out.push(Piece::Picture(pic));
                        continue;
                    }
                    let hashes = line.chars().take_while(|&c| c == '#').count();
                    let (kind, rest) = if (1..=6).contains(&hashes) && line[hashes..].starts_with(' ') {
                        (ParaKind::Heading(hashes), &line[hashes + 1..])
                    } else if let Some(rest) = line.strip_prefix("- ") {
                        // (`docs::word`: three spaces for each level, the number in a comment, which no text of a file can be)
                        let level = (raw.len() - raw.trim_start_matches(' ').len()) / 3;
                        let (label, rest) = rest.strip_prefix("<!-- ").and_then(|r| r.split_once(" -->")).unwrap_or(("", rest));
                        (ParaKind::Item(level.min(8), label.to_string()), rest)
                    } else {
                        (ParaKind::Body, line)
                    };
                    let (text, emph) = parse_inline(rest.trim());
                    out.push(Piece::Para(Para { kind, text, emph }));
                }
            }
            OfficeBlock::Table(rows) => out.push(Piece::Table(rows)),
        }
    }
    out
}

/// The sheets of a workbook's Markdown (`rf_win::docs::xlsx`: a `## name` heading per sheet, `<!-- frozen rows columns -->` when it has
/// any, its table, `*…*` when cut short).
pub(crate) fn office_sheets(md: &str) -> Vec<OfficeSheet> {
    let mut sheets: Vec<OfficeSheet> = Vec::new();
    for block in office_blocks(md) {
        match block {
            OfficeBlock::Text(text) => {
                for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
                    if let Some(name) = line.strip_prefix("## ") {
                        let mut plain = String::new();
                        let mut chars = name.chars();
                        while let Some(c) = chars.next() {
                            if c == '\\' { plain.extend(chars.next()) } else { plain.push(c) }
                        }
                        sheets.push(OfficeSheet { name: plain, rows: Vec::new(), cut: false, frozen: (0, 0) });
                    } else if let Some(frozen) = line.strip_prefix("<!-- frozen ").and_then(|l| l.strip_suffix(" -->")) {
                        let mut n = frozen.split(' ').map(|n| n.parse().unwrap_or(0));
                        if let Some(last) = sheets.last_mut() { last.frozen = (n.next().unwrap_or(0), n.next().unwrap_or(0)) }
                    } else if line == "*…*" {
                        if let Some(last) = sheets.last_mut() { last.cut = true }
                    }
                }
            }
            OfficeBlock::Table(rows) => match sheets.last_mut() {
                Some(last) if last.rows.is_empty() => last.rows = rows,
                _ => sheets.push(OfficeSheet { name: String::new(), rows, cut: false, frozen: (0, 0) }),
            },
        }
    }
    sheets
}

/// A piece of the Markdown `rf_win::docs` makes of an Office file: prose, or a table's rows (head first) with its cells unescaped.
#[derive(Debug, PartialEq)]
pub(crate) enum OfficeBlock {
    Text(String),
    Table(Vec<Vec<String>>),
}

/// `rf_win::docs` writes each table as `| a | b |` lines with a `| --- |` line under the head (`docs::table`), cells escaped with a
/// backslash; everything between is Markdown prose.
pub(crate) fn office_blocks(md: &str) -> Vec<OfficeBlock> {
    let mut out = Vec::new();
    let mut text = String::new();
    let mut lines = md.lines().peekable();
    while let Some(line) = lines.next() {
        let is_row = |l: &str| l.trim_start().starts_with('|');
        let is_rule = |l: &str| l.trim().trim_matches('|').split('|').all(|c| !c.trim().is_empty() && c.trim().chars().all(|ch| ch == '-' || ch == ':'));
        if is_row(line) && lines.peek().is_some_and(|n| is_row(n) && is_rule(n)) {
            lines.next();
            let mut rows = vec![table_cells(line)];
            while let Some(n) = lines.next_if(|n| is_row(n)) {
                rows.push(table_cells(n));
            }
            if !text.trim().is_empty() {
                out.push(OfficeBlock::Text(std::mem::take(&mut text)));
            }
            text.clear();
            out.push(OfficeBlock::Table(rows));
        } else {
            text.push_str(line);
            text.push('\n');
        }
    }
    if !text.trim().is_empty() {
        out.push(OfficeBlock::Text(text));
    }
    out
}

pub(crate) fn table_cells(line: &str) -> Vec<String> {
    let line = line.trim();
    let line = line.strip_prefix('|').unwrap_or(line);
    let mut cells = vec![String::new()];
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => cells.last_mut().unwrap().extend(chars.next()),
            '|' => cells.push(String::new()),
            c => cells.last_mut().unwrap().push(c),
        }
    }
    if cells.last().is_some_and(|c| c.trim().is_empty()) {
        cells.pop();
    }
    cells.into_iter().map(|c| c.trim().to_string()).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn columns_are_lettered_as_in_excel() {
        let got: Vec<String> = [0, 25, 26, 27, 51, 52, 701, 702, 16_383].into_iter().map(super::column_name).collect();
        assert_eq!(got, ["A", "Z", "AA", "AB", "AZ", "BA", "ZZ", "AAA", "XFD"]);
    }

    #[test]
    fn a_workbooks_frozen_panes_reach_their_sheet() {
        let sheets = super::office_sheets("## A\n\n<!-- frozen 2 1 -->\n\n| 1 |\n| --- |\n| 2 |\n\n## B\n\n| 1 |\n| --- |\n\n");
        assert_eq!(sheets.iter().map(|s| (s.name.as_str(), s.rows.len(), s.frozen)).collect::<Vec<_>>(), [("A", 2, (2, 1)), ("B", 1, (0, 0))]);
    }

    /// A CSV file's first line is its head, which its own old table kept in view too.
    #[test]
    fn a_csv_files_head_stays_in_view() {
        assert_eq!(super::csv_sheet("a,b\n1,2\n", ',', false).frozen, (1, 0));
    }

    /// Frozen rows leave most of a small pane to the rows that scroll.
    #[test]
    fn frozen_rows_take_at_most_half_of_the_view() {
        assert_eq!(super::frozen_fit([20.0; 3].into_iter(), 300.0), 3);
        assert_eq!(super::frozen_fit([20.0; 40].into_iter(), 300.0), 7);
        assert_eq!(super::frozen_fit([400.0].into_iter(), 300.0), 0);
    }
    /// Zooming keeps what is in the middle of the view there: on row 999 it went on to about row 1300, as the scroll offset stayed
    /// the same while the rows got lower.
    #[test]
    fn zooming_keeps_the_middle_of_the_view() {
        use super::zoomed_offset;
        // rows of 20 px in a view of 400 px: the middle is at 19 800 + 200 px, row 1000; at half the size that row is at 10 000 px
        assert_eq!(zoomed_offset(-19_800.0, 400.0, (0.0, 0.0), 0.5), -9_800.0);
        // under a head of 40 px that shrinks to 20 px, the middle of the cells moves up by 10 px
        assert_eq!(zoomed_offset(-1000.0, 440.0, (40.0, 20.0), 0.5), -390.0);
        // the start of a sheet stays its start, and a small sheet does not leave it
        assert_eq!(zoomed_offset(0.0, 400.0, (0.0, 0.0), 2.0), 0.0);
        assert_eq!(zoomed_offset(-10.0, 400.0, (0.0, 0.0), 0.5), 0.0);
    }

    /// An Office file's Markdown comes apart into its prose and its tables, with the cells as they were written (a bar or a star
    /// in a cell is escaped by `docs::cell`, and comes back without the backslash).
    #[test]
    fn an_office_text_comes_apart_into_prose_and_tables() {
        use super::{OfficeBlock, office_blocks};
        let md = "## Blad1\n\n| Product | Q1 \\| Q2 | Note |\n| --- | --- | --- |\n| Pens | 12 | \\*new\\* |\n| Paper |  | |\n\nAfter the table.\n";
        assert_eq!(
            office_blocks(md),
            vec![
                OfficeBlock::Text("## Blad1\n\n".into()),
                OfficeBlock::Table(vec![
                    vec!["Product".into(), "Q1 | Q2".into(), "Note".into()],
                    vec!["Pens".into(), "12".into(), "*new*".into()],
                    vec!["Paper".into(), "".into(), "".into()],
                ]),
                OfficeBlock::Text("\nAfter the table.\n".into()),
            ]
        );
        // a workbook comes apart into its sheets, each with its name (unescaped) and whether it was cut short
        let book = "## Sales \\#1\n\n| A | B |\n| --- | --- |\n| 1 | 2 |\n\n*…*\n\n## Empty\n\n## Notes\n\n| X |\n| --- |\n| y |\n";
        assert_eq!(
            super::office_sheets(book),
            vec![
                super::OfficeSheet { name: "Sales #1".into(), rows: vec![vec!["A".into(), "B".into()], vec!["1".into(), "2".into()]], cut: true, frozen: (0, 0) },
                super::OfficeSheet { name: "Empty".into(), rows: vec![], cut: false, frozen: (0, 0) },
                super::OfficeSheet { name: "Notes".into(), rows: vec![vec!["X".into()], vec!["y".into()]], cut: false, frozen: (0, 0) },
            ]
        );
        // a line that starts with a bar but has no rule under it stays prose
        assert_eq!(office_blocks("| not a table\nnext"), vec![OfficeBlock::Text("| not a table\nnext\n".into())]);
    }

    /// A Word line loses its Markdown: escapes, and the stars and tildes of bold, italic and struck-through text, whose stretches
    /// are kept (they are drawn, and copying gives the plain text).
    #[test]
    fn a_picture_has_its_file_its_size_and_what_is_cropped_off() {
        use super::{Piece, office_pieces};
        let pieces = office_pieces("text\n\n<!-- picture 50 100 25000 0 37800 0 word/media/a photo.jpg -->\n\n\\<!-- picture 1 1 0 0 0 0 x -->\n");
        let Piece::Picture(pic) = &pieces[1] else { panic!() };
        assert_eq!(*pic, super::Picture { part: "word/media/a photo.jpg".into(), size: (50.0, 100.0), crop: [25000, 0, 37800, 0] });
        assert!(matches!(&pieces[2], Piece::Para(p) if p.text.starts_with("<!-- picture")), "what a text says is no picture");
    }

    #[test]
    fn a_picture_is_cropped_and_kept_small() {
        // left half red, right half blue
        let img = image::RgbaImage::from_fn(400, 100, |x, _| if x < 200 { image::Rgba([255, 0, 0, 255]) } else { image::Rgba([0, 0, 255, 255]) });
        let mut png = std::io::Cursor::new(Vec::new());
        img.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let pic = super::Picture { part: String::new(), size: (50.0, 25.0), crop: [50_000, 0, 0, 0] };
        let shown = super::decode_picture(png.get_ref(), &pic, 2.0).unwrap();
        assert_eq!((shown.size(0).width.0, shown.size(0).height.0), (100, 50));
        assert_eq!(&shown.as_bytes(0).unwrap()[..4], [255, 0, 0, 255], "the right half, blue, as GPUI wants it: blue first");
        assert!(super::decode_picture(b"an EMF drawing", &pic, 2.0).is_none());
    }

    /// A picture stretched on its page keeps that shape, also when its file has too few pixels for it: GPUI draws it in the shape it has.
    #[test]
    fn a_stretched_picture_keeps_the_shape_of_its_page() {
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(200, 100).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let pic = super::Picture { part: String::new(), size: (100.0, 100.0), crop: [0; 4] };
        let shape = |scale| super::decode_picture(png.get_ref(), &pic, scale).map(|i| (i.size(0).width.0, i.size(0).height.0));
        assert_eq!((shape(0.5), shape(4.0)), (Some((50, 50)), Some((200, 200))));
    }

    #[test]
    fn many_pictures_are_kept_smaller() {
        let page = super::Picture { part: String::new(), size: (600.0, 800.0), crop: [0; 4] };
        assert_eq!(super::picture_scale([page.size].into_iter()), 2.0);
        let many = super::picture_scale(std::iter::repeat_n(page.size, 1000));
        assert!((many * many * 600.0 * 800.0 * 4.0 * 1000.0 - super::PICTURES_MAX).abs() < 1000.0, "{many}");
    }

    #[test]
    fn list_items_keep_their_level_and_number() {
        use super::{ParaKind, Piece, office_pieces};
        let of = |md: &str| match office_pieces(md).remove(0) {
            Piece::Para(p) => (p.kind, p.text),
            _ => panic!(),
        };
        assert_eq!(of("- point"), (ParaKind::Item(0, String::new()), "point".into()));
        assert_eq!(of("      - <!-- 2.a) --> **bold**"), (ParaKind::Item(2, "2.a)".into()), "bold".into()));
        assert_eq!(of("- \\<!-- text --> x"), (ParaKind::Item(0, String::new()), "<!-- text --> x".into()));
    }

    #[test]
    fn a_line_of_prose_loses_its_markdown_and_keeps_its_emphasis() {
        use super::{Emph, parse_inline};
        let (text, emph) = parse_inline("Plain **bold** and *it* or ***both*** ~~gone~~ 5 \\* 3");
        assert_eq!(text, "Plain bold and it or both gone 5 * 3");
        let b = Emph { bold: true, ..Emph::default() };
        let i = Emph { italic: true, ..Emph::default() };
        let bi = Emph { bold: true, italic: true, ..Emph::default() };
        let s = Emph { strike: true, ..Emph::default() };
        assert_eq!(emph, vec![(6..10, b), (15..17, i), (21..25, bi), (26..30, s)]);
        assert_eq!(parse_inline("no marks"), ("no marks".to_string(), vec![]));
    }

    /// Finding ignores case, also beyond ASCII, and gives byte ranges of the text as written.
    #[test]
    fn a_word_is_found_whatever_its_case() {
        use super::find;
        assert_eq!(find("Tape, TAPE and tape", "tape"), vec![0..4, 6..10, 15..19]);
        assert_eq!(find("Çalışma ÇALIŞMA", "çalış"), vec![0..8, 11..18]);
        assert_eq!(find("aaa", "aa"), vec![0..2]);
        assert!(find("anything", "").is_empty());
        assert!(find("short", "longer text").is_empty());
    }

    /// A CSV file becomes one sheet without a name, its first row the head; a line break inside quotes shows as a space, and a file
    /// longer than the rows drawn says so.
    #[test]
    fn a_csv_file_becomes_one_sheet() {
        use super::{CSV_COLS, CSV_ROWS, csv_sheet};
        let s = csv_sheet("\u{feff}ad;not\r\nAli;\"iki\r\nsatır\"\r\nVeli;x\r\n", ';', false);
        assert_eq!(s.name, "");
        assert!(!s.cut);
        assert_eq!(s.rows, vec![vec!["ad", "not"], vec!["Ali", "iki satır"], vec!["Veli", "x"]]);
        let long = "a\n".repeat(CSV_ROWS + 3);
        let s = csv_sheet(&long, ',', false);
        assert_eq!((s.rows.len(), s.cut), (CSV_ROWS, true));
        // (only the start of the file was read)
        assert!(csv_sheet("a,b\n1,2\n", ',', true).cut);
        // (a line of nothing but separators: more columns than a sheet has)
        let s = csv_sheet(&format!("a,b\n{}\n", ",".repeat(50_000)), ',', false);
        assert_eq!((s.rows[0].len(), s.rows[1].len(), s.cut), (2, CSV_COLS, true));
    }

    #[test]
    fn a_wide_sheet_has_only_the_columns_in_view_drawn() {
        use super::{CSV_COLS, WHOLE_COLS, cols_in_view};
        assert_eq!(cols_in_view(&[50.0; WHOLE_COLS], 0.0, 400.0), 0..WHOLE_COLS, "one of few columns is drawn whole");
        let wide = vec![50.0; CSV_COLS];
        assert_eq!(cols_in_view(&wide, 0.0, 400.0), 0..10);
        assert_eq!(cols_in_view(&wide, 5000.0, 400.0), 98..110);
        assert_eq!(cols_in_view(&wide, 5025.0, 400.0), 98..111);
        assert_eq!(cols_in_view(&wide, 50.0 * CSV_COLS as f32 - 400.0, 400.0).end, CSV_COLS, "scrolled to its end");
        assert_eq!(cols_in_view(&wide, 1e9, 400.0), CSV_COLS - 2..CSV_COLS, "past its end, as after zooming out");
    }

    /// The emphasis and the matches of a text become separate, ordered styled stretches, a match over bold text keeping both.
    #[test]
    fn emphasis_and_matches_make_separate_styled_stretches() {
        use super::{Emph, style_runs};
        let p = crate::theme::Palette::dark();
        let b = Emph { bold: true, ..Emph::default() };
        let runs = style_runs(20, &[(5..10, b)], &[(8..14, false), (16..18, true)], &p);
        let ranges: Vec<_> = runs.iter().map(|(r, _)| r.clone()).collect();
        assert_eq!(ranges, vec![5..8, 8..10, 10..14, 16..18]);
        assert!(runs[1].1.font_weight.is_some() && runs[1].1.background_color.is_some());
        assert!(runs[0].1.background_color.is_none() && runs[2].1.font_weight.is_none());
        // the current match is marked stronger than the others
        assert!(runs[3].1.background_color.unwrap().a > runs[2].1.background_color.unwrap().a);
    }
}
