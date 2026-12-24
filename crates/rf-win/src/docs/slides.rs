//! A PowerPoint file (pptx) as slides: each shape, text, picture and table where it stands, in the colours and fonts of the
//! presentation's design. What a slide leaves out it takes from its layout, the layout from its master, and the master from the
//! theme, so those are read too, and what they draw themselves (a band, a logo) stands behind the slide's own shapes.
//!
//! For a preview: no animation, no shadow.
//!
//! All measures are in pixels of 1/96 inch, colours 0xRRGGBBAA.

use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;

use roxmltree::{Document, Node};

pub use super::word_page::Anchor;
use super::word_page::{Align, Look, Para};
use super::{attr, child, open_zip, zip_text};

mod chart;
mod color;
mod form;

use color::{Colors, Rgba};

#[derive(Debug, Clone, PartialEq)]
pub struct Slides {
    pub size: (f32, f32),
    pub slides: Vec<Slide>,
    /// Every picture once: a design's logo stands on each slide.
    pub pictures: Vec<Picture>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Slide {
    pub back: Option<Fill>,
    /// From the back to the front.
    pub shapes: Vec<Shape>,
}

/// A box on the slide (`at` its top left, before it is turned) with what is in it, drawn in the order of the fields.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shape {
    pub at: (f32, f32),
    pub size: (f32, f32),
    pub outlines: Vec<Outline>,
    /// In `Slides::pictures`.
    pub picture: Option<usize>,
    pub text: Option<Text>,
    pub table: Option<Table>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Fill {
    Color(u32),
    /// Clockwise from up, in degrees, with its two ends.
    Gradient(f32, u32, u32),
    /// In `Slides::pictures`.
    Picture(usize),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub color: u32,
    pub width: f32,
    pub dash: Vec<f32>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Outline {
    pub steps: Vec<Step>,
    pub fill: Option<Fill>,
    pub line: Option<Line>,
    /// It is the shape's own box, with corners this round: drawn sharper than a path.
    pub plain: Option<f32>,
}

pub type Point = (f32, f32);

/// On the slide, turned already.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    Move(Point),
    Line(Point),
    Curve(Point, Point, Point),
    Close,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Text {
    pub paras: Vec<Para>,
    /// The room round it: left, top, right, bottom.
    pub inset: [f32; 4],
    pub anchor: Anchor,
    /// It runs on past the edge of the box.
    pub one_line: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Table {
    pub widths: Vec<f32>,
    pub rows: Vec<Row>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Row {
    /// At least.
    pub height: f32,
    pub cells: Vec<Cell>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Cell {
    pub span: usize,
    pub text: Text,
    pub fill: Option<u32>,
    /// Left, top, right, bottom.
    pub lines: [Option<(u32, f32)>; 4],
}

#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    Part(String),
    /// A gradient with more to it than two colours along a line.
    Gradient(Gradient),
    /// Something that is not drawn here.
    None,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Gradient {
    /// Clockwise from up, in degrees; None: from `from` (0..1) outwards.
    pub angle: Option<f32>,
    pub from: Point,
    pub stops: Vec<(f32, u32)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub source: Source,
    /// The largest it stands on a slide.
    pub size: (f32, f32),
    /// Cropped off its left, top, right and bottom, in 1/100000.
    pub crop: [u32; 4],
    pub turn: f32,
    pub flip: (bool, bool),
    /// Its dark and its light parts in these colours.
    pub duotone: Option<(u32, u32)>,
    /// 0xRRGGBBAA's last two: how much of it is seen.
    pub alpha: u8,
    pub ellipse: bool,
}

/// More XML than this is not drawn (it is still read as text).
const XML_MAX: usize = 64 << 20;
/// More shapes than this on one slide are left out.
const SHAPES_MAX: usize = 5000;
/// More slides than this are left out.
const SLIDES_MAX: usize = 1000;
/// More XML than this is not gone through for shapes, all slides together. It is more than a file can have (`XML_MAX`), as a design's
/// shapes are drawn on each slide; but a file can name one slide, or one drawing, any number of times.
const WALK_MAX: usize = 128 << 20;
/// Groups in groups, no further than this.
const DEPTH: usize = 32;
/// The file's units in a pixel.
const EMU: f32 = 9525.0;

type Docs<'a> = HashMap<&'a str, Document<'a>>;

/// A slide, a layout or a master: its XML, and the files it names.
#[derive(Clone)]
struct Sheet<'a> {
    root: Node<'a, 'a>,
    rels: Rc<HashMap<String, String>>,
}

/// What a slide draws with that is not its own.
struct Design<'a> {
    layout: Option<Sheet<'a>>,
    master: Option<Sheet<'a>>,
    theme: Option<Sheet<'a>>,
    colors: Colors,
    /// For headings and for text.
    fonts: (String, String),
    /// How text looks where nothing says so.
    defaults: Option<Node<'a, 'a>>,
    tables: Option<Node<'a, 'a>>,
    number: usize,
}

/// Where the shapes of a group go: from the group's measure to the slide's.
#[derive(Clone)]
struct Place<'a> {
    m: [f32; 6],
    turn: f32,
    /// What a shape that is filled "as its group" is filled with.
    fill: Option<(Node<'a, 'a>, Sheet<'a>)>,
    depth: usize,
}

impl Place<'_> {
    fn to(&self, (x, y): Point) -> Point {
        let m = &self.m;
        (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
    }

    /// This measure with another in it: `n` first, then this.
    fn over(&self, n: [f32; 6]) -> [f32; 6] {
        let (o, x, y) = (self.to((n[4], n[5])), self.to((n[0] + n[4], n[1] + n[5])), self.to((n[2] + n[4], n[3] + n[5])));
        [x.0 - o.0, x.1 - o.1, y.0 - o.0, y.1 - o.1, o.0, o.1]
    }

    fn scale(&self) -> (f32, f32) {
        (self.m[0].hypot(self.m[1]), self.m[2].hypot(self.m[3]))
    }
}

/// The `xfrm` of a shape: its box before it is turned, in pixels.
#[derive(Clone, Copy)]
struct Frame {
    at: Point,
    size: Point,
    turn: f32,
    flip: (bool, bool),
}

impl Frame {
    /// From a box at 0, 0 to where it stands.
    fn matrix(&self) -> [f32; 6] {
        let (s, c) = self.turn.to_radians().sin_cos();
        let (fx, fy) = (if self.flip.0 { -1.0 } else { 1.0 }, if self.flip.1 { -1.0 } else { 1.0 });
        let m = [c * fx, s * fx, -s * fy, c * fy];
        let (hx, hy) = (self.size.0 / 2.0, self.size.1 / 2.0);
        [m[0], m[1], m[2], m[3], self.at.0 + hx - m[0] * hx - m[2] * hy, self.at.1 + hy - m[1] * hx - m[3] * hy]
    }
}

fn number(n: Node, name: &str) -> Option<f32> {
    attr(n, name).and_then(|v| v.parse::<f32>().ok()).filter(|v| v.is_finite())
}

fn yes(n: Node, name: &str) -> Option<bool> {
    attr(n, name).map(|v| matches!(v, "1" | "true" | "on"))
}

/// The attribute that names another file (`r:embed`, `r:id`): a slide's entry has an `id` of its own beside it.
fn rel<'a>(n: Node<'a, '_>, name: &str) -> Option<&'a str> {
    n.attributes().find(|a| a.name() == name && a.namespace().is_some()).map(|a| a.value())
}

fn pair(n: Option<Node>, x: &str, y: &str) -> Option<Point> {
    n.and_then(|n| Some((number(n, x)? / EMU, number(n, y)? / EMU)))
}

fn frame_of(x: Node) -> Option<Frame> {
    Some(Frame {
        at: pair(child(x, "off"), "x", "y")?,
        size: pair(child(x, "ext"), "cx", "cy")?,
        turn: number(x, "rot").unwrap_or(0.0) / 60_000.0,
        flip: (yes(x, "flipH") == Some(true), yes(x, "flipV") == Some(true)),
    })
}

/// The file with the names of the files a part names.
fn rels_of(part: &str) -> String {
    let (dir, name) = part.rsplit_once('/').unwrap_or(("", part));
    format!("{dir}/_rels/{name}.rels")
}

/// The files a part names, by the names it gives them, written from the top of the zip.
fn rels(files: &HashMap<String, String>, part: &str) -> HashMap<String, String> {
    let dir = part.rsplit_once('/').map_or("", |p| p.0);
    let Some(doc) = files.get(&rels_of(part)).and_then(|x| Document::parse(x).ok()) else { return HashMap::new() };
    let full = |to: &str| {
        let mut path: Vec<&str> = if to.starts_with('/') { Vec::new() } else { dir.split('/').collect() };
        for p in to.split('/') {
            match p {
                "" | "." => {}
                ".." => drop(path.pop()),
                p => path.push(p),
            }
        }
        path.join("/")
    };
    doc.root_element().children().filter(|r| attr(*r, "TargetMode") != Some("External")).filter_map(|r| Some((attr(r, "Id")?.to_string(), full(attr(r, "Target")?)))).collect()
}

/// What says how a stretch of text looks; None where it says nothing.
#[derive(Debug, Clone, Default)]
struct RunProps {
    font: Option<String>,
    size: Option<f32>,
    bold: Option<bool>,
    italic: Option<bool>,
    underline: Option<bool>,
    strike: Option<bool>,
    caps: Option<bool>,
    raised: Option<f32>,
    color: Option<Rgba>,
    back: Option<Rgba>,
}

#[derive(Debug, Clone, Copy)]
enum Room {
    /// Times a line.
    Times(f32),
    Px(f32),
}

#[derive(Debug, Clone)]
enum Bullet {
    None,
    Char(String),
    Number(String, usize),
}

#[derive(Debug, Clone, Default)]
struct ParaProps {
    align: Option<Align>,
    left: Option<f32>,
    first: Option<f32>,
    before: Option<Room>,
    after: Option<Room>,
    line: Option<Room>,
    bullet: Option<Bullet>,
    bullet_font: Option<String>,
    bullet_color: Option<Rgba>,
}

macro_rules! over {
    ($a:ident, $b:ident, $($f:ident),*) => { $( if $b.$f.is_some() { $a.$f = $b.$f; } )* };
}

impl RunProps {
    fn add(&mut self, b: RunProps) {
        let a = self;
        over!(a, b, font, size, bold, italic, underline, strike, caps, raised, color, back);
    }
}

impl ParaProps {
    fn add(&mut self, b: ParaProps) {
        let a = self;
        over!(a, b, align, left, first, before, after, line, bullet, bullet_font, bullet_color);
    }
}

fn room(n: Option<Node>) -> Option<Room> {
    let n = n?;
    child(n, "spcPct").and_then(|p| number(p, "val")).map(|v| Room::Times((v / 100_000.0).clamp(0.0, 10.0))).or_else(|| child(n, "spcPts").and_then(|p| number(p, "val")).map(|v| Room::Px((v / 75.0).clamp(0.0, 2000.0))))
}

/// The letters of the font Symbol: Greek, and what a formula needs.
fn symbol(c: char) -> Option<char> {
    let from = "abgdezhqiklmnxoprstufjcywVABGDEZHQIKLMNXOPRSTUFCYWJ\u{A3}\u{A5}\u{AE}\u{AC}\u{B0}\u{B1}\u{B3}\u{B4}\u{B7}\u{B9}\u{BB}\u{C5}\u{CE}\u{D1}\u{D6}\u{D7}\u{DB}\u{DE}\u{E5}\u{F2}";
    let to = "αβγδεζηθικλμνξοπρστυφϕχψωςΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡΣΤΥΦΧΨΩϑ≤∞→←°±≥×•≠≈⊕∈∇√⋅⇔⇒∑∫";
    from.chars().position(|f| f == c).and_then(|i| to.chars().nth(i))
}

/// A bullet of one of the fonts that hold pictures in the place of letters, as a character every font has.
fn bullet_char(c: &str, font: &str) -> String {
    let font = font.to_lowercase();
    let Some(ch) = c.chars().next() else { return "•".into() };
    // (such a font's letters can also be written in Unicode's private part)
    let code = if (0xF020..=0xF0FF).contains(&(ch as u32)) { char::from_u32(ch as u32 - 0xF000).unwrap_or(ch) } else { ch };
    let as_picture = font.contains("wingdings") || font.contains("webdings") || font.contains("symbol");
    if !as_picture && code == ch {
        return c.to_string();
    }
    if font.contains("wingdings 3") {
        return "▶".into();
    }
    if font.contains("symbol")
        && let Some(c) = symbol(code)
    {
        return c.to_string();
    }
    match code {
        '§' => "▪",
        'n' => "■",
        'q' | 'o' | '¨' => "□",
        'l' => "●",
        'm' => "○",
        'u' => "◆",
        'v' => "❖",
        'Ø' => "➢",
        'à' | 'è' => "→",
        'ü' => "✓",
        'û' => "✗",
        'þ' => "☑",
        '-' | '–' => "–",
        _ => "•",
    }
    .into()
}

/// Small raised or lowered letters, where Unicode has them; None when it lacks one.
fn small(text: &str, raised: bool) -> Option<String> {
    let from = "0123456789+-−=()ni";
    let to = if raised { "⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻⁻⁼⁽⁾ⁿⁱ" } else { "₀₁₂₃₄₅₆₇₈₉₊₋₋₌₍₎ₙᵢ" };
    text.chars().map(|c| if c.is_whitespace() { Some(c) } else { from.chars().position(|f| f == c).and_then(|i| to.chars().nth(i)) }).collect()
}

/// "arabicPeriod" and its like.
fn numbered(kind: &str, n: usize) -> String {
    let fmt = if kind.starts_with("alphaLc") {
        "lowerLetter"
    } else if kind.starts_with("alphaUc") {
        "upperLetter"
    } else if kind.starts_with("romanLc") {
        "lowerRoman"
    } else if kind.starts_with("romanUc") {
        "upperRoman"
    } else {
        "decimal"
    };
    let n = super::word::number(n, fmt);
    if kind.ends_with("Period") {
        format!("{n}.")
    } else if kind.ends_with("ParenBoth") {
        format!("({n})")
    } else if kind.ends_with("ParenR") {
        format!("{n})")
    } else {
        n
    }
}

/// Where the text of a shape gets its look, the furthest first.
struct TextLook<'a> {
    lists: Vec<Node<'a, 'a>>,
    /// Of the shape's own style, or of the table's: over the lists of the design, under the shape's own.
    run: RunProps,
    own: Option<Node<'a, 'a>>,
    /// The `bodyPr`s, the nearest first.
    bodies: Vec<Node<'a, 'a>>,
}

struct Reader<'a> {
    docs: &'a Docs<'a>,
    files: &'a HashMap<String, String>,
    pictures: Vec<Picture>,
    size: Point,
    /// Of `WALK_MAX`.
    left: std::cell::Cell<usize>,
}

impl<'a> Reader<'a> {
    /// Takes this much off what may still be gone through; false: that was all.
    fn spend(&self, bytes: usize) -> bool {
        self.left.set(self.left.get().saturating_sub(bytes));
        self.left.get() > 0
    }

    fn sheet(&self, part: &str) -> Option<Sheet<'a>> {
        self.spend(self.files.get(&rels_of(part)).map_or(0, String::len));
        Some(Sheet { root: self.docs.get(part)?.root_element(), rels: Rc::new(rels(self.files, part)) })
    }

    /// The part of this kind (its folder) that a sheet names.
    fn named(&self, from: &Sheet, folder: &str) -> Option<Sheet<'a>> {
        from.rels.values().find(|t| t.starts_with(folder)).and_then(|t| self.sheet(t))
    }

    fn design(&self, slide: &Sheet<'a>, defaults: Option<Node<'a, 'a>>, number: usize) -> Design<'a> {
        let layout = self.named(slide, "ppt/slideLayouts/");
        let master = layout.as_ref().and_then(|l| self.named(l, "ppt/slideMasters/"));
        let theme = master.as_ref().and_then(|m| self.named(m, "ppt/theme/"));
        let mut colors = Colors::default();
        let mut fonts = Default::default();
        if let Some(e) = theme.as_ref().and_then(|t| child(t.root, "themeElements")) {
            if let Some(s) = child(e, "clrScheme") {
                colors.read_theme(s);
            }
            let font = |name: &str| child(e, "fontScheme").and_then(|f| child(f, name)).and_then(|f| child(f, "latin")).and_then(|l| attr(l, "typeface")).unwrap_or("").to_string();
            fonts = (font("majorFont"), font("minorFont"));
        }
        colors.read_map(master.as_ref().and_then(|m| child(m.root, "clrMap")));
        colors.read_map(layout.as_ref().and_then(|l| color::own_map(l.root)));
        colors.read_map(color::own_map(slide.root));
        Design { layout, master, theme, colors, fonts, defaults, tables: self.docs.get("ppt/tableStyles.xml").map(|d| d.root_element()), number }
    }

    fn slide(&mut self, sheet: Sheet<'a>, d: &Design<'a>) -> Slide {
        let mut out = Slide::default();
        let place = Place { m: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], turn: 0.0, fill: None, depth: 0 };
        let sheets: Vec<Sheet> = [Some(sheet.clone()), d.layout.clone(), d.master.clone()].into_iter().flatten().collect();
        out.back = sheets.iter().find_map(|s| child(s.root, "cSld").and_then(|c| child(c, "bg")).map(|bg| (bg, s))).and_then(|(bg, s)| {
            let whole = Some(self.size);
            if let Some(own) = child(bg, "bgPr") {
                return own.children().find_map(|f| self.fill(f, s, d, None, whole, false, &place));
            }
            let asked = child(bg, "bgRef")?;
            self.theme_fill(asked, d, whole, false, &place)
        });
        let shown = |s: &Sheet| yes(s.root, "showMasterSp") != Some(false);
        let with_layout = shown(&sheet);
        let with_master = with_layout && d.layout.as_ref().is_none_or(shown);
        for (s, own, on) in [(&d.master, false, with_master), (&d.layout, false, with_layout), (&Some(sheet), true, true)] {
            if let Some((s, tree)) = s.as_ref().filter(|_| on).and_then(|s| Some((s, child(child(s.root, "cSld")?, "spTree")?))) {
                self.walk(tree, s, d, &place, own, &mut out.shapes);
            }
        }
        out
    }

    /// The shapes under `tree`. `own`: of the slide itself; the places a layout keeps for its slides are not drawn.
    fn walk(&mut self, tree: Node<'a, 'a>, s: &Sheet<'a>, d: &Design<'a>, place: &Place<'a>, own: bool, out: &mut Vec<Shape>) {
        for n in tree.children().filter(|n| n.is_element()) {
            // (what is in a group is counted when it is come to)
            let holds = matches!(n.tag_name().name(), "grpSp" | "AlternateContent");
            if out.len() >= SHAPES_MAX || place.depth > DEPTH || !self.spend(if holds { 64 } else { n.range().len() }) {
                return;
            }
            let about = n.children().find(|c| c.tag_name().name().starts_with("nv"));
            if about.and_then(|a| child(a, "cNvPr")).and_then(|c| yes(c, "hidden")) == Some(true) {
                continue;
            }
            match n.tag_name().name() {
                "sp" | "cxnSp" | "pic" => {
                    let ph = about.and_then(|a| child(a, "nvPr")).and_then(|p| child(p, "ph"));
                    if own || ph.is_none() {
                        self.shape(n, ph, s, d, place, out);
                    }
                }
                "grpSp" => {
                    let props = child(n, "grpSpPr");
                    let mut inner = Place { depth: place.depth + 1, ..place.clone() };
                    if let Some((f, x)) = props.and_then(|p| child(p, "xfrm")).and_then(|x| Some((frame_of(x)?, x))) {
                        let from = pair(child(x, "chOff"), "x", "y").unwrap_or(f.at);
                        let size = pair(child(x, "chExt"), "cx", "cy").unwrap_or(f.size);
                        let k = |to: f32, from: f32| if from > 0.0 { to / from } else { 1.0 };
                        let (kx, ky) = (k(f.size.0, size.0), k(f.size.1, size.1));
                        let outer = Place { m: place.over(f.matrix()), ..place.clone() };
                        inner.m = outer.over([kx, 0.0, 0.0, ky, -from.0 * kx, -from.1 * ky]);
                        inner.turn += f.turn;
                    }
                    if let Some(f) = props.and_then(|p| p.children().find(|c| matches!(c.tag_name().name(), "solidFill" | "gradFill" | "blipFill"))) {
                        inner.fill = Some((f, s.clone()));
                    }
                    self.walk(n, s, d, &inner, own, out);
                }
                "graphicFrame" => self.graphic(n, s, d, place, out),
                // (a formula, ink, a 3D model: the picture of it that PowerPoint keeps for programs that cannot draw it)
                "AlternateContent" => {
                    let full = |name: &str| child(n, name).filter(|c| c.children().any(|c| c.is_element()));
                    if let Some(c) = full("Fallback").or_else(|| full("Choice")) {
                        self.walk(c, s, d, &Place { depth: place.depth + 1, ..place.clone() }, own, out);
                    }
                }
                _ => {}
            }
        }
    }

    /// The shape of the layout or the master that a slide's placeholder fills in.
    fn kept_place(&self, sheet: Option<&Sheet<'a>>, ph: Node, by_index: bool) -> Option<Node<'a, 'a>> {
        fn kind<'k>(ph: Node<'k, '_>, plain: bool) -> &'k str {
            match attr(ph, "type").unwrap_or("obj") {
                "ctrTitle" | "title" => "title",
                k @ ("dt" | "ftr" | "sldNum" | "hdr") => k,
                k if !plain => k,
                _ => "body",
            }
        }
        let tree = child(child(sheet?.root, "cSld")?, "spTree")?;
        let all: Vec<_> = tree.descendants().filter(|n| n.tag_name().name() == "ph").filter_map(|p| Some((p, p.ancestors().find(|a| matches!(a.tag_name().name(), "sp" | "pic"))?))).collect();
        let index = |p: Node| attr(p, "idx").unwrap_or("0").to_string();
        let find = |f: &dyn Fn(Node) -> bool| all.iter().find(|(p, _)| f(*p)).map(|(_, n)| *n);
        let same = |plain: bool| find(&|p| kind(p, plain) == kind(ph, plain));
        if by_index && kind(ph, true) == "body" { find(&|p| index(p) == index(ph)).or_else(|| same(false)) } else { same(false).or_else(|| same(true)) }
    }

    fn shape(&mut self, n: Node<'a, 'a>, ph: Option<Node<'a, 'a>>, s: &Sheet<'a>, d: &Design<'a>, place: &Place<'a>, out: &mut Vec<Shape>) {
        let layout = ph.and_then(|ph| self.kept_place(d.layout.as_ref(), ph, true));
        let master = ph.and_then(|ph| self.kept_place(d.master.as_ref(), ph, false));
        // itself, then the places it fills in, each with the sheet whose files it names
        let from: Vec<(Node, &Sheet)> = [Some((n, s)), layout.zip(d.layout.as_ref()), master.zip(d.master.as_ref())].into_iter().flatten().collect();
        let props = || from.iter().filter_map(|(n, s)| Some((child(*n, "spPr")?, *s)));
        let Some(f) = props().find_map(|(p, _)| child(p, "xfrm").and_then(frame_of)) else { return };
        let (w, h) = f.size;
        if !(w.is_finite() && h.is_finite()) || w < 0.0 || h < 0.0 || (w == 0.0 && h == 0.0) {
            return;
        }
        let there = Place { m: place.over(f.matrix()), ..place.clone() };
        let scale = there.scale();
        let turn = (place.turn + f.turn).rem_euclid(360.0);
        let mid = there.to((w / 2.0, h / 2.0));
        let size = (w * scale.0, h * scale.1);
        let around = |size: Point| (mid.0 - size.0 / 2.0, mid.1 - size.1 / 2.0);
        let upright = turn < 0.1 || turn > 359.9;

        let form = props().find_map(|(p, _)| {
            let own = child(p, "custGeom").map(|g| form::drawn(g, w, h, EMU));
            own.or_else(|| child(p, "prstGeom").map(|g| form::preset(attr(g, "prst").unwrap_or("rect"), &form::adjusted(g), w, h)))
        });
        let form = form.unwrap_or_else(|| form::preset("rect", &HashMap::new(), w, h));
        let style = child(n, "style");
        let whole = form.plain.is_some() || form.ellipse;

        let mut picture = None;
        if let Some(b) = child(n, "blipFill") {
            picture = self.blip(b, s, d, None, form.ellipse, true);
        }
        let mut fill = None;
        if picture.is_none() && n.tag_name().name() != "cxnSp" {
            let own = props().find_map(|(p, s)| p.children().find(|c| is_fill(*c)).map(|c| (c, s)));
            fill = match own {
                Some((c, s)) => self.fill(c, s, d, None, whole.then_some(size), form.ellipse, place),
                None => style.and_then(|s| child(s, "fillRef")).and_then(|r| self.theme_fill(r, d, whole.then_some(size), form.ellipse, place)),
            };
        }
        if let Some(Fill::Picture(p)) = fill {
            (picture, fill) = (Some(p), None);
        }
        let line = self.line(&props().filter_map(|(p, _)| child(p, "ln")).collect::<Vec<_>>(), style.and_then(|s| child(s, "lnRef")), d, scale.0.min(scale.1));

        let mut shape = Shape { at: around(size), size, ..Shape::default() };
        for p in &form.paths {
            let o = Outline {
                steps: form::mapped(&p.steps, |p| there.to(p)),
                fill: fill.clone().filter(|_| p.fill).map(|f| if let Fill::Gradient(a, x, y) = f { Fill::Gradient(a + turn, x, y) } else { f }),
                line: line.clone().filter(|_| p.line),
                plain: form.plain.filter(|_| upright).map(|r| r * scale.0.min(scale.1)),
            };
            if o.fill.is_some() || o.line.is_some() {
                shape.outlines.push(o);
            }
        }
        if let (Some(line), [o]) = (&line, &shape.outlines[..])
            && !o.steps.contains(&Step::Close)
        {
            let ends: Vec<Node> = props().filter_map(|(p, _)| child(p, "ln")).take(1).collect();
            let head = |name: &str| ends.first().and_then(|l| child(*l, name)).filter(|e| !matches!(attr(*e, "type"), None | Some("none")));
            let heads = [head("tailEnd").and_then(|e| arrow_head(e, &o.steps, line, true)), head("headEnd").and_then(|e| arrow_head(e, &o.steps, line, false))];
            shape.outlines.extend(heads.into_iter().flatten());
        }
        if let Some(p) = picture {
            let pic = &mut self.pictures[p];
            let turned = (pic.turn, pic.flip) != (turn, f.flip);
            let i = if turned { self.keep(Picture { turn, flip: f.flip, ..self.pictures[p].clone() }) } else { p };
            self.pictures[i].size = (self.pictures[i].size.0.max(size.0), self.pictures[i].size.1.max(size.1));
            // the room a turned picture takes
            let (sin, cos) = turn.to_radians().sin_cos();
            let (sin, cos) = (sin.abs(), cos.abs());
            let room = (size.0 * cos + size.1 * sin, size.0 * sin + size.1 * cos);
            out.push(Shape { at: around(room), size: room, picture: Some(i), ..Shape::default() });
        }

        if let Some(tx) = child(n, "txBody") {
            let kind = ph.map(|p| attr(p, "type").unwrap_or("obj"));
            let styles = d.master.as_ref().and_then(|m| child(m.root, "txStyles")).and_then(|t| {
                child(t, match kind {
                    Some("title" | "ctrTitle") => "titleStyle",
                    None | Some("dt" | "ftr" | "sldNum" | "hdr") => "otherStyle",
                    _ => "bodyStyle",
                })
            });
            let body = |n: Option<Node<'a, 'a>>, name: &str| n.and_then(|n| child(n, "txBody")).and_then(|t| child(t, name));
            let mut run = RunProps::default();
            if let Some(r) = style.and_then(|s| child(s, "fontRef")) {
                run.color = d.colors.of(r, None);
                run.font = match attr(r, "idx") {
                    Some("major") => Some(d.fonts.0.clone()),
                    Some("minor") => Some(d.fonts.1.clone()),
                    _ => None,
                };
            }
            let look = TextLook {
                lists: [d.defaults, styles, body(master, "lstStyle"), body(layout, "lstStyle")].into_iter().flatten().collect(),
                run,
                own: child(tx, "lstStyle"),
                bodies: [child(tx, "bodyPr"), body(layout, "bodyPr"), body(master, "bodyPr")].into_iter().flatten().collect(),
            };
            let mut text = self.text(tx, &look, d, [9.6, 4.8, 9.6, 4.8]);
            if text.paras.iter().any(|p| !p.text.trim().is_empty()) {
                let (mut at, mut size) = (shape.at, shape.size);
                // (SmartArt says where its text stands beside where the shape does)
                if let Some(t) = child(n, "txXfrm").and_then(frame_of) {
                    let mid = place.to((t.at.0 + t.size.0 / 2.0, t.at.1 + t.size.1 / 2.0));
                    size = (t.size.0 * scale.0, t.size.1 * scale.1);
                    at = (mid.0 - size.0 / 2.0, mid.1 - size.1 / 2.0);
                } else {
                    for (room, more) in text.inset.iter_mut().zip(form.inset) {
                        *room += more * scale.0.min(scale.1);
                    }
                }
                // Text is drawn level here, whichever way it is turned: a column of it gets the room to be read.
                if look.bodies.iter().find_map(|b| attr(*b, "vert")).is_some_and(|v| v != "horz") {
                    let mid = (at.0 + size.0 / 2.0, at.1 + size.1 / 2.0);
                    size = (size.1, size.0);
                    at = (mid.0 - size.0 / 2.0, mid.1 - size.1 / 2.0);
                }
                if (at, size) == (shape.at, shape.size) {
                    shape.text = Some(text);
                } else {
                    out.push(std::mem::take(&mut shape));
                    shape = Shape { at, size, text: Some(text), ..Shape::default() };
                }
            }
        }
        out.push(shape);
        out.retain(|s| !s.outlines.is_empty() || s.picture.is_some() || s.text.is_some() || s.table.is_some());
    }

    /// A table, a chart, SmartArt, or something of another program.
    fn graphic(&mut self, n: Node<'a, 'a>, s: &Sheet<'a>, d: &Design<'a>, place: &Place<'a>, out: &mut Vec<Shape>) {
        let Some(f) = child(n, "xfrm").and_then(frame_of) else { return };
        let there = Place { m: place.over([1.0, 0.0, 0.0, 1.0, f.at.0, f.at.1]), depth: place.depth + 1, ..place.clone() };
        let scale = there.scale();
        let (at, size) = (there.to((0.0, 0.0)), (f.size.0 * scale.0, f.size.1 * scale.1));
        let find = |name: &str| n.descendants().find(|c| c.tag_name().name() == name);
        if let Some(t) = find("tbl") {
            let table = self.table(t, d, scale);
            out.push(Shape { at, size, table: Some(table), ..Shape::default() });
            return;
        }
        // SmartArt: PowerPoint keeps the shapes it came to beside the list it was made from
        if let Some(data) = find("relIds").and_then(|r| rel(r, "dm")).and_then(|id| s.rels.get(id)) {
            self.spend(self.files.get(data).map_or(0, String::len));
            let drawing = self.docs.get(data.as_str()).and_then(|x| x.descendants().find(|c| c.tag_name().name() == "dataModelExt")).and_then(|e| attr(e, "relId")).and_then(|id| s.rels.get(id));
            if let Some((sheet, tree)) = drawing.and_then(|p| self.sheet(p)).and_then(|x| child(x.root, "spTree").map(|t| (x.clone(), t))) {
                self.walk(tree, &sheet, d, &there, true, out);
                return;
            }
        }
        if let Some(pic) = n.descendants().find(|c| c.tag_name().name() == "pic" && child(*c, "blipFill").is_some()) {
            if let Some(p) = child(pic, "blipFill").and_then(|b| self.blip(b, s, d, None, false, true)) {
                self.pictures[p].size = (self.pictures[p].size.0.max(size.0), self.pictures[p].size.1.max(size.1));
                out.push(Shape { at, size, picture: Some(p), ..Shape::default() });
            }
            return;
        }
        if let Some(shapes) = find("chart").and_then(|c| rel(c, "id")).and_then(|id| s.rels.get(id)).cloned().and_then(|part| self.chart(&part, d, at, size)) {
            out.extend(shapes);
            return;
        }
        let p = self.keep(Picture { source: Source::None, size, crop: [0; 4], turn: 0.0, flip: (false, false), duotone: None, alpha: 255, ellipse: false });
        out.push(Shape { at, size, picture: Some(p), ..Shape::default() });
    }

    /// The number of a picture, which is the same for the same picture.
    fn keep(&mut self, pic: Picture) -> usize {
        let same = |p: &Picture| Picture { size: pic.size, ..p.clone() } == pic;
        if let Some(i) = self.pictures.iter().position(same) {
            self.pictures[i].size = (self.pictures[i].size.0.max(pic.size.0), self.pictures[i].size.1.max(pic.size.1));
            return i;
        }
        self.pictures.push(pic);
        self.pictures.len() - 1
    }

    fn blip(&mut self, n: Node<'a, 'a>, s: &Sheet<'a>, d: &Design<'a>, ph: Option<Rgba>, ellipse: bool, told: bool) -> Option<usize> {
        let blip = child(n, "blip")?;
        let part = rel(blip, "embed").and_then(|id| s.rels.get(id));
        if part.is_none() && !told {
            return None;
        }
        let cropped = child(n, "srcRect");
        let crop = ["l", "t", "r", "b"].map(|side| cropped.and_then(|c| number(c, side)).unwrap_or(0.0).clamp(0.0, 100_000.0) as u32);
        let crop = if crop[0] + crop[2] < 100_000 && crop[1] + crop[3] < 100_000 { crop } else { [0; 4] };
        let duotone = child(blip, "duotone").and_then(|t| {
            let mut c = t.children().filter_map(|c| d.colors.read(c, ph)).map(color::packed);
            Some((c.next()?, c.next()?))
        });
        let alpha = child(blip, "alphaModFix").and_then(|a| number(a, "amt")).map_or(255, |v| (v / 100_000.0 * 255.0).clamp(0.0, 255.0) as u8);
        Some(self.keep(Picture { source: part.map_or(Source::None, |p| Source::Part(p.clone())), size: (1.0, 1.0), crop, turn: 0.0, flip: (false, false), duotone, alpha, ellipse }))
    }

    /// `whole`: the size of what is filled, when it is a box or an ellipse, which a picture can fill.
    #[allow(clippy::too_many_arguments)]
    fn fill(&mut self, n: Node<'a, 'a>, s: &Sheet<'a>, d: &Design<'a>, ph: Option<Rgba>, whole: Option<Point>, ellipse: bool, place: &Place<'a>) -> Option<Fill> {
        match n.tag_name().name() {
            "solidFill" => d.colors.of(n, ph).map(|c| Fill::Color(color::packed(c))),
            "gradFill" => {
                let mut stops: Vec<(f32, u32)> = child(n, "gsLst")?.children().filter_map(|g| Some((number(g, "pos")? / 100_000.0, color::packed(d.colors.of(g, ph)?)))).collect();
                stops.sort_by(|a, b| a.0.total_cmp(&b.0));
                let (first, last) = (*stops.first()?, *stops.last()?);
                let from = child(n, "path").map(|p| {
                    let r = child(p, "fillToRect");
                    let of = |a: &str, b: &str| {
                        let v = |side: &str| r.and_then(|r| number(r, side)).unwrap_or(0.0) / 100_000.0;
                        ((v(a) + 1.0 - v(b)) / 2.0).clamp(0.0, 1.0)
                    };
                    (of("l", "r"), of("t", "b"))
                });
                // (the file counts from the right, a gradient here from the top)
                let angle = child(n, "lin").and_then(|l| number(l, "ang")).unwrap_or(0.0) / 60_000.0 + 90.0;
                let simple = from.is_none() && stops.len() == 2 && first.0 <= 0.0 && last.0 >= 1.0;
                match whole.filter(|_| !simple) {
                    Some(size) => {
                        let source = Source::Gradient(Gradient { angle: from.is_none().then_some(angle), from: from.unwrap_or_default(), stops });
                        Some(Fill::Picture(self.keep(Picture { source, size, crop: [0; 4], turn: 0.0, flip: (false, false), duotone: None, alpha: 255, ellipse })))
                    }
                    None => Some(Fill::Gradient(angle, first.1, last.1)),
                }
            }
            "blipFill" => {
                let p = self.blip(n, s, d, ph, ellipse, false)?;
                if let Some(size) = whole {
                    self.pictures[p].size = (self.pictures[p].size.0.max(size.0), self.pictures[p].size.1.max(size.1));
                }
                Some(Fill::Picture(p))
            }
            // (a pattern: the colour it comes to from afar)
            "pattFill" => {
                let (a, b) = (child(n, "fgClr").and_then(|c| d.colors.of(c, ph))?, child(n, "bgClr").and_then(|c| d.colors.of(c, ph))?);
                Some(Fill::Color(color::packed([0, 1, 2, 3].map(|i| a[i] * 0.3 + b[i] * 0.7))))
            }
            "grpFill" => {
                let (f, s) = place.fill.clone()?;
                self.fill(f, &s, d, ph, whole, ellipse, place)
            }
            _ => None,
        }
    }

    /// The theme's fill of this number, in the colour asked for.
    fn theme_fill(&mut self, asked: Node<'a, 'a>, d: &Design<'a>, whole: Option<Point>, ellipse: bool, place: &Place<'a>) -> Option<Fill> {
        let n = attr(asked, "idx")?.parse::<usize>().ok().filter(|n| *n > 0)?;
        let color = d.colors.of(asked, None);
        let theme = d.theme.as_ref()?;
        let formats = child(child(theme.root, "themeElements")?, "fmtScheme")?;
        // (from 1001 they are those for a background)
        let (list, n) = if n > 1000 { ("bgFillStyleLst", n - 1001) } else { ("fillStyleLst", n - 1) };
        match child(formats, list).and_then(|l| l.children().filter(|c| c.is_element()).nth(n)) {
            Some(f) => self.fill(f, theme, d, color, whole, ellipse, place),
            None => color.map(|c| Fill::Color(color::packed(c))),
        }
    }

    /// The line round a shape: what it says itself (the nearest first), over the theme's line of the number its style asks for.
    fn line(&self, own: &[Node<'a, 'a>], asked: Option<Node<'a, 'a>>, d: &Design<'a>, scale: f32) -> Option<Line> {
        let ph = asked.and_then(|a| d.colors.of(a, None));
        let theme = asked.and_then(|a| attr(a, "idx")?.parse::<usize>().ok()?.checked_sub(1)).and_then(|n| {
            let formats = child(child(d.theme.as_ref()?.root, "themeElements")?, "fmtScheme")?;
            child(formats, "lnStyleLst")?.children().filter(|c| c.is_element()).nth(n)
        });
        let all = || own.iter().copied().map(|l| (l, None)).chain(theme.map(|l| (l, ph)));
        let (paint, ph) = all().find_map(|(l, ph)| l.children().find(|c| is_fill(*c)).map(|f| (f, ph)))?;
        let color = match paint.tag_name().name() {
            "solidFill" => d.colors.of(paint, ph)?,
            "gradFill" => d.colors.of(child(paint, "gsLst")?.children().find(|g| g.is_element())?, ph)?,
            _ => return None,
        };
        let width = all().find_map(|(l, _)| number(l, "w")).unwrap_or(EMU) / EMU * scale;
        let dash: &[f32] = match all().find_map(|(l, _)| child(l, "prstDash")).and_then(|p| attr(p, "val")) {
            Some("dash") => &[4.0, 3.0],
            Some("lgDash") => &[8.0, 3.0],
            Some("sysDash") => &[3.0, 1.0],
            Some("dot") => &[1.0, 3.0],
            Some("sysDot") => &[1.0, 1.0],
            Some("dashDot") => &[4.0, 3.0, 1.0, 3.0],
            Some("lgDashDot") => &[8.0, 3.0, 1.0, 3.0],
            Some("lgDashDotDot") => &[8.0, 3.0, 1.0, 3.0, 1.0, 3.0],
            Some("sysDashDot") => &[3.0, 1.0, 1.0, 1.0],
            Some("sysDashDotDot") => &[3.0, 1.0, 1.0, 1.0, 1.0, 1.0],
            _ => &[],
        };
        Some(Line { color: color::packed(color), width, dash: dash.iter().map(|v| v * width).collect() })
    }

    fn run_props(&self, n: Node, d: &Design) -> RunProps {
        let on = |v: &str| v != "none" && v != "noStrike";
        RunProps {
            font: child(n, "latin").and_then(|l| attr(l, "typeface")).map(|f| match f {
                "+mj-lt" => d.fonts.0.clone(),
                "+mn-lt" => d.fonts.1.clone(),
                f => f.to_string(),
            }),
            // (in hundredths of a point)
            size: number(n, "sz").map(|v| (v / 75.0).clamp(1.0, 1000.0)),
            bold: yes(n, "b"),
            italic: yes(n, "i"),
            underline: attr(n, "u").map(on).or_else(|| child(n, "hlinkClick").map(|_| true)),
            strike: attr(n, "strike").map(on),
            caps: attr(n, "cap").map(|v| v == "all"),
            raised: number(n, "baseline"),
            color: child(n, "hlinkClick")
                .and_then(|_| d.colors.theme.get("hlink").copied())
                .or_else(|| child(n, "solidFill").and_then(|f| d.colors.of(f, None)))
                .or_else(|| child(n, "gradFill").and_then(|g| child(g, "gsLst")).and_then(|l| l.children().find(|g| g.is_element())).and_then(|g| d.colors.of(g, None))),
            back: child(n, "highlight").and_then(|h| d.colors.of(h, None)),
        }
    }

    fn para_props(&self, n: Node, d: &Design) -> ParaProps {
        ParaProps {
            align: attr(n, "algn").map(|v| match v {
                "ctr" => Align::Center,
                "r" => Align::Right,
                _ => Align::Left,
            }),
            left: number(n, "marL").map(|v| v / EMU),
            first: number(n, "indent").map(|v| v / EMU),
            before: room(child(n, "spcBef")),
            after: room(child(n, "spcAft")),
            line: room(child(n, "lnSpc")),
            bullet: n.children().find_map(|c| match c.tag_name().name() {
                "buNone" => Some(Bullet::None),
                "buChar" => Some(Bullet::Char(attr(c, "char").unwrap_or("•").to_string())),
                "buBlip" => Some(Bullet::Char("•".into())),
                "buAutoNum" => Some(Bullet::Number(attr(c, "type").unwrap_or("arabicPeriod").to_string(), number(c, "startAt").map_or(1, |v| v as usize))),
                _ => None,
            }),
            bullet_font: child(n, "buFont").and_then(|f| attr(f, "typeface")).map(str::to_string),
            bullet_color: child(n, "buClr").and_then(|c| d.colors.of(c, None)),
        }
    }

    fn text(&self, tx: Node<'a, 'a>, look: &TextLook<'a>, d: &Design<'a>, inset: [f32; 4]) -> Text {
        let said = |name: &str| look.bodies.iter().find_map(|b| attr(*b, name));
        // PowerPoint writes down how much smaller it made the text to fit its box
        let fit = child(tx, "bodyPr").and_then(|b| child(b, "normAutofit"));
        let part = |name: &str, or: f32| fit.and_then(|f| number(f, name)).map_or(or, |v| v / 100_000.0);
        let (smaller, closer) = (part("fontScale", 1.0), 1.0 - part("lnSpcReduction", 0.0));
        let mut counts: Vec<(usize, String)> = Vec::new();
        let mut paras: Vec<Para> = Vec::new();
        for p in tx.children().filter(|n| n.tag_name().name() == "p") {
            let own = child(p, "pPr");
            let level = own.and_then(|o| number(o, "lvl")).map_or(0, |v| v.clamp(0.0, 8.0) as usize);
            let name = format!("lvl{}pPr", level + 1);
            let (mut run, mut para) = (RunProps::default(), ParaProps::default());
            let mut add = |n: Node, run: &mut RunProps| {
                para.add(self.para_props(n, d));
                if let Some(r) = child(n, "defRPr") {
                    run.add(self.run_props(r, d));
                }
            };
            look.lists.iter().filter_map(|l| child(*l, &name)).for_each(|n| add(n, &mut run));
            run.add(look.run.clone());
            look.own.and_then(|l| child(l, &name)).into_iter().for_each(|n| add(n, &mut run));
            own.into_iter().for_each(|n| add(n, &mut run));

            let mut out = Para { align: para.align.unwrap_or_default(), left: para.left.unwrap_or(0.0), first: para.first.unwrap_or(0.0), ..Para::default() };
            let mut sizes: Vec<(usize, (String, f32))> = Vec::new();
            let mut first_color = None;
            let plain = d.colors.of_name("tx1");
            for r in p.children() {
                let mut props = run.clone();
                if let Some(rp) = child(r, "rPr") {
                    props.add(self.run_props(rp, d));
                }
                let mut t = match r.tag_name().name() {
                    "r" => child(r, "t").and_then(|t| t.text()).unwrap_or("").to_string(),
                    "br" => "\n".to_string(),
                    "fld" if attr(r, "type") == Some("slidenum") => d.number.to_string(),
                    "fld" => child(r, "t").and_then(|t| t.text()).unwrap_or("").to_string(),
                    _ => continue,
                };
                // (a line break inside a run is written as this)
                t = t.replace(['\u{b}', '\r'], "\n");
                // (a letter of a font of symbols is kept as one of its private characters, which other fonts have no picture of)
                if t.contains(|c| matches!(c, '\u{F020}'..='\u{F0FF}')) {
                    let font = child(r, "rPr").and_then(|p| child(p, "sym")).and_then(|s| attr(s, "typeface")).unwrap_or("Symbol");
                    t = t.chars().map(|c| if matches!(c, '\u{F020}'..='\u{F0FF}') { bullet_char(&c.to_string(), font) } else { c.to_string() }).collect();
                }
                if props.caps == Some(true) {
                    t = t.to_uppercase();
                }
                if let Some(up) = props.raised.filter(|v| *v != 0.0) {
                    t = small(&t, up > 0.0).unwrap_or(t);
                }
                let range = out.text.len()..out.text.len() + t.len();
                if range.is_empty() {
                    continue;
                }
                out.text.push_str(&t);
                let color = props.color.or(plain);
                first_color = first_color.or(color);
                let on = |v: Option<bool>| v == Some(true);
                let l = Look { bold: on(props.bold), italic: on(props.italic), underline: on(props.underline), strike: on(props.strike), color: color.map(|c| color::packed(c) >> 8), back: props.back.map(|c| color::packed(c) >> 8) };
                match out.looks.last_mut() {
                    Some((r, last)) if *last == l && r.end == range.start => r.end = range.end,
                    _ => out.looks.push((range.clone(), l)),
                }
                let font = (props.font.unwrap_or_default(), props.size.unwrap_or(24.0));
                match sizes.iter_mut().find(|(_, f)| *f == font) {
                    Some((n, _)) => *n += range.len(),
                    None => sizes.push((range.len(), font)),
                }
            }
            if sizes.is_empty() {
                if let Some(e) = child(p, "endParaRPr") {
                    run.add(self.run_props(e, d));
                }
                sizes.push((0, (run.font.clone().unwrap_or_default(), run.size.unwrap_or(24.0))));
            }
            // the font and size of most of the text
            let (font, size) = sizes.into_iter().max_by_key(|(n, _)| *n).map(|(_, f)| f).unwrap_or_default();
            out.font = font;
            out.size = size * smaller;
            let line = out.size * 1.2;
            let px = |r: Option<Room>, or: f32| match r {
                Some(Room::Times(t)) => t * line,
                Some(Room::Px(v)) => v,
                None => or,
            };
            out.line = (px(para.line, line) * closer).max(1.0);
            // (nothing over the first line of a box)
            out.before = if paras.is_empty() { 0.0 } else { px(para.before, 0.0) * closer };
            out.after = px(para.after, 0.0) * closer;

            // the numbers of a list go on until a paragraph of its level, or of a higher one, is no part of it
            counts.truncate(level + 1);
            counts.resize(level + 1, Default::default());
            let number = if let Some(Bullet::Number(kind, start)) = &para.bullet { Some((kind.clone(), *start)) } else { None };
            if out.text.is_empty() {
                // (an empty line has no bullet, and is not counted)
            } else if let Some((kind, start)) = number {
                let c = &mut counts[level];
                *c = if c.1 == kind { (c.0 + 1, kind) } else { (start, kind) };
                out.label = numbered(&c.1, c.0);
            } else {
                counts[level] = Default::default();
                if let Some(Bullet::Char(c)) = &para.bullet {
                    out.label = bullet_char(c, para.bullet_font.as_deref().unwrap_or(""));
                }
            }
            out.label_color = para.bullet_color.or(first_color).map(|c| color::packed(c) >> 8);
            paras.push(out);
        }
        let of = |name: &str, or: f32| said(name).and_then(|v| v.parse::<f32>().ok()).map_or(or, |v| v / EMU);
        Text {
            paras,
            inset: [of("lIns", inset[0]), of("tIns", inset[1]), of("rIns", inset[2]), of("bIns", inset[3])],
            anchor: match said("anchor") {
                Some("ctr") => Anchor::Middle,
                Some("b") => Anchor::Bottom,
                _ => Anchor::Top,
            },
            one_line: said("wrap") == Some("none"),
        }
    }

    fn table(&self, t: Node<'a, 'a>, d: &Design<'a>, scale: Point) -> Table {
        let props = child(t, "tblPr");
        let on = |name: &str| props.and_then(|p| yes(p, name)) == Some(true);
        let id = props.and_then(|p| child(p, "tableStyleId")).and_then(|i| i.text()).unwrap_or("").trim();
        let style = d.tables.and_then(|l| l.children().find(|s| attr(*s, "styleId") == Some(id)));
        let part = |name: &str| style.and_then(|s| child(s, name));
        // (the one design that is only lines, which a file does not always spell out)
        let grid = style.is_none() && id == "{5940675A-B579-460E-94D1-54222C63F5DA}";
        let mut table = Table { widths: child(t, "tblGrid").iter().flat_map(|g| g.children()).filter_map(|c| number(c, "w")).map(|w| w / EMU * scale.0).collect(), rows: Vec::new() };
        let rows: Vec<Node> = t.children().filter(|r| r.tag_name().name() == "tr").collect();
        let last = (rows.len().saturating_sub(1), table.widths.len().saturating_sub(1));
        // what each column is filled with, for a cell that goes on in the next row
        let mut above: Vec<Option<u32>> = vec![None; table.widths.len()];
        for (y, tr) in rows.iter().enumerate() {
            let mut row = Row { height: number(*tr, "h").unwrap_or(0.0) / EMU * scale.1, cells: Vec::new() };
            for (x, tc) in tr.children().filter(|c| c.tag_name().name() == "tc").enumerate() {
                if yes(tc, "hMerge") == Some(true) {
                    continue;
                }
                let span = number(tc, "gridSpan").map_or(1, |v| v.clamp(1.0, 256.0) as usize);
                let lower = yes(tc, "vMerge") == Some(true);
                let deep = number(tc, "rowSpan").map_or(1, |v| v.max(1.0) as usize);
                // the parts of the design that say something of this cell, the last the strongest
                let head = on("firstRow") && y == 0;
                let mut parts = vec![part("wholeTbl")];
                if on("bandRow") && !head {
                    parts.push(part(if (y + usize::from(!on("firstRow"))) % 2 == 1 { "band1H" } else { "band2H" }));
                }
                if on("bandCol") {
                    parts.push(part(if (x + usize::from(!on("firstCol"))) % 2 == 1 { "band1V" } else { "band2V" }));
                }
                for (is, name) in [(on("firstCol") && x == 0, "firstCol"), (on("lastCol") && x == last.1, "lastCol"), (on("lastRow") && y == last.0, "lastRow"), (head, "firstRow")] {
                    if is {
                        parts.push(part(name));
                    }
                }
                let mut fill = None;
                let mut run = RunProps::default();
                let mut lines: [Option<(u32, f32)>; 4] = [grid.then_some((0x000000FF, 1.0)); 4];
                for p in parts.into_iter().flatten() {
                    if let Some(tx) = child(p, "tcTxStyle") {
                        run.bold = yes(tx, "b").or(run.bold);
                        run.color = d.colors.of(tx, None).or(run.color);
                    }
                    let Some(st) = child(p, "tcStyle") else { continue };
                    if let Some(f) = child(st, "fill").and_then(|f| f.children().find(|c| is_fill(*c))) {
                        fill = d.colors.of(f, None).map(color::packed);
                    } else if let Some(r) = child(st, "fillRef") {
                        fill = d.colors.of(r, None).map(color::packed);
                    }
                    if let Some(b) = child(st, "tcBdr") {
                        let edges = [("left", "insideV", x == 0), ("top", "insideH", y == 0), ("right", "insideV", x + span > last.1), ("bottom", "insideH", y == last.0)];
                        for (i, (outer, inner, at_edge)) in edges.into_iter().enumerate() {
                            // (the edge of a part that is one row or column is its own; only the whole table's lies at the table's edge)
                            let whole = p.tag_name().name() == "wholeTbl";
                            let name = if at_edge || !whole { outer } else { inner };
                            if let Some(e) = child(b, name) {
                                lines[i] = child(e, "ln").and_then(|l| self.line(&[l], None, d, 1.0)).map(|l| (l.color, l.width));
                            }
                        }
                    }
                }
                let pr = child(tc, "tcPr");
                if let Some(f) = pr.and_then(|p| p.children().find(|c| is_fill(*c))) {
                    fill = match f.tag_name().name() {
                        "solidFill" => d.colors.of(f, None).map(color::packed),
                        "gradFill" => child(f, "gsLst").and_then(|l| l.children().find(|g| g.is_element())).and_then(|g| d.colors.of(g, None)).map(color::packed),
                        _ => None,
                    };
                }
                for (i, name) in ["lnL", "lnT", "lnR", "lnB"].into_iter().enumerate() {
                    if let Some(l) = pr.and_then(|p| child(p, name)) {
                        lines[i] = self.line(&[l], None, d, 1.0).map(|l| (l.color, l.width));
                    }
                }
                if lower {
                    fill = above.get(x).copied().flatten();
                    lines[1] = None;
                }
                if lower || deep > 1 {
                    above.iter_mut().skip(x).take(span).for_each(|a| *a = fill);
                    // (its lower edge is that of its last row, which is not looked for)
                    lines[3] = lines[3].filter(|_| y == last.0);
                }
                let look = TextLook { lists: d.defaults.into_iter().collect(), run, own: child(tc, "txBody").and_then(|b| child(b, "lstStyle")), bodies: Vec::new() };
                let mut text = child(tc, "txBody").filter(|_| !lower).map(|b| self.text(b, &look, d, [9.6, 4.8, 9.6, 4.8])).unwrap_or_default();
                if let Some(p) = pr {
                    for (i, name) in ["marL", "marT", "marR", "marB"].into_iter().enumerate() {
                        if let Some(v) = number(p, name) {
                            text.inset[i] = v / EMU;
                        }
                    }
                    text.anchor = match attr(p, "anchor") {
                        Some("ctr") => Anchor::Middle,
                        Some("b") => Anchor::Bottom,
                        _ => Anchor::Top,
                    };
                }
                row.cells.push(Cell { span, text, fill, lines });
            }
            table.rows.push(row);
        }
        table
    }
}

fn is_fill(n: Node) -> bool {
    matches!(n.tag_name().name(), "solidFill" | "gradFill" | "blipFill" | "pattFill" | "noFill" | "grpFill")
}

/// The head of an arrow at the end of a line (or, with `last` false, at its start), pointing on.
fn arrow_head(end: Node, steps: &[Step], line: &Line, last: bool) -> Option<Outline> {
    let points: Vec<Point> = steps
        .iter()
        .flat_map(|s| match s {
            Step::Move(p) | Step::Line(p) => vec![*p],
            Step::Curve(a, b, c) => vec![*a, *b, *c],
            Step::Close => vec![],
        })
        .collect();
    let tip = if last { *points.last()? } else { *points.first()? };
    let far = |p: &&Point| (p.0 - tip.0).hypot(p.1 - tip.1) > 0.01;
    let from = if last { points.iter().rev().find(far)? } else { points.iter().find(far)? };
    let len = (tip.0 - from.0).hypot(tip.1 - from.1);
    let (dx, dy) = ((tip.0 - from.0) / len, (tip.1 - from.1) / len);
    let times = |name: &str| match attr(end, name) {
        Some("sm") => 2.0,
        Some("lg") => 5.0,
        _ => 3.0,
    };
    let thick = line.width.max(2.0);
    let (long, half) = (times("len") * thick, times("w") * thick / 2.0);
    let on = |back: f32, side: f32| (tip.0 - dx * back - dy * side, tip.1 - dy * back + dx * side);
    let points = match attr(end, "type")? {
        "oval" => (0..12).map(|i| (std::f32::consts::TAU * i as f32 / 12.0).sin_cos()).map(|(s, c)| on(c * long / 2.0, s * half)).collect(),
        "diamond" => vec![on(-long / 2.0, 0.0), on(0.0, half), on(long / 2.0, 0.0), on(0.0, -half)],
        "stealth" => vec![on(0.0, 0.0), on(long, half), on(long * 0.6, 0.0), on(long, -half)],
        _ => vec![on(0.0, 0.0), on(long, half), on(long, -half)],
    };
    let steps = points.iter().enumerate().map(|(i, p)| if i == 0 { Step::Move(*p) } else { Step::Line(*p) }).chain([Step::Close]).collect();
    Some(Outline { steps, fill: Some(Fill::Color(line.color)), line: None, plain: None })
}

/// The slides of a PowerPoint file; None when it cannot be read.
pub fn slides(path: &Path) -> Option<Slides> {
    let mut zip = open_zip(path).ok()?;
    let wanted = |n: &str| (n.ends_with(".xml") || n.ends_with(".rels")) && ["ppt/presentation.xml", "ppt/tableStyles.xml", "ppt/_rels/", "ppt/slides/", "ppt/slideLayouts/", "ppt/slideMasters/", "ppt/theme/", "ppt/diagrams/", "ppt/charts/chart"].iter().any(|p| n.starts_with(p));
    let names: Vec<String> = zip.file_names().filter_map(|n| Some(n.ok()?.into_owned())).filter(|n| wanted(n)).collect();
    let mut files = HashMap::new();
    let mut size = 0;
    for name in names {
        let Some(xml) = zip_text(&mut zip, &name) else { continue };
        size += xml.len();
        if size > XML_MAX {
            return None;
        }
        files.insert(name, xml);
    }
    let docs: Docs = files.iter().filter(|(n, _)| n.ends_with(".xml")).filter_map(|(n, x)| Some((n.as_str(), Document::parse(x).ok()?))).collect();
    read(&docs, &files)
}

fn read<'a>(docs: &'a Docs<'a>, files: &'a HashMap<String, String>) -> Option<Slides> {
    let main = docs.get("ppt/presentation.xml")?.root_element();
    let names = rels(files, "ppt/presentation.xml");
    let size = pair(child(main, "sldSz"), "cx", "cy").map_or((960.0, 720.0), |(w, h)| (w.clamp(50.0, 8000.0), h.clamp(50.0, 8000.0)));
    let mut r = Reader { docs, files, pictures: Vec::new(), size, left: std::cell::Cell::new(WALK_MAX) };
    let first = number(main, "firstSlideNum").map_or(1, |v| v as usize);
    let mut slides = Vec::new();
    for (i, id) in child(main, "sldIdLst")?.children().filter_map(|s| rel(s, "id")).take(SLIDES_MAX).enumerate() {
        if r.left.get() == 0 {
            break;
        }
        let Some(sheet) = names.get(id).and_then(|p| r.sheet(p)) else { continue };
        let design = r.design(&sheet, child(main, "defaultTextStyle"), first + i);
        slides.push(r.slide(sheet, &design));
    }
    (!slides.is_empty()).then_some(Slides { size, slides, pictures: r.pictures })
}

#[cfg(test)]
mod tests {
    use super::super::tests::{tmp, zip_of};
    use super::*;

    const RELS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

    fn rels(list: &[(&str, &str)]) -> String {
        let list: String = list.iter().map(|(id, to)| format!(r#"<Relationship Id="{id}" Type="x/{}" Target="{to}"/>"#, to.trim_matches(|c| c == '.' || c == '/').split('/').next().unwrap())).collect();
        format!("<Relationships>{list}</Relationships>")
    }

    /// A presentation of one layout and one master with these shapes on its slide.
    const CHART: &str = r#"<c:chartSpace xmlns:c="c" xmlns:a="a"><c:chart><c:plotArea><c:pieChart><c:ser><c:idx val="0"/><c:cat><c:strRef><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>Bikes</c:v></c:pt></c:strCache></c:strRef></c:cat>
        <c:val><c:numRef><c:numCache><c:ptCount val="1"/><c:pt idx="0"><c:v>3</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:pieChart></c:plotArea><c:legend/></c:chart></c:chartSpace>"#;

    fn deck(name: &str, slide: &str, layout: &str, master: &str) -> Slides {
        let p = tmp(name);
        let xml = |tag: &str, shapes: &str, more: &str| format!(r#"<p:{tag} xmlns:p="p" xmlns:a="a" xmlns:r="{RELS}" xmlns:mc="mc"><p:cSld>{}<p:spTree>{shapes}</p:spTree></p:cSld>{more}</p:{tag}>"#, if tag == "sldMaster" { r#"<p:bg><p:bgPr><a:solidFill><a:schemeClr val="bg1"/></a:solidFill></p:bgPr></p:bg>"# } else { "" });
        let styles = r#"<p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1"/><p:txStyles>
            <p:titleStyle><a:lvl1pPr algn="l"><a:buNone/><a:defRPr sz="4400"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill><a:latin typeface="+mj-lt"/></a:defRPr></a:lvl1pPr></p:titleStyle>
            <p:bodyStyle><a:lvl1pPr marL="228600" indent="-228600"><a:lnSpc><a:spcPct val="90000"/></a:lnSpc><a:spcBef><a:spcPts val="1000"/></a:spcBef><a:buChar char="•"/><a:defRPr sz="2800"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill><a:latin typeface="+mn-lt"/></a:defRPr></a:lvl1pPr>
            <a:lvl2pPr marL="685800" indent="-228600"><a:buChar char="–"/><a:defRPr sz="2400"/></a:lvl2pPr></p:bodyStyle><p:otherStyle/></p:txStyles>"#;
        let theme = r#"<a:theme xmlns:a="a"><a:themeElements><a:clrScheme name="x"><a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1><a:lt1><a:srgbClr val="FFFFFF"/></a:lt1><a:dk2><a:srgbClr val="0E2841"/></a:dk2><a:lt2><a:srgbClr val="E8E8E8"/></a:lt2><a:accent1><a:srgbClr val="156082"/></a:accent1><a:accent2><a:srgbClr val="E97132"/></a:accent2></a:clrScheme>
            <a:fontScheme name="x"><a:majorFont><a:latin typeface="Georgia"/></a:majorFont><a:minorFont><a:latin typeface="Calibri"/></a:minorFont></a:fontScheme>
            <a:fmtScheme name="x"><a:fillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:fillStyleLst><a:lnStyleLst><a:ln w="12700"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln><a:ln w="19050"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln></a:lnStyleLst><a:bgFillStyleLst/></a:fmtScheme></a:themeElements></a:theme>"#;
        zip_of(
            &p,
            &[
                ("ppt/presentation.xml", &format!(r#"<p:presentation xmlns:p="p" xmlns:a="a" xmlns:r="{RELS}"><p:sldIdLst><p:sldId id="256" r:id="rId7"/><p:sldId id="257" r:id="rId3"/></p:sldIdLst><p:sldSz cx="9525000" cy="4762500"/></p:presentation>"#)),
                ("ppt/_rels/presentation.xml.rels", &rels(&[("rId3", "slides/slide1.xml"), ("rId7", "slides/slide2.xml")])),
                ("ppt/slides/slide1.xml", &xml("sld", "", "")),
                ("ppt/slides/_rels/slide1.xml.rels", &rels(&[("rId1", "../slideLayouts/slideLayout1.xml")])),
                ("ppt/slides/slide2.xml", &xml("sld", slide, "")),
                ("ppt/slides/_rels/slide2.xml.rels", &rels(&[("rId1", "../slideLayouts/slideLayout1.xml"), ("rId2", "../media/image1.png"), ("rId4", "../charts/chart1.xml")])),
                ("ppt/charts/chart1.xml", CHART),
                ("ppt/slideLayouts/slideLayout1.xml", &xml("sldLayout", layout, "")),
                ("ppt/slideLayouts/_rels/slideLayout1.xml.rels", &rels(&[("rId1", "../slideMasters/slideMaster1.xml")])),
                ("ppt/slideMasters/slideMaster1.xml", &xml("sldMaster", master, styles)),
                ("ppt/slideMasters/_rels/slideMaster1.xml.rels", &rels(&[("rId1", "../theme/theme1.xml"), ("rId2", "../media/image1.png")])),
                ("ppt/theme/theme1.xml", theme),
            ],
        );
        slides(&p).expect("read")
    }

    fn at(x: i32, y: i32, w: i32, h: i32) -> String {
        format!(r#"<a:off x="{}" y="{}"/><a:ext cx="{}" cy="{}"/>"#, x * 9525, y * 9525, w * 9525, h * 9525)
    }

    fn ph(kind: &str, sp_pr: &str, body: &str) -> String {
        format!(r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="x"/><p:nvPr><p:ph {kind}/></p:nvPr></p:nvSpPr><p:spPr>{sp_pr}</p:spPr><p:txBody>{body}</p:txBody></p:sp>"#)
    }

    fn sp(sp_pr: &str, more: &str) -> String {
        format!(r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="x"/><p:nvPr/></p:nvSpPr><p:spPr>{sp_pr}</p:spPr>{more}</p:sp>"#)
    }

    fn near(a: (f32, f32), b: (f32, f32)) -> bool {
        (a.0 - b.0).abs() < 0.1 && (a.1 - b.1).abs() < 0.1
    }

    /// The order is the presentation's, not that of the files' names; a slide's text stands where its layout says, in the font,
    /// size and colour of the master.
    #[test]
    fn a_slide_takes_what_it_leaves_out_from_its_layout_and_master() {
        let slide = ph(r#"type="title""#, "", "<a:bodyPr/><a:p><a:r><a:t>Agenda</a:t></a:r></a:p>")
            + &ph(r#"idx="1""#, "", r#"<a:bodyPr><a:normAutofit fontScale="50000"/></a:bodyPr><a:p><a:r><a:t>One</a:t></a:r></a:p><a:p><a:pPr lvl="1"/><a:r><a:rPr b="1"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:rPr><a:t>Two</a:t></a:r></a:p>"#);
        let layout = ph(r#"type="title""#, "", "<a:bodyPr/><a:p/>") + &ph(r#"idx="1""#, &format!("<a:xfrm>{}</a:xfrm>", at(50, 120, 600, 300)), "<a:bodyPr/><a:p><a:r><a:t>Click here</a:t></a:r></a:p>");
        let master = ph(r#"type="title""#, &format!("<a:xfrm>{}</a:xfrm>", at(50, 20, 900, 80)), r#"<a:bodyPr anchor="ctr"/><a:p/>"#) + &sp(&format!(r#"<a:xfrm>{}</a:xfrm><a:prstGeom prst="rect"/><a:solidFill><a:schemeClr val="accent1"/></a:solidFill>"#, at(0, 0, 1000, 10)), "");
        let s = deck("inherit.pptx", &slide, &layout, &master);
        assert_eq!(s.size, (1000.0, 500.0));
        assert_eq!(s.slides.len(), 2);
        // slide 2.xml comes first; the master's band is on both, and the texts of its placeholders on neither
        assert_eq!(s.slides[1].shapes.len(), 1);
        assert_eq!(s.slides[0].back, Some(Fill::Color(0xFFFFFFFF)));
        let [band, title, body] = &s.slides[0].shapes[..] else { panic!("{:?}", s.slides[0].shapes) };
        assert_eq!(band.outlines[0].fill, Some(Fill::Color(0x156082FF)));
        assert_eq!((title.at, title.size), ((50.0, 20.0), (900.0, 80.0)));
        let text = title.text.as_ref().unwrap();
        assert_eq!((text.anchor, text.paras[0].text.as_str(), text.paras[0].font.as_str()), (Anchor::Middle, "Agenda", "Georgia"));
        assert!((text.paras[0].size - 44.0 * 96.0 / 72.0).abs() < 0.1);
        assert_eq!(body.at, (50.0, 120.0));
        let paras = &body.text.as_ref().unwrap().paras;
        assert_eq!((paras[0].label.as_str(), paras[0].left, paras[0].first, paras[0].font.as_str()), ("•", 24.0, -24.0, "Calibri"));
        assert!((paras[0].size - 14.0 * 96.0 / 72.0).abs() < 0.1);
        assert_eq!((paras[1].label.as_str(), paras[1].left), ("–", 72.0));
        assert_eq!((paras[1].looks[0].1.bold, paras[1].looks[0].1.color), (true, Some(0xFF0000)));
    }

    #[test]
    fn colours_are_changed_as_the_theme_says() {
        let fill = |c: &str| sp(&format!(r#"<a:xfrm>{}</a:xfrm><a:prstGeom prst="rect"/><a:solidFill>{c}</a:solidFill>"#, at(0, 0, 10, 10)), "");
        let s = deck(
            "colours.pptx",
            &[
                r#"<a:schemeClr val="accent1"><a:tint val="40000"/></a:schemeClr>"#,
                r#"<a:schemeClr val="tx1"><a:lumMod val="50000"/><a:lumOff val="50000"/></a:schemeClr>"#,
                r#"<a:srgbClr val="00FF00"><a:alpha val="50000"/></a:srgbClr>"#,
                r#"<a:prstClr val="red"/>"#,
            ]
            .map(fill)
            .concat(),
            "",
            "",
        );
        let got: Vec<u32> = s.slides[0].shapes.iter().map(|s| if let Some(Fill::Color(c)) = s.outlines[0].fill { c } else { 0 }).collect();
        // (the first is what PowerPoint draws in a table's band)
        let close = |a: u32, b: u32| a.to_be_bytes().iter().zip(b.to_be_bytes()).all(|(a, b)| a.abs_diff(b) <= 2);
        for (got, want) in got.iter().zip([0xCCD2D8FF, 0x808080FF, 0x00FF0080, 0xFF0000FF]) {
            assert!(close(*got, want), "{got:08X} {want:08X}");
        }
    }

    /// Shapes in a group stand in the group's own measure; a turned group turns them round its middle.
    #[test]
    fn a_groups_shapes_go_where_the_group_puts_them() {
        let child = sp(&format!(r#"<a:xfrm>{}</a:xfrm><a:prstGeom prst="rect"/><a:solidFill><a:srgbClr val="000000"/></a:solidFill>"#, at(0, 0, 100, 100)), "");
        let group = |rot: &str| format!(r#"<p:grpSp><p:grpSpPr><a:xfrm {rot}><a:off x="952500" y="952500"/><a:ext cx="1905000" cy="952500"/><a:chOff x="0" y="0"/><a:chExt cx="1905000" cy="1905000"/></a:xfrm></p:grpSpPr>{child}</p:grpSp>"#);
        let s = deck("group.pptx", &(group("") + &group(r#"rot="5400000""#)), "", "");
        let [plain, turned] = &s.slides[0].shapes[..] else { panic!() };
        assert_eq!((plain.at, plain.size), ((100.0, 100.0), (100.0, 50.0)));
        // the group's middle is 200, 150: its left half goes on top
        let Step::Move(first) = turned.outlines[0].steps[0] else { panic!() };
        assert!(near(first, (250.0, 50.0)), "{first:?}");
        assert_eq!(turned.outlines[0].plain, None);
    }

    #[test]
    fn a_shapes_style_colours_what_it_does_not_say_itself() {
        let style = r#"<p:style><a:lnRef idx="2"><a:srgbClr val="112233"/></a:lnRef><a:fillRef idx="1"><a:schemeClr val="accent1"/></a:fillRef><a:effectRef idx="0"/><a:fontRef idx="minor"><a:schemeClr val="lt1"/></a:fontRef></p:style>"#;
        let text = r#"<p:txBody><a:bodyPr anchor="b" lIns="0"/><a:p><a:pPr algn="ctr"/><a:r><a:t>In it</a:t></a:r></a:p></p:txBody>"#;
        let s = deck("style.pptx", &(sp(&format!(r#"<a:xfrm>{}</a:xfrm><a:prstGeom prst="ellipse"/>"#, at(0, 0, 100, 50)), &format!("{style}{text}")) + &sp(&format!(r#"<a:xfrm>{}</a:xfrm><a:prstGeom prst="rect"/><a:noFill/><a:ln><a:noFill/></a:ln>"#, at(0, 0, 9, 9)), style)), "", "");
        let shape = &s.slides[0].shapes[0];
        let outline = &shape.outlines[0];
        assert_eq!(outline.fill, Some(Fill::Color(0x156082FF)));
        assert_eq!(outline.line, Some(Line { color: 0x112233FF, width: 2.0, dash: vec![] }));
        let text = shape.text.as_ref().unwrap();
        assert_eq!(text.anchor, Anchor::Bottom);
        // (its own room, and what keeps the text inside the ellipse)
        assert!(near((text.inset[0], text.inset[1]), (14.64, 4.8 + 7.32)), "{:?}", text.inset);
        assert_eq!((text.paras[0].align, text.paras[0].looks[0].1.color), (Align::Center, Some(0xFFFFFF)));
        // (nothing of the second is seen)
        assert_eq!(s.slides[0].shapes.len(), 1);
    }

    /// A design's logo is one picture, however many slides it stands on; a formula is drawn as the picture PowerPoint keeps of it.
    #[test]
    fn a_picture_is_kept_once() {
        let pic = |more: &str| format!(r#"<p:pic><p:blipFill><a:blip r:embed="rId2"/>{more}</p:blipFill><p:spPr><a:xfrm>{}</a:xfrm><a:prstGeom prst="rect"/></p:spPr></p:pic>"#, at(10, 10, 40, 30));
        let formula = format!(r#"<mc:AlternateContent><mc:Choice Requires="a14">{}</mc:Choice><mc:Fallback>{}</mc:Fallback></mc:AlternateContent>"#, sp("", "<p:txBody><a:p><a:r><a:t>x</a:t></a:r></a:p></p:txBody>"), sp(&format!(r#"<a:xfrm>{}</a:xfrm><a:prstGeom prst="rect"/><a:blipFill><a:blip r:embed="rId2"/></a:blipFill>"#, at(0, 0, 80, 60)), ""));
        let s = deck("picture.pptx", &(pic(r#"<a:srcRect l="10000"/>"#) + &formula), "", &pic(""));
        assert_eq!(s.pictures.len(), 2);
        assert_eq!((s.slides[0].shapes[0].picture, s.slides[1].shapes[0].picture), (Some(0), Some(0)));
        assert_eq!((s.pictures[0].source.clone(), s.pictures[0].size), (Source::Part("ppt/media/image1.png".into()), (80.0, 60.0)));
        assert_eq!(s.pictures[1].crop, [10_000, 0, 0, 0]);
        assert_eq!(s.slides[0].shapes[2].picture, Some(0));
    }

    /// A chart is drawn from its own part; one that is not known stays an empty box.
    #[test]
    fn a_chart_is_drawn_where_it_stands() {
        let frame = |id: &str, y: i32| format!(r#"<p:graphicFrame><p:xfrm>{}</p:xfrm><a:graphic><a:graphicData uri="chart"><c:chart xmlns:c="c" r:id="{id}"/></a:graphicData></a:graphic></p:graphicFrame>"#, at(20, y, 300, 200));
        let s = deck("chart.pptx", &(frame("rId4", 30) + &frame("rId9", 240)), "", "");
        let shapes = &s.slides[0].shapes;
        assert_eq!((shapes[0].at, shapes[0].size, shapes[0].picture), ((20.0, 30.0), (300.0, 200.0), None));
        // (in the colours of the theme, with the name of its part)
        assert!(shapes[0].outlines.iter().any(|o| o.fill == Some(Fill::Color(0x156082FF))));
        assert!(shapes.iter().filter_map(|s| s.text.as_ref()).any(|t| t.paras[0].text == "Bikes"));
        let last = shapes.last().unwrap();
        assert_eq!((last.at, last.picture.map(|p| s.pictures[p].source.clone())), ((20.0, 240.0), Some(Source::None)));
    }

    #[test]
    fn a_table_has_its_own_cells() {
        let cell = |t: &str, more: &str, pr: &str| format!(r#"<a:tc {more}><a:txBody><a:bodyPr/><a:p><a:r><a:t>{t}</a:t></a:r></a:p></a:txBody><a:tcPr {pr}</a:tcPr></a:tc>"#);
        let frame = format!(
            r#"<p:graphicFrame><p:xfrm>{}</p:xfrm><a:graphic><a:graphicData uri="table"><a:tbl><a:tblPr/><a:tblGrid><a:gridCol w="952500"/><a:gridCol w="1905000"/></a:tblGrid><a:tr h="381000">{}{}</a:tr><a:tr h="381000">{}{}</a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#,
            at(20, 30, 300, 80),
            cell("Wide", r#"gridSpan="2""#, r#"anchor="ctr"><a:lnB w="12700"><a:solidFill><a:srgbClr val="000000"/></a:solidFill></a:lnB><a:solidFill><a:schemeClr val="accent2"/></a:solidFill>"#),
            cell("", r#"hMerge="1""#, ">"),
            cell("a", "", ">"),
            cell("b", "", ">")
        );
        let s = deck("table.pptx", &frame, "", "");
        let shape = &s.slides[0].shapes[0];
        let table = shape.table.as_ref().unwrap();
        assert_eq!((shape.at, table.widths.clone(), table.rows.len()), ((20.0, 30.0), vec![100.0, 200.0], 2));
        let top = &table.rows[0].cells;
        assert_eq!((top.len(), top[0].span, top[0].fill, top[0].text.anchor), (1, 2, Some(0xE97132FF), Anchor::Middle));
        assert_eq!(top[0].lines[3].map(|l| l.0), Some(0x000000FF));
        assert_eq!(table.rows[1].cells[1].text.paras[0].text, "b");
        assert_eq!(table.rows[0].height, 40.0);
    }

    #[test]
    fn numbers_count_on_and_small_text_is_written_small() {
        let item = |t: &str, lvl: &str| format!(r#"<a:p><a:pPr {lvl}><a:buFont typeface="+mj-lt"/><a:buAutoNum type="arabicPeriod"/></a:pPr><a:r><a:t>{t}</a:t></a:r></a:p>"#);
        let body = format!(r#"<p:txBody><a:bodyPr wrap="none"/>{}{}{}{}<a:p><a:pPr><a:buFont typeface="Wingdings"/><a:buChar char="ü"/></a:pPr><a:r><a:rPr><a:sym typeface="Wingdings"/></a:rPr><a:t> </a:t></a:r><a:r><a:t>H</a:t></a:r><a:r><a:rPr baseline="-25000"/><a:t>2</a:t></a:r><a:r><a:t>O m</a:t></a:r><a:r><a:rPr baseline="30000"/><a:t>2</a:t></a:r></a:p></p:txBody>"#, item("a", ""), item("b", ""), item("c", r#"lvl="1""#), item("d", ""));
        let s = deck("numbers.pptx", &sp(&format!("<a:xfrm>{}</a:xfrm>", at(0, 0, 100, 50)), &body), "", "");
        let text = s.slides[0].shapes[0].text.as_ref().unwrap();
        let got: Vec<_> = text.paras.iter().map(|p| (p.label.as_str(), p.text.as_str())).collect();
        assert_eq!(got, [("1.", "a"), ("2.", "b"), ("1.", "c"), ("3.", "d"), ("✓", "→▪ H₂O m²")]);
        assert_eq!(["a", "W", "\u{B3}"].map(|c| bullet_char(c, "Symbol")), ["α", "Ω", "≥"]);
        assert!(text.one_line);
    }

    #[test]
    fn a_drawn_shape_and_a_line_with_an_arrow_are_paths() {
        let free = r#"<a:custGeom><a:pathLst><a:path w="100" h="100"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="100" y="0"/></a:lnTo><a:cubicBezTo><a:pt x="100" y="50"/><a:pt x="50" y="100"/><a:pt x="0" y="100"/></a:cubicBezTo><a:close/></a:path></a:pathLst></a:custGeom><a:solidFill><a:srgbClr val="000000"/></a:solidFill>"#;
        let line = format!(r#"<p:cxnSp><p:spPr><a:xfrm flipV="1">{}</a:xfrm><a:prstGeom prst="straightConnector1"/><a:ln w="9525"><a:solidFill><a:srgbClr val="0000FF"/></a:solidFill><a:prstDash val="dash"/><a:tailEnd type="triangle"/></a:ln></p:spPr></p:cxnSp>"#, at(0, 0, 100, 50));
        let s = deck("paths.pptx", &(sp(&format!("<a:xfrm>{}</a:xfrm>{free}", at(10, 10, 200, 100)), "") + &line), "", "");
        assert_eq!(s.slides[0].shapes[0].outlines[0].steps, [Step::Move((10.0, 10.0)), Step::Line((210.0, 10.0)), Step::Curve((210.0, 60.0), (110.0, 110.0), (10.0, 110.0)), Step::Close]);
        let line = &s.slides[0].shapes[1].outlines;
        assert_eq!(line[0].steps, [Step::Move((0.0, 50.0)), Step::Line((100.0, 0.0))]);
        assert_eq!(line[0].line.as_ref().map(|l| l.dash.len()), Some(2));
        // the arrow's head, filled in the line's colour, with its point at the end
        assert_eq!((line.len(), line[1].fill.clone()), (2, Some(Fill::Color(0x0000FFFF))));
        assert!(matches!(line[1].steps[0], Step::Move(p) if near(p, (100.0, 0.0))));
    }

    /// How long reading takes: `RF_PPTX` holds files, parted by `|` (their names are not printed).
    #[test]
    #[ignore]
    fn time_reading() {
        for f in std::env::var("RF_PPTX").unwrap_or_default().split('|').filter(|f| !f.is_empty()) {
            let t = std::time::Instant::now();
            let s = slides(Path::new(f));
            let count = |s: &Slides| (s.slides.len(), s.slides.iter().map(|s| s.shapes.len()).sum::<usize>(), s.pictures.len());
            println!("{:?} (slides, shapes, pictures) in {:.1?}", s.as_ref().map(count), t.elapsed());
        }
    }

    /// A presentation of these slides (the numbers of their files), all of whose files are given.
    fn read_files(slides: &[usize], more: &[(&str, String)]) -> Slides {
        let ids: String = slides.iter().map(|n| format!(r#"<p:sldId r:id="rId{n}"/>"#)).collect();
        let named: Vec<(String, String)> = slides.iter().map(|n| (format!("rId{n}"), format!("slides/slide{n}.xml"))).collect();
        let mut files: HashMap<String, String> = more.iter().map(|(n, x)| (n.to_string(), x.clone())).collect();
        files.insert("ppt/presentation.xml".into(), format!(r#"<p:presentation xmlns:p="p" xmlns:r="{RELS}"><p:sldIdLst>{ids}</p:sldIdLst></p:presentation>"#));
        files.insert("ppt/_rels/presentation.xml.rels".into(), rels(&named.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect::<Vec<_>>()));
        let docs: Docs = files.iter().filter(|(n, _)| n.ends_with(".xml")).map(|(n, x)| (n.as_str(), Document::parse(x).unwrap())).collect();
        read(&docs, &files).expect("read")
    }

    fn slide_of(shapes: &str) -> String {
        format!(r#"<p:sld xmlns:p="p" xmlns:a="a" xmlns:r="{RELS}" xmlns:mc="mc" xmlns:d="d"><p:cSld><p:spTree>{shapes}</p:spTree></p:cSld></p:sld>"#)
    }

    /// A drawing that has itself in it twice was gone through 2^32 times, and nothing of it is a shape that would be counted.
    #[test]
    fn a_drawing_that_holds_itself_ends() {
        let frame = format!(r#"<p:graphicFrame><p:xfrm>{}</p:xfrm><a:graphic><a:graphicData><d:relIds r:dm="rId1"/></a:graphicData></a:graphic></p:graphicFrame>"#, at(0, 0, 100, 100));
        let own = rels(&[("rId1", "../diagrams/data1.xml"), ("rId2", "../diagrams/drawing1.xml")]);
        let s = read_files(
            &[1],
            &[
                ("ppt/slides/slide1.xml", slide_of(&frame)),
                ("ppt/slides/_rels/slide1.xml.rels", own.clone()),
                ("ppt/diagrams/data1.xml", r#"<d:dataModel xmlns:d="d"><d:dataModelExt relId="rId2"/></d:dataModel>"#.into()),
                ("ppt/diagrams/drawing1.xml", format!(r#"<d:drawing xmlns:d="d" xmlns:p="p" xmlns:a="a" xmlns:r="{RELS}"><d:spTree>{frame}{frame}</d:spTree></d:drawing>"#)),
                ("ppt/diagrams/_rels/drawing1.xml.rels", own),
            ],
        );
        assert_eq!(s.slides.len(), 1);
    }

    /// Each level is a call inside the one before, and thousands of them end the program.
    #[test]
    fn what_stands_too_deep_is_left_out() {
        let shape = sp(&format!(r#"<a:xfrm>{}</a:xfrm><a:prstGeom prst="rect"/><a:solidFill><a:srgbClr val="000000"/></a:solidFill>"#, at(0, 0, 100, 100)), "");
        let deep = |n: usize| slide_of(&format!("{}{shape}{}", "<mc:AlternateContent><mc:Choice>".repeat(n), "</mc:Choice></mc:AlternateContent>".repeat(n)));
        let count = |n: usize| read_files(&[1], &[("ppt/slides/slide1.xml", deep(n))]).slides[0].shapes.len();
        assert_eq!(count(3), 1);
        assert_eq!(count(DEPTH as usize + 2), 0);
    }

    /// A slide can be named again and again, and each time takes its room.
    #[test]
    fn a_slide_named_over_and_over_does_not_fill_the_memory() {
        let shape = sp(&format!(r#"<a:xfrm>{}</a:xfrm><a:prstGeom prst="rect"/><a:solidFill><a:srgbClr val="000000"/></a:solidFill>"#, at(0, 0, 100, 100)), "");
        let slide = |shapes: usize| [("ppt/slides/slide1.xml", slide_of(&shape.repeat(shapes)))];
        assert_eq!(read_files(&vec![1; SLIDES_MAX + 10], &slide(1)).slides.len(), SLIDES_MAX);
        let s = read_files(&vec![1; SLIDES_MAX], &slide(2000));
        let drawn: usize = s.slides.iter().map(|s| s.shapes.len()).sum();
        assert!(s.slides.len() < SLIDES_MAX && drawn * shape.len() <= WALK_MAX, "{} slides, {drawn} shapes", s.slides.len());
    }

    #[test]
    fn a_file_that_is_no_presentation_is_not_read() {
        let p = tmp("none.pptx");
        zip_of(&p, &[("ppt/presentation.xml", "<p/>")]);
        assert!(slides(&p).is_none());
        std::fs::write(&p, b"PK\x03\x04").unwrap();
        assert!(slides(&p).is_none());
    }
}
