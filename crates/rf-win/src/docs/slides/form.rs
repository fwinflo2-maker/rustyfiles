//! The outlines of PowerPoint's shapes, as lines and curves in a box of `w` by `h`. The common ones; one that is not here is drawn as
//! its box. The proportions are those of the file format (ECMA-376, "preset shape definitions").

use std::collections::HashMap;

use roxmltree::Node;

use super::super::{attr, child};
use super::{Point, Step};

pub(super) struct Path {
    pub(super) steps: Vec<Step>,
    pub(super) fill: bool,
    pub(super) line: bool,
}

pub(super) struct Form {
    pub(super) paths: Vec<Path>,
    /// It is the box itself, with corners this round.
    pub(super) plain: Option<f32>,
    pub(super) ellipse: bool,
    /// The room between the box and the text in it: left, top, right, bottom.
    pub(super) inset: [f32; 4],
}

#[derive(Default)]
struct Pen(Vec<Step>);

impl Pen {
    fn poly(points: &[Point], close: bool) -> Vec<Step> {
        let mut p = Pen::default();
        p.lines(points);
        if close {
            p.0.push(Step::Close);
        }
        p.0
    }

    /// Lines through these, from the first when nothing is drawn yet.
    fn lines(&mut self, points: &[Point]) {
        for p in points {
            let start = matches!(self.0.last(), None | Some(Step::Close));
            self.0.push(if start { Step::Move(*p) } else { Step::Line(*p) });
        }
    }

    fn at(&self) -> Point {
        self.0.iter().rev().find_map(|s| match s {
            Step::Move(p) | Step::Line(p) | Step::Curve(_, _, p) => Some(*p),
            Step::Close => None,
        }).unwrap_or_default()
    }

    /// A part of an ellipse from where the pen is, which is at `start` degrees on it (clockwise, from the right).
    fn arc(&mut self, rx: f32, ry: f32, start: f32, sweep: f32) {
        let (x, y) = self.at();
        let (s, c) = start.to_radians().sin_cos();
        let mid = (x - rx * c, y - ry * s);
        let n = (sweep.abs() / 90.0).ceil().clamp(1.0, 8.0);
        let step = (sweep / n).to_radians();
        let k = 4.0 / 3.0 * (step / 4.0).tan();
        let mut a = start.to_radians();
        for _ in 0..n as usize {
            let ((s0, c0), (s1, c1)) = (a.sin_cos(), (a + step).sin_cos());
            let on = |c: f32, s: f32| (mid.0 + rx * c, mid.1 + ry * s);
            self.0.push(Step::Curve(on(c0 - k * s0, s0 + k * c0), on(c1 + k * s1, s1 - k * c1), on(c1, s1)));
            a += step;
        }
    }
}

fn ellipse(x: f32, y: f32, rx: f32, ry: f32) -> Vec<Step> {
    let mut p = Pen::default();
    p.lines(&[(x + rx, y)]);
    p.arc(rx, ry, 0.0, 360.0);
    p.0.push(Step::Close);
    p.0
}

/// A box with corners of these sizes (top left, top right, bottom right, bottom left), round or cut off.
fn corners(w: f32, h: f32, r: [f32; 4], round: bool) -> Vec<Step> {
    let mut p = Pen::default();
    let turn = |p: &mut Pen, r: f32, from: f32, to: Point| if round && r > 0.0 { p.arc(r, r, from, 90.0) } else { p.lines(&[to]) };
    p.lines(&[(0.0, r[0])]);
    turn(&mut p, r[0], 180.0, (r[0], 0.0));
    p.lines(&[(w - r[1], 0.0)]);
    turn(&mut p, r[1], 270.0, (w, r[1]));
    p.lines(&[(w, h - r[2])]);
    turn(&mut p, r[2], 0.0, (w - r[2], h));
    p.lines(&[(r[3], h)]);
    turn(&mut p, r[3], 90.0, (0.0, h - r[3]));
    p.0.push(Step::Close);
    p.0
}

pub(super) fn mapped(steps: &[Step], f: impl Fn(Point) -> Point) -> Vec<Step> {
    steps
        .iter()
        .map(|s| match s {
            Step::Move(p) => Step::Move(f(*p)),
            Step::Line(p) => Step::Line(f(*p)),
            Step::Curve(a, b, c) => Step::Curve(f(*a), f(*b), f(*c)),
            Step::Close => Step::Close,
        })
        .collect()
}

/// An arrow to the right: how thick its shaft is, and how long its head (of the shorter side).
fn arrow(w: f32, h: f32, shaft: f32, head: f32, back: f32) -> Vec<Step> {
    let (x, y) = (w - (head * w.min(h)).min(w), h * (1.0 - shaft.min(1.0)) / 2.0);
    let notch = back * (w - x) * (1.0 - 2.0 * y / h).max(0.0);
    let mut points = vec![(0.0, y), (x, y), (x, 0.0), (w, h / 2.0), (x, h), (x, h - y), (0.0, h - y)];
    if notch > 0.0 {
        points.push((notch, h / 2.0));
    }
    Pen::poly(&points, true)
}

fn star(w: f32, h: f32, n: usize, inner: f32, grow: Point) -> Vec<Step> {
    let (rx, ry) = (w / 2.0 * grow.0, h / 2.0 * grow.1);
    let points: Vec<Point> = (0..n * 2)
        .map(|i| {
            let (s, c) = (std::f32::consts::PI * (i as f32 / n as f32 - 0.5)).sin_cos();
            let r = if i % 2 == 0 { 1.0 } else { inner };
            (w / 2.0 + rx * r * c, ry + ry * r * s)
        })
        .collect();
    Pen::poly(&points, true)
}

/// The outlines of the shape called `kind`; `adj` holds what someone dragged its yellow handles to.
pub(super) fn preset(kind: &str, adj: &HashMap<String, f32>, w: f32, h: f32) -> Form {
    let ss = w.min(h);
    let a = |name: &str, or: f32| adj.get(name).copied().unwrap_or(or) / 100_000.0;
    let angle = |name: &str, or: f32| adj.get(name).copied().unwrap_or(or) / 60_000.0;
    let (mx, my) = (w / 2.0, h / 2.0);
    let mut form = Form { paths: Vec::new(), plain: None, ellipse: false, inset: [0.0; 4] };
    let one = |steps| vec![Path { steps, fill: true, line: true }];
    let open = |steps| vec![Path { steps, fill: false, line: true }];
    let poly = |p: &[Point]| one(Pen::poly(p, true));
    let mirror = |steps: Vec<Step>| mapped(&steps, |(x, y)| (w - x, y));
    // (drawn lying down, then stood up)
    let stand = |steps: Vec<Step>| mapped(&steps, |(x, y)| (y, h - x));
    let hang = |steps: Vec<Step>| mapped(&steps, |(x, y)| (y, x));
    form.paths = match kind {
        "roundRect" | "flowChartAlternateProcess" | "flowChartTerminator" | "round2SameRect" | "round1Rect" | "round2DiagRect" => {
            let r = match kind {
                "flowChartTerminator" => 0.5,
                "round2SameRect" => a("adj1", 16667.0),
                "round2DiagRect" => a("adj1", 16667.0),
                _ => a("adj", 16667.0),
            }
            .clamp(0.0, 0.5)
                * ss;
            let at = match kind {
                "round2SameRect" => [r, r, 0.0, 0.0],
                "round1Rect" => [0.0, r, 0.0, 0.0],
                "round2DiagRect" => [r, 0.0, r, 0.0],
                _ => [r; 4],
            };
            form.plain = (at == [r; 4]).then_some(r);
            form.inset = [r * 0.29; 4];
            one(corners(w, h, at, true))
        }
        "snip1Rect" | "snip2SameRect" | "snip2DiagRect" | "octagon" => {
            let r = match kind {
                "octagon" => a("adj", 29289.0),
                "snip2DiagRect" => a("adj2", 16667.0),
                "snip2SameRect" => a("adj1", 16667.0),
                _ => a("adj", 16667.0),
            }
            .clamp(0.0, 0.5)
                * ss;
            one(corners(
                w,
                h,
                match kind {
                    "octagon" => [r; 4],
                    "snip1Rect" => [0.0, r, 0.0, 0.0],
                    "snip2SameRect" => [r, r, 0.0, 0.0],
                    _ => [0.0, r, 0.0, r],
                },
                false,
            ))
        }
        "ellipse" | "flowChartConnector" | "smileyFace" => {
            form.ellipse = true;
            form.inset = [w * 0.1464, h * 0.1464, w * 0.1464, h * 0.1464];
            one(ellipse(mx, my, mx, my))
        }
        "triangle" | "flowChartExtract" => {
            let x = w * a("adj", 50000.0);
            form.inset = [x / 2.0, my, (w - x) / 2.0, 0.0];
            poly(&[(0.0, h), (x, 0.0), (w, h)])
        }
        "flowChartMerge" => poly(&[(0.0, 0.0), (w, 0.0), (mx, h)]),
        "rtTriangle" => poly(&[(0.0, h), (0.0, 0.0), (w, h)]),
        "diamond" | "flowChartDecision" => {
            form.inset = [w / 4.0, h / 4.0, w / 4.0, h / 4.0];
            poly(&[(0.0, my), (mx, 0.0), (w, my), (mx, h)])
        }
        "parallelogram" | "flowChartInputOutput" => {
            let x = if kind == "parallelogram" { (ss * a("adj", 25000.0)).min(w) } else { w / 5.0 };
            form.inset = [x / 2.0, 0.0, x / 2.0, 0.0];
            poly(&[(0.0, h), (x, 0.0), (w, 0.0), (w - x, h)])
        }
        "trapezoid" => {
            let x = (ss * a("adj", 25000.0)).min(mx);
            poly(&[(0.0, h), (x, 0.0), (w - x, 0.0), (w, h)])
        }
        "pentagon" => {
            let p: Vec<Point> = (0..5).map(|i| (std::f32::consts::TAU * i as f32 / 5.0).sin_cos()).map(|(s, c)| (mx + mx * 1.05146 * s, h * 0.55279 - h * 0.55279 * c)).collect();
            poly(&p)
        }
        "hexagon" | "flowChartPreparation" => {
            let x = if kind == "hexagon" { (ss * a("adj", 25000.0)).min(mx) } else { w / 5.0 };
            poly(&[(0.0, my), (x, 0.0), (w - x, 0.0), (w, my), (w - x, h), (x, h)])
        }
        "plus" => {
            let r = ss * a("adj", 25000.0).min(0.5);
            poly(&[(0.0, r), (r, r), (r, 0.0), (w - r, 0.0), (w - r, r), (w, r), (w, h - r), (w - r, h - r), (w - r, h), (r, h), (r, h - r), (0.0, h - r)])
        }
        "homePlate" => {
            let x = w - (ss * a("adj", 50000.0)).min(w);
            poly(&[(0.0, 0.0), (x, 0.0), (w, my), (x, h), (0.0, h)])
        }
        "chevron" => {
            let x = (ss * a("adj", 50000.0)).min(w);
            form.inset = [x * 0.7, 0.0, x * 0.7, 0.0];
            poly(&[(0.0, 0.0), (w - x, 0.0), (w, my), (w - x, h), (0.0, h), (x, my)])
        }
        "corner" => {
            let (y, x) = (h - ss * a("adj1", 50000.0), ss * a("adj2", 50000.0));
            poly(&[(0.0, 0.0), (x, 0.0), (x, y), (w, y), (w, h), (0.0, h)])
        }
        "rightArrow" => one(arrow(w, h, a("adj1", 50000.0), a("adj2", 50000.0), 0.0)),
        "notchedRightArrow" => one(arrow(w, h, a("adj1", 50000.0), a("adj2", 50000.0), 1.0)),
        "leftArrow" => one(mirror(arrow(w, h, a("adj1", 50000.0), a("adj2", 50000.0), 0.0))),
        "upArrow" => one(stand(arrow(h, w, a("adj1", 50000.0), a("adj2", 50000.0), 0.0))),
        "downArrow" => one(hang(arrow(h, w, a("adj1", 50000.0), a("adj2", 50000.0), 0.0))),
        "leftRightArrow" | "upDownArrow" => {
            let up = kind == "upDownArrow";
            let (l, t) = if up { (h, w) } else { (w, h) };
            let (shaft, head) = (a("adj1", 50000.0), a("adj2", 50000.0));
            let (x, y) = ((ss * head).min(l / 2.0), t * (1.0 - shaft.min(1.0)) / 2.0);
            let steps = Pen::poly(&[(0.0, t / 2.0), (x, 0.0), (x, y), (l - x, y), (l - x, 0.0), (l, t / 2.0), (l - x, t), (l - x, t - y), (x, t - y), (x, t)], true);
            one(if up { hang(steps) } else { steps })
        }
        "bentUpArrow" => {
            let (thick, half, head) = (ss * a("adj1", 25000.0), ss * a("adj2", 25000.0), ss * a("adj3", 25000.0));
            let x = w - half;
            poly(&[(0.0, h - thick), (x - thick / 2.0, h - thick), (x - thick / 2.0, head), (x - half, head), (x, 0.0), (w, head), (x + thick / 2.0, head), (x + thick / 2.0, h), (0.0, h)])
        }
        "star4" => one(star(w, h, 4, a("adj", 12500.0) * 2.0, (1.0, 1.0))),
        "star5" => one(star(w, h, 5, a("adj", 19098.0) * 2.0, (1.05146, 1.10557))),
        "star6" => one(star(w, h, 6, a("adj", 28868.0) * 2.0, (1.1547, 1.0))),
        "star8" | "star10" | "star12" | "star16" | "star24" | "star32" => one(star(w, h, kind[4..].parse().unwrap_or(8), a("adj", 37500.0) * 2.0, (1.0, 1.0))),
        "heart" => {
            let (far, near) = (w * 49.0 / 48.0, w * 10.0 / 48.0);
            let top = -h / 3.0;
            one(vec![Step::Move((mx, h / 4.0)), Step::Curve((mx + near, top), (mx + far, h / 4.0), (mx, h)), Step::Curve((mx - far, h / 4.0), (mx - near, top), (mx, h / 4.0)), Step::Close])
        }
        "sun" => {
            let r = 0.5 - a("adj", 25000.0).clamp(0.125, 0.46875);
            let mut paths = one(ellipse(mx, my, w * r, h * r));
            for i in 0..8 {
                let on = |deg: f32, r: f32| {
                    let (s, c) = (deg + 45.0 * i as f32).to_radians().sin_cos();
                    (mx + w * r * c, my + h * r * s)
                };
                let base = r + 0.06;
                paths.extend(poly(&[on(0.0, 0.5), on(14.0, base), on(-14.0, base)]));
            }
            paths
        }
        "cloud" | "cloudCallout" => {
            const ARCS: [[f32; 4]; 11] = [
                [6753., 9190., -11429249., 7426832.],
                [5333., 7267., -8646143., 5396714.],
                [4365., 5945., -8748475., 5983381.],
                [4857., 6595., -7859164., 7034504.],
                [5333., 7273., -4722533., 6541615.],
                [6775., 9220., -2776035., 7816140.],
                [5785., 7867., 37501., 6842000.],
                [6752., 9215., 1347096., 6910353.],
                [7720., 10543., 3974558., 4542661.],
                [4360., 5918., -16496525., 8804134.],
                [4345., 5945., -14809710., 9151131.],
            ];
            let mut p = Pen::default();
            p.lines(&[(w * 3900.0 / 43200.0, h * 14370.0 / 43200.0)]);
            for [rx, ry, start, sweep] in ARCS {
                p.arc_by(w * rx / 43200.0, h * ry / 43200.0, start / 60_000.0, sweep / 60_000.0);
            }
            p.0.push(Step::Close);
            form.inset = [w * 0.1, h * 0.15, w * 0.15, h * 0.15];
            one(p.0)
        }
        "foldedCorner" => {
            let r = ss * a("adj", 16667.0);
            let mut paths = poly(&[(0.0, 0.0), (w, 0.0), (w, h - r), (w - r, h), (0.0, h)]);
            paths.extend(open(Pen::poly(&[(w - r, h), (w - r * 0.8, h - r * 0.8), (w, h - r)], false)));
            paths
        }
        "can" | "flowChartMagneticDisk" => {
            let r = ss * a("adj", 25000.0) / 2.0;
            let mut p = Pen::default();
            p.lines(&[(0.0, r)]);
            p.arc(mx, r, 180.0, 180.0);
            p.lines(&[(w, h - r)]);
            p.arc(mx, r, 0.0, 180.0);
            p.0.push(Step::Close);
            let mut lid = Pen::default();
            lid.lines(&[(w, r)]);
            lid.arc(mx, r, 0.0, 180.0);
            form.inset = [0.0, 2.0 * r, 0.0, 0.0];
            one(p.0).into_iter().chain(open(lid.0)).collect()
        }
        "cube" => {
            let r = ss * a("adj", 25000.0);
            let mut paths = poly(&[(0.0, r), (r, 0.0), (w, 0.0), (w, h - r), (w - r, h), (0.0, h)]);
            paths.extend(open(Pen::poly(&[(0.0, r), (w - r, r), (w - r, h)], false)));
            paths.extend(open(Pen::poly(&[(w - r, r), (w, 0.0)], false)));
            form.inset = [0.0, r, r, 0.0];
            paths
        }
        "donut" => {
            let r = ss * a("adj", 25000.0).min(0.5);
            let mut steps = ellipse(mx, my, mx, my);
            steps.extend(ellipse(mx, my, mx - r, my - r));
            one(steps)
        }
        "frame" => {
            let r = ss * a("adj1", 12500.0).min(0.5);
            let mut steps = Pen::poly(&[(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)], true);
            steps.extend(Pen::poly(&[(r, r), (r, h - r), (w - r, h - r), (w - r, r)], true));
            one(steps)
        }
        "arc" | "pie" | "chord" => {
            let (from, to) = if kind == "arc" { (angle("adj1", 16_200_000.0), angle("adj2", 0.0)) } else if kind == "pie" { (angle("adj1", 0.0), angle("adj2", 16_200_000.0)) } else { (angle("adj1", 2_700_000.0), angle("adj2", 16_200_000.0)) };
            let mut p = Pen::default();
            let (s, c) = from.to_radians().sin_cos();
            p.lines(&[(mx + mx * c, my + my * s)]);
            p.arc(mx, my, from, (to - from).rem_euclid(360.0));
            if kind == "arc" {
                open(p.0)
            } else {
                if kind == "pie" {
                    p.lines(&[(mx, my)]);
                }
                p.0.push(Step::Close);
                one(p.0)
            }
        }
        "blockArc" => {
            let (from, to, r) = (angle("adj1", 10_800_000.0), angle("adj2", 0.0), ss * a("adj3", 25000.0).min(0.5));
            let sweep = (to - from).rem_euclid(360.0);
            let on = |deg: f32, rx: f32, ry: f32| (mx + rx * deg.to_radians().cos(), my + ry * deg.to_radians().sin());
            let mut p = Pen::default();
            p.lines(&[on(from, mx, my)]);
            p.arc(mx, my, from, sweep);
            p.lines(&[on(from + sweep, mx - r, my - r)]);
            p.arc(mx - r, my - r, from + sweep, -sweep);
            p.0.push(Step::Close);
            one(p.0)
        }
        "leftBracket" | "rightBracket" | "leftBrace" | "rightBrace" => {
            let mut p = Pen::default();
            p.lines(&[(w, 0.0)]);
            if kind.ends_with("Bracket") {
                let r = (ss * a("adj", 8333.0)).min(my);
                p.arc(w, r, 270.0, -90.0);
                p.lines(&[(0.0, h - r)]);
                p.arc(w, r, 180.0, -90.0);
            } else {
                let y = h * a("adj2", 50000.0);
                let r = (ss * a("adj1", 8333.0)).min(y.min(h - y) / 2.0);
                p.arc(mx, r, 270.0, -90.0);
                p.lines(&[(mx, y - r)]);
                p.arc(mx, r, 0.0, 90.0);
                p.arc(mx, r, 270.0, 90.0);
                p.lines(&[(mx, h - r)]);
                p.arc(mx, r, 180.0, -90.0);
            }
            open(if kind.starts_with("right") { mirror(p.0) } else { p.0 })
        }
        "bracketPair" => {
            let r = ss * a("adj", 16667.0);
            let mut p = Pen::default();
            p.lines(&[(r, 0.0)]);
            p.arc(r, r, 270.0, -90.0);
            p.lines(&[(0.0, h - r)]);
            p.arc(r, r, 180.0, -90.0);
            let right = mirror(p.0.clone());
            open(p.0).into_iter().chain(open(right)).collect()
        }
        "wedgeRectCallout" | "wedgeRoundRectCallout" | "wedgeEllipseCallout" => {
            let tip = (mx + w * a("adj1", -20833.0), my + h * a("adj2", 62500.0));
            if kind == "wedgeEllipseCallout" {
                form.inset = [w * 0.1464, h * 0.1464, w * 0.1464, h * 0.1464];
                let to = ((tip.1 - my) / h).atan2((tip.0 - mx) / w).to_degrees() + 11.0;
                let mut p = Pen::default();
                p.lines(&[tip, (mx + mx * to.to_radians().cos(), my + my * to.to_radians().sin())]);
                p.arc(mx, my, to, 338.0);
                p.0.push(Step::Close);
                one(p.0)
            } else {
                let (dx, dy) = ((tip.0 - mx) / w, (tip.1 - my) / h);
                // the edge the tip is past, and the side of its middle the wedge starts on
                let part = |v: f32, side: f32| if v < 0.0 { (side / 6.0, side * 5.0 / 12.0) } else { (side * 7.0 / 12.0, side * 5.0 / 6.0) };
                let ((x0, x1), (y0, y1)) = (part(dx, w), part(dy, h));
                let mut p = vec![(0.0, 0.0)];
                if dy.abs() > dx.abs() && dy < 0.0 {
                    p.extend([(x0, 0.0), tip, (x1, 0.0)]);
                }
                p.push((w, 0.0));
                if dx.abs() >= dy.abs() && dx > 0.0 {
                    p.extend([(w, y0), tip, (w, y1)]);
                }
                p.push((w, h));
                if dy.abs() > dx.abs() && dy >= 0.0 {
                    p.extend([(x1, h), tip, (x0, h)]);
                }
                p.push((0.0, h));
                if dx.abs() >= dy.abs() && dx <= 0.0 {
                    p.extend([(0.0, y1), tip, (0.0, y0)]);
                }
                poly(&p)
            }
        }
        "flowChartDocument" => one(vec![Step::Move((0.0, 0.0)), Step::Line((w, 0.0)), Step::Line((w, h * 0.8)), Step::Curve((mx, h * 0.8), (mx, h * 1.1), (0.0, h * 0.93)), Step::Close]),
        "mathPlus" | "mathMinus" | "mathMultiply" | "mathEqual" => {
            let (dx, dy, t) = (w * 0.36745, h * 0.36745, ss * a("adj1", 23520.0) / 2.0);
            let bar = |y: f32, t: f32| poly(&[(mx - dx, y - t), (mx + dx, y - t), (mx + dx, y + t), (mx - dx, y + t)]);
            match kind {
                "mathMinus" => bar(my, h * a("adj1", 23520.0) / 2.0),
                "mathEqual" => {
                    let (t, gap) = (h * a("adj1", 23520.0) / 2.0, h * a("adj2", 11760.0) / 2.0);
                    bar(my - gap - t, t).into_iter().chain(bar(my + gap + t, t)).collect()
                }
                _ => {
                    let plus = Pen::poly(&[(-dx, -t), (-t, -t), (-t, -dy), (t, -dy), (t, -t), (dx, -t), (dx, t), (t, t), (t, dy), (-t, dy), (-t, t), (-dx, t)], true);
                    let (s, c) = if kind == "mathMultiply" { h.atan2(w).sin_cos() } else { (0.0, 1.0) };
                    one(mapped(&plus, |(x, y)| (mx + x * c - y * s, my + x * s + y * c)))
                }
            }
        }
        "line" | "straightConnector1" => open(Pen::poly(&[(0.0, 0.0), (w, h)], false)),
        "bentConnector2" => open(Pen::poly(&[(0.0, 0.0), (w, 0.0), (w, h)], false)),
        "bentConnector3" => {
            let x = w * a("adj1", 50000.0);
            open(Pen::poly(&[(0.0, 0.0), (x, 0.0), (x, h), (w, h)], false))
        }
        "bentConnector4" => {
            let (x, y) = (w * a("adj1", 50000.0), h * a("adj2", 50000.0));
            open(Pen::poly(&[(0.0, 0.0), (x, 0.0), (x, y), (w, y), (w, h)], false))
        }
        "bentConnector5" => {
            let (x, y, x2) = (w * a("adj1", 50000.0), h * a("adj2", 50000.0), w * a("adj3", 50000.0));
            open(Pen::poly(&[(0.0, 0.0), (x, 0.0), (x, y), (x2, y), (x2, h), (w, h)], false))
        }
        "curvedConnector2" => open(vec![Step::Move((0.0, 0.0)), Step::Curve((mx, 0.0), (w, my), (w, h))]),
        "curvedConnector3" | "curvedConnector4" | "curvedConnector5" => {
            let x = w * a("adj1", 50000.0);
            open(vec![Step::Move((0.0, 0.0)), Step::Curve((x / 2.0, 0.0), (x, h / 4.0), (x, my)), Step::Curve((x, h * 0.75), ((x + w) / 2.0, h), (w, h))])
        }
        _ => {
            form.plain = Some(0.0);
            one(corners(w, h, [0.0; 4], false))
        }
    };
    form
}

impl Pen {
    /// An arc of the file format: its angles are those of a circle that was then pressed into the ellipse.
    fn arc_by(&mut self, rx: f32, ry: f32, start: f32, sweep: f32) {
        let on = |deg: f32| {
            let (s, c) = deg.to_radians().sin_cos();
            // (kept in the same turn as `deg`)
            let at = (rx * s).atan2(ry * c).to_degrees();
            deg + (at - deg + 180.0).rem_euclid(360.0) - 180.0
        };
        let (a, b) = (on(start), on(start + sweep));
        self.arc(rx, ry, a, b - a);
    }
}

/// What the yellow handles of a shape say.
pub(super) fn adjusted(geom: Node) -> HashMap<String, f32> {
    let list = child(geom, "avLst");
    list.iter().flat_map(|l| l.children()).filter_map(|g| Some((attr(g, "name")?.to_string(), attr(g, "fmla")?.strip_prefix("val ")?.trim().parse().ok()?))).collect()
}

/// The values a drawn shape gives names to: numbers of its box, and what they come to together (`*/ w 1 2`).
fn guides(geom: Node, w: f32, h: f32) -> HashMap<String, f32> {
    let ss = w.min(h);
    let mut known: HashMap<String, f32> = [("l", 0.0), ("t", 0.0), ("w", w), ("h", h), ("r", w), ("b", h), ("hc", w / 2.0), ("vc", h / 2.0), ("ss", ss), ("wd2", w / 2.0), ("hd2", h / 2.0), ("cd4", 5_400_000.0), ("cd2", 10_800_000.0), ("3cd4", 16_200_000.0)].map(|(n, v)| (n.to_string(), v)).into();
    for g in ["avLst", "gdLst"].iter().filter_map(|l| child(geom, l)).flat_map(|l| l.children()) {
        let (Some(name), Some(formula)) = (attr(g, "name"), attr(g, "fmla")) else { continue };
        let mut words = formula.split_whitespace();
        let op = words.next().unwrap_or("");
        let v: Vec<f32> = words.map(|x| x.parse().ok().or_else(|| known.get(x).copied()).unwrap_or(0.0)).chain([0.0; 3]).take(3).collect();
        let turn = |a: f32| (a / 60_000.0).to_radians();
        let value = match op {
            "val" => v[0],
            "*/" => v[0] * v[1] / if v[2] == 0.0 { 1.0 } else { v[2] },
            "+-" => v[0] + v[1] - v[2],
            "+/" => (v[0] + v[1]) / if v[2] == 0.0 { 1.0 } else { v[2] },
            "?:" => if v[0] > 0.0 { v[1] } else { v[2] },
            "abs" => v[0].abs(),
            "max" => v[0].max(v[1]),
            "min" => v[0].min(v[1]),
            "pin" => v[1].max(v[0]).min(v[2]),
            "sqrt" => v[0].max(0.0).sqrt(),
            "mod" => (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt(),
            "sin" => v[0] * turn(v[1]).sin(),
            "cos" => v[0] * turn(v[1]).cos(),
            "tan" => v[0] * turn(v[1]).tan(),
            "at2" => v[1].atan2(v[0]).to_degrees() * 60_000.0,
            "cat2" => v[0] * v[2].atan2(v[1]).cos(),
            "sat2" => v[0] * v[2].atan2(v[1]).sin(),
            _ => 0.0,
        };
        known.insert(name.to_string(), value);
    }
    known
}

/// A shape someone drew. `w` and `h`: its box; `unit`: how many of the file's units are one of them.
pub(super) fn drawn(geom: Node, w: f32, h: f32, unit: f32) -> Form {
    let known = guides(geom, w * unit, h * unit);
    let number = |n: Node, name: &str| attr(n, name).and_then(|v| v.parse::<f32>().ok().or_else(|| known.get(v).copied())).unwrap_or(0.0);
    let mut paths = Vec::new();
    for path in child(geom, "pathLst").iter().flat_map(|l| l.children()).filter(|p| p.tag_name().name() == "path") {
        // (a path without a size of its own is in the units of the shape)
        let of = |name: &str, side: f32| Some(number(path, name)).filter(|v| *v > 0.0).map_or(1.0 / unit, |v| side / v);
        let (kx, ky) = (of("w", w), of("h", h));
        let mut pen = Pen::default();
        for step in path.children().filter(|s| s.is_element()) {
            let p: Vec<Point> = step.children().filter(|p| p.tag_name().name() == "pt").map(|p| (number(p, "x") * kx, number(p, "y") * ky)).collect();
            match (step.tag_name().name(), &p[..]) {
                ("moveTo", [a]) => pen.0.push(Step::Move(*a)),
                ("lnTo", [a]) => pen.lines(&[*a]),
                ("cubicBezTo", [a, b, c]) => pen.0.push(Step::Curve(*a, *b, *c)),
                ("quadBezTo", [a, b]) => {
                    let from = pen.at();
                    let third = |p: Point| (p.0 + (a.0 - p.0) * 2.0 / 3.0, p.1 + (a.1 - p.1) * 2.0 / 3.0);
                    pen.0.push(Step::Curve(third(from), third(*b), *b));
                }
                ("arcTo", _) => pen.arc_by(number(step, "wR") * kx, number(step, "hR") * ky, number(step, "stAng") / 60_000.0, number(step, "swAng") / 60_000.0),
                ("close", _) => pen.0.push(Step::Close),
                _ => {}
            }
        }
        if !matches!(pen.0.first(), Some(Step::Move(_))) {
            continue;
        }
        paths.push(Path { steps: pen.0, fill: attr(path, "fill") != Some("none"), line: !matches!(attr(path, "stroke"), Some("0" | "false")) });
    }
    Form { paths, plain: None, ellipse: false, inset: [0.0; 4] }
}
