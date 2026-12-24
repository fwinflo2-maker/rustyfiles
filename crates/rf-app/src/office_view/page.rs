//! A Word text drawn as pages (`rf_win::docs::word_page`): sheets of paper under each other, with the document's own fonts, sizes,
//! colours and room between the paragraphs. The paper fits the width of the view at 100 %, and is never drawn larger than it is then.
//!
//! Every paragraph has a number, in the order it is read, that stands for it where the reading view has the number of its piece: the
//! find box, the marks and the pictures work the same in both.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use rf_win::docs::word_page::{Align, Anchor, Block, Look, Pages, Para, Table};

use super::*;

/// The room round a sheet of paper.
pub(super) const GAP: f32 = 14.0;
/// The room left and right of a cell's text (Word's own, 0.08 inch).
const CELL: f32 = 7.2;
const PAPER: u32 = 0xFFFFFF;
const INK: u32 = 0x000000;

/// The height of each page as it was last drawn, at one pixel of paper to a pixel.
pub(super) type Heights = Rc<RefCell<Vec<f32>>>;

/// Every paragraph and picture with its number, those in tables too.
fn each<'a>(blocks: &'a [Block], n: &mut usize, f: &mut dyn FnMut(usize, &'a Block)) {
    for b in blocks {
        if let Block::Table(t) = b {
            t.rows.iter().flat_map(|r| &r.cells).for_each(|c| each(&c.blocks, n, f));
        } else {
            f(*n, b);
            *n += 1;
        }
    }
}

/// Every paragraph and picture of the pages: its page, its number, itself.
pub(super) fn all(pages: &Pages) -> Vec<(usize, usize, &Block)> {
    let (mut out, mut n) = (Vec::new(), 0);
    for (page, blocks) in pages.pages.iter().enumerate() {
        each(blocks, &mut n, &mut |n, b| out.push((page, n, b)));
    }
    out
}

/// What is drawn as sheets of paper.
pub(super) enum Paper {
    Pages(Pages),
    Slides(rf_win::docs::slides::Slides),
}

impl Paper {
    fn width(&self) -> f32 {
        match self {
            Paper::Pages(p) => p.size.0,
            Paper::Slides(s) => s.size.0,
        }
    }

    /// Its paragraphs with their numbers.
    pub(super) fn texts(&self) -> Vec<(usize, &str)> {
        match self {
            Paper::Pages(p) => all(p).into_iter().filter_map(|(_, n, b)| if let Block::Para(p) = b { Some((n, p.text.as_str())) } else { None }).collect(),
            Paper::Slides(s) => slide::texts(s),
        }
    }

    /// Gives every paragraph a font this PC has.
    pub(super) fn use_fonts(&mut self, fonts: &TextSystem) {
        let here = fonts.all_font_names().iter().map(|f| f.to_lowercase()).collect();
        match self {
            Paper::Pages(p) => use_fonts(p, &here),
            Paper::Slides(s) => {
                let mut known: HashMap<(String, char), f32> = HashMap::new();
                let wide = |name: &str, c: char| {
                    *known.entry((name.to_string(), c)).or_insert_with(|| {
                        let id = fonts.resolve_font(&font(name.to_string()));
                        fonts.advance(id, px(100.0), c).map_or(0.55, |s| f32::from(s.width) / 100.0)
                    })
                };
                slide::use_fonts(s, |f| font_here(f, &here), wide)
            }
        }
    }
}

/// The pictures of the pages, by their number, to be read as the reading view's are.
pub(super) fn pictures(pages: &Pages) -> Vec<(usize, Picture)> {
    all(pages).into_iter().filter_map(|(_, n, b)| if let Block::Picture(p) = b { Some((n, Picture { part: p.part.clone(), size: p.size, crop: p.crop })) } else { None }).collect()
}

/// How large the paper is drawn at 100 %: as wide as the view leaves room for, but not larger than it is.
fn fit(view: f32, paper: f32) -> f32 {
    ((view - 2.0 * GAP - BAR) / paper).clamp(0.05, 1.0)
}

/// The pages to draw, of pages this high under each other: those in view and a view's height round it.
pub(super) fn in_view(heights: impl Iterator<Item = f32>, top: f32, view: f32) -> Range<usize> {
    let (mut y, mut from, mut to) = (GAP, None, 0);
    for (i, h) in heights.enumerate() {
        if y + h >= top - view && y <= top + 2.0 * view {
            from.get_or_insert(i);
            to = i + 1;
        }
        y += h + GAP;
    }
    from.unwrap_or(0)..to
}

/// The font a paragraph is drawn in: its own when this PC has it. Else one that is chosen here, as GPUI's own choice for a missing
/// font has no bold and no italic (Aptos, Word's font since 2023, is not on a PC as a font of Windows).
fn font_here(wanted: &str, here: &HashSet<String>) -> String {
    let has = |f: &str| here.contains(&f.to_lowercase());
    if has(wanted) {
        return wanted.to_string();
    }
    let serif = ["times", "serif", "roman", "garamond", "georgia", "cambria", "book", "palatino", "century"];
    // (Word's own font for a document that names none is Times New Roman)
    let like_book = wanted.is_empty() || (!wanted.to_lowercase().contains("sans") && serif.iter().any(|s| wanted.to_lowercase().contains(s)));
    if like_book { "Times New Roman" } else { "Segoe UI" }.to_string()
}

fn use_fonts(pages: &mut Pages, here: &HashSet<String>) {
    fn walk(blocks: &mut [Block], here: &HashSet<String>) {
        for b in blocks {
            match b {
                Block::Para(p) => p.font = font_here(&p.font, here),
                Block::Table(t) => t.rows.iter_mut().flat_map(|r| &mut r.cells).for_each(|c| walk(&mut c.blocks, here)),
                Block::Picture(_) => {}
            }
        }
    }
    pages.pages.iter_mut().for_each(|p| walk(p, here));
}

fn emph(look: &Look) -> Emph {
    let color = |c: Option<u32>| c.map(|c| Hsla::from(rgb(c)));
    Emph { bold: look.bold, italic: look.italic, strike: look.strike, underline: look.underline, color: color(look.color), back: color(look.back) }
}

pub(super) type Marks = HashMap<(usize, usize, usize, usize), Vec<(Range<usize>, bool)>>;

impl OfficeView {
    /// How many pixels a pixel of paper is drawn as; None before the view has a size.
    pub(super) fn paper_scale(&self, zoom: usize) -> Option<f32> {
        let (width, height) = (f32::from(self.scroll.bounds().size.width), f32::from(self.scroll.bounds().size.height));
        self.paper.as_ref().filter(|_| width > 0.0).map(|p| {
            let k = fit(width, p.width());
            // (a slide shown alone is seen whole)
            let k = self.one_slide().map_or(k, |s| k.min(((height - 2.0 * GAP) / s.size.1).max(0.05)));
            k * ZOOMS[zoom]
        })
    }

    /// How wide what scrolls is at a zoom step.
    fn paper_room(&self, zoom: usize) -> f32 {
        let paper = self.paper.as_ref().map_or(0.0, Paper::width);
        (paper * self.paper_scale(zoom).unwrap_or(1.0) + 2.0 * GAP + BAR).max(f32::from(self.scroll.bounds().size.width))
    }

    /// Where the view goes sideways when the zoom changes: a sheet that did not fill it keeps its middle in the middle.
    pub(super) fn paper_offset(&self, off: f32, from: usize, to: usize) -> f32 {
        let (view, old, new) = (f32::from(self.scroll.bounds().size.width), self.paper_room(from), self.paper_room(to));
        if old <= view { ((view - new) / 2.0).min(0.0) } else { zoomed_offset(off, view, (0.0, 0.0), new / old).max(view - new) }
    }

    pub(super) fn paper_body(&self, paper: &Paper, cx: &mut Context<Self>) -> AnyElement {
        let marks = self.marks();
        let mut col = v_flex().w(px(self.paper_room(self.zoom))).items_center().gap(px(GAP)).py(px(GAP));
        let one = self.one_slide().is_some();
        if one {
            col = col.min_h_full().justify_center();
        }
        if let Some(k) = self.paper_scale(self.zoom) {
            col = match paper {
                Paper::Pages(p) => col.children(self.page_sheets(p, k, &marks, cx)),
                Paper::Slides(s) => col.children(self.slide_sheets(s, k, &marks)),
            };
        }
        // the width of the view decides the size of the paper: another width is another drawing (and another height, for a slide shown alone)
        let (me, size) = (cx.entity().downgrade(), self.scroll.bounds().size);
        let back = if self.p.content_bg.a > 0.9 { self.p.text.opacity(0.1) } else { self.p.hover };
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .rounded(theme::RADIUS_SM)
            .bg(back)
            .child(
                canvas(
                    move |bounds, window, _| {
                        if bounds.size.width != size.width || (one && bounds.size.height != size.height) {
                            window.on_next_frame(move |_, cx| {
                                let _ = me.update(cx, |_, cx| cx.notify());
                            });
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .child(div().id("office-pages").size_full().overflow_scroll().track_scroll(&self.scroll).child(col))
            .child(Scrollbar::vertical("office-pages-y", &self.scroll, ScrollbarMode::Always).ink(self.p.text_secondary))
            .child(Scrollbar::horizontal("office-pages-x", &self.scroll, crate::folder_view::scrollbar_mode()).ink(self.p.text_secondary))
            .into_any_element()
    }

    fn page_sheets(&self, pages: &Pages, k: f32, marks: &Marks, cx: &mut Context<Self>) -> Vec<Div> {
        let mut sheets = Vec::with_capacity(pages.pages.len());
        let heights = self.heights.borrow().clone();
        let high = |i: usize| heights.get(i).copied().unwrap_or(0.0).max(pages.size.1) * k;
        let view = f32::from(self.scroll.bounds().size.height);
        let shown = in_view((0..pages.pages.len()).map(high), -f32::from(self.scroll.offset().y), view);
        // (the page of the current match is drawn wherever it is: the match brings itself into view)
        let hit = self.hits.get(self.at).map(|h| h.piece);
        let mut n = 0;
        for (i, blocks) in pages.pages.iter().enumerate() {
            let first = n;
            each(blocks, &mut n, &mut |_, _| {});
            let sheet = div().flex_none().w(px(pages.size.0 * k)).bg(rgb(PAPER)).shadow_md();
            if !shown.contains(&i) && !hit.is_some_and(|h| (first..n).contains(&h)) {
                sheets.push(sheet.h(px(high(i))));
                continue;
            }
            let [l, t, r, b] = pages.margins.map(|m| px(m * k));
            let known = self.heights.clone();
            let me = cx.entity().downgrade();
            let mut at = first;
            sheets.push(
                sheet
                    .relative()
                    .min_h(px(pages.size.1 * k))
                    .pl(l)
                    .pt(t)
                    .pr(r)
                    .pb(b)
                    .text_color(rgb(INK))
                    // a sheet with more on it than Word had is longer: how long is known once it is drawn
                    .child(
                        canvas(
                            move |bounds, window, _| {
                                let h = f32::from(bounds.size.height) / k;
                                let mut known = known.borrow_mut();
                                if known.len() <= i {
                                    known.resize(i + 1, 0.0);
                                }
                                if (known[i] - h).abs() > 1.0 {
                                    known[i] = h;
                                    window.on_next_frame(move |_, cx| {
                                        let _ = me.update(cx, |_, cx| cx.notify());
                                    });
                                }
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full(),
                    )
                    .child(self.paper_blocks(blocks, k, &mut at, marks)),
            );
        }
        sheets
    }

    fn paper_blocks(&self, blocks: &[Block], k: f32, n: &mut usize, marks: &Marks) -> Div {
        let mut col = v_flex().w_full().min_w_0();
        for b in blocks {
            col = match b {
                Block::Para(p) => {
                    *n += 1;
                    col.child(self.paper_para(p, k, *n - 1, marks))
                }
                Block::Picture(p) => {
                    *n += 1;
                    let row = h_flex().w_full().pl(px(p.left.max(0.0) * k));
                    col.child(aligned(row, p.align).child(self.picture_el(*n - 1, p.size, p.size.0 * k)))
                }
                Block::Table(t) => col.child(aligned(h_flex().w_full(), t.align).child(self.paper_table(t, k, n, marks).ml(px(t.left * k)))),
            };
        }
        col
    }

    pub(super) fn paper_para(&self, para: &Para, k: f32, n: usize, marks: &Marks) -> Div {
        let looks: Vec<_> = para.looks.iter().map(|(r, l)| (r.clone(), emph(l))).collect();
        // (a line that starts further in than the others cannot be drawn: all start where the text does)
        let hang = para.first.min(0.0);
        let text = if para.text.is_empty() {
            // an empty paragraph is an empty line
            div().h(px(para.line * k)).into_any_element()
        } else {
            self.text_el(n, &para.text, &looks, marks.get(&(0, n, 0, 0)), None, Reveal::ALL, "\n")
        };
        h_flex()
            .w_full()
            .items_start()
            .mt(px(para.before * k))
            .mb(px(para.after * k))
            .pl(px((para.left + hang).max(0.0) * k))
            .pr(px(para.right.max(0.0) * k))
            .text_size(px(para.size * k))
            .line_height(px(para.line * k))
            .font_family(para.font.clone())
            .when_some(para.fill, |d, c| d.bg(rgb(c)))
            .when(!para.label.is_empty(), |d| d.child(div().flex_none().min_w(px(-hang * k)).pr(px(4.0 * k)).when_some(para.label_color, |d, c| d.text_color(rgb(c))).child(para.label.clone())))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .map(|d| match para.align {
                        Align::Left => d,
                        Align::Center => d.text_center(),
                        Align::Right => d.text_right(),
                    })
                    .child(text),
            )
    }

    fn paper_table(&self, table: &Table, k: f32, n: &mut usize, marks: &Marks) -> Div {
        let mut grid = v_flex().flex_none();
        for row in &table.rows {
            let mut at = 0;
            let mut cells = h_flex().items_stretch().min_h(px(row.height * k));
            for cell in &row.cells {
                let width: f32 = (at..at + cell.span).map(|c| table.widths.get(c).copied().unwrap_or(96.0)).sum();
                at += cell.span;
                // (each line lies on the edge itself, where the cell beside it draws the same one)
                let edge = |side: usize| cell.lines[side].map(|(color, w)| (thick(w, k), div().absolute().bg(rgb(color))));
                cells = cells.child(
                    v_flex()
                        .relative()
                        .flex_none()
                        .w(px(width * k))
                        .px(px(CELL * k))
                        .map(|d| match cell.anchor {
                            Anchor::Top => d,
                            Anchor::Middle => d.justify_center(),
                            Anchor::Bottom => d.justify_end(),
                        })
                        .when_some(cell.fill, |d, c| d.bg(rgb(c)))
                        .child(self.paper_blocks(&cell.blocks, k, n, marks).flex_none())
                        .children(edge(0).map(|(w, d)| d.top_0().bottom_0().left(px(-w / 2.0)).w(px(w))))
                        .children(edge(1).map(|(w, d)| d.left_0().right_0().top(px(-w / 2.0)).h(px(w))))
                        .children(edge(2).map(|(w, d)| d.top_0().bottom_0().right(px(-w / 2.0)).w(px(w))))
                        .children(edge(3).map(|(w, d)| d.left_0().right_0().bottom(px(-w / 2.0)).h(px(w)))),
                );
            }
            grid = grid.child(cells);
        }
        grid
    }
}

/// How thick a line is drawn: a thin one stays seen on a small page.
pub(super) fn thick(line: f32, k: f32) -> f32 {
    (line * k).max(0.75)
}

fn aligned(row: Div, align: Align) -> Div {
    match align {
        Align::Left => row,
        Align::Center => row.justify_center(),
        Align::Right => row.justify_end(),
    }
}

#[cfg(test)]
mod tests {
    use super::{BAR, GAP, all, fit, font_here, in_view};
    use rf_win::docs::word_page::{Block, Cell, Pages, Para, Row, Table};

    #[test]
    fn paragraphs_are_numbered_as_they_are_read() {
        let p = |t: &str| Block::Para(Para { text: t.into(), ..Para::default() });
        let cell = |b| Cell { span: 1, blocks: vec![b], ..Cell::default() };
        let table = Block::Table(Table { rows: vec![Row { cells: vec![cell(p("b")), cell(p("c"))], ..Row::default() }], ..Table::default() });
        let pages = Pages { size: (800.0, 1000.0), margins: [0.0; 4], pages: vec![vec![p("a"), table], vec![p("d")]] };
        let got: Vec<_> = all(&pages).into_iter().map(|(page, n, b)| (page, n, if let Block::Para(p) = b { p.text.as_str() } else { "" })).collect();
        assert_eq!(got, [(0, 0, "a"), (0, 1, "b"), (0, 2, "c"), (1, 3, "d")]);
    }

    #[test]
    fn a_font_this_pc_does_not_have_is_replaced_by_one_with_a_bold() {
        let here = ["calibri", "segoe ui", "times new roman"].map(String::from).into();
        let got = ["Calibri", "Aptos", "EB Garamond", "PT Sans Serif", ""].map(|f| font_here(f, &here));
        assert_eq!(got, ["Calibri", "Segoe UI", "Times New Roman", "Segoe UI", "Times New Roman"]);
    }

    #[test]
    fn the_paper_fits_the_view_and_is_not_blown_up() {
        assert_eq!(fit(2000.0, 800.0), 1.0);
        assert_eq!(fit(400.0 + 2.0 * GAP + BAR, 800.0), 0.5);
    }

    #[test]
    fn only_the_pages_round_the_view_are_drawn() {
        let pages = || std::iter::repeat_n(1000.0, 50);
        assert_eq!(in_view(pages(), 0.0, 800.0), 0..2);
        assert_eq!(in_view(pages(), 10_200.0, 800.0), 9..12);
        assert_eq!(in_view(pages(), 50_000.0, 800.0).end, 50);
    }
}
