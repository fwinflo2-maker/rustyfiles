//! A Word file (docx) as pages: the size of the paper, and each paragraph, table and picture as the document's styles draw it. For a
//! preview that looks like the page; not a copy of Word's own layout (a line can break elsewhere, text does not run round a picture).
//!
//! Where the pages end is not worked out here: Word writes in the file where they ended when it last saved it
//! (`lastRenderedPageBreak`). A file of another program often has only the breaks someone put in, and is then one long sheet.
//!
//! All measures are in pixels of 1/96 inch.

use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;

use roxmltree::Node;

use super::word::{STYLE_DEPTH, Word, inside, is, picture, val};
use super::{attr, child, open_zip, zip_text};

/// More text than this is not drawn as pages (it is still drawn as text).
const TEXT_MAX: usize = 1 << 20;

#[derive(Debug, Clone, PartialEq)]
pub struct Pages {
    /// The paper, and its margins: left, top, right, bottom.
    pub size: (f32, f32),
    pub margins: [f32; 4],
    pub pages: Vec<Vec<Block>>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Para(Para),
    Table(Table),
    Picture(Picture),
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

/// Where in its cell a text stands.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum Anchor {
    #[default]
    Top,
    Middle,
    Bottom,
}

/// How a stretch of text looks where it differs from the plain text of its paragraph.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Look {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    /// 0xRRGGBB
    pub color: Option<u32>,
    pub back: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Para {
    pub text: String,
    pub looks: Vec<(Range<usize>, Look)>,
    /// What stands before it in a list, in the room before `left`.
    pub label: String,
    pub label_color: Option<u32>,
    /// The font and size of most of its text.
    pub font: String,
    pub size: f32,
    /// The height of a line.
    pub line: f32,
    pub before: f32,
    pub after: f32,
    pub left: f32,
    pub right: f32,
    /// How much further its first line starts (less than 0: further out).
    pub first: f32,
    pub align: Align,
    pub fill: Option<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub part: String,
    pub size: (f32, f32),
    /// Cropped off its left, top, right and bottom, in 1/100000.
    pub crop: [u32; 4],
    pub align: Align,
    pub left: f32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Table {
    pub widths: Vec<f32>,
    pub rows: Vec<Row>,
    pub align: Align,
    /// Where it starts, from the left margin of the page (less than 0: out in the margin).
    pub left: f32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Row {
    pub cells: Vec<Cell>,
    /// It is at least this high.
    pub height: f32,
}

/// A line round a cell: its colour and how thick it is.
pub type Edge = Option<(u32, f32)>;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Cell {
    /// The columns it covers.
    pub span: usize,
    pub blocks: Vec<Block>,
    pub fill: Option<u32>,
    /// It goes on from the cell above.
    pub lower: bool,
    /// The lines at its left, top, right and bottom.
    pub lines: [Edge; 4],
    pub anchor: Anchor,
}

/// What a style or a paragraph says of its text; None where it says nothing.
#[derive(Debug, Clone, Default)]
struct RunProps {
    font: Option<String>,
    size: Option<f32>,
    bold: Option<bool>,
    italic: Option<bool>,
    underline: Option<bool>,
    strike: Option<bool>,
    hidden: Option<bool>,
    caps: Option<bool>,
    /// None in it: the page's own.
    color: Option<Option<u32>>,
    back: Option<Option<u32>>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Line {
    /// Times the font's own.
    Times(f32),
    Exact(f32),
    AtLeast(f32),
}

#[derive(Debug, Clone, Default)]
struct ParaProps {
    align: Option<Align>,
    before: Option<f32>,
    after: Option<f32>,
    line: Option<Line>,
    left: Option<f32>,
    right: Option<f32>,
    first: Option<f32>,
    fill: Option<Option<u32>>,
    /// No room between two paragraphs of the same style.
    tight: Option<bool>,
    new_page: Option<bool>,
}

macro_rules! over {
    ($a:ident, $b:ident, $($f:ident),*) => { $( if $b.$f.is_some() { $a.$f = $b.$f.clone(); } )* };
}

impl RunProps {
    /// With what `b` says laid over it.
    fn with(mut self, b: &RunProps) -> Self {
        let a = &mut self;
        over!(a, b, font, size, bold, italic, underline, strike, hidden, caps, color, back);
        self
    }
}

impl ParaProps {
    fn with(mut self, b: &ParaProps) -> Self {
        let a = &mut self;
        over!(a, b, align, before, after, line, left, right, first, fill, tight, new_page);
        self
    }
}

/// What a table, its style or a cell says of the lines: left, top, right, bottom, between the rows and between the columns.
type Lines = [Option<Edge>; 6];

#[derive(Default)]
struct Style {
    based_on: Option<String>,
    run: RunProps,
    para: ParaProps,
    /// The lines a table style draws.
    lines: Lines,
}

/// A twentieth of a point, Word's usual measure, in pixels.
fn twips(v: &str) -> Option<f32> {
    v.parse::<f32>().ok().map(|v| v / 15.0).filter(|v| v.abs() < 5000.0)
}

fn hex(v: &str) -> Option<u32> {
    (v.len() == 6).then(|| u32::from_str_radix(v, 16).ok()).flatten()
}

/// The names of Word's marker pen.
fn marker(name: &str) -> Option<u32> {
    Some(match name {
        "yellow" => 0xFFFF00,
        "green" => 0x00FF00,
        "cyan" => 0x00FFFF,
        "magenta" => 0xFF00FF,
        "blue" => 0x0000FF,
        "red" => 0xFF0000,
        "darkBlue" => 0x000080,
        "darkCyan" => 0x008080,
        "darkGreen" => 0x008000,
        "darkMagenta" => 0x800080,
        "darkRed" => 0x800000,
        "darkYellow" => 0x808000,
        "darkGray" => 0x808080,
        "lightGray" => 0xC0C0C0,
        "black" => 0x000000,
        "white" => 0xFFFFFF,
        _ => return None,
    })
}

/// A property that can be on, off, or not there.
fn flag(n: Node, name: &str) -> Option<bool> {
    child(n, name).map(|b| !matches!(attr(b, "val"), Some("0" | "false" | "none" | "off")))
}

/// The colour a `shd` fills with.
fn fill(n: Option<Node>) -> Option<Option<u32>> {
    n.and_then(|n| child(n, "shd")).and_then(|s| attr(s, "fill")).map(hex)
}

#[derive(Default)]
struct Reader {
    word: Word,
    styles: HashMap<String, Style>,
    /// The style of a paragraph that names none.
    plain: String,
    /// What the document says of all its text.
    base: (RunProps, ParaProps),
    /// The theme's fonts, for headings and for text.
    fonts: (String, String),
    /// The indents of the lists' levels, by list and level.
    indents: HashMap<(String, usize), ParaProps>,
    pages: Vec<Vec<Block>>,
    /// The page has something on it (more than empty paragraphs).
    used: bool,
    /// The text read so far.
    len: usize,
}

impl Reader {
    fn run_props(&self, rp: Option<Node>) -> RunProps {
        let Some(rp) = rp else { return RunProps::default() };
        let font = child(rp, "rFonts").and_then(|f| match attr(f, "asciiTheme") {
            Some(t) => Some(if t.starts_with("major") { &self.fonts.0 } else { &self.fonts.1 }).filter(|f| !f.is_empty()).cloned(),
            None => attr(f, "ascii").map(str::to_string),
        });
        RunProps {
            font,
            // (in half points)
            size: val(rp, "sz").and_then(|v| v.parse::<f32>().ok()).map(|v| (v / 2.0).clamp(1.0, 400.0) * 96.0 / 72.0),
            bold: flag(rp, "b"),
            italic: flag(rp, "i"),
            underline: flag(rp, "u"),
            strike: flag(rp, "strike").or_else(|| flag(rp, "dstrike")),
            hidden: flag(rp, "vanish"),
            caps: flag(rp, "caps"),
            color: val(rp, "color").map(hex),
            back: val(rp, "highlight").map(marker).or_else(|| fill(Some(rp))),
        }
    }

    fn para_props(&self, pp: Option<Node>) -> ParaProps {
        let Some(pp) = pp else { return ParaProps::default() };
        let spacing = child(pp, "spacing");
        let of = |n: Option<Node>, name: &str| n.and_then(|n| attr(n, name)).and_then(twips);
        let line = spacing.and_then(|s| {
            let v = attr(s, "line")?.parse::<f32>().ok().filter(|v| *v > 0.0)?;
            Some(match attr(s, "lineRule") {
                Some("exact") => Line::Exact(v / 15.0),
                Some("atLeast") => Line::AtLeast(v / 15.0),
                _ => Line::Times((v / 240.0).min(10.0)),
            })
        });
        let ind = child(pp, "ind");
        ParaProps {
            align: val(pp, "jc").map(|v| match v {
                "center" => Align::Center,
                "right" | "end" => Align::Right,
                // (text is not stretched to both edges here)
                _ => Align::Left,
            }),
            before: of(spacing, "before"),
            after: of(spacing, "after"),
            line,
            left: of(ind, "left").or_else(|| of(ind, "start")),
            right: of(ind, "right").or_else(|| of(ind, "end")),
            first: of(ind, "hanging").map(|v| -v).or_else(|| of(ind, "firstLine")),
            fill: fill(Some(pp)),
            tight: flag(pp, "contextualSpacing"),
            new_page: flag(pp, "pageBreakBefore"),
        }
    }

    /// A style with those it is based on under it.
    fn style(&self, id: &str) -> (RunProps, ParaProps, Lines) {
        let mut chain = Vec::new();
        let mut at = Some(id);
        while let Some(s) = at.and_then(|id| self.styles.get(id)).filter(|_| chain.len() < STYLE_DEPTH) {
            chain.push(s);
            at = s.based_on.as_deref();
        }
        chain.iter().rev().fold(Default::default(), |(r, p, l): (RunProps, ParaProps, Lines), s| (r.with(&s.run), p.with(&s.para), over(l, s.lines)))
    }

    fn read_styles(&mut self, xml: &str) {
        let Ok(doc) = roxmltree::Document::parse(xml) else { return };
        let root = doc.root_element();
        if let Some(d) = child(root, "docDefaults") {
            let of = |outer: &str, inner: &str| child(d, outer).and_then(|n| child(n, inner));
            self.base = (self.run_props(of("rPrDefault", "rPr")), self.para_props(of("pPrDefault", "pPr")));
        }
        for s in root.children().filter(|n| is(*n, "style")) {
            let Some(id) = attr(s, "styleId") else { continue };
            if attr(s, "type") == Some("paragraph") && matches!(attr(s, "default"), Some("1" | "true")) {
                self.plain = id.to_string();
            }
            let lines = lines(child(s, "tblPr"), "tblBorders");
            let style = Style { based_on: val(s, "basedOn").map(str::to_string), run: self.run_props(child(s, "rPr")), para: self.para_props(child(s, "pPr")), lines };
            self.styles.insert(id.to_string(), style);
        }
    }

    fn read_indents(&mut self, xml: &str) {
        let Ok(doc) = roxmltree::Document::parse(xml) else { return };
        for n in doc.root_element().children().filter(|n| is(*n, "abstractNum")) {
            for l in n.children().filter(|l| is(*l, "lvl")) {
                if let (Some(id), Some(level)) = (attr(n, "abstractNumId"), attr(l, "ilvl").and_then(|v| v.parse().ok())) {
                    self.indents.insert((id.to_string(), level), self.para_props(child(l, "pPr")));
                }
            }
        }
    }

    fn put(&mut self, block: Block) {
        self.used |= !matches!(&block, Block::Para(p) if p.text.trim().is_empty() && p.label.is_empty());
        if self.pages.is_empty() {
            self.pages.push(Vec::new());
        }
        self.pages.last_mut().unwrap().push(block);
    }

    /// The next page starts here. `told`: only because Word ended a page here, which it also says after a break someone put in.
    fn turn(&mut self, told: bool) {
        if told && !self.used {
            return;
        }
        if self.pages.is_empty() {
            self.pages.push(Vec::new());
        }
        self.pages.push(Vec::new());
        self.used = false;
    }

    fn blocks(&mut self, parent: Node, table: Option<&ParaProps>) {
        let mut last: Option<String> = None;
        for n in parent.children() {
            if self.len > TEXT_MAX {
                return;
            }
            match n.tag_name().name() {
                "p" => {
                    let style = child(n, "pPr").and_then(|p| val(p, "pStyle")).unwrap_or(&self.plain).to_string();
                    for part in self.paragraph(n, table) {
                        match part {
                            Part::Turn(told) => self.turn(told),
                            Part::Block(mut b) => {
                                if let Block::Para(p) = &mut b
                                    && last.as_ref() == Some(&style)
                                    && self.style(&style).1.tight == Some(true)
                                {
                                    p.before = 0.0;
                                    if let Some(Block::Para(above)) = self.pages.last_mut().and_then(|p| p.last_mut()) {
                                        above.after = 0.0;
                                    }
                                }
                                self.put(b);
                            }
                        }
                    }
                    last = Some(style);
                }
                "tbl" => {
                    self.table(n);
                    last = None;
                }
                "sdt" | "sdtContent" | "customXml" | "smartTag" => self.blocks(n, table),
                _ => {}
            }
        }
    }

    /// A paragraph, in more than one part when a page ends in it or a picture stands in it.
    fn paragraph(&mut self, p: Node, table: Option<&ParaProps>) -> Vec<Part> {
        let props = child(p, "pPr");
        let own_style = props.and_then(|pp| val(pp, "pStyle"));
        let style = own_style.unwrap_or(&self.plain).to_string();
        let (run, para, _) = self.style(&style);
        let run = self.base.0.clone().with(&run);
        let mut item = self.word.item(props, own_style);
        let mut look = self.base.1.clone();
        if let Some(t) = table {
            look = look.with(t);
        }
        look = look.with(&para);
        if let Some(i) = &item {
            look = look.with(self.indents.get(&(i.list.clone(), i.level)).unwrap_or(&ParaProps::default()));
        }
        let look = look.with(&self.para_props(props));

        let mut out = Runs { reader: self, run, parts: vec![], text: String::new(), looks: vec![], sizes: vec![], boxes: vec![] };
        if look.new_page == Some(true) {
            out.parts.push(Raw::Turn(true));
        }
        out.walk(p);
        out.end(true);
        let (raw, boxes, plain) = (out.parts, out.boxes, out.run);

        let mut parts = Vec::new();
        let count = raw.iter().filter(|r| matches!(r, Raw::Text(..))).count();
        let align = look.align.unwrap_or_default();
        let left = look.left.unwrap_or(0.0);
        let mut seen = 0;
        for r in raw {
            match r {
                Raw::Turn(told) => parts.push(Part::Turn(told)),
                Raw::Picture(part, size, crop) => parts.push(Part::Block(Block::Picture(Picture { part, size, crop, align, left }))),
                Raw::Text(text, looks, sizes) => {
                    // the font and size of most of the text
                    let (font, size) = sizes.iter().max_by_key(|(n, _)| *n).map(|(_, f)| f.clone()).unwrap_or((plain.font.clone().unwrap_or_default(), plain.size.unwrap_or(13.33)));
                    let line = match look.line.unwrap_or(Line::Times(1.0)) {
                        // (a font's own line is about 1.22 times its size)
                        Line::Times(t) => size * 1.22 * t,
                        Line::Exact(v) => v,
                        Line::AtLeast(v) => v.max(size * 1.22),
                    };
                    self.len += text.len();
                    let first = seen == 0;
                    seen += 1;
                    parts.push(Part::Block(Block::Para(Para {
                        text,
                        looks,
                        label: if first { item.take().map(|i| if i.label.is_empty() { "•".to_string() } else { i.label }).unwrap_or_default() } else { String::new() },
                        label_color: None,
                        font,
                        size,
                        line,
                        before: if first { look.before.unwrap_or(0.0) } else { 0.0 },
                        after: if seen == count { look.after.unwrap_or(0.0) } else { 0.0 },
                        left,
                        right: look.right.unwrap_or(0.0),
                        first: if first { look.first.unwrap_or(0.0) } else { 0.0 },
                        align,
                        fill: look.fill.flatten(),
                    })));
                }
            }
        }
        for b in boxes {
            for n in b.children().filter(|n| is(*n, "p")) {
                parts.extend(self.paragraph(n, None).into_iter().filter(|p| matches!(p, Part::Block(_))));
            }
        }
        // (a section that starts on a new page ends with this paragraph)
        if let Some(sect) = props.and_then(|p| child(p, "sectPr"))
            && val(sect, "type") != Some("continuous")
        {
            parts.push(Part::Turn(false));
        }
        parts
    }

    fn table(&mut self, tbl: Node) {
        let props = child(tbl, "tblPr");
        let (_, para, ruled) = props.and_then(|p| val(p, "tblStyle")).map(|s| self.style(s)).unwrap_or_default();
        let widths: Vec<f32> = child(tbl, "tblGrid").map(|g| g.children().filter_map(|c| attr(c, "w").and_then(twips)).collect()).unwrap_or_default();
        let align = props.map(|p| self.para_props(Some(p)).align.unwrap_or_default()).unwrap_or_default();
        let ruled = over(ruled, lines(props, "tblBorders"));
        // (one in the middle or at the right stands there whatever its indent)
        let left = if align == Align::Left { props.and_then(|p| child(p, "tblInd")).and_then(|i| attr(i, "w")).and_then(twips).unwrap_or(0.0) } else { 0.0 };
        let empty = Table { widths, rows: Vec::new(), align, left };
        let mut table = empty.clone();
        let mut told = Vec::new();
        for tr in inside(tbl, "tr") {
            let props = child(tr, "trPr");
            if props.is_some_and(|p| child(p, "del").is_some()) {
                continue;
            }
            // (a page that ended in a row: the row goes to the next page whole)
            if !table.rows.is_empty() && tr.descendants().any(|n| is(n, "lastRenderedPageBreak")) {
                rule(&mut table, &ruled, &std::mem::take(&mut told));
                self.put(Block::Table(std::mem::replace(&mut table, empty.clone())));
                self.turn(true);
            }
            let number = |n: Option<Node>, name: &str| n.and_then(|p| val(p, name)).and_then(|v| v.parse::<usize>().ok()).unwrap_or(0).min(64);
            let mut row = Row { height: props.and_then(|p| val(p, "trHeight")).and_then(twips).unwrap_or(0.0).max(0.0), cells: Vec::new() };
            if number(props, "gridBefore") > 0 {
                row.cells.push(Cell { span: number(props, "gridBefore"), ..Cell::default() });
            }
            let mut own = vec![Lines::default(); row.cells.len()];
            for tc in inside(tr, "tc") {
                let props = child(tc, "tcPr");
                let lower = props.and_then(|p| child(p, "vMerge")).is_some_and(|m| attr(m, "val") != Some("restart"));
                // the cell's text is read as a page of its own
                let outer = (std::mem::take(&mut self.pages), self.used);
                self.blocks(tc, Some(&para));
                let blocks = std::mem::replace(&mut self.pages, outer.0).into_iter().flatten().collect();
                self.used = outer.1;
                let anchor = match props.and_then(|p| val(p, "vAlign")) {
                    Some("center" | "both") => Anchor::Middle,
                    Some("bottom") => Anchor::Bottom,
                    _ => Anchor::Top,
                };
                own.push(lines(props, "tcBorders"));
                row.cells.push(Cell { span: number(props, "gridSpan").max(1), blocks, fill: fill(props).flatten(), lower, anchor, ..Cell::default() });
            }
            told.push(own);
            table.rows.push(row);
        }
        if !table.rows.is_empty() {
            rule(&mut table, &ruled, &told);
            self.put(Block::Table(table));
        }
    }
}

fn lines(n: Option<Node>, name: &str) -> Lines {
    let Some(b) = n.and_then(|n| child(n, name)) else { return Lines::default() };
    [["left", "start"], ["top", ""], ["right", "end"], ["bottom", ""], ["insideH", ""], ["insideV", ""]].map(|names| {
        let l = names.iter().find_map(|n| child(b, n))?;
        Some(match attr(l, "val") {
            None | Some("none" | "nil") => None,
            // (in eighths of a point; "auto" is black)
            _ => Some((attr(l, "color").and_then(hex).unwrap_or(0), attr(l, "sz").and_then(|v| v.parse::<f32>().ok()).unwrap_or(4.0).clamp(2.0, 96.0) / 6.0)),
        })
    })
}

/// `a` with what `b` says laid over it.
fn over(a: Lines, b: Lines) -> Lines {
    std::array::from_fn(|i| b[i].or(a[i]))
}

/// Gives every cell its lines: what it says itself (`told`), else what the table says of its edge and of the lines inside.
fn rule(table: &mut Table, of: &Lines, told: &[Vec<Lines>]) {
    let at = |row: &Row, i: usize| row.cells[..i].iter().map(|c| c.span).sum::<usize>();
    // the columns of each row that go on from the row above
    let lower: Vec<Vec<usize>> = table.rows.iter().map(|r| (0..r.cells.len()).filter(|i| r.cells[*i].lower).map(|i| at(r, i)).collect()).collect();
    let last = table.rows.len().saturating_sub(1);
    for (r, row) in table.rows.iter_mut().enumerate() {
        let end = row.cells.len().saturating_sub(1);
        for i in 0..row.cells.len() {
            let col = at(row, i);
            let side = |s: usize, inside: usize, edge: bool| told[r][i][s].or(of[if edge { s } else { inside }]).flatten();
            row.cells[i].lines = [
                side(0, 5, i == 0),
                // (one merged with the cell above has no line between them)
                side(1, 4, r == 0).filter(|_| !row.cells[i].lower),
                side(2, 5, i == end),
                side(3, 4, r == last).filter(|_| !lower.get(r + 1).is_some_and(|l| l.contains(&col))),
            ];
        }
    }
}

enum Part {
    Turn(bool),
    Block(Block),
}

type Font = (String, f32);

enum Raw {
    Turn(bool),
    Picture(String, (f32, f32), [u32; 4]),
    Text(String, Vec<(Range<usize>, Look)>, Vec<(usize, Font)>),
}

/// The runs of a paragraph being read.
struct Runs<'r, 'a, 'i> {
    reader: &'r Reader,
    /// How its text looks where a run says nothing.
    run: RunProps,
    parts: Vec<Raw>,
    text: String,
    looks: Vec<(Range<usize>, Look)>,
    /// How much of the text has which font and size.
    sizes: Vec<(usize, Font)>,
    boxes: Vec<Node<'a, 'i>>,
}

impl<'a, 'i> Runs<'_, 'a, 'i> {
    /// Ends the text so far. `last`: the paragraph ends, which is a line of its own even when it is empty.
    fn end(&mut self, last: bool) {
        // (after a break someone put in, what is left of its paragraph is no line on the new page, as in Word)
        let alone = !self.parts.iter().any(|p| matches!(p, Raw::Text(..) | Raw::Picture(..) | Raw::Turn(false)));
        if !self.text.is_empty() || (last && alone) {
            self.parts.push(Raw::Text(std::mem::take(&mut self.text), std::mem::take(&mut self.looks), std::mem::take(&mut self.sizes)));
        }
    }

    fn walk(&mut self, n: Node<'a, 'i>) {
        for c in n.children() {
            match c.tag_name().name() {
                "r" => self.run(c),
                "pPr" | "del" | "moveFrom" => {}
                _ => self.walk(c),
            }
        }
    }

    fn run(&mut self, r: Node<'a, 'i>) {
        let rp = child(r, "rPr");
        let mut props = self.run.clone();
        if let Some(style) = rp.and_then(|p| val(p, "rStyle")) {
            props = props.with(&self.reader.style(style).0);
        }
        let props = props.with(&self.reader.run_props(rp));
        let on = |f: Option<bool>| f == Some(true);
        if on(props.hidden) {
            return;
        }
        let look = Look { bold: on(props.bold), italic: on(props.italic), underline: on(props.underline), strike: on(props.strike), color: props.color.flatten(), back: props.back.flatten() };
        for c in r.children() {
            let t = match c.tag_name().name() {
                "t" => c.text().unwrap_or(""),
                "tab" | "ptab" => "\t",
                "br" if attr(c, "type") == Some("page") => {
                    self.end(false);
                    self.parts.push(Raw::Turn(false));
                    continue;
                }
                "br" | "cr" => "\n",
                "noBreakHyphen" => "\u{2011}",
                "lastRenderedPageBreak" => {
                    self.end(false);
                    self.parts.push(Raw::Turn(true));
                    continue;
                }
                "drawing" | "pict" | "object" | "AlternateContent" => {
                    self.drawing(c);
                    continue;
                }
                _ => continue,
            };
            let t = if on(props.caps) { t.to_uppercase() } else { t.to_string() };
            let from = self.text.len();
            self.text.push_str(&t);
            let range = from..self.text.len();
            if range.is_empty() {
                continue;
            }
            let font = (props.font.clone().unwrap_or_default(), props.size.unwrap_or(13.33));
            match self.sizes.iter_mut().find(|(_, f)| *f == font) {
                Some((n, _)) => *n += range.len(),
                None => self.sizes.push((range.len(), font)),
            }
            if look != Look::default() {
                match self.looks.last_mut() {
                    Some((r, l)) if *l == look && r.end == range.start => r.end = range.end,
                    _ => self.looks.push((range, look)),
                }
            }
        }
    }

    fn drawing(&mut self, n: Node<'a, 'i>) {
        if is(n, "AlternateContent") {
            if let Some(c) = child(n, "Choice").or_else(|| child(n, "Fallback")) {
                self.drawing(c);
            }
        } else if is(n, "txbxContent") {
            self.boxes.push(n);
        } else if is(n, "pic") {
            if let Some((p, part)) = picture(n).and_then(|p| Some((self.reader.word.file(p.rel)?.to_string(), p))).map(|(f, p)| (p, f)) {
                self.end(false);
                self.parts.push(Raw::Picture(part, (p.size.0 as f32, p.size.1 as f32), p.crop));
            }
        } else {
            n.children().for_each(|c| self.drawing(c));
        }
    }
}

/// The pages of a Word file; None when it cannot be read.
pub fn pages(path: &Path) -> Option<Pages> {
    let mut zip = open_zip(path).ok()?;
    let xml = zip_text(&mut zip, "word/document.xml")?;
    let mut part = |name: &str| zip_text(&mut zip, name).unwrap_or_default();
    let (styles, numbering, rels, theme) = (part("word/styles.xml"), part("word/numbering.xml"), part("word/_rels/document.xml.rels"), part("word/theme/theme1.xml"));
    read(&xml, &styles, &numbering, &rels, &theme)
}

fn read(xml: &str, styles: &str, numbering: &str, rels: &str, theme: &str) -> Option<Pages> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    let body = doc.descendants().find(|n| is(*n, "body"))?;
    let mut r = Reader { word: Word::new(Some(styles), Some(numbering), Some(rels)), ..Reader::default() };
    if let Ok(doc) = roxmltree::Document::parse(theme) {
        let font = |name: &str| doc.descendants().find(|n| is(*n, name)).and_then(|f| child(f, "latin")).and_then(|l| attr(l, "typeface")).unwrap_or("").to_string();
        r.fonts = (font("majorFont"), font("minorFont"));
    }
    r.read_styles(styles);
    r.read_indents(numbering);
    r.blocks(body, None);
    if r.len > TEXT_MAX {
        return None;
    }
    // (the last section's paper, for all pages)
    let sect = child(body, "sectPr");
    let of = |name: &str, side: &str| sect.and_then(|s| child(s, name)).and_then(|n| attr(n, side)).and_then(twips);
    let size = (of("pgSz", "w").unwrap_or(793.7).clamp(100.0, 4000.0), of("pgSz", "h").unwrap_or(1122.5).clamp(100.0, 4000.0));
    // (a margin can be less than nothing: the header may then stand in the text)
    let margins = ["left", "top", "right", "bottom"].map(|s| of("pgMar", s).unwrap_or(94.5).abs().min(size.0.min(size.1) * 0.4));
    let mut pages = r.pages;
    while pages.len() > 1 && pages.last().is_some_and(Vec::is_empty) {
        pages.pop();
    }
    Some(Pages { size, margins, pages })
}

#[cfg(test)]
mod tests {
    use super::*;

    const STYLES: &str = r#"<w:styles xmlns:w="w"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:asciiTheme="minorHAnsi"/><w:sz w:val="24"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="150" w:line="240" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults>
<w:style w:type="paragraph" w:default="1" w:styleId="Standaard"><w:name w:val="Normal"/></w:style>
<w:style w:type="paragraph" w:styleId="Kop1"><w:name w:val="heading 1"/><w:basedOn w:val="Standaard"/><w:pPr><w:spacing w:before="300"/><w:jc w:val="center"/></w:pPr><w:rPr><w:rFonts w:asciiTheme="majorHAnsi"/><w:color w:val="0F4761"/><w:sz w:val="48"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="List"><w:name w:val="List Paragraph"/><w:pPr><w:contextualSpacing/></w:pPr></w:style>
<w:style w:type="character" w:styleId="Strong"><w:rPr><w:b/></w:rPr></w:style>
<w:style w:type="table" w:styleId="Grid"><w:pPr><w:spacing w:after="0"/></w:pPr><w:tblPr><w:tblBorders><w:top w:val="single"/></w:tblBorders></w:tblPr></w:style></w:styles>"#;
    const THEME: &str = r#"<a:theme xmlns:a="a"><a:majorFont><a:latin typeface="Aptos Display"/></a:majorFont><a:minorFont><a:latin typeface="Aptos"/></a:minorFont></a:theme>"#;
    const LISTS: &str = r#"<w:numbering xmlns:w="w"><w:abstractNum w:abstractNumId="7"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="7"/></w:num></w:numbering>"#;

    fn of(body: &str) -> Pages {
        let xml = format!(r#"<w:document xmlns:w="w" xmlns:a="a" xmlns:pic="p" xmlns:r="r"><w:body>{body}<w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:left="1500" w:top="-1440" w:right="1440" w:bottom="1440"/></w:sectPr></w:body></w:document>"#);
        read(&xml, STYLES, LISTS, r#"<R xmlns="x"><Relationship Id="r1" Target="media/a.png"/></R>"#, THEME).unwrap()
    }

    fn p(props: &str, text: &str) -> String {
        format!("<w:p><w:pPr>{props}</w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>")
    }

    fn para(b: &Block) -> &Para {
        let Block::Para(p) = b else { panic!("{b:?}") };
        p
    }

    /// The text of each page, its paragraphs parted by `/`.
    fn texts(p: &Pages) -> Vec<String> {
        p.pages.iter().map(|page| page.iter().map(|b| if let Block::Para(p) = b { p.text.as_str() } else { "#" }).collect::<Vec<_>>().join("/")).collect()
    }

    #[test]
    fn the_paper_has_its_size_and_margins() {
        let d = of(&p("", "x"));
        assert_eq!((d.size, d.margins), ((816.0, 1056.0), [100.0, 96.0, 96.0, 96.0]));
    }

    #[test]
    fn a_paragraph_looks_as_its_styles_and_itself_say() {
        let d = of(&(p(r#"<w:pStyle w:val="Kop1"/>"#, "Title") + r#"<w:p><w:pPr><w:spacing w:line="300" w:lineRule="exact"/><w:ind w:firstLine="150"/></w:pPr><w:r><w:t xml:space="preserve">plain </w:t></w:r><w:r><w:rPr><w:rStyle w:val="Strong"/><w:u w:val="single"/><w:color w:val="FF0000"/><w:highlight w:val="yellow"/></w:rPr><w:t>strong</w:t></w:r><w:r><w:rPr><w:sz w:val="12"/><w:caps/></w:rPr><w:t> end</w:t></w:r></w:p>"#));
        let (title, text) = (para(&d.pages[0][0]), para(&d.pages[0][1]));
        assert_eq!((title.font.as_str(), title.size, title.align, title.before, title.after), ("Aptos Display", 32.0, Align::Center, 20.0, 10.0));
        assert_eq!(title.looks, vec![(0..5, Look { color: Some(0x0F4761), ..Look::default() })]);
        assert_eq!((text.font.as_str(), text.size, text.line, text.first), ("Aptos", 16.0, 20.0, 10.0));
        assert_eq!(text.text, "plain strong END");
        assert_eq!(text.looks, vec![(6..12, Look { bold: true, underline: true, color: Some(0xFF0000), back: Some(0xFFFF00), ..Look::default() })]);
    }

    /// Word says where a page ended also after a break someone put in: that is one new page, not two.
    #[test]
    fn pages_end_where_word_ended_them() {
        let told = "<w:lastRenderedPageBreak/>";
        let body = [
            p("", "one"),
            format!("<w:p><w:r><w:t>be</w:t></w:r><w:r>{told}<w:t>tween</w:t></w:r></w:p>"),
            r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#.into(),
            p("", ""),
            format!("<w:p><w:r>{told}<w:t>three</w:t></w:r></w:p>"),
            p("<w:pageBreakBefore/>", "four"),
            p("<w:sectPr/>", "end"),
            format!("<w:p><w:r>{told}<w:t>five</w:t></w:r></w:p>"),
        ]
        .concat();
        assert_eq!(texts(&of(&body)), ["one/be", "tween", "/three", "four/end", "five"]);
    }

    #[test]
    fn a_list_item_hangs_its_number_before_its_text() {
        let item = |t: &str| p(r#"<w:pStyle w:val="List"/><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr>"#, t);
        let d = of(&(item("a") + &item("b") + &p("", "after")));
        let (a, b) = (para(&d.pages[0][0]), para(&d.pages[0][1]));
        assert_eq!((a.label.as_str(), a.left, a.first, a.after), ("1.", 48.0, -24.0, 0.0), "no room between items of one style");
        assert_eq!((b.label.as_str(), b.after), ("2.", 10.0));
    }

    #[test]
    fn a_table_has_its_widths_lines_and_fills_and_breaks_between_rows() {
        let row = |cells: &str| format!("<w:tr>{cells}</w:tr>");
        let cell = |props: &str, t: &str| format!("<w:tc><w:tcPr>{props}</w:tcPr>{}</w:tc>", p("", t));
        let body = format!(
            r#"<w:tbl><w:tblPr><w:tblStyle w:val="Grid"/><w:jc w:val="center"/></w:tblPr><w:tblGrid><w:gridCol w:w="1500"/><w:gridCol w:w="3000"/></w:tblGrid>{}{}</w:tbl>"#,
            row(&cell(r#"<w:gridSpan w:val="2"/><w:shd w:fill="DDEEFF"/>"#, "head")),
            row(&(cell("<w:vMerge/>", "") + "<w:tc><w:p><w:r><w:lastRenderedPageBreak/><w:t>x</w:t></w:r></w:p></w:tc>")),
        );
        let d = of(&body);
        assert_eq!(d.pages.len(), 2);
        let Block::Table(t) = &d.pages[0][0] else { panic!() };
        assert_eq!((&t.widths[..], t.align, t.rows.len()), (&[100.0, 200.0][..], Align::Center, 1));
        assert_eq!((t.rows[0].cells[0].span, t.rows[0].cells[0].fill, para(&t.rows[0].cells[0].blocks[0]).after), (2, Some(0xDDEEFF), 0.0));
        let Block::Table(t) = &d.pages[1][0] else { panic!() };
        assert!(t.rows[0].cells[0].lower);
        assert_eq!(para(&t.rows[0].cells[1].blocks[0]).text, "x");
    }

    #[test]
    fn a_table_stands_and_is_ruled_as_it_says() {
        let cell = |props: &str| format!("<w:tc><w:tcPr>{props}</w:tcPr>{}</w:tc>", p("", "x"));
        let grey = r#"<w:tcBorders><w:left w:val="nil"/><w:bottom w:val="single" w:sz="12" w:color="E6E6E6"/></w:tcBorders><w:vAlign w:val="center"/>"#;
        let body = format!(
            r#"<w:tbl><w:tblPr><w:tblInd w:w="-1500" w:type="dxa"/><w:tblBorders><w:left w:val="single"/><w:top w:val="single" w:sz="6"/><w:insideH w:val="single" w:sz="6" w:color="FF0000"/></w:tblBorders></w:tblPr><w:tblGrid><w:gridCol w:w="1500"/><w:gridCol w:w="1500"/></w:tblGrid><w:tr><w:trPr><w:trHeight w:val="600"/></w:trPr>{}{}</w:tr><w:tr>{}{}</w:tr></w:tbl>"#,
            cell(r#"<w:vMerge w:val="restart"/>"#), cell(grey), cell("<w:vMerge/>"), cell(""),
        );
        let Block::Table(t) = &of(&body).pages[0][0] else { panic!() };
        assert_eq!((t.left, t.rows[0].height, t.rows[1].height), (-100.0, 40.0, 0.0));
        let red = Some((0xFF0000, 1.0));
        let of = |r: usize, c: usize| t.rows[r].cells[c].lines;
        assert_eq!(of(0, 0), [Some((0, 4.0 / 6.0)), Some((0, 1.0)), None, None], "nothing between two merged cells");
        assert_eq!((of(0, 1), t.rows[0].cells[1].anchor), ([None, Some((0, 1.0)), None, Some((0xE6E6E6, 2.0))], Anchor::Middle));
        assert_eq!((of(1, 0)[1], of(1, 1)[1], of(1, 1)[3]), (None, red, None));
    }

    #[test]
    fn a_text_too_long_for_pages_is_not_cut_off() {
        let body = p("", &"x".repeat(TEXT_MAX + 1)) + &p("", "end");
        assert_eq!(read(&format!(r#"<w:document xmlns:w="w"><w:body>{body}</w:body></w:document>"#), STYLES, LISTS, "", THEME), None);
    }

    #[test]
    fn a_picture_stands_between_the_text_around_it() {
        let pic = r#"<w:drawing><pic:pic><a:blip r:embed="r1"/><a:ext cx="952500" cy="476250"/></pic:pic></w:drawing>"#;
        let d = of(&format!(r#"<w:p><w:pPr><w:jc w:val="right"/></w:pPr><w:r><w:t>before</w:t>{pic}<w:t>after</w:t></w:r></w:p><w:p><w:r>{pic}</w:r></w:p>"#));
        assert_eq!(texts(&d), ["before/#/after/#"]);
        assert_eq!(d.pages[0][1], Block::Picture(Picture { part: "word/media/a.png".into(), size: (100.0, 50.0), crop: [0; 4], align: Align::Right, left: 0.0 }));
    }
}
