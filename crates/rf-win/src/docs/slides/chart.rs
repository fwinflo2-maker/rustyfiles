//! A chart on a slide, as shapes and texts: columns and bars, lines, areas, pies and rings, points, bubbles and radars, with their
//! axes, legend and labels. The file keeps the numbers it was drawn from, so the workbook inside it is not opened.
//!
//! Where the file leaves a place or a scale to PowerPoint, these are the ones PowerPoint chooses, measured from its own pictures.
//! Text cannot be turned here: the name of an upright axis stands over it, and names that do not fit beside each other are thinned
//! out. A chart in three dimensions is drawn flat, and a surface is not drawn.

use super::super::numfmt::{Format, Locale};
use super::*;

/// More numbers than this in a series are left out.
const POINTS_MAX: usize = 20_000;
/// More series than this in a chart are left out (PowerPoint has no more either), and more charts drawn over each other.
const SERIES_MAX: usize = 255;
const GROUPS_MAX: usize = 32;
/// More numbers than this in all series together are left out. A series says itself how many it has, so a few letters can ask for
/// `POINTS_MAX` of them.
const NUMBERS_MAX: usize = 200_000;
/// More texts than this in a chart are left out.
const TEXTS_MAX: usize = 1000;
const MARKS_MAX: usize = 200;
/// A number no further from 0 than this can be counted with.
const NUMBER_MAX: f64 = 1e300;
/// Between the numbers of an axis and the plot.
const BESIDE: f32 = 14.0;
/// Between the plot and the names under it.
const UNDER: f32 = 12.0;
/// Between two names in more lines, in parts of their size.
const BETWEEN: f32 = 0.2;
/// Between the name of an upright axis and the plot.
const ABOVE: f32 = 14.0;
/// The size of a text that has none of its own: 10 points.
const TEXT: f32 = 40.0 / 3.0;
const GREY: u32 = 0x868686FF;

/// The `val` of a child.
fn val<'a>(n: Node<'a, '_>, name: &str) -> Option<&'a str> {
    child(n, name).and_then(|c| attr(c, "val"))
}

fn num(n: Node, name: &str) -> Option<f64> {
    val(n, name).and_then(|v| v.trim_end_matches('%').parse::<f64>().ok()).filter(|v| v.abs() <= NUMBER_MAX)
}

/// A switch that is on where it stands without a value.
fn on(n: Node, name: &str) -> Option<bool> {
    child(n, name).map(|c| yes(c, "val").unwrap_or(true))
}

/// How wide a text is, about: what does not fit is laid out with this, and the text itself is placed by its middle or its end.
fn wide(text: &str, size: f32) -> f32 {
    let of = |c: char| match c {
        'i' | 'l' | 'j' | 'I' | '.' | ',' | ':' | ';' | '\'' | '|' | '!' | ' ' => 0.27,
        'f' | 'r' | 't' | '(' | ')' | '-' => 0.36,
        'm' | 'w' | 'M' | 'W' | '%' | '@' => 0.85,
        c if c.is_uppercase() => 0.64,
        c if u32::from(c) >= 0x2E80 => 1.0,
        _ => 0.53,
    };
    text.chars().map(of).sum::<f32>() * size
}

/// The lines a text takes in this width; None: a word of it is wider.
fn wrapped(text: &str, size: f32, room: f32) -> Option<usize> {
    let (mut n, mut x) = (1, 0.0);
    for word in text.split_whitespace() {
        let w = wide(word, size);
        if w > room {
            return None;
        }
        if x > 0.0 && x + w > room {
            n += 1;
            x = 0.0;
        }
        x += w + wide(" ", size);
    }
    Some(n)
}

struct Scale {
    min: f64,
    max: f64,
    unit: f64,
    /// Each step this many times the one before.
    log: Option<f64>,
    /// From high to low.
    back: bool,
}

impl Scale {
    /// The scale of numbers from `lo` to `hi`, in no more steps than there is `room` for; what the axis says itself goes first.
    /// `points`: of points, whose lowest number stands nearer to the edge than that of lines and columns.
    fn new(lo: f64, hi: f64, room: f32, points: bool, axis: Option<Node>) -> Scale {
        let said = |name: &str| axis.and_then(|a| child(a, "scaling")).and_then(|s| num(s, name));
        let (min, max) = (said("min"), said("max"));
        let back = axis.and_then(|a| child(a, "scaling")).and_then(|s| val(s, "orientation")) == Some("maxMin");
        let (mut lo, mut hi) = if lo <= hi { (lo, hi) } else { (0.0, 0.0) };
        if let Some(base) = said("logBase").filter(|b| *b > 1.0) {
            let power = |v: f64| v.max(1e-200).log(base);
            let a = min.unwrap_or(base.powf(power(if lo > 0.0 { lo } else { 1.0 }).floor())).max(1e-200);
            let z = max.unwrap_or(base.powf(power(hi).ceil())).max(a * base);
            return Scale { min: a, max: z, unit: base, log: Some(base), back };
        }
        if lo == 0.0 && hi == 0.0 {
            hi = 0.9;
        }
        // numbers far from each other are seen from 0
        if lo > 0.0 && (lo == hi || (hi - lo) / hi > 1.0 / 6.0) {
            lo = 0.0;
        } else if hi < 0.0 && (lo == hi || (hi - lo) / -lo > 1.0 / 6.0) {
            hi = 0.0;
        }
        let more = (hi - lo) * 0.05;
        lo = min.unwrap_or(if lo == 0.0 { lo } else if lo > 0.0 && !points { lo - (hi - lo) / 2.0 } else { lo - more });
        hi = max.unwrap_or(if hi == 0.0 { hi } else { hi + more });
        if hi <= lo {
            hi = lo + lo.abs().max(1.0);
        }
        let ends = |unit: f64| (min.unwrap_or((lo / unit).floor() * unit), max.unwrap_or((hi / unit).ceil() * unit));
        let steps = f64::from(room).clamp(1.0, 10.0);
        let own = axis.and_then(|a| num(a, "majorUnit")).filter(|u| *u > 0.0 && (hi - lo) / u < MARKS_MAX as f64);
        let unit = own.unwrap_or_else(|| {
            let least = (hi - lo) / steps;
            let ten = 10f64.powf(least.log10().floor());
            let fits = |u: &f64| *u >= least * (1.0 - 1e-9) && (ends(*u).1 - ends(*u).0) / u <= steps + 1e-6;
            [1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0].map(|k| k * ten).into_iter().find(fits).unwrap_or(hi - lo)
        });
        let (min, max) = ends(unit);
        Scale { min, max, unit, log: None, back }
    }

    /// Of shares: up to 1, and down to -1 where something is less than 0.
    fn shares(below: bool, room: f32, axis: Option<Node>) -> Scale {
        let mut s = Scale::new(if below { -1.0 } else { 0.0 }, 1.0, room, true, axis);
        let said = |name: &str| axis.and_then(|a| child(a, "scaling")).and_then(|x| num(x, name));
        (s.min, s.max) = (said("min").unwrap_or(if below { -1.0 } else { 0.0 }), said("max").unwrap_or(1.0));
        if axis.and_then(|a| num(a, "majorUnit")).is_none() {
            let long = s.max - s.min;
            s.unit = [0.1, 0.2, 0.25, 0.5].into_iter().find(|u| long / u <= f64::from(room).max(1.0) + 1e-6).unwrap_or(long);
        }
        s
    }

    /// Where a number stands, from 0 to 1.
    fn at(&self, v: f64) -> f32 {
        let part = match self.log {
            Some(_) => (v.max(self.min) / self.min).ln() / (self.max / self.min).ln(),
            None => (v - self.min) / (self.max - self.min),
        };
        let part = if part.is_finite() { part.clamp(0.0, 1.0) as f32 } else { 0.0 };
        if self.back { 1.0 - part } else { part }
    }

    fn marks(&self) -> Vec<f64> {
        if let Some(base) = self.log {
            return std::iter::successors(Some(self.min), |v| Some(v * base)).take_while(|v| *v <= self.max * 1.000001).take(MARKS_MAX).collect();
        }
        let n = ((self.max - self.min) / self.unit + 1e-6).floor().clamp(0.0, MARKS_MAX as f64) as usize;
        // (0 itself, not what is left of it after counting up)
        (0..=n).map(|i| self.min + self.unit * i as f64).map(|v| if v.abs() < self.unit * 1e-9 { 0.0 } else { v }).collect()
    }
}

#[derive(Clone, Copy, Debug)]
struct Area {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Area {
    /// `a` along the names, `v` along the numbers; `across`: the numbers go to the right.
    fn at(&self, a: f32, v: f32, across: bool) -> Point {
        let (x, y) = if across { (v, a) } else { (a, v) };
        (self.x + x * self.w, self.y + (1.0 - y) * self.h)
    }

    fn middle(&self) -> Point {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Bar,
    Line,
    Area,
    Pie,
    Points,
    Bubbles,
    Radar,
}

#[derive(Clone, Copy, PartialEq)]
enum Stack {
    No,
    Sum,
    Share,
}

struct Series<'a> {
    node: Node<'a, 'a>,
    /// Its colour in the design.
    idx: usize,
    name: String,
    vals: Vec<Option<f64>>,
    xs: Vec<Option<f64>>,
    sizes: Vec<Option<f64>>,
    code: String,
    /// What it says of one point, and of one point's label.
    points: HashMap<usize, Node<'a, 'a>>,
    labels: HashMap<usize, Node<'a, 'a>>,
}

struct Group<'a> {
    node: Node<'a, 'a>,
    kind: Kind,
    stack: Stack,
    /// Bars, not columns.
    across: bool,
    series: Vec<Series<'a>>,
    pair: usize,
}

/// The two axes some of the series are drawn along.
#[derive(Clone, Copy)]
struct Pair<'a> {
    names: Option<Node<'a, 'a>>,
    numbers: Option<Node<'a, 'a>>,
}

/// How a pair of axes is laid out.
struct Axes {
    /// Of the points and bubbles, whose names are numbers too.
    x: Option<Scale>,
    v: Scale,
    /// How many names, and whether they stand between the marks.
    count: usize,
    between: bool,
    back: bool,
    across: bool,
}

impl Axes {
    fn slot(&self) -> f32 {
        1.0 / if self.between { self.count.max(1) } else { self.count.max(2) - 1 } as f32
    }

    /// The middle of a name.
    fn name(&self, i: f32) -> f32 {
        let a = if self.between { (i + 0.5) * self.slot() } else { i * self.slot() };
        if self.back { 1.0 - a } else { a }
    }
}

struct Key {
    name: String,
    fill: Option<Fill>,
    line: Option<Line>,
    mark: Option<Mark>,
}

#[derive(Clone)]
struct Mark {
    symbol: &'static str,
    size: f32,
    fill: Option<Fill>,
    line: Option<Line>,
}

struct Label {
    text: String,
    place: String,
    run: RunProps,
}

/// The points a series keeps under this name: their texts, how many there are, and the format of the numbers. `room`: how many
/// there may still be.
fn cache(n: Node, name: &str, room: &mut usize) -> Option<(Vec<Option<String>>, String)> {
    let n = child(n, name)?;
    let c = n.descendants().find(|c| matches!(c.tag_name().name(), "numCache" | "strCache" | "numLit" | "strLit" | "multiLvlStrCache"))?;
    let most = POINTS_MAX.min(*room);
    let count = num(c, "ptCount").map_or(0, |v| v.max(0.0) as usize).min(most);
    let mut out = vec![None; count];
    // (names in levels: those nearest to the axis)
    let from = child(c, "lvl").unwrap_or(c);
    for p in from.children().filter(|p| p.tag_name().name() == "pt") {
        let Some(i) = attr(p, "idx").and_then(|i| i.parse::<usize>().ok()).filter(|i| *i < most) else { continue };
        if i >= out.len() {
            out.resize(i + 1, None);
        }
        out[i] = child(p, "v").and_then(|v| v.text()).map(str::to_string);
    }
    *room -= out.len();
    Some((out, child(c, "formatCode").and_then(|f| f.text()).unwrap_or("General").to_string()))
}

fn numbers(n: Node, name: &str, room: &mut usize) -> (Vec<Option<f64>>, String) {
    let Some((texts, code)) = cache(n, name, room) else { return Default::default() };
    (texts.into_iter().map(|t| t?.parse::<f64>().ok().filter(|v| v.abs() <= NUMBER_MAX)).collect(), code)
}

fn series<'a>(n: Node<'a, 'a>, at: usize, room: &mut usize) -> Series<'a> {
    let (vals, code) = numbers(n, if child(n, "val").is_some() { "val" } else { "yVal" }, room);
    let by_index = |from: Node<'a, 'a>, name: &str| -> HashMap<usize, Node<'a, 'a>> { from.children().filter(|p| p.tag_name().name() == name).filter_map(|p| Some((num(p, "idx")? as usize, p))).collect() };
    let name = cache(n, "tx", room).map(|(t, _)| t.into_iter().flatten().collect::<Vec<_>>().join(" ")).or_else(|| child(n, "tx").and_then(|t| child(t, "v")).and_then(|v| v.text()).map(str::to_string));
    Series {
        node: n,
        idx: num(n, "idx").map_or(at, |v| v.max(0.0) as usize),
        name: name.unwrap_or_else(|| format!("{}", at + 1)),
        vals,
        // (places that are texts are counted: `of_x`)
        xs: if child(n, "xVal").is_some_and(|x| x.descendants().any(|c| matches!(c.tag_name().name(), "strCache" | "strLit" | "multiLvlStrCache"))) { Vec::new() } else { numbers(n, "xVal", room).0 },
        sizes: numbers(n, "bubbleSize", room).0,
        code,
        points: by_index(n, "dPt"),
        labels: child(n, "dLbls").map(|l| by_index(l, "dLbl")).unwrap_or_default(),
    }
}

fn groups<'a>(plot: Node<'a, 'a>, pairs: &mut Vec<Pair<'a>>) -> Option<Vec<Group<'a>>> {
    let axes: Vec<Node> = plot.children().filter(|n| matches!(n.tag_name().name(), "catAx" | "dateAx" | "valAx" | "serAx")).collect();
    let mut out: Vec<Group> = Vec::new();
    let mut ids: Vec<Vec<&str>> = Vec::new();
    let (mut left, mut room) = (SERIES_MAX, NUMBERS_MAX);
    for n in plot.children().filter(|n| n.tag_name().name().ends_with("Chart")).take(GROUPS_MAX) {
        let kind = match n.tag_name().name() {
            "barChart" | "bar3DChart" => Kind::Bar,
            "lineChart" | "line3DChart" | "stockChart" => Kind::Line,
            "areaChart" | "area3DChart" => Kind::Area,
            "pieChart" | "pie3DChart" | "doughnutChart" | "ofPieChart" => Kind::Pie,
            "scatterChart" => Kind::Points,
            "bubbleChart" => Kind::Bubbles,
            "radarChart" => Kind::Radar,
            _ => return None,
        };
        let own: Vec<&str> = n.children().filter(|a| a.tag_name().name() == "axId").filter_map(|a| attr(a, "val")).take(2).collect();
        let pair = ids.iter().position(|i| *i == own).unwrap_or_else(|| {
            let mut found: Vec<Node> = own.iter().filter_map(|id| axes.iter().copied().find(|a| val(*a, "axId") == Some(id))).collect();
            // (of two axes of numbers, the one that lies down is that of the names)
            found.sort_by_key(|a| (a.tag_name().name() == "valAx", !matches!(val(*a, "axPos"), Some("b" | "t"))));
            let numbers = found.last().copied().filter(|a| a.tag_name().name() == "valAx");
            pairs.push(Pair { names: found.first().copied().filter(|a| Some(*a) != numbers), numbers });
            ids.push(own);
            ids.len() - 1
        });
        let stack = match val(n, "grouping") {
            Some("stacked") => Stack::Sum,
            Some("percentStacked") => Stack::Share,
            _ => Stack::No,
        };
        let mut list: Vec<Node> = n.children().filter(|s| s.tag_name().name() == "ser").collect();
        list.sort_by_key(|s| num(*s, "order").unwrap_or(0.0) as i64);
        list.truncate(left);
        left -= list.len();
        let series = list.into_iter().enumerate().map(|(i, s)| series(s, i, &mut room)).collect();
        out.push(Group { node: n, kind, stack, across: kind == Kind::Bar && val(n, "barDir") == Some("bar"), series, pair });
    }
    (out.iter().any(|g| !g.series.is_empty())).then_some(out)
}

impl Group<'_> {
    /// From where to where each number of each series goes.
    fn spans(&self) -> Vec<Vec<Option<(f64, f64)>>> {
        let count = self.series.iter().map(|s| s.vals.len()).max().unwrap_or(0);
        let mut ends = vec![(0.0, 0.0); count];
        let whole: Vec<f64> = (0..count).map(|i| self.series.iter().filter_map(|s| s.vals.get(i).copied().flatten()).map(f64::abs).sum()).collect();
        let put = |s: &Series, ends: &mut Vec<(f64, f64)>| {
            let one = |(i, v): (usize, &Option<f64>)| {
                let v = match self.stack {
                    Stack::No => return v.map(|v| (0.0, v)),
                    Stack::Sum => (*v)?,
                    Stack::Share => (*v)? / if whole[i] > 0.0 { whole[i] } else { 1.0 },
                };
                // (columns under 0 are stacked down; lines and areas are one sum)
                let end = if v < 0.0 && self.kind == Kind::Bar { &mut ends[i].1 } else { &mut ends[i].0 };
                let from = *end;
                *end = (from + v).clamp(-NUMBER_MAX, NUMBER_MAX);
                Some((from, *end))
            };
            s.vals.iter().enumerate().map(one).collect()
        };
        self.series.iter().map(|s| put(s, &mut ends)).collect()
    }
}

fn poly(points: &[Point], close: bool) -> Vec<Step> {
    let mut steps: Vec<Step> = points.iter().enumerate().map(|(i, p)| if i == 0 { Step::Move(*p) } else { Step::Line(*p) }).collect();
    if close && !steps.is_empty() {
        steps.push(Step::Close);
    }
    steps
}

/// A line through these points without a corner, on from the last step.
fn smooth(points: &[Point], steps: &mut Vec<Step>) {
    for i in 1..points.len() {
        let p = |i: isize| points[i.clamp(0, points.len() as isize - 1) as usize];
        let i = i as isize;
        let (before, from, to, after) = (p(i - 2), p(i - 1), p(i), p(i + 1));
        let a = (from.0 + (to.0 - before.0) / 6.0, from.1 + (to.1 - before.1) / 6.0);
        let b = (to.0 - (after.0 - from.0) / 6.0, to.1 - (after.1 - from.1) / 6.0);
        steps.push(Step::Curve(a, b, to));
    }
}

/// Clockwise from up, in degrees.
fn round(middle: Point, r: f32, deg: f32) -> Point {
    let (s, c) = deg.to_radians().sin_cos();
    (middle.0 + s * r, middle.1 - c * r)
}

fn arc(middle: Point, r: f32, from: f32, to: f32, steps: &mut Vec<Step>) {
    let n = ((to - from).abs() / 90.0).ceil().max(1.0);
    let part = (to - from) / n;
    let k = 4.0 / 3.0 * (part.to_radians() / 4.0).tan() * r;
    for i in 0..n as usize {
        let (a, b) = (from + part * i as f32, from + part * (i + 1) as f32);
        let along = |deg: f32| (deg.to_radians().cos() * k, deg.to_radians().sin() * k);
        let (p, q, u, v) = (round(middle, r, a), round(middle, r, b), along(a), along(b));
        steps.push(Step::Curve((p.0 + u.0, p.1 + u.1), (q.0 - v.0, q.1 - v.1), q));
    }
}

/// What is drawn: the lines and faces, and over them the texts.
#[derive(Default)]
struct Out {
    outlines: Vec<Outline>,
    texts: Vec<Shape>,
}

impl Out {
    fn draw(&mut self, steps: Vec<Step>, fill: Option<Fill>, line: Option<Line>) {
        if !steps.is_empty() && (fill.is_some() || line.is_some()) {
            self.outlines.push(Outline { steps, fill, line, plain: None });
        }
    }

    fn text(&mut self, t: Text, a: Area) {
        if self.texts.len() < TEXTS_MAX {
            self.texts.push(Shape { at: (a.x, a.y), size: (a.w, a.h), text: Some(t), ..Shape::default() });
        }
    }

    fn mark(&mut self, m: &Mark, (x, y): Point) {
        let r = m.size / 2.0;
        let on = |list: &[Point]| -> Vec<Point> { list.iter().map(|p| (x + p.0 * r, y + p.1 * r)).collect() };
        let ink = || m.line.clone().or_else(|| if let Some(Fill::Color(color)) = m.fill { Some(Line { color, width: 1.0, dash: vec![] }) } else { None });
        match m.symbol {
            "circle" => {
                let mut steps = vec![Step::Move((x, y - r))];
                arc((x, y), r, 0.0, 360.0, &mut steps);
                self.draw(steps, m.fill.clone(), m.line.clone());
            }
            "diamond" => self.draw(poly(&on(&[(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)]), true), m.fill.clone(), m.line.clone()),
            "triangle" => self.draw(poly(&on(&[(0.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]), true), m.fill.clone(), m.line.clone()),
            "dash" => self.draw(poly(&on(&[(-1.0, 0.0), (1.0, 0.0)]), false), None, ink()),
            "x" | "plus" | "star" => {
                let mut steps = Vec::new();
                if m.symbol != "plus" {
                    steps.extend(poly(&on(&[(-1.0, -1.0), (1.0, 1.0)]), false));
                    steps.extend(poly(&on(&[(-1.0, 1.0), (1.0, -1.0)]), false));
                }
                if m.symbol != "x" {
                    steps.extend(poly(&on(&[(0.0, -1.0), (0.0, 1.0)]), false));
                    steps.extend(poly(&on(&[(-1.0, 0.0), (1.0, 0.0)]), false));
                }
                self.draw(steps, None, ink());
            }
            _ => self.draw(poly(&on(&[(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]), true), m.fill.clone(), m.line.clone()),
        }
    }
}

/// What is the same for all of a chart.
struct Chart<'c, 'a> {
    sheet: Sheet<'a>,
    d: &'c Design<'a>,
    /// Its texts, where they say nothing themselves.
    run: RunProps,
    locale: Locale,
    /// The names along the axis, or of the parts of a pie.
    names: Vec<String>,
}

impl<'a> Chart<'_, 'a> {
    fn accent(&self, i: usize) -> u32 {
        let c = self.d.colors.of_name(&format!("accent{}", i % 6 + 1)).unwrap_or([0.5, 0.5, 0.5, 1.0]);
        // (the seventh is the first again, darker)
        color::packed(if i / 6 % 2 == 1 { [c[0] * 0.6, c[1] * 0.6, c[2] * 0.6, c[3]] } else { c })
    }

    fn one(&self, text: &str, run: &RunProps, align: Align, anchor: Anchor, one_line: bool) -> Text {
        let size = run.size.unwrap_or(TEXT);
        let color = run.color.or(self.d.colors.of_name("tx1")).map(|c| color::packed(c) >> 8);
        let look = Look { bold: run.bold == Some(true), italic: run.italic == Some(true), color, ..Look::default() };
        let para = Para { text: text.to_string(), looks: vec![(0..text.len(), look)], font: run.font.clone().unwrap_or_else(|| self.d.fonts.1.clone()), size, line: size * 1.2, align, ..Para::default() };
        Text { paras: vec![para], inset: [0.0; 4], anchor, one_line }
    }

    fn shown(&self, v: f64, code: &str) -> String {
        Format::new(code, &self.locale).show(v, false, &self.locale)
    }
}

impl<'a> Reader<'a> {
    /// The shapes of the chart in this part, in a box on the slide; None when it is of a kind that is not drawn.
    pub(super) fn chart(&mut self, part: &str, d: &Design<'a>, at: Point, size: Point) -> Option<Vec<Shape>> {
        // (a file can name one chart on a slide any number of times)
        if !self.spend(self.files.get(part).map_or(0, String::len)) {
            return None;
        }
        let sheet = self.sheet(part)?;
        let root = sheet.root;
        let chart = child(root, "chart")?;
        let plot = child(chart, "plotArea")?;
        let mut pairs = Vec::new();
        let groups = groups(plot, &mut pairs)?;
        let mut run = RunProps { size: Some(TEXT), ..RunProps::default() };
        run.add(self.said(root, d));
        let mut c = Chart { sheet, d, run, locale: Locale::user(), names: Vec::new() };
        c.names = self.names(&groups, &pairs, &c);
        let mut out = Out::default();
        let all = Area { x: at.0, y: at.1, w: size.0, h: size.1 };
        let frame = |a: Area| poly(&[(a.x, a.y), (a.x + a.w, a.y), (a.x + a.w, a.y + a.h), (a.x, a.y + a.h)], true);
        let (fill, line) = (self.paint(root, None, &c), self.stroke(root, None, &c));
        out.draw(frame(all), fill, line);

        // the title at the top, the legend at its side, and the plot in what is left
        let mut left = Area { x: all.x + 9.0, y: all.y + 15.0, w: all.w - 24.0, h: all.h - 27.0 };
        let only = if let [Group { series, .. }] = &groups[..] { if let [s] = &series[..] { s.name.as_str() } else { "" } } else { "" };
        let title = child(chart, "title");
        if title.is_some() || on(chart, "autoTitleDeleted") == Some(false) {
            let big = RunProps { size: c.run.size.map(|s| s * 1.2), bold: Some(true), ..c.run.clone() };
            if let Some(t) = self.title(title, big, only, &c) {
                let high = high(&t, all.w * 0.9);
                let a = moved(title, Area { x: all.x + all.w * 0.05, y: all.y + 9.0, w: all.w * 0.9, h: high }, all);
                out.text(t, a);
                if title.and_then(|t| on(t, "overlay")) != Some(true) {
                    let top = (all.y + 9.0 + high + 18.0).min(all.y + all.h * 0.5);
                    left = Area { y: top, h: left.y + left.h - top, ..left };
                }
            }
        }
        if let Some(legend) = child(chart, "legend") {
            let keys = self.keys(&groups, legend, &c);
            self.legend(legend, keys, all, &mut left, &c, &mut out);
        }
        let own = child(plot, "layout").and_then(|l| child(l, "manualLayout")).and_then(|m| {
            let of = |name: &str| num(m, name).map(|v| v.clamp(0.0, 1.0) as f32);
            Some((Area { x: all.x + of("x")? * all.w, y: all.y + of("y")? * all.h, w: of("w")? * all.w, h: of("h")? * all.h }, val(m, "layoutTarget") == Some("inner")))
        });
        left.w = left.w.max(10.0);
        left.h = left.h.max(10.0);
        let place = own.unwrap_or((left, false));
        match groups[0].kind {
            Kind::Pie => {
                let g = &groups[0];
                self.pie(g, place.0, &c, &mut out);
            }
            Kind::Radar => self.radar(&groups, &pairs, place.0, &c, &mut out),
            _ => self.plot(plot, &groups, &pairs, place, &c, &mut out),
        }
        let mut shapes = vec![Shape { at, size, outlines: out.outlines, ..Shape::default() }];
        shapes.extend(out.texts);
        shapes.retain(|s| !s.outlines.is_empty() || s.text.is_some());
        Some(shapes)
    }

    /// What the `txPr` of a part of the chart says of its text.
    fn said(&self, n: Node<'a, 'a>, d: &Design<'a>) -> RunProps {
        let p = child(n, "txPr").and_then(|t| child(t, "p")).and_then(|p| child(p, "pPr")).and_then(|p| child(p, "defRPr"));
        p.map(|p| self.run_props(p, d)).unwrap_or_default()
    }

    fn run_of(&self, n: Node<'a, 'a>, c: &Chart<'_, 'a>) -> RunProps {
        let mut run = c.run.clone();
        run.add(self.said(n, c.d));
        run
    }

    /// The fill the `spPr` of a part of the chart says, or else this colour.
    fn paint(&mut self, n: Node<'a, 'a>, or: Option<u32>, c: &Chart<'_, 'a>) -> Option<Fill> {
        let or = or.map(Fill::Color);
        let Some(f) = child(n, "spPr").and_then(|p| p.children().find(|f| is_fill(*f))) else { return or };
        if f.tag_name().name() == "noFill" {
            return None;
        }
        let place = Place { m: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], turn: 0.0, fill: None, depth: 0 };
        // (a picture fills only a box)
        self.fill(f, &c.sheet, c.d, None, None, false, &place).filter(|f| !matches!(f, Fill::Picture(_))).or(or)
    }

    fn stroke(&self, n: Node<'a, 'a>, or: Option<Line>, c: &Chart<'_, 'a>) -> Option<Line> {
        let Some(l) = child(n, "spPr").and_then(|p| child(p, "ln")) else { return or };
        match l.children().find(|f| is_fill(*f)) {
            Some(f) if f.tag_name().name() == "noFill" => None,
            Some(_) => self.line(&[l], None, c.d, 1.0),
            None => or.map(|o| Line { width: number(l, "w").map_or(o.width, |w| w / EMU), ..o }),
        }
    }

    fn names(&self, groups: &[Group<'a>], pairs: &[Pair<'a>], c: &Chart<'_, 'a>) -> Vec<String> {
        let count = groups.iter().flat_map(|g| &g.series).map(|s| s.vals.len()).max().unwrap_or(0);
        let mut names: Vec<String> = (1..=count).map(|i| i.to_string()).collect();
        let from = groups.iter().flat_map(|g| g.series.iter().map(move |s| (g, s))).find_map(|(g, s)| Some((g, s, cache(s.node, "cat", &mut { POINTS_MAX })?)));
        if let Some((g, s, (texts, code))) = from {
            // (a date is written as the axis says)
            let own = pairs.get(g.pair).and_then(|p| p.names).and_then(|n| child(n, "numFmt")).filter(|f| yes(*f, "sourceLinked") != Some(true)).and_then(|f| attr(f, "formatCode"));
            let numbers = child(s.node, "cat").is_some_and(|n| n.descendants().any(|c| matches!(c.tag_name().name(), "numCache" | "numLit")));
            for (name, t) in names.iter_mut().zip(texts.into_iter().chain(std::iter::repeat(None))) {
                let t = t.unwrap_or_default();
                *name = match t.parse::<f64>() {
                    Ok(v) if numbers => c.shown(v, own.unwrap_or(&code)),
                    _ => t,
                };
            }
        }
        names
    }

    fn title(&self, n: Option<Node<'a, 'a>>, mut run: RunProps, or: &str, c: &Chart<'_, 'a>) -> Option<Text> {
        if let Some(n) = n {
            run.add(self.said(n, c.d));
            if let Some(rich) = child(n, "tx").and_then(|t| child(t, "rich")) {
                let look = TextLook { lists: Vec::new(), run, own: child(rich, "lstStyle"), bodies: Vec::new() };
                let mut t = self.text(rich, &look, c.d, [0.0; 4]);
                t.paras.iter_mut().for_each(|p| p.align = Align::Center);
                return t.paras.iter().any(|p| !p.text.trim().is_empty()).then_some(t);
            }
        }
        let own = n.and_then(|n| cache(n, "tx", &mut { POINTS_MAX })).map(|(t, _)| t.into_iter().flatten().collect::<Vec<_>>().join(" "));
        let text = own.unwrap_or_else(|| or.to_string());
        (!text.trim().is_empty()).then(|| c.one(&text, &run, Align::Center, Anchor::Top, false))
    }

    /// The colours of a series, or of one point of it. `vary`: each point has its own in the design.
    fn face(&mut self, s: &Series<'a>, point: Option<usize>, vary: bool, c: &Chart<'_, 'a>) -> (Option<Fill>, Option<Line>) {
        let own = point.and_then(|i| s.points.get(&i)).copied().filter(|p| child(*p, "spPr").is_some());
        let color = c.accent(point.filter(|_| vary).unwrap_or(s.idx));
        let n = own.unwrap_or(s.node);
        (self.paint(n, Some(color), c), self.stroke(n, None, c))
    }

    /// The line of a series of lines or points.
    fn ink(&self, s: &Series<'a>, c: &Chart<'_, 'a>) -> Option<Line> {
        self.stroke(s.node, Some(Line { color: c.accent(s.idx), width: 4.0, dash: vec![] }), c)
    }

    fn mark(&mut self, g: &Group<'a>, s: &Series<'a>, c: &Chart<'_, 'a>) -> Option<Mark> {
        let own = child(s.node, "marker");
        let with = match g.kind {
            Kind::Points => true,
            Kind::Radar => val(g.node, "radarStyle") == Some("marker"),
            _ => on(g.node, "marker") == Some(true),
        };
        let symbol = match own.and_then(|m| val(m, "symbol")) {
            Some("none") => return None,
            None if own.is_none() && !with => return None,
            None | Some("auto") => ["diamond", "square", "triangle", "x", "star", "circle"][s.idx % 6],
            Some(v) => ["circle", "diamond", "triangle", "dash", "x", "plus", "star", "dot"].into_iter().find(|k| *k == v).unwrap_or("square"),
        };
        let symbol = if symbol == "dot" { "circle" } else { symbol };
        let size = own.and_then(|m| num(m, "size")).unwrap_or(5.0).clamp(2.0, 72.0) as f32 * 96.0 / 72.0;
        let color = self.ink(s, c).map_or(c.accent(s.idx), |l| l.color);
        let (fill, line) = own.map_or((Some(Fill::Color(color)), None), |m| (self.paint(m, Some(color), c), self.stroke(m, None, c)));
        Some(Mark { symbol, size, fill, line })
    }

    fn keys(&mut self, groups: &[Group<'a>], legend: Node<'a, 'a>, c: &Chart<'_, 'a>) -> Vec<Key> {
        let mut keys = Vec::new();
        for g in groups {
            let vary = matches!(&g.series[..], [_]) && on(g.node, "varyColors").unwrap_or(g.kind == Kind::Pie);
            if g.kind == Kind::Pie || (vary && matches!(g.kind, Kind::Bar)) {
                let Some(s) = g.series.first() else { continue };
                for i in 0..s.vals.len().min(TEXTS_MAX) {
                    let (fill, _) = self.face(s, Some(i), vary, c);
                    keys.push(Key { name: c.names.get(i).cloned().unwrap_or_default(), fill, line: None, mark: None });
                }
                continue;
            }
            // (beside the chart they stand as they are stacked, the last at the top)
            let up = g.stack != Stack::No && !g.across && matches!(val(legend, "legendPos"), None | Some("r" | "l" | "tr"));
            let list: Vec<&Series> = if up { g.series.iter().rev().collect() } else { g.series.iter().collect() };
            for s in list {
                let lines = matches!(g.kind, Kind::Line | Kind::Points | Kind::Radar) && val(g.node, "radarStyle") != Some("filled");
                let key = if lines {
                    Key { name: s.name.clone(), fill: None, line: self.ink(s, c), mark: self.mark(g, s, c) }
                } else {
                    Key { name: s.name.clone(), fill: self.face(s, None, false, c).0, line: None, mark: None }
                };
                keys.push(key);
            }
        }
        let gone: Vec<usize> = legend.children().filter(|e| e.tag_name().name() == "legendEntry" && on(*e, "delete") == Some(true)).filter_map(|e| num(e, "idx")).map(|v| v as usize).collect();
        keys.into_iter().enumerate().filter(|(i, _)| !gone.contains(i)).map(|(_, k)| k).collect()
    }

    /// Draws the legend and takes its room off what is `left`.
    fn legend(&self, n: Node<'a, 'a>, keys: Vec<Key>, all: Area, left: &mut Area, c: &Chart<'_, 'a>, out: &mut Out) {
        let run = self.run_of(n, c);
        let size = run.size.unwrap_or(13.0);
        let (line, long) = (size * 1.45, keys.iter().any(|k| k.fill.is_none()));
        let key = if long { size * 1.8 } else { size * 0.5 };
        let widths: Vec<f32> = keys.iter().map(|k| key + 5.0 + wide(&k.name, size) + size * 0.7).collect();
        let most = widths.iter().copied().fold(0.0, f32::max);
        let place = val(n, "legendPos").unwrap_or("r");
        let beside = matches!(place, "r" | "l" | "tr");
        let own = child(n, "layout").and_then(|l| child(l, "manualLayout"));
        let room = own.and_then(|m| num(m, "w")).map_or(if beside { most.min(all.w * 0.45) } else { all.w * 0.92 }, |w| (w as f32 * all.w).max(most.min(all.w)));
        let mut rows: Vec<(f32, Vec<usize>)> = Vec::new();
        for (i, w) in widths.iter().enumerate() {
            match rows.last_mut() {
                Some((x, row)) if *x + w <= room + 0.5 && !(beside && own.is_none()) => {
                    *x += w;
                    row.push(i);
                }
                _ => rows.push((*w, vec![i])),
            }
        }
        // (no more of them than there is room for)
        rows.truncate(((all.h * if beside { 0.95 } else { 0.4 }) / line).max(1.0) as usize);
        let (w, h) = (rows.iter().map(|r| r.0).fold(0.0, f32::max), rows.len() as f32 * line);
        let bottom = all.y + all.h - 12.0;
        let at = match place {
            "t" => Area { x: all.x + (all.w - w) / 2.0, y: left.y - 6.0, w, h },
            "b" => Area { x: all.x + (all.w - w) / 2.0, y: bottom - h, w, h },
            "l" => Area { x: all.x + 9.0, y: all.y + (all.h - h) / 2.0, w, h },
            "tr" => Area { x: all.x + all.w - 9.0 - w, y: left.y, w, h },
            _ => Area { x: all.x + all.w - 9.0 - w, y: all.y + (all.h - h) / 2.0, w, h },
        };
        if on(n, "overlay") != Some(true) {
            match place {
                "t" => (left.y, left.h) = (left.y + h + 6.0, left.h - h - 6.0),
                "b" => left.h = at.y - UNDER - left.y,
                "l" => (left.x, left.w) = (left.x + w + 9.0, left.w - w - 9.0),
                _ => left.w = at.x - 15.0 - left.x,
            }
        }
        let at = moved(Some(n), at, all);
        for (r, (wide_row, row)) in rows.iter().enumerate() {
            let y = at.y + (r as f32 + 0.5) * line;
            let mut x = at.x + if beside { 0.0 } else { (at.w - wide_row).max(0.0) / 2.0 };
            for &i in row {
                let k = &keys[i];
                if let Some(f) = &k.fill {
                    let half = size * 0.25;
                    let from = x + key - half * 2.0;
                    out.draw(poly(&[(from, y - half), (x + key, y - half), (x + key, y + half), (from, y + half)], true), Some(f.clone()), None);
                }
                if let Some(l) = &k.line {
                    out.draw(poly(&[(x, y), (x + key, y)], false), None, Some(l.clone()));
                }
                if let Some(m) = &k.mark {
                    out.mark(m, (x + key / 2.0, y));
                }
                out.text(c.one(&k.name, &run, Align::Left, Anchor::Middle, true), Area { x: x + key + 5.0, y: y - line / 2.0, w: widths[i] - key - 5.0, h: line });
                x += widths[i];
            }
        }
    }

    /// The label of a point, if it has one. `share`: its part of the whole.
    fn label(&self, g: &Group<'a>, s: &Series<'a>, i: usize, v: f64, share: Option<f64>, c: &Chart<'_, 'a>) -> Option<Label> {
        let list = child(s.node, "dLbls").or_else(|| child(g.node, "dLbls"))?;
        let own = s.labels.get(&i).copied();
        if own.map_or_else(|| on(list, "delete"), |o| on(o, "delete")) == Some(true) {
            return None;
        }
        let shows = |name: &str| own.and_then(|o| on(o, name)).or_else(|| on(list, name)) == Some(true);
        let said = |name: &str| own.and_then(|o| child(o, name)).or_else(|| child(list, name));
        let code = said("numFmt").filter(|f| yes(*f, "sourceLinked") != Some(true)).and_then(|f| attr(f, "formatCode"));
        let mut parts = Vec::new();
        if shows("showSerName") {
            parts.push(s.name.clone());
        }
        if shows("showCatName") {
            parts.push(if matches!(g.kind, Kind::Points | Kind::Bubbles) { s.xs.get(i).copied().flatten().map(|x| c.shown(x, "General")).unwrap_or_default() } else { c.names.get(i).cloned().unwrap_or_default() });
        }
        let percent = shows("showPercent") && share.is_some();
        if shows("showVal") {
            parts.push(c.shown(v, code.filter(|_| !percent).unwrap_or(&s.code)));
        }
        if shows("showBubbleSize") {
            parts.extend(s.sizes.get(i).copied().flatten().map(|b| c.shown(b, code.unwrap_or("General"))));
        }
        if let Some(p) = share.filter(|_| percent) {
            parts.push(c.shown(p, code.filter(|c| *c != "General").unwrap_or("0%")));
        }
        let between = said("separator").and_then(|s| s.text()).unwrap_or(if percent { "\n" } else { ", " });
        // (what someone wrote over it)
        let written = own.and_then(|o| child(o, "tx")).map(|t| t.descendants().filter(|n| n.tag_name().name() == "t").filter_map(|n| n.text()).collect::<String>()).filter(|t| !t.is_empty());
        let text = written.unwrap_or_else(|| parts.join(between));
        let mut run = self.run_of(list, c);
        if let Some(o) = own {
            run.add(self.said(o, c.d));
        }
        (!text.trim().is_empty()).then(|| Label { text, place: said("dLblPos").and_then(|p| attr(p, "val")).unwrap_or("").to_string(), run })
    }

    /// Writes a label with its middle at `p`, or beside it.
    fn put(&self, l: &Label, p: Point, side: (f32, f32), c: &Chart<'_, 'a>, out: &mut Out) {
        let size = l.run.size.unwrap_or(13.0);
        let lines = l.text.lines().count().max(1) as f32;
        let (w, h) = (l.text.lines().map(|t| wide(t, size)).fold(0.0, f32::max) * 1.15 + 4.0, lines * size * 1.2);
        let middle = (p.0 + side.0 * (w / 2.0 + 4.0), p.1 + side.1 * (h / 2.0 + 3.0));
        out.text(c.one(&l.text, &l.run, Align::Center, Anchor::Middle, true), Area { x: middle.0 - w / 2.0, y: middle.1 - h / 2.0, w, h });
    }

    fn pie(&mut self, g: &Group<'a>, a: Area, c: &Chart<'_, 'a>, out: &mut Out) {
        let middle = a.middle();
        let hole = if g.node.tag_name().name() == "doughnutChart" { num(g.node, "holeSize").unwrap_or(50.0).clamp(1.0, 90.0) as f32 / 100.0 } else { 0.0 };
        // (a pie is one series; a ring can have more, the first the innermost)
        let list = if hole > 0.0 { &g.series[..] } else { &g.series[..g.series.len().min(1)] };
        let apart = |s: &Series<'a>, i: usize| s.points.get(&i).and_then(|p| num(*p, "explosion")).or_else(|| num(s.node, "explosion")).unwrap_or(0.0).clamp(0.0, 400.0) as f32 / 100.0;
        let furthest = list.iter().flat_map(|s| (0..s.vals.len()).map(|i| apart(s, i))).fold(0.0, f32::max);
        let labels = list.iter().any(|s| (0..s.vals.len()).any(|i| self.label(g, s, i, 1.0, Some(0.5), c).is_some()));
        let r = a.w.min(a.h) / 2.0 / (1.0 + furthest) * if labels && hole == 0.0 { 0.87 } else { 1.0 };
        let ring = r * (1.0 - hole) / list.len().max(1) as f32;
        for (n, s) in list.iter().enumerate() {
            let vary = on(g.node, "varyColors").unwrap_or(true);
            let whole: f64 = s.vals.iter().flatten().map(|v| v.abs()).sum();
            if whole <= 0.0 || !whole.is_finite() {
                continue;
            }
            let (outer, inner) = if hole > 0.0 { (r * hole + ring * (n + 1) as f32, r * hole + ring * n as f32) } else { (r, 0.0) };
            let mut from = num(g.node, "firstSliceAng").unwrap_or(0.0) as f32;
            for (i, v) in s.vals.iter().enumerate().filter_map(|(i, v)| Some((i, (*v)?))) {
                let share = v.abs() / whole;
                let to = from + share as f32 * 360.0;
                let mid = (from + to) / 2.0;
                let middle = round(middle, apart(s, i) * r, mid);
                let mut steps = vec![Step::Move(round(middle, outer, from))];
                arc(middle, outer, from, to, &mut steps);
                if inner > 0.0 {
                    steps.push(Step::Line(round(middle, inner, to)));
                    arc(middle, inner, to, from, &mut steps);
                } else if share < 0.9999 {
                    steps.push(Step::Line(middle));
                }
                steps.push(Step::Close);
                let (fill, line) = self.face(s, Some(i), vary, c);
                if share > 0.0 {
                    out.draw(steps, fill, line);
                }
                if let Some(l) = self.label(g, s, i, v, Some(share), c) {
                    let size = l.run.size.unwrap_or(13.0);
                    let outside = hole == 0.0 && (l.place == "outEnd" || l.place == "bestFit" && share < 0.08);
                    let far = if hole > 0.0 {
                        (outer + inner) / 2.0
                    } else if outside {
                        r + size * 0.6
                    } else if l.place == "ctr" {
                        r / 2.0
                    } else {
                        r - size * 1.4
                    };
                    let (dx, dy) = mid.to_radians().sin_cos();
                    self.put(&l, round(middle, far, mid), if outside { (dx, -dy) } else { (0.0, 0.0) }, c, out);
                }
                from = to;
            }
        }
    }

    fn radar(&mut self, groups: &[Group<'a>], pairs: &[Pair<'a>], a: Area, c: &Chart<'_, 'a>, out: &mut Out) {
        let g = &groups[0];
        let pair = pairs[g.pair];
        let shown = |n: Option<Node<'a, 'a>>| n.filter(|n| on(*n, "delete") != Some(true) && val(*n, "tickLblPos") != Some("none"));
        let run = pair.names.map_or(c.run.clone(), |n| self.run_of(n, c));
        let (size, count) = (run.size.unwrap_or(13.0), c.names.len().max(1));
        let names = shown(pair.names).is_some();
        let widest = if names { c.names.iter().map(|n| wide(n, size)).fold(0.0, f32::max).min(a.w / 4.0) } else { 0.0 };
        let r = (a.w / 2.0 - widest - 6.0).min(a.h / 2.0 - if names { size * 1.4 } else { 0.0 }).max(5.0);
        let middle = a.middle();
        let numbers = || groups.iter().flat_map(|g| &g.series).flat_map(|s| &s.vals).flatten().copied();
        let numbers_run = pair.numbers.map_or(c.run.clone(), |n| self.run_of(n, c));
        let small = numbers_run.size.unwrap_or(13.0);
        let scale = Scale::new(numbers().fold(f64::MAX, f64::min), numbers().fold(f64::MIN, f64::max), r / (small * 1.5), false, pair.numbers);
        let on_spoke = |i: usize, v: f64| round(middle, r * scale.at(v), 360.0 * i as f32 / count as f32);
        if let Some(lines) = pair.numbers.and_then(|n| child(n, "majorGridlines")) {
            let line = self.stroke(lines, Some(Line { color: GREY, width: 1.0, dash: vec![] }), c);
            for m in scale.marks() {
                let ring: Vec<Point> = (0..count.min(1000)).map(|i| on_spoke(i, m)).collect();
                out.draw(poly(&ring, true), None, line.clone());
            }
        }
        for g in groups {
            for s in &g.series {
                let points: Vec<(usize, f64)> = s.vals.iter().enumerate().filter_map(|(i, v)| Some((i, (*v)?))).collect();
                let steps = poly(&points.iter().map(|(i, v)| on_spoke(*i, *v)).collect::<Vec<_>>(), true);
                if val(g.node, "radarStyle") == Some("filled") {
                    let (fill, line) = self.face(s, None, false, c);
                    out.draw(steps, fill, line);
                    continue;
                }
                out.draw(steps, None, self.ink(s, c));
                let mark = self.mark(g, s, c);
                for (i, v) in points {
                    if let Some(m) = &mark {
                        out.mark(m, on_spoke(i, v));
                    }
                    if let Some(l) = self.label(g, s, i, v, None, c) {
                        self.put(&l, on_spoke(i, v), (0.0, -1.0), c, out);
                    }
                }
            }
        }
        if let Some(n) = shown(pair.numbers) {
            let code = self.code(n, groups, g.pair, Stack::No);
            for m in scale.marks() {
                let y = on_spoke(0, m).1;
                out.text(c.one(&c.shown(m, &code), &numbers_run, Align::Right, Anchor::Middle, true), Area { x: middle.0 - 70.0, y: y - small, w: 60.0, h: small * 2.0 });
            }
        }
        if names {
            for (i, name) in c.names.iter().enumerate() {
                let deg = 360.0 * i as f32 / count as f32;
                let (sin, cos) = deg.to_radians().sin_cos();
                let (x, y) = round(middle, r + 5.0, deg);
                let align = if sin > 0.05 { Align::Left } else if sin < -0.05 { Align::Right } else { Align::Center };
                let w = widest.max(size) * 1.1;
                let x = x - match align { Align::Left => 0.0, Align::Right => w, _ => w / 2.0 };
                out.text(c.one(name, &run, align, Anchor::Middle, true), Area { x, y: y - size * 0.7 - cos * size * 0.7, w, h: size * 1.4 });
            }
        }
    }

    /// The format the numbers of an axis are written in.
    fn code(&self, axis: Node<'a, 'a>, groups: &[Group<'a>], pair: usize, stack: Stack) -> String {
        let own = child(axis, "numFmt").filter(|f| yes(*f, "sourceLinked") != Some(true)).and_then(|f| attr(f, "formatCode"));
        let from = || groups.iter().filter(|g| g.pair == pair).flat_map(|g| &g.series).map(|s| s.code.as_str()).find(|c| !c.is_empty());
        own.unwrap_or_else(|| if stack == Stack::Share { "0%" } else { from().unwrap_or("General") }).to_string()
    }
}

/// How high a text stands in this width.
fn high(t: &Text, room: f32) -> f32 {
    t.paras.iter().map(|p| p.before + p.after + p.line * p.text.lines().map(|l| wrapped(l, p.size, room).unwrap_or(1)).sum::<usize>().max(1) as f32).sum()
}

/// Where the file puts a title or the legend itself.
fn moved(n: Option<Node>, a: Area, all: Area) -> Area {
    let Some(m) = n.and_then(|n| child(n, "layout")).and_then(|l| child(l, "manualLayout")) else { return a };
    let of = |name: &str, mode: &str, or: f32, from: f32, long: f32| match num(m, name) {
        Some(v) if val(m, mode) == Some("edge") => from + v as f32 * long,
        Some(v) => or + v as f32 * long,
        None => or,
    };
    let edge = val(m, "xMode") == Some("edge");
    let (x, y) = (of("x", "xMode", a.x, all.x, all.w), of("y", "yMode", a.y, all.y, all.h));
    // (a title says where its text starts, and its box here is wider than that)
    let title = n.is_some_and(|n| n.tag_name().name() == "title");
    if title && edge {
        let text = n.map(|n| n.descendants().filter(|t| t.tag_name().name() == "t").filter_map(|t| t.text()).map(str::len).sum::<usize>()).unwrap_or(0);
        let size = n.and_then(|n| n.descendants().find_map(|r| attr(r, "sz").and_then(|s| s.parse::<f32>().ok()))).map_or(18.0, |s| s / 75.0);
        let long = (text as f32 * size * 0.52).min(all.w);
        return Area { x: x + long / 2.0 - a.w / 2.0, y, ..a };
    }
    Area { x, y, ..a }
}

/// How many steps there is room for along an axis, whose numbers lie beside each other or stand over each other.
fn room(long: f32, size: f32, lies: bool) -> f32 {
    if lies { long * 0.9 / (size * 4.0) } else { long * 0.85 / (size * 1.4) }
}

/// Which of the names along an axis are written, and in how many lines: all, or every so many when they do not fit.
fn thinned(names: &[String], size: f32, slot: f32, own: Option<f64>) -> (usize, usize) {
    let widest = names.iter().map(|n| wide(n, size)).fold(0.0, f32::max);
    if let Some(n) = own.filter(|n| *n >= 1.0) {
        return (n as usize, 1);
    }
    if widest <= slot * 0.98 {
        return (1, 1);
    }
    match names.iter().try_fold(1, |most, n| wrapped(n, size, slot - size * BETWEEN).map(|l| l.max(most))) {
        Some(lines) if lines <= 3 => (1, lines),
        _ => (((widest + size * 0.6) / slot.max(0.1)).ceil().max(1.0) as usize, 1),
    }
}

/// The number an axis says it crosses the other at.
fn crossing(axis: Option<Node>, other: &Scale) -> f32 {
    let v = match axis.map(|a| (num(a, "crossesAt"), val(a, "crosses"))) {
        Some((Some(v), _)) => v,
        Some((_, Some("max"))) => other.max,
        Some((_, Some("min"))) => other.min,
        _ => 0.0,
    };
    other.at(v.clamp(other.min, other.max))
}

/// The texts of an axis: how far along they stand, on which line across it, and beyond which side of that line.
struct Written {
    texts: Vec<(f32, String)>,
    run: RunProps,
    at: f32,
    far: bool,
    /// How wide or high they are, and how far out they start.
    room: f32,
    out: f32,
    lines: usize,
    every: usize,
}

impl Written {
    fn new(axis: Option<Node>, at: f32, back: bool, run: RunProps) -> Written {
        let (at, far) = match axis.and_then(|a| val(a, "tickLblPos")) {
            Some("low") => (f32::from(back), back),
            Some("high") => (f32::from(!back), !back),
            _ => (at, at > 0.999),
        };
        Written { texts: Vec::new(), run, at, far, room: 0.0, out: 0.0, lines: 1, every: 1 }
    }

    fn size(&self) -> f32 {
        self.run.size.unwrap_or(13.0)
    }

    /// Takes its room beside the plot, when it stands there; `sides`: before and after it.
    fn take(&mut self, room: f32, gap: f32, sides: (&mut f32, &mut f32)) {
        self.room = room;
        let side = if self.far { sides.1 } else { sides.0 };
        if self.at < 0.001 || self.at > 0.999 {
            self.out = *side;
            *side += room + gap;
        }
    }
}

impl<'a> Reader<'a> {
    fn plot(&mut self, node: Node<'a, 'a>, groups: &[Group<'a>], pairs: &[Pair<'a>], (area, inner): (Area, bool), c: &Chart<'_, 'a>, out: &mut Out) {
        let spans: Vec<_> = groups.iter().map(Group::spans).collect();
        let shown = |n: Option<Node<'a, 'a>>| n.filter(|n| on(*n, "delete") != Some(true));
        let written = |n: Option<Node<'a, 'a>>| shown(n).filter(|n| val(*n, "tickLblPos") != Some("none"));
        let grey = || Some(Line { color: GREY, width: 1.0, dash: vec![] });

        // the scales, and what is written along them
        let mut all: Vec<(Axes, Written, Written, f32, f32)> = Vec::new();
        for (p, pair) in pairs.iter().enumerate() {
            let mine = || groups.iter().zip(&spans).filter(|(g, _)| g.pair == p);
            let across = mine().any(|(g, _)| g.across);
            let numeric = mine().any(|(g, _)| matches!(g.kind, Kind::Points | Kind::Bubbles));
            let stack = mine().map(|(g, _)| g.stack).find(|s| *s == Stack::Share).unwrap_or(Stack::No);
            let ends = || mine().flat_map(|(_, s)| s).flatten().flatten().map(|s| s.1);
            let (lo, hi) = (ends().fold(f64::MAX, f64::min), ends().fold(f64::MIN, f64::max));
            let run = |n: Option<Node<'a, 'a>>| n.map_or(c.run.clone(), |n| self.run_of(n, c));
            let (names_run, numbers_run) = (run(pair.names), run(pair.numbers));
            let steps = |size: f32, lies: bool| room(if lies { area.w } else { area.h }, size, lies);
            let steps_v = steps(numbers_run.size.unwrap_or(13.0), across);
            // (room for half of the largest bubble)
            let bubbles = mine().any(|(g, _)| g.kind == Kind::Bubbles);
            let more = |v: f64| if bubbles && v > 0.0 { v * 1.1 } else { v };
            let v = if stack == Stack::Share { Scale::shares(lo < 0.0, steps_v, pair.numbers) } else { Scale::new(lo, more(hi), steps_v, numeric, pair.numbers) };
            let count = mine().flat_map(|(g, _)| &g.series).map(|s| s.vals.len()).max().unwrap_or(0);
            let x = numeric.then(|| {
                let xs = || mine().flat_map(|(g, _)| &g.series).flat_map(|s| (0..s.vals.len()).map(|i| of_x(s, i)));
                Scale::new(xs().fold(f64::MAX, f64::min), more(xs().fold(f64::MIN, f64::max)), steps(names_run.size.unwrap_or(13.0), true), true, pair.names)
            });
            let only_areas = mine().all(|(g, _)| g.kind == Kind::Area);
            let between = pair.numbers.and_then(|n| val(n, "crossBetween")).map_or(!only_areas, |b| b != "midCat");
            let back = pair.names.and_then(|n| child(n, "scaling")).and_then(|s| val(s, "orientation")) == Some("maxMin");
            let on_v = crossing(pair.names, &v);
            let axes = Axes { x, v, count, between, back, across };
            let on_a = match &axes.x {
                Some(x) => crossing(pair.numbers, x),
                None => {
                    let a = match pair.numbers.map(|n| (num(n, "crossesAt"), val(n, "crosses"))) {
                        Some((Some(at), _)) => ((at - 1.0) as f32 * axes.slot()).clamp(0.0, 1.0),
                        Some((_, Some("max"))) => 1.0,
                        _ => 0.0,
                    };
                    if back { 1.0 - a } else { a }
                }
            };
            let mut names = Written::new(pair.names, on_v, axes.v.back, names_run);
            let mut numbers = Written::new(pair.numbers, on_a, back, numbers_run);
            if let Some(n) = written(pair.numbers) {
                let (code, by) = (self.code(n, groups, p, stack), units(n).0);
                numbers.texts = axes.v.marks().into_iter().map(|m| (axes.v.at(m), c.shown(m / by, &code))).collect();
            }
            if let Some(n) = written(pair.names) {
                names.texts = match &axes.x {
                    Some(x) => {
                        let code = child(n, "numFmt").and_then(|f| attr(f, "formatCode")).unwrap_or("General");
                        x.marks().into_iter().map(|m| (x.at(m), c.shown(m, code))).collect()
                    }
                    None => c.names.iter().take(axes.count).enumerate().map(|(i, t)| (axes.name(i as f32), t.clone())).collect(),
                };
            }
            all.push((axes, names, numbers, on_v, on_a));
        }

        // the room they take: left, top, right, bottom
        let mut edge = [0.0f32; 4];
        let widest = |w: &Written| w.texts.iter().map(|(_, t)| wide(t, w.size())).fold(0.0, f32::max);
        let lies = |edge: &mut [f32; 4], w: &mut Written, high: f32| {
            let [_, t, _, b] = edge;
            w.take(high, UNDER, (b, t));
        };
        let stands = |edge: &mut [f32; 4], w: &mut Written, long: f32| {
            let [l, _, r, _] = edge;
            w.take(long, BESIDE, (l, r));
        };
        for (axes, _, numbers, ..) in all.iter_mut().filter(|a| !a.2.texts.is_empty()) {
            let (long, high) = (widest(numbers), numbers.size() * 1.2);
            if axes.across { lies(&mut edge, numbers, high) } else { stands(&mut edge, numbers, long) }
        }
        for ((axes, names, ..), pair) in all.iter_mut().zip(pairs).filter(|(a, _)| !a.1.texts.is_empty()) {
            if axes.across {
                let long = widest(names).min(area.w * 0.4);
                stands(&mut edge, names, long);
                continue;
            }
            if axes.x.is_none() {
                let plot = area.w - if inner { 0.0 } else { edge[0] + edge[2] };
                let own = pair.names.and_then(|n| num(n, "tickLblSkip"));
                (names.every, names.lines) = thinned(&c.names, names.size(), plot.max(1.0) * axes.slot(), own);
            }
            let high = names.lines as f32 * names.size() * 1.2;
            lies(&mut edge, names, high);
        }
        // the names of the axes: under those that lie down, over those that stand
        let mut titles: Vec<(Text, bool, bool, f32, f32)> = Vec::new();
        for ((axes, names, numbers, ..), pair) in all.iter().zip(pairs) {
            for (n, w, lies_down) in [(pair.names, names, !axes.across), (pair.numbers, numbers, axes.across)] {
                let Some(n) = shown(n) else { continue };
                let run = RunProps { bold: Some(true), ..w.run.clone() };
                let title = child(n, "title");
                let of_units = child(n, "dispUnits").and_then(|u| child(u, "dispUnitsLbl")).map(|_| units(n).1);
                if title.is_none() && of_units.is_none() {
                    continue;
                }
                let Some(t) = self.title(title.or_else(|| child(n, "dispUnits").and_then(|u| child(u, "dispUnitsLbl"))), run, of_units.unwrap_or(""), c) else { continue };
                let high = high(&t, area.w * 0.8);
                let side = if lies_down && !w.far { 3 } else { 1 };
                let from = if lies_down { edge[side] + 6.0 } else { 0.0 };
                titles.push((t, lies_down, w.far, from, high));
                if lies_down {
                    edge[side] += high + 8.0;
                }
            }
        }
        let over = titles.iter().filter(|t| !t.1).map(|t| t.4 + ABOVE).fold(0.0, f32::max);
        let at = if inner {
            area
        } else {
            let (w, h) = ((area.w - edge[0] - edge[2]).max(area.w * 0.2), (area.h - edge[1] - over - edge[3]).max(area.h * 0.2));
            Area { x: area.x + edge[0].min(area.w - w), y: area.y + (edge[1] + over).min(area.h - h), w, h }
        };

        let frame = poly(&[(at.x, at.y), (at.x + at.w, at.y), (at.x + at.w, at.y + at.h), (at.x, at.y + at.h)], true);
        let (fill, line) = (self.paint(node, None, c), self.stroke(node, None, c));
        out.draw(frame, fill, line);
        for ((axes, ..), pair) in all.iter().zip(pairs) {
            if let Some(g) = pair.numbers.and_then(|n| child(n, "majorGridlines")) {
                let line = self.stroke(g, grey(), c);
                for f in axes.v.marks().into_iter().map(|m| axes.v.at(m)) {
                    out.draw(poly(&[at.at(0.0, f, axes.across), at.at(1.0, f, axes.across)], false), None, line.clone());
                }
            }
            if let Some(g) = pair.names.and_then(|n| child(n, "majorGridlines")) {
                let line = self.stroke(g, grey(), c);
                for a in parts(axes) {
                    out.draw(poly(&[at.at(a, 0.0, axes.across), at.at(a, 1.0, axes.across)], false), None, line.clone());
                }
            }
        }
        // (areas behind columns, and those behind lines)
        let mut order: Vec<usize> = (0..groups.len()).collect();
        order.sort_by_key(|i| match groups[*i].kind {
            Kind::Area => 0,
            Kind::Bar => 1,
            _ => 2,
        });
        let blanks = node.parent().and_then(|p| val(p, "dispBlanksAs")).unwrap_or("gap");
        for g in order {
            let (axes, _, _, on_v, _) = &all[groups[g].pair];
            match groups[g].kind {
                Kind::Bar => self.bars(&groups[g], &spans[g], axes, *on_v, at, c, out),
                Kind::Area => self.areas(&groups[g], &spans[g], axes, *on_v, at, c, out),
                Kind::Bubbles => self.bubbles(&groups[g], axes, at, c, out),
                _ => self.lines(&groups[g], &spans[g], axes, at, blanks, c, out),
            }
        }
        for ((axes, names, numbers, on_v, on_a), pair) in all.iter().zip(pairs) {
            let mut axis = |n: Option<Node<'a, 'a>>, from: Point, to: Point, marks: Vec<Point>, away: Point| {
                let Some(n) = shown(n) else { return };
                let Some(line) = self.stroke(n, grey(), c) else { return };
                let mut steps = poly(&[from, to], false);
                if matches!(val(n, "majorTickMark"), Some("out" | "cross")) && marks.len() <= MARKS_MAX {
                    for m in marks {
                        steps.extend([Step::Move(m), Step::Line((m.0 + away.0 * 5.0, m.1 + away.1 * 5.0))]);
                    }
                }
                out.draw(steps, None, Some(line));
            };
            let across = axes.across;
            let away = |lies: bool, far: bool| match (lies, far) {
                (true, false) => (0.0, 1.0),
                (true, true) => (0.0, -1.0),
                (false, false) => (-1.0, 0.0),
                (false, true) => (1.0, 0.0),
            };
            axis(pair.names, at.at(0.0, *on_v, across), at.at(1.0, *on_v, across), parts(axes).into_iter().map(|a| at.at(a, *on_v, across)).collect(), away(!across, names.far));
            axis(pair.numbers, at.at(*on_a, 0.0, across), at.at(*on_a, 1.0, across), axes.v.marks().into_iter().map(|m| at.at(*on_a, axes.v.at(m), across)).collect(), away(across, numbers.far));

            let slot = if axes.x.is_some() || axes.count == 0 { 0.0 } else { axes.slot() };
            for (w, along_names) in [(numbers, false), (names, true)] {
                let size = w.size();
                for (f, t) in w.texts.iter().step_by(w.every.max(1)) {
                    let (x, y) = if along_names { at.at(*f, w.at, across) } else { at.at(w.at, *f, across) };
                    let one = w.lines == 1;
                    if along_names != across {
                        // (each name in its own room, so a long one goes on under itself)
                        let wide = if one { wide(t, size) * 1.2 + 8.0 } else { slot * at.w - size * BETWEEN };
                        let y = if w.far { y - UNDER - w.out - w.room } else { y + UNDER + w.out };
                        out.text(c.one(t, &w.run, Align::Center, Anchor::Top, one), Area { x: x - wide / 2.0, y, w: wide, h: w.room });
                    } else {
                        let high = (size * 1.2).max(if along_names { slot * at.h } else { 0.0 });
                        let (x, align) = if w.far { (x + BESIDE + w.out, Align::Left) } else { (x - BESIDE - w.out - w.room - 20.0, Align::Right) };
                        let fits = wide(t, size) <= w.room + 0.5;
                        let (x, wide) = if fits { (x, w.room + 20.0) } else { (if w.far { x } else { x + 20.0 }, w.room) };
                        out.text(c.one(t, &w.run, align, Anchor::Middle, fits), Area { x, y: y - high / 2.0, w: wide, h: high });
                    }
                }
            }
        }
        for (t, lies, far, from, high) in titles {
            let wide = area.w * 0.8;
            let mut t = t;
            let a = if lies {
                Area { x: at.x + at.w / 2.0 - wide / 2.0, y: if far { at.y - from - high } else { at.y + at.h + from }, w: wide, h: high }
            } else {
                t.paras.iter_mut().for_each(|p| p.align = if far { Align::Right } else { Align::Left });
                let y = at.y - ABOVE - high;
                if far { Area { x: at.x + at.w + edge[2] - wide, y, w: wide, h: high } } else { Area { x: at.x - edge[0], y, w: wide, h: high } }
            };
            out.text(t, a);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn bars(&mut self, g: &Group<'a>, spans: &[Vec<Option<(f64, f64)>>], axes: &Axes, base: f32, at: Area, c: &Chart<'_, 'a>, out: &mut Out) {
        let part = |name: &str, or: f64, most: f64| num(g.node, name).unwrap_or(or).clamp(-100.0, most) as f32 / 100.0;
        let (gap, over, n) = (part("gapWidth", 150.0, 500.0).max(0.0), part("overlap", 0.0, 100.0), g.series.len() as f32);
        let slot = axes.slot();
        let thick = slot / (n - (n - 1.0) * over + gap);
        let vary = g.series.len() == 1 && on(g.node, "varyColors") == Some(true);
        for (k, s) in g.series.iter().enumerate() {
            let whole = self.face(s, None, false, c);
            for (i, (from, to)) in spans[k].iter().enumerate().filter_map(|(i, v)| Some((i, (*v)?))) {
                let left = (i as f32 - if axes.between { 0.0 } else { 0.5 }) * slot + thick * (gap / 2.0 + k as f32 * (1.0 - over));
                let (a, b) = if axes.back { (1.0 - left, 1.0 - left - thick) } else { (left, left + thick) };
                let (low, high) = (if g.stack == Stack::No { base } else { axes.v.at(from) }, axes.v.at(to));
                let (p, q) = (at.at(a, low, axes.across), at.at(b, high, axes.across));
                let (fill, line) = if vary || s.points.contains_key(&i) { self.face(s, Some(i), vary, c) } else { whole.clone() };
                if low != high {
                    out.draw(poly(&[p, (q.0, p.1), q, (p.0, q.1)], true), fill, line);
                }
                let share = (g.stack == Stack::Share).then_some(to - from);
                if let Some(l) = self.label(g, s, i, s.vals[i].unwrap_or(0.0), share, c) {
                    let up = if high < low || high == low && to < from { -1.0 } else { 1.0 };
                    let along = |by: f32| if axes.across { (up * by, 0.0) } else { (0.0, -up * by) };
                    let place = if l.place.is_empty() { if g.stack == Stack::No { "outEnd" } else { "ctr" } } else { l.place.as_str() };
                    let (v, side) = match place {
                        "outEnd" => (high, along(1.0)),
                        "inEnd" => (high, along(-1.0)),
                        "inBase" => (low, along(1.0)),
                        _ => ((low + high) / 2.0, (0.0, 0.0)),
                    };
                    self.put(&l, at.at((a + b) / 2.0, v, axes.across), side, c, out);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn areas(&mut self, g: &Group<'a>, spans: &[Vec<Option<(f64, f64)>>], axes: &Axes, base: f32, at: Area, c: &Chart<'_, 'a>, out: &mut Out) {
        for (k, s) in g.series.iter().enumerate() {
            let on = |i: usize, v: f32| at.at(axes.name(i as f32), v, false);
            let ends: Vec<(f32, f32)> = spans[k].iter().map(|v| v.map_or((base, base), |(from, to)| (if g.stack == Stack::No { base } else { axes.v.at(from) }, axes.v.at(to)))).collect();
            let mut points: Vec<Point> = ends.iter().enumerate().map(|(i, e)| on(i, e.1)).collect();
            points.extend(ends.iter().enumerate().rev().map(|(i, e)| on(i, e.0)));
            let (fill, line) = self.face(s, None, false, c);
            out.draw(poly(&points, true), fill, line);
            for (i, v) in s.vals.iter().enumerate().filter_map(|(i, v)| Some((i, (*v)?))) {
                if let Some(l) = self.label(g, s, i, v, None, c) {
                    self.put(&l, on(i, (ends[i].0 + ends[i].1) / 2.0), (0.0, 0.0), c, out);
                }
            }
        }
    }

    /// Lines along names, and points along numbers.
    #[allow(clippy::too_many_arguments)]
    fn lines(&mut self, g: &Group<'a>, spans: &[Vec<Option<(f64, f64)>>], axes: &Axes, at: Area, blanks: &str, c: &Chart<'_, 'a>, out: &mut Out) {
        let place = |s: &Series<'a>, i: usize, v: f64| at.at(axes.x.as_ref().map_or_else(|| axes.name(i as f32), |x| x.at(of_x(s, i))), axes.v.at(v), false);
        // from the lowest to the highest of a name, and from the first to the last (a chart of prices)
        let count = spans.iter().map(Vec::len).max().unwrap_or(0);
        let of = |k: usize, i: usize| spans[k].get(i).copied().flatten().map(|s| s.1);
        if let (Some(n), Some(first)) = (child(g.node, "hiLowLines"), g.series.first()) {
            let line = self.stroke(n, Some(Line { color: GREY, width: 1.0, dash: vec![] }), c);
            for i in 0..count {
                let all = || (0..spans.len()).filter_map(|k| of(k, i));
                let (lo, hi) = (all().fold(f64::MAX, f64::min), all().fold(f64::MIN, f64::max));
                if lo < hi {
                    out.draw(poly(&[place(first, i, lo), place(first, i, hi)], false), None, line.clone());
                }
            }
        }
        if let (Some(n), Some(first)) = (child(g.node, "upDownBars"), g.series.first()) {
            let half = axes.slot() / (1.0 + num(n, "gapWidth").unwrap_or(150.0).clamp(0.0, 500.0) as f32 / 100.0) / 2.0 * at.w;
            for i in 0..count {
                let (Some(a), Some(b)) = (of(0, i), of(spans.len() - 1, i)) else { continue };
                let (name, color) = if b >= a { ("upBars", 0xFFFFFFFF) } else { ("downBars", 0x404040FF) };
                let Some(bar) = child(n, name) else { continue };
                let (p, q) = (place(first, i, a), place(first, i, b));
                let (fill, line) = (self.paint(bar, Some(color), c), self.stroke(bar, Some(Line { color: GREY, width: 1.0, dash: vec![] }), c));
                out.draw(poly(&[(p.0 - half, p.1), (p.0 + half, p.1), (p.0 + half, q.1), (p.0 - half, q.1)], true), fill, line);
            }
        }
        for (k, s) in g.series.iter().enumerate() {
            let mut runs: Vec<Vec<Point>> = vec![Vec::new()];
            for (i, v) in spans[k].iter().enumerate() {
                match v.map(|v| v.1).or((blanks == "zero").then_some(0.0)) {
                    Some(v) => runs.last_mut().unwrap().push(place(s, i, v)),
                    None if blanks == "span" => {}
                    None => runs.push(Vec::new()),
                }
            }
            let mut steps = Vec::new();
            for r in runs.iter().filter(|r| r.len() > 1) {
                if on(s.node, "smooth") == Some(true) {
                    steps.push(Step::Move(r[0]));
                    smooth(r, &mut steps);
                } else {
                    steps.extend(poly(r, false));
                }
            }
            out.draw(steps, None, self.ink(s, c));
            let mark = self.mark(g, s, c);
            for (i, v) in spans[k].iter().enumerate().filter_map(|(i, v)| Some((i, (*v)?.1))) {
                let p = place(s, i, v);
                if let Some(m) = &mark {
                    // (a point with colours of its own)
                    let own = s.points.get(&i).and_then(|p| child(*p, "marker")).filter(|m| child(*m, "spPr").is_some());
                    match own {
                        Some(o) => {
                            let m = Mark { fill: self.paint(o, None, c), line: self.stroke(o, None, c), ..m.clone() };
                            out.mark(&m, p);
                        }
                        None => out.mark(m, p),
                    }
                }
                if let Some(l) = self.label(g, s, i, s.vals[i].unwrap_or(v), None, c) {
                    let side = match l.place.as_str() {
                        "t" => (0.0, -1.0),
                        "b" => (0.0, 1.0),
                        "l" => (-1.0, 0.0),
                        "ctr" => (0.0, 0.0),
                        _ => (1.0, 0.0),
                    };
                    self.put(&l, p, side, c, out);
                }
            }
        }
    }

    fn bubbles(&mut self, g: &Group<'a>, axes: &Axes, at: Area, c: &Chart<'_, 'a>, out: &mut Out) {
        let most = g.series.iter().flat_map(|s| &s.sizes).flatten().copied().fold(0.0, f64::max);
        // (the largest is a quarter of the plot)
        let large = at.w.min(at.h) / 8.0 * num(g.node, "bubbleScale").unwrap_or(100.0).clamp(0.0, 300.0) as f32 / 100.0;
        let vary = g.series.len() == 1 && on(g.node, "varyColors") == Some(true);
        for s in &g.series {
            for (i, v) in s.vals.iter().enumerate().filter_map(|(i, v)| Some((i, (*v)?))) {
                let size = s.sizes.get(i).copied().flatten().unwrap_or(most);
                if size <= 0.0 || most <= 0.0 {
                    continue;
                }
                let r = large * (size / most).sqrt() as f32;
                let p = at.at(axes.x.as_ref().map_or(0.0, |x| x.at(of_x(s, i))), axes.v.at(v), false);
                let mut steps = vec![Step::Move((p.0, p.1 - r))];
                arc(p, r, 0.0, 360.0, &mut steps);
                steps.push(Step::Close);
                let (fill, line) = self.face(s, Some(i), vary, c);
                out.draw(steps, fill, line);
                if let Some(l) = self.label(g, s, i, v, None, c) {
                    self.put(&l, p, (0.0, 0.0), c, out);
                }
            }
        }
    }
}

/// How far to the right a point stands: a file without these numbers counts them.
fn of_x(s: &Series, i: usize) -> f64 {
    s.xs.get(i).copied().flatten().unwrap_or(i as f64 + 1.0)
}

/// The places between the names, or the marks of the numbers under points.
fn parts(axes: &Axes) -> Vec<f32> {
    match &axes.x {
        Some(x) => x.marks().into_iter().map(|m| x.at(m)).collect(),
        None => (0..=(1.0 / axes.slot()).round() as usize).take(MARKS_MAX + 1).map(|i| i as f32 * axes.slot()).collect(),
    }
}

/// What the numbers of an axis are divided by, and what that is called.
fn units(axis: Node) -> (f64, &'static str) {
    let Some(u) = child(axis, "dispUnits") else { return (1.0, "") };
    match val(u, "builtInUnit") {
        Some("hundreds") => (1e2, "Hundreds"),
        Some("thousands") => (1e3, "Thousands"),
        Some("tenThousands") => (1e4, "x 10000"),
        Some("hundredThousands") => (1e5, "x 100000"),
        Some("millions") => (1e6, "Millions"),
        Some("tenMillions") => (1e7, "x 10000000"),
        Some("hundredMillions") => (1e8, "x 100000000"),
        Some("billions") => (1e9, "Billions"),
        Some("trillions") => (1e12, "Trillions"),
        _ => (num(u, "custUnit").filter(|v| *v > 0.0).unwrap_or(1.0), ""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ends and steps PowerPoint itself gives these numbers.
    #[test]
    fn a_scale_ends_where_powerpoint_ends_it() {
        let auto = |lo: f64, hi: f64, room: f32| {
            let s = Scale::new(lo, hi, room, true, None);
            (s.min, s.max, s.unit)
        };
        for (lo, hi, want) in [
            (1.8, 5.0, (0.0, 6.0, 1.0)),
            (0.0, 12.3, (0.0, 14.0, 2.0)),
            (45.0, 80.0, (0.0, 90.0, 10.0)),
            (3.5, 18.4, (0.0, 20.0, 2.0)),
            (120.0, 510.0, (0.0, 600.0, 100.0)),
            (-1300.0, 2100.0, (-1500.0, 2500.0, 500.0)),
            // (close together: not from 0)
            (31.5, 35.1, (31.0, 35.5, 0.5)),
        ] {
            let got = auto(lo, hi, 13.0);
            let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
            assert!(near(got.0, want.0) && near(got.1, want.1) && near(got.2, want.2), "{lo}..{hi}: {got:?}, not {want:?}");
        }
        // (nothing, one number, and numbers that would take a step for ever)
        assert_eq!(auto(0.0, 0.0, 10.0), (0.0, 1.0, 0.1));
        assert!(auto(-5.0, -5.0, 10.0).0 < -5.0);
        // (lines and columns close together have more room under them than points)
        let s = Scale::new(70.9, 71.4, 13.0, false, None);
        assert!((s.min - 70.6).abs() < 1e-6 && (s.max - 71.5).abs() < 1e-6, "{}..{}", s.min, s.max);
        assert!(Scale::new(0.0, 1e300, 10.0, true, None).marks().len() < 20);
    }

    fn ser(i: usize, name: &str, more: &str, vals: &[&str]) -> String {
        let points = |v: &[&str]| v.iter().enumerate().filter(|(_, v)| !v.is_empty()).map(|(i, v)| format!(r#"<c:pt idx="{i}"><c:v>{v}</c:v></c:pt>"#)).collect::<String>();
        let color = ["FF0000", "00FF00", "0000FF"][i];
        format!(
            r#"<c:ser><c:idx val="{i}"/><c:order val="{i}"/><c:tx><c:strRef><c:strCache>{}</c:strCache></c:strRef></c:tx><c:spPr><a:solidFill><a:srgbClr val="{color}"/></a:solidFill><a:ln w="19050"><a:solidFill><a:srgbClr val="{color}"/></a:solidFill></a:ln></c:spPr>{more}
            <c:cat><c:strRef><c:strCache><c:ptCount val="{n}"/>{}</c:strCache></c:strRef></c:cat><c:val><c:numRef><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="{n}"/>{}</c:numCache></c:numRef></c:val></c:ser>"#,
            points(&[name]),
            points(&["Spring", "Summer", "Autumn", "Winter"][..vals.len()]),
            points(vals),
            n = vals.len()
        )
    }

    const AXES: &str = r#"<c:catAx><c:axId val="1"/><c:delete val="0"/><c:axPos val="b"/><c:crossAx val="2"/></c:catAx><c:valAx><c:axId val="2"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="l"/><c:majorGridlines/><c:crossAx val="1"/><c:crossBetween val="between"/></c:valAx>"#;

    /// The shapes of a chart of 400 by 300 at 100, 50.
    fn chart(plot: &str, more: &str) -> Vec<Shape> {
        chart_with(plot, more, r#"<c:txPr><a:p><a:pPr><a:defRPr sz="1000"/></a:pPr></a:p></c:txPr>"#)
    }

    fn chart_with(plot: &str, more: &str, text: &str) -> Vec<Shape> {
        let part = "ppt/charts/chart1.xml".to_string();
        let xml = format!(r#"<c:chartSpace xmlns:c="c" xmlns:a="a"><c:chart><c:autoTitleDeleted val="1"/><c:plotArea>{plot}</c:plotArea>{more}</c:chart>{text}</c:chartSpace>"#);
        let files = HashMap::from([(part.clone(), xml)]);
        let docs: Docs = files.iter().map(|(n, x)| (n.as_str(), Document::parse(x).unwrap())).collect();
        let mut r = Reader { docs: &docs, files: &files, pictures: Vec::new(), size: (960.0, 540.0), left: std::cell::Cell::new(WALK_MAX) };
        let d = Design { layout: None, master: None, theme: None, colors: Colors::default(), fonts: Default::default(), defaults: None, tables: None, number: 1 };
        r.chart(&part, &d, (100.0, 50.0), (400.0, 300.0)).unwrap_or_default()
    }

    fn texts(shapes: &[Shape]) -> Vec<&str> {
        shapes.iter().filter_map(|s| s.text.as_ref()).flat_map(|t| &t.paras).map(|p| p.text.as_str()).collect()
    }

    /// The boxes (left, top, right, bottom) filled in a colour.
    fn boxes(shapes: &[Shape], color: u32) -> Vec<[f32; 4]> {
        let of = |o: &Outline| {
            o.steps.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, s| match s {
                Step::Move(p) | Step::Line(p) | Step::Curve(_, _, p) => [b[0].min(p.0), b[1].min(p.1), b[2].max(p.0), b[3].max(p.1)],
                Step::Close => b,
            })
        };
        shapes.iter().flat_map(|s| &s.outlines).filter(|o| o.fill == Some(Fill::Color(color))).map(of).collect()
    }

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.6
    }

    #[test]
    fn columns_stand_beside_each_other_and_as_high_as_their_numbers() {
        let s = chart(&format!(r#"<c:barChart><c:barDir val="col"/><c:grouping val="clustered"/>{}{}<c:gapWidth val="100"/><c:axId val="1"/><c:axId val="2"/></c:barChart>{AXES}"#, ser(0, "North", "", &["2", "4", ""]), ser(1, "South", "", &["1", "-2", "3"])), "");
        let (a, b) = (boxes(&s, 0xFF0000FF), boxes(&s, 0x00FF00FF));
        assert_eq!((a.len(), b.len()), (2, 3), "a number that is missing is no column");
        let high = |b: &[f32; 4]| b[3] - b[1];
        assert!(near(high(&a[1]), high(&a[0]) * 2.0) && near(high(&b[0]) * 2.0, high(&a[0])));
        // beside each other, on the same line; one below 0 hangs from it
        assert!(near(a[0][2], b[0][0]) && near(a[0][3], b[0][3]) && near(b[1][1], a[1][3]));
        for t in ["Spring", "Summer", "Autumn", "0", "4", "-2"] {
            assert!(texts(&s).contains(&t), "{t} in {:?}", texts(&s));
        }
        // all of it in its frame
        for x in a.iter().chain(&b) {
            assert!(x[0] > 100.0 && x[1] > 50.0 && x[2] < 500.0 && x[3] < 350.0, "{x:?}");
        }
    }

    #[test]
    fn shares_are_stacked_to_a_hundred_percent() {
        let s = chart(&format!(r#"<c:barChart><c:barDir val="bar"/><c:grouping val="percentStacked"/>{}{}<c:overlap val="100"/><c:axId val="1"/><c:axId val="2"/></c:barChart>{AXES}"#, ser(0, "North", "", &["1", "30"]), ser(1, "South", "", &["3", "10"])), "");
        let (a, b) = (boxes(&s, 0xFF0000FF), boxes(&s, 0x00FF00FF));
        let long = |b: &[f32; 4]| b[2] - b[0];
        assert!(near(long(&a[0]) * 3.0, long(&b[0])) && near(long(&a[1]), long(&b[1]) * 3.0));
        assert!(near(a[0][2], b[0][0]) && near(b[0][2], b[1][2]));
        // bars go up from the first
        assert!(a[0][1] > a[1][1]);
        assert!(texts(&s).contains(&"100%"));
    }

    #[test]
    fn a_line_is_broken_where_a_number_is_missing() {
        let more = r#"<c:marker><c:symbol val="none"/></c:marker>"#;
        let s = chart(&format!(r#"<c:lineChart><c:grouping val="standard"/>{}<c:axId val="1"/><c:axId val="2"/></c:lineChart>{AXES}"#, ser(0, "North", more, &["1", "", "3", "2"])), "");
        let steps = &s.iter().flat_map(|s| &s.outlines).find(|o| o.line.as_ref().is_some_and(|l| l.color == 0xFF0000FF)).unwrap().steps;
        assert!(matches!(steps[..], [Step::Move(_), Step::Line(_)]), "{steps:?}");
    }

    #[test]
    fn a_pie_tells_the_share_of_each_part() {
        let point = |i: usize, c: &str| format!(r#"<c:dPt><c:idx val="{i}"/><c:spPr><a:solidFill><a:srgbClr val="{c}"/></a:solidFill></c:spPr></c:dPt>"#);
        let labels = r#"<c:dLbls><c:dLbl><c:idx val="2"/><c:delete val="1"/></c:dLbl><c:showVal val="0"/><c:showPercent val="1"/></c:dLbls>"#;
        let legend = r#"<c:legend><c:legendPos val="r"/></c:legend>"#;
        let s = chart(&format!(r#"<c:pieChart><c:varyColors val="1"/>{}</c:pieChart>"#, ser(0, "x", &(point(0, "112233") + &point(1, "445566") + labels), &["2", "1", "1"])), legend);
        let half = boxes(&s, 0x112233FF);
        // (the first starts at the top and goes to the right; the other box is its key in the legend)
        let (key, pie) = (half[0], half[1]);
        assert!(near((pie[3] - pie[1]) / 2.0, pie[2] - pie[0]), "{pie:?}");
        assert!(key[0] > pie[2]);
        assert_eq!(texts(&s).iter().filter(|t| t.ends_with('%')).collect::<Vec<_>>(), [&"50%", &"25%"]);
        assert!(texts(&s).contains(&"Spring") && texts(&s).contains(&"Autumn"));
    }

    /// Dates and years are kept as numbers; the axis says how they are written.
    #[test]
    fn names_are_written_as_their_axis_says() {
        let plot = |axis: &str| format!(r#"<c:barChart><c:barDir val="col"/>{}<c:axId val="1"/><c:axId val="2"/></c:barChart>{}"#, ser(0, "x", "", &["1", "2"]).replace("Spring", "46023").replace("Summer", "46400").replacen("strCache><c:ptCount", "numCache><c:ptCount", 1).replacen("</c:strCache></c:strRef></c:cat>", "</c:numCache></c:strRef></c:cat>", 1), AXES.replacen("<c:crossAx", &format!("{axis}<c:crossAx"), 1));
        let s = chart(&plot(r#"<c:numFmt formatCode="yyyy" sourceLinked="0"/>"#), "");
        assert!(texts(&s).contains(&"2026") && texts(&s).contains(&"2027"), "{:?}", texts(&s));
        let s = chart(&plot(r#"<c:numFmt formatCode="yyyy" sourceLinked="1"/>"#), "");
        assert!(texts(&s).contains(&"46023"), "{:?}", texts(&s));
    }

    #[test]
    fn a_chart_keeps_so_many_series_and_numbers() {
        let read = |plot: &str| -> Vec<Vec<usize>> {
            let xml = format!(r#"<c:plotArea xmlns:c="c">{plot}</c:plotArea>"#);
            let doc = Document::parse(&xml).unwrap();
            groups(doc.root_element(), &mut Vec::new()).unwrap().iter().map(|g| g.series.iter().map(|s| s.vals.len()).collect()).collect()
        };
        let ser = |count: usize| format!(r#"<c:ser><c:val><c:numCache><c:ptCount val="{count}"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:val></c:ser>"#);
        let chart = |sers: String| format!("<c:barChart>{sers}</c:barChart>");
        assert_eq!(read(&chart(ser(4))), [[4]], "places without a number are places too");
        assert_eq!(read(&chart(ser(2).repeat(300)))[0].len(), SERIES_MAX);
        let over = read(&chart(ser(1).repeat(5)).repeat(100));
        assert_eq!((over.len(), over.concat().len()), (GROUPS_MAX, 5 * GROUPS_MAX));
        let many = read(&chart(ser(POINTS_MAX).repeat(200)));
        assert_eq!(many.concat().iter().sum::<usize>(), NUMBERS_MAX);
    }

    /// Points whose places are texts are counted, as PowerPoint does.
    #[test]
    fn points_at_texts_stand_beside_each_other() {
        let xs = r#"<c:xVal><c:strRef><c:strCache><c:ptCount val="3"/><c:pt idx="0"><c:v>20</c:v></c:pt><c:pt idx="1"><c:v>21</c:v></c:pt><c:pt idx="2"><c:v>90</c:v></c:pt></c:strCache></c:strRef></c:xVal>"#;
        let points = ser(0, "x", r#"<c:marker><c:symbol val="square"/><c:size val="5"/></c:marker>"#, &["1", "2", "3"]).replace("c:val>", "c:yVal>").replace("<c:cat>", &format!("{xs}<c:cat>"));
        let s = chart(&format!(r#"<c:scatterChart>{points}<c:axId val="1"/><c:axId val="2"/></c:scatterChart>{AXES}"#), "");
        let b = boxes(&s, 0xFF0000FF);
        assert_eq!(b.len(), 3);
        assert!(near(b[1][0] - b[0][0], b[2][0] - b[1][0]), "{b:?}");
    }

    /// Measured from PowerPoint's own pictures: text of 10 points and lines of 3 where the file says nothing, six names of up to
    /// four words in three lines, and nine steps under letters of 20 points.
    #[test]
    fn what_is_not_said_is_as_in_powerpoint() {
        let line = ser(0, "x", r#"<c:marker><c:symbol val="none"/></c:marker>"#, &["1", "2"]);
        let bare = format!("{}{}", &line[..line.find("<c:spPr>").unwrap()], &line[line.find("</c:spPr>").unwrap() + 9..]);
        let s = chart_with(&format!(r#"<c:lineChart>{bare}<c:axId val="1"/><c:axId val="2"/></c:lineChart>{AXES}"#), "", "");
        assert!(s.iter().filter_map(|s| s.text.as_ref()).flat_map(|t| &t.paras).all(|p| near(p.size, 13.33)));
        assert!(s.iter().flat_map(|s| &s.outlines).any(|o| o.line.as_ref().is_some_and(|l| l.width == 4.0)));
        let names = ["Bicycle repair workshop", "Second hand market", "Test ride of electric bikes", "Food and drinks", "Information about the club", "Route planning"].map(str::to_string);
        assert_eq!(thinned(&names, 16.0, 87.0, None), (1, 3));
        assert_eq!(room(415.0, 26.67, false) as usize, 9);
    }

    /// What is not drawn says so (None: the box a chart had before), and numbers that make no sense do not end the program.
    #[test]
    fn a_chart_that_is_not_known_is_none() {
        assert!(chart("<c:surfaceChart/>", "").is_empty());
        assert!(chart("", "").is_empty());
        let odd = format!(r#"<c:barChart><c:barDir val="col"/>{}<c:gapWidth val="-9"/><c:axId val="1"/><c:axId val="2"/></c:barChart>{}"#, ser(0, "x", "", &["NaN", "1e308", "-1e308"]), AXES.replace("<c:scaling>", r#"<c:scaling><c:max val="1"/><c:min val="1"/>"#));
        chart(&odd, "");
    }
}
