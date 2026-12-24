//! A PowerPoint file drawn as slides (`rf_win::docs::slides`), under each other as the pages of a Word text are (see `page`): each
//! shape where it stands, its text to be selected and found.

use std::time::{Duration, Instant};

use rf_win::docs::slides::{Anchor, Fill, Gradient, Line, Outline, Picture, Shape, Slide, Slides, Source, Step, Table, Text};
use rf_win::docs::word_page::Para;

use super::page::{GAP, Marks, in_view, thick};
use super::*;

/// The paragraphs of a slide in the order they are drawn, which is the order they are numbered in.
fn paras(slide: &Slide) -> impl Iterator<Item = &Para> {
    slide.shapes.iter().flat_map(|s| s.text.iter().chain(s.table.iter().flat_map(|t| &t.rows).flat_map(|r| r.cells.iter().map(|c| &c.text)))).flat_map(|t| &t.paras)
}

/// The slide a paragraph is on, by its number.
pub(super) fn slide_of(slides: &Slides, n: usize) -> usize {
    let mut end = 0;
    slides.slides.iter().take_while(|s| { end += paras(s).count(); end <= n }).count().min(slides.slides.len().saturating_sub(1))
}

/// How far the wheel is turned before the next slide comes (a notch of a mouse is more).
const TURN_PX: f32 = 40.0;
/// Two fingers that rest this long begin a new swipe.
const SWIPE_GAP: Duration = Duration::from_millis(150);

/// The wheel, or two fingers on a touchpad, over slides shown one at a time.
#[derive(Default)]
pub(super) struct Wheel {
    turned: f32,
    /// When it last moved, and whether that swipe has turned a slide.
    last: Option<Instant>,
    done: bool,
}

impl Wheel {
    /// How many slides to go on (less than 0: back). A swipe is one slide however long it runs on: it goes on by itself after the
    /// fingers are lifted, and went through ten slides at once.
    pub(super) fn turn(&mut self, px: f32, touchpad: bool, now: Instant) -> isize {
        let new = self.last.is_none_or(|l| now.saturating_duration_since(l) > SWIPE_GAP);
        self.last = Some(now);
        if new || self.turned * px < 0.0 {
            self.turned = 0.0;
        }
        self.done &= touchpad && !new;
        if self.done {
            return 0;
        }
        self.turned += px;
        if self.turned.abs() < TURN_PX {
            return 0;
        }
        let by = if self.turned < 0.0 { 1 } else { -1 };
        self.turned = 0.0;
        self.done = touchpad;
        by
    }
}

pub(super) fn texts(slides: &Slides) -> Vec<(usize, &str)> {
    slides.slides.iter().flat_map(paras).enumerate().map(|(n, p)| (n, p.text.as_str())).collect()
}

/// Gives every paragraph a font this PC has. The one that takes the place of a missing font is mostly wider, and its text then ran out
/// of its box and over what stands under it: such a text is made smaller until it fits. `wide`: how wide a letter of a font is, in
/// parts of its size.
pub(super) fn use_fonts(slides: &mut Slides, font: impl Fn(&str) -> String, mut wide: impl FnMut(&str, char) -> f32) {
    let change = |t: &mut Text| {
        let mut other = false;
        for p in &mut t.paras {
            let wanted = if p.font.is_empty() { "Calibri".to_string() } else { p.font.clone() };
            p.font = font(&wanted);
            if p.font != wanted {
                other = true;
                // (Office's own fonts of today, which it keeps to itself: Segoe UI is this much wider)
                shrink(p, match wanted.as_str() {
                    "Aptos Display" => 0.9,
                    "Aptos" => 0.965,
                    _ => 1.0,
                });
            }
        }
        other
    };
    for shape in slides.slides.iter_mut().flat_map(|s| &mut s.shapes) {
        if let Some(t) = &mut shape.text
            && change(t)
        {
            fit(t, shape.size, &mut wide);
        }
        shape.table.iter_mut().flat_map(|t| &mut t.rows).flat_map(|r| &mut r.cells).for_each(|c| {
            change(&mut c.text);
        });
    }
}

fn shrink(p: &mut Para, by: f32) {
    for v in [&mut p.size, &mut p.line, &mut p.before, &mut p.after] {
        *v *= by;
    }
}

/// How many lines a text takes in this width.
fn lines(text: &str, room: f32, mut wide: impl FnMut(char) -> f32) -> usize {
    let mut n = 0;
    for line in text.split('\n') {
        n += 1;
        let mut x = 0.0;
        for word in line.split_inclusive(' ') {
            let w: f32 = word.trim_end().chars().map(&mut wide).sum();
            if x > 0.0 && x + w > room {
                n += 1;
                x = 0.0;
            }
            x += w + if word.ends_with(' ') { wide(' ') } else { 0.0 };
        }
    }
    n
}

fn fit(t: &mut Text, size: (f32, f32), wide: &mut impl FnMut(&str, char) -> f32) {
    let [l, top, r, b] = t.inset;
    let room = (size.0 - l - r, size.1 - top - b);
    for _ in 0..8 {
        let mut high = 0.0;
        let mut out = false;
        for p in &t.paras {
            // (bold letters are wider)
            let bold = p.looks.iter().filter(|(_, l)| l.bold).map(|(r, _)| r.len()).sum::<usize>() * 2 > p.text.len();
            let k = p.size * if bold { 1.07 } else { 1.0 };
            let n = lines(&p.text, if t.one_line { f32::MAX } else { room.0 - p.left - p.right }, |c| wide(&p.font, c) * k);
            high += p.before + p.after + p.line * n as f32;
            out |= t.one_line && p.text.split('\n').any(|l| l.chars().map(|c| wide(&p.font, c) * k).sum::<f32>() > room.0 * 1.02);
        }
        if high <= room.1 * 1.04 && !out {
            return;
        }
        t.paras.iter_mut().for_each(|p| shrink(p, 0.95));
    }
}

/// The slides each picture stands on.
pub(super) fn places(slides: &Slides) -> Vec<Vec<usize>> {
    let mut on = vec![Vec::new(); slides.pictures.len()];
    for (i, s) in slides.slides.iter().enumerate() {
        let back = if let Some(Fill::Picture(p)) = s.back { Some(p) } else { None };
        for p in s.shapes.iter().filter_map(|s| s.picture).chain(back) {
            on[p].push(i);
        }
    }
    on
}

/// Which of these pictures to read next: one of the slide in view, or of the nearest to it.
pub(super) fn nearest(left: &[usize], on: &[Vec<usize>], slide: usize) -> Option<usize> {
    left.iter().enumerate().min_by_key(|(_, p)| on[**p].iter().map(|s| s.abs_diff(slide)).min().unwrap_or(usize::MAX)).map(|(i, _)| i)
}

fn channels(c: u32) -> [f32; 4] {
    c.to_be_bytes().map(|v| v as f32)
}

fn gradient(g: &Gradient, (w, h): (f32, f32)) -> image::RgbaImage {
    // (it is soft: a few hundred pixels are enough, whatever its size)
    let k = (384.0 / w.max(h).max(1.0)).min(1.0);
    let (tw, th) = ((w * k).ceil().max(1.0) as u32, (h * k).ceil().max(1.0) as u32);
    let color = |t: f32| {
        let after = g.stops.iter().position(|s| s.0 >= t).unwrap_or(g.stops.len());
        let (Some(a), Some(b)) = (g.stops.get(after.saturating_sub(1)), g.stops.get(after).or(g.stops.last())) else { return [0.0; 4] };
        let part = if b.0 > a.0 { ((t - a.0) / (b.0 - a.0)).clamp(0.0, 1.0) } else { 0.0 };
        let (a, b) = (channels(a.1), channels(b.1));
        [0, 1, 2, 3].map(|i| a[i] + (b[i] - a[i]) * part)
    };
    image::RgbaImage::from_fn(tw, th, |x, y| {
        let (x, y) = ((x as f32 + 0.5) / tw as f32, (y as f32 + 0.5) / th as f32);
        let t = match g.angle {
            Some(a) => {
                let (s, c) = a.to_radians().sin_cos();
                // the way through the box, from the corner it starts in to the one it ends in
                let long = (w * s).abs() + (h * c).abs();
                0.5 + ((x - 0.5) * w * s - (y - 0.5) * h * c) / long.max(1.0)
            }
            // from the point to the corner furthest from it
            None => {
                let far = |v: f32| v.max(1.0 - v);
                ((x - g.from.0) / far(g.from.0)).hypot((y - g.from.1) / far(g.from.1)) / std::f32::consts::SQRT_2
            }
        };
        image::Rgba(color(t.clamp(0.0, 1.0)).map(|v| v.round() as u8))
    })
}

/// Turned clockwise about its middle, in the room that takes.
fn turned(img: image::RgbaImage, deg: f32) -> image::RgbaImage {
    use image::imageops::{rotate90, rotate180, rotate270};
    let near = |v: f32| (deg.rem_euclid(360.0) - v).abs() < 0.1;
    if near(0.0) || near(360.0) {
        return img;
    }
    for (v, f) in [(90.0, rotate90 as fn(&image::RgbaImage) -> image::RgbaImage), (180.0, rotate180), (270.0, rotate270)] {
        if near(v) {
            return f(&img);
        }
    }
    let (w, h) = (img.width() as f32, img.height() as f32);
    let (s, c) = deg.to_radians().sin_cos();
    let (tw, th) = (w * c.abs() + h * s.abs(), w * s.abs() + h * c.abs());
    image::RgbaImage::from_fn(tw.ceil() as u32, th.ceil() as u32, |x, y| {
        let (x, y) = (x as f32 + 0.5 - tw / 2.0, y as f32 + 0.5 - th / 2.0);
        // (the four pixels round where this one comes from)
        let (x, y) = (x * c + y * s + w / 2.0 - 0.5, y * c - x * s + h / 2.0 - 0.5);
        let (x0, y0) = (x.floor(), y.floor());
        let mut sum = [0.0f32; 4];
        for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
            let (px, py) = (x0 + dx, y0 + dy);
            if px < 0.0 || py < 0.0 || px >= w || py >= h {
                continue;
            }
            let part = (1.0 - (x - px).abs()) * (1.0 - (y - py).abs());
            let p = img.get_pixel(px as u32, py as u32).0;
            let seen = part * p[3] as f32;
            for i in 0..3 {
                sum[i] += p[i] as f32 * seen;
            }
            sum[3] += seen;
        }
        let a = sum[3];
        image::Rgba(if a > 0.0 { [(sum[0] / a) as u8, (sum[1] / a) as u8, (sum[2] / a) as u8, a.round() as u8] } else { [0; 4] })
    })
}

/// A picture as it stands on its slides, `scale` times that size (never larger than it is).
pub(super) fn picture(file: &Path, pic: &Picture, scale: f32) -> Option<Arc<RenderImage>> {
    let img = match &pic.source {
        Source::Part(part) => decode(&rf_win::docs::part(file, part)?, pic.size, pic.crop, scale)?,
        Source::Gradient(g) => gradient(g, pic.size),
        Source::None => return None,
    };
    let mut img = finish(img, pic);
    crate::icon_theme::to_bgra(img.as_mut());
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(img)])))
}

fn finish(mut img: image::RgbaImage, pic: &Picture) -> image::RgbaImage {
    if let Some((dark, light)) = pic.duotone {
        let (dark, light) = (channels(dark), channels(light));
        for p in img.pixels_mut() {
            let l = (p.0[0] as f32 * 0.2126 + p.0[1] as f32 * 0.7152 + p.0[2] as f32 * 0.0722) / 255.0;
            for i in 0..3 {
                p.0[i] = (dark[i] + (light[i] - dark[i]) * l) as u8;
            }
        }
    }
    if pic.ellipse || pic.alpha < 255 {
        let (rx, ry) = (img.width() as f32 / 2.0, img.height() as f32 / 2.0);
        for (x, y, p) in img.enumerate_pixels_mut() {
            let edge = (1.0 - ((x as f32 + 0.5 - rx) / rx).hypot((y as f32 + 0.5 - ry) / ry)) * rx.min(ry) + 0.5;
            let seen = if pic.ellipse { edge.clamp(0.0, 1.0) } else { 1.0 };
            p.0[3] = (p.0[3] as f32 * seen * pic.alpha as f32 / 255.0) as u8;
        }
    }
    if pic.flip.0 {
        image::imageops::flip_horizontal_in_place(&mut img);
    }
    if pic.flip.1 {
        image::imageops::flip_vertical_in_place(&mut img);
    }
    turned(img, pic.turn)
}

fn background(fill: &Fill) -> Option<Background> {
    match fill {
        Fill::Color(c) => Some(rgba(*c).into()),
        Fill::Gradient(angle, a, b) => Some(linear_gradient(*angle, linear_color_stop(rgba(*a), 0.0), linear_color_stop(rgba(*b), 1.0))),
        Fill::Picture(_) => None,
    }
}

fn path(steps: &[Step], mut b: PathBuilder, from: Point<Pixels>, k: f32) -> Option<gpui::Path> {
    let on = |p: &(f32, f32)| point(from.x + px(p.0 * k), from.y + px(p.1 * k));
    for s in steps {
        match s {
            Step::Move(p) => b.move_to(on(p)),
            Step::Line(p) => b.line_to(on(p)),
            Step::Curve(c, d, p) => b.cubic_bezier_to(on(p), on(c), on(d)),
            Step::Close => b.close(),
        }
    }
    b.build().ok()
}

fn outlines(list: Vec<Outline>, k: f32) -> impl IntoElement {
    canvas(|_, _, _| (), move |bounds, _, window, _| {
        for o in &list {
            if let Some((b, p)) = o.fill.as_ref().and_then(background).and_then(|b| Some((b, path(&o.steps, PathBuilder::fill(), bounds.origin, k)?))) {
                window.paint_path(p, b);
            }
            if let Some(l) = &o.line {
                let dash: Vec<Pixels> = l.dash.iter().map(|v| px(v * k)).collect();
                let b = PathBuilder::stroke(px(thick(l.width, k)));
                if let Some(p) = path(&o.steps, if dash.is_empty() { b } else { b.dash_array(&dash) }, bounds.origin, k) {
                    window.paint_path(p, rgba(l.color));
                }
            }
        }
    })
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

fn placed(at: (f32, f32), size: (f32, f32), k: f32) -> Div {
    div().absolute().left(px(at.0 * k)).top(px(at.1 * k)).w(px(size.0 * k)).h(px(size.1 * k))
}

/// A box with straight or round corners: sharper as a box than as a path. None when it is not one.
fn as_box(shape: &Shape, k: f32) -> Option<Div> {
    let [o] = &shape.outlines[..] else { return None };
    let round = o.plain?;
    let (line, (x, y), (w, h)) = (o.line.as_ref(), shape.at, shape.size);
    if line.is_some_and(|l| !l.dash.is_empty()) {
        return None;
    }
    // (half of the line lies outside the box)
    let out = line.map_or(0.0, |Line { width, .. }| thick(*width, k) / k);
    let d = placed((x - out / 2.0, y - out / 2.0), (w + out, h + out), k).rounded(px((round + if round > 0.0 { out / 2.0 } else { 0.0 }) * k));
    let d = if let Some(l) = line { d.border(px(out * k)).border_color(rgba(l.color)) } else { d };
    Some(if let Some(b) = o.fill.as_ref().and_then(background) { d.bg(b) } else { d })
}

impl OfficeView {
    /// The slides, when they are shown one at a time.
    pub(super) fn one_slide(&self) -> Option<&Slides> {
        match &self.paper {
            Some(Paper::Slides(s)) if self.one => Some(s),
            _ => None,
        }
    }

    /// From slides under each other to one at a time and back, at the same slide.
    pub(super) fn turn_one(&mut self, cx: &mut Context<Self>) {
        let Some(Paper::Slides(s)) = &self.paper else { return };
        let (at, high) = (self.slide_in_view(s), s.size.1);
        self.one = !self.one;
        self.slide = at;
        let y = if self.one { 0.0 } else { at as f32 * (high * self.paper_scale(self.zoom).unwrap_or(1.0) + GAP) };
        self.scroll.set_offset(point(px(0.), px(-y)));
        cx.notify();
    }

    /// To another slide of those shown one at a time; past the first and the last there is none.
    pub(super) fn to_slide(&mut self, slide: isize, cx: &mut Context<Self>) {
        let Some(s) = self.one_slide() else { return };
        let to = slide.clamp(0, s.slides.len() as isize - 1).max(0) as usize;
        if to != self.slide {
            self.slide = to;
            self.scroll.set_offset(point(px(0.), px(0.)));
            cx.notify();
        }
    }

    pub(super) fn step_slide(&mut self, by: isize, cx: &mut Context<Self>) {
        self.to_slide(self.slide as isize + by, cx);
    }

    /// The wheel over a slide that is seen whole goes to the next one; false: it scrolls, as over anything larger than the view.
    pub(super) fn wheel_slide(&mut self, px: f32, touchpad: bool, cx: &mut Context<Self>) -> bool {
        if self.one_slide().is_none() || f32::from(self.scroll.max_offset().y) > 1.0 {
            return false;
        }
        let by = self.wheel.turn(px, touchpad, Instant::now());
        self.step_slide(by, cx);
        true
    }

    /// The buttons under a slide shown alone, and which one it is.
    pub(super) fn slide_bar(&self, slides: &Slides, cx: &mut Context<Self>) -> Div {
        let (at, n) = (self.slide, slides.slides.len());
        h_flex()
            .flex_none()
            .w_full()
            .pt_1()
            .gap_1()
            .items_center()
            .justify_center()
            .text_size(px(self.base))
            .text_color(self.p.text_secondary)
            .child(self.tool("office-slide-prev", L::ChevronLeft, at > 0, cx, |v, cx| v.step_slide(-1, cx)))
            .child(div().flex_none().min_w(px(56.)).text_center().whitespace_nowrap().child(format!("{} / {n}", at + 1)))
            .child(self.tool("office-slide-next", L::ChevronRight, at + 1 < n, cx, |v, cx| v.step_slide(1, cx)))
    }

    /// The slide at the top of the view.
    pub(super) fn slide_in_view(&self, slides: &Slides) -> usize {
        if self.one {
            return self.slide.min(slides.slides.len().saturating_sub(1));
        }
        let high = slides.size.1 * self.paper_scale(self.zoom).unwrap_or(1.0) + GAP;
        ((-f32::from(self.scroll.offset().y) / high).max(0.0).round() as usize).min(slides.slides.len().saturating_sub(1))
    }

    pub(super) fn slide_sheets(&self, slides: &Slides, k: f32, marks: &Marks) -> Vec<Div> {
        let (w, h) = (slides.size.0 * k, slides.size.1 * k);
        let shown = in_view(slides.slides.iter().map(|_| h), -f32::from(self.scroll.offset().y), f32::from(self.scroll.bounds().size.height));
        // (the slide of the current match is drawn wherever it is: the match brings itself into view)
        let hit = self.hits.get(self.at).map(|h| h.piece);
        let mut n = 0;
        let mut sheets = Vec::with_capacity(slides.slides.len());
        for (i, slide) in slides.slides.iter().enumerate() {
            let first = n;
            n += paras(slide).count();
            if self.one && i != self.slide {
                continue;
            }
            let sheet = div().relative().flex_none().overflow_hidden().w(px(w)).h(px(h)).bg(rgb(0xFFFFFF)).shadow_md();
            if !self.one && !shown.contains(&i) && !hit.is_some_and(|h| (first..n).contains(&h)) {
                sheets.push(sheet);
                continue;
            }
            let mut sheet = match &slide.back {
                Some(Fill::Picture(p)) => sheet.child(self.slide_picture(*p, (0.0, 0.0), slides.size, k)),
                Some(f) => sheet.when_some(background(f), |d, b| d.bg(b)),
                None => sheet,
            };
            let mut at = first;
            for shape in &slide.shapes {
                if let Some(p) = shape.picture {
                    sheet = sheet.child(self.slide_picture(p, shape.at, shape.size, k));
                }
                if let Some(b) = as_box(shape, k) {
                    sheet = sheet.child(b);
                } else if !shape.outlines.is_empty() {
                    sheet = sheet.child(outlines(shape.outlines.clone(), k));
                }
                if let Some(t) = &shape.text {
                    sheet = sheet.child(self.slide_text(t, k, &mut at, marks, placed(shape.at, shape.size, k)));
                }
                if let Some(t) = &shape.table {
                    sheet = sheet.child(self.slide_table(t, k, &mut at, marks).absolute().left(px(shape.at.0 * k)).top(px(shape.at.1 * k)));
                }
            }
            sheets.push(sheet);
        }
        sheets
    }

    fn slide_picture(&self, i: usize, at: (f32, f32), size: (f32, f32), k: f32) -> Div {
        let room = placed(at, size, k);
        match self.pictures.get(&i) {
            Some(Some(image)) => room.child(img(image.clone()).size_full().object_fit(ObjectFit::Fill)),
            // (not read yet)
            None => room,
            // something that is not drawn here: a chart, a drawing of Windows' own
            Some(None) => {
                let ink = rgb(0x808080);
                room.bg(rgba(0x80808018)).border_1().border_color(rgba(0x80808060)).flex().items_center().justify_center().child(Icon::new(L::Image).text_color(ink))
            }
        }
    }

    fn slide_text(&self, t: &Text, k: f32, n: &mut usize, marks: &Marks, room: Div) -> Div {
        let [l, top, r, b] = t.inset.map(|v| px(v * k));
        let mut col = room.flex().flex_col().pl(l).pt(top).pr(r).pb(b).when(t.one_line, |d| d.whitespace_nowrap());
        col = match t.anchor {
            Anchor::Top => col,
            Anchor::Middle => col.justify_center(),
            Anchor::Bottom => col.justify_end(),
        };
        for p in &t.paras {
            // (a text longer than its box runs on under it, as in PowerPoint; it does not press its lines together)
            col = col.child(self.paper_para(p, k, *n, marks).flex_none());
            *n += 1;
        }
        col
    }

    fn slide_table(&self, t: &Table, k: f32, n: &mut usize, marks: &Marks) -> Div {
        let mut grid = v_flex();
        for row in &t.rows {
            let mut cells = h_flex().items_stretch().min_h(px(row.height * k));
            let mut at = 0;
            for c in &row.cells {
                let width: f32 = t.widths.iter().skip(at).take(c.span).sum();
                at += c.span;
                let edge = |side: usize| c.lines[side].map(|(color, w)| (thick(w, k), div().absolute().bg(rgba(color))));
                let cell = div()
                    .relative()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .w(px(width * k))
                    .when_some(c.fill, |d, f| d.bg(rgba(f)))
                    .child(self.slide_text(&c.text, k, n, marks, div().flex_1()))
                    .children(edge(0).map(|(w, d)| d.top_0().bottom_0().left(px(-w / 2.0)).w(px(w))))
                    .children(edge(1).map(|(w, d)| d.left_0().right_0().top(px(-w / 2.0)).h(px(w))))
                    .children(edge(2).map(|(w, d)| d.top_0().bottom_0().right(px(-w / 2.0)).w(px(w))))
                    .children(edge(3).map(|(w, d)| d.left_0().right_0().bottom(px(-w / 2.0)).h(px(w))));
                cells = cells.child(cell);
            }
            grid = grid.child(cells);
        }
        grid
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{Wheel, finish, gradient, nearest, places, slide_of, texts, turned, use_fonts};
    use rf_win::docs::slides::{Cell, Fill, Gradient, Picture, Row, Shape, Slide, Slides, Source, Table, Text};
    use rf_win::docs::word_page::Para;

    fn text(t: &str) -> Text {
        Text { paras: vec![Para { text: t.into(), ..Para::default() }], ..Text::default() }
    }

    fn pic() -> Picture {
        Picture { source: Source::None, size: (4.0, 2.0), crop: [0; 4], turn: 0.0, flip: (false, false), duotone: None, alpha: 255, ellipse: false }
    }

    #[test]
    fn the_texts_are_numbered_as_they_are_drawn() {
        let table = Table { widths: vec![], rows: vec![Row { height: 1.0, cells: vec![Cell { text: text("b"), ..Cell::default() }, Cell { text: text("c"), ..Cell::default() }] }] };
        let one = Slide { back: None, shapes: vec![Shape { text: Some(text("a")), ..Shape::default() }, Shape { table: Some(table), ..Shape::default() }] };
        let two = Slide { back: None, shapes: vec![Shape::default(), Shape { text: Some(text("d")), ..Shape::default() }] };
        let s = Slides { size: (1.0, 1.0), slides: vec![one, two], pictures: vec![] };
        assert_eq!(texts(&s), [(0, "a"), (1, "b"), (2, "c"), (3, "d")]);
        assert_eq!([0, 2, 3, 99].map(|n| slide_of(&s, n)), [0, 0, 1, 1]);
    }

    #[test]
    fn a_text_in_another_font_is_made_to_fit() {
        let title = |font: &str, high: f32| {
            let p = Para { text: "eight letters wide".into(), font: font.into(), size: 10.0, line: 12.0, ..Para::default() };
            let shape = Shape { size: (100.0, high), text: Some(Text { paras: vec![p], ..Text::default() }), ..Shape::default() };
            let mut s = Slides { size: (1.0, 1.0), slides: vec![Slide { back: None, shapes: vec![shape] }], pictures: vec![] };
            use_fonts(&mut s, |f| if f == "Here" { f.into() } else { "Other".into() }, |_, _| 0.6);
            s.slides[0].shapes[0].text.as_ref().unwrap().paras[0].size
        };
        // 18 letters of 6 pixels are more than the 100 there are: two lines, unless they are smaller
        assert_eq!(title("Here", 12.0), 10.0);
        assert_eq!(title("Gone", 24.0), 10.0);
        assert!((9.0..9.3).contains(&title("Gone", 12.0)), "{}", title("Gone", 12.0));
        assert_eq!(super::lines("one two\nthree", 40.0, |_| 10.0), 3);
    }

    /// In a presentation of 200 MB the pictures of the last slides came minutes after someone scrolled there.
    #[test]
    fn a_notch_or_a_swipe_is_one_slide() {
        let (t, ms) = (Instant::now(), Duration::from_millis);
        let mut w = Wheel::default();
        assert_eq!([0, 30, 60].map(|m| w.turn(-60.0, false, t + ms(m))), [1, 1, 1], "each notch of a mouse");
        assert_eq!(w.turn(60.0, false, t + ms(90)), -1);
        let mut w = Wheel::default();
        assert_eq!([0, 10, 20, 30, 900].map(|m| w.turn(-30.0, true, t + ms(m))), [0, 1, 0, 0, 0], "a swipe that runs on");
        assert_eq!(w.turn(-30.0, true, t + ms(910)), 1, "the next swipe");
    }

    #[test]
    fn the_pictures_in_view_are_read_first() {
        let on = |p: usize| Shape { picture: Some(p), ..Shape::default() };
        let slide = |shapes| Slide { back: Some(Fill::Picture(3)), shapes };
        let s = Slides { size: (1.0, 1.0), slides: vec![slide(vec![on(0)]), slide(vec![on(1)]), slide(vec![on(2), on(0)])], pictures: vec![pic(); 4] };
        let on = places(&s);
        assert_eq!(on, [vec![0, 2], vec![1], vec![2], vec![0, 1, 2]]);
        assert_eq!(nearest(&[1, 2], &on, 2), Some(1));
        assert_eq!(nearest(&[1, 2], &on, 0), Some(0));
        assert_eq!(nearest(&[], &on, 0), None);
    }

    #[test]
    fn a_picture_is_turned_and_coloured() {
        let mut img = image::RgbaImage::from_pixel(4, 2, image::Rgba([255, 255, 255, 255]));
        img.put_pixel(0, 0, image::Rgba([0, 0, 0, 255]));
        // clockwise: what was at the top left goes to the top right
        let on_side = finish(img.clone(), &Picture { turn: 90.0, duotone: Some((0xFF0000FF, 0x0000FFFF)), ..pic() });
        assert_eq!((on_side.dimensions(), on_side.get_pixel(1, 0).0, on_side.get_pixel(0, 3).0), ((2, 4), [255, 0, 0, 255], [0, 0, 255, 255]));
        let flipped = finish(img, &Picture { flip: (true, false), ..pic() });
        assert_eq!(flipped.get_pixel(3, 0).0, [0, 0, 0, 255]);
        let big = image::RgbaImage::from_pixel(40, 40, image::Rgba([9, 9, 9, 255]));
        let round = finish(big.clone(), &Picture { ellipse: true, ..pic() });
        assert_eq!((round.get_pixel(0, 0).0[3], round.get_pixel(20, 20).0[3]), (0, 255));
        let leaning = turned(big, 45.0);
        assert_eq!((leaning.width(), leaning.get_pixel(0, 0).0[3], leaning.get_pixel(28, 28).0), (57, 0, [9, 9, 9, 255]));
    }

    #[test]
    fn a_gradient_has_all_its_colours() {
        let g = Gradient { angle: Some(90.0), from: (0.0, 0.0), stops: vec![(0.0, 0x000000FF), (0.5, 0xFF0000FF), (1.0, 0x000000FF)] };
        let img = gradient(&g, (100.0, 10.0));
        let red = |x: u32| img.get_pixel(x, 5).0[0];
        assert!(red(0) < 6 && red(50) > 250 && red(99) < 6 && red(25).abs_diff(128) < 6);
        let img = gradient(&Gradient { angle: None, from: (0.5, 0.5), ..g }, (100.0, 100.0));
        assert!(img.get_pixel(50, 50).0[0] < 10 && img.get_pixel(0, 0).0[0] < 10 && img.get_pixel(85, 50).0[0] > 200);
    }
}
