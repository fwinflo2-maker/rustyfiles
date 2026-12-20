//! The shape and timing of the genie effect, with no Windows call in it.
//!
//! Ported from MacDock `Genie.cs` (the experiment `experiment/dock-genie`): `Durations`, `Ease`, `Pull`, `Sides`, `Render` and the
//! pose numbers of `GenieGpu.Pose`/`ScalePose` and its strip layout. The numbers are kept as they were; only the C# `Rectangle`
//! arithmetic is expressed with [`Rect`].
//!
//! `p` is the position of the effect: 0 = the window in its place, 1 = inside the dock icon. A minimize runs `p = t`; a restore
//! runs `p = 1 - t`. Everything that draws a frame (CPU or compositor) asks this module for the pose and the row spans, so the two
//! renderers cannot drift apart.
//!
//! The geometry is written in the plan, the frame in which the dock is at the bottom (see [`super::turn::Turn`]): `x` runs
//! across the funnel and `y` from the window towards the icon. A dock on another edge is the same geometry turned, so no
//! function here takes an edge; [`Flight::turn`] is what the renderers use to place what this module describes.

use super::turn::Turn;
use crate::dock::layout::Rect;

/// The width and height of the mouth the picture slides into (MacDock `IconSize`).
pub const ICON_SIZE: f64 = 54.0;
/// The widest soft edge, in pixels, where the funnel runs nearly flat (MacDock `MaxRamp`).
pub const MAX_RAMP: f64 = 6.0;
/// "scale" fades out over the last tenth of the way (MacDock `FadeFrom`).
pub const FADE_FROM: f64 = 0.90;
/// The side edges have bent into the funnel at this point of the way (MacDock `BendEnd`).
pub const BEND_END: f64 = 0.5;
/// The picture starts sliding down into the icon here (MacDock `SlideStart`).
pub const SLIDE_START: f64 = 0.15;
/// The first picture holds this long so that the stand-in is gone before anything moves (`GenieGpu.LeadMs`).
pub const LEAD_MS: u32 = 20;
/// Keyframes in a compositor animation (`GenieGpu.Samples`).
pub const SAMPLES: usize = 60;
/// Source rows per strip (`GenieGpu.StripRows`).
pub const STRIP_ROWS: i32 = 6;
/// The most strips a flight uses (`GenieGpu.MaxStrips`).
pub const MAX_STRIPS: usize = 100;
/// Frames the compositor is given to compose the stand-in before it is copied (`Genie.Compose`).
pub const COMPOSE_FRAMES: u32 = 2;
/// Frames the stand-in stays under the first picture (`GenieOverlay.HandoverFrames`).
pub const HANDOVER_FRAMES: u32 = 2;
/// Frames the last restored picture stays up while the real window paints (`GenieOverlay.SettleFrames`).
pub const SETTLE_FRAMES: u32 = 18;
/// How long those settle frames last (`GenieOverlay.SettleMs`).
pub const SETTLE_MS: u32 = 220;
/// The smallest part of a window that is worth an effect, in pixels (`GenieOverlay.Setup`).
pub const MIN_COPY: i32 = 40;
/// The restore cache's budget (MacDock `CacheBudget`).
pub const CACHE_BUDGET: u64 = 192 << 20;

/// The three looks of the effect. The dock plays the genie; MacDock's other two stay with the ported renderer and its tests.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// The funnel: the sides bend into the icon and the picture slides in.
    Genie,
    /// The whole picture shrinks towards the icon and fades over the last tenth.
    Scale,
    /// The picture shrinks a little and fades as it travels.
    Fade,
}

impl Style {
    /// Whether this style bends the sides into a funnel (the CPU and compositor paths share this test).
    pub fn is_genie(self) -> bool {
        self == Style::Genie
    }
}

/// The pace of the effect. The dock plays the normal pace; MacDock's other steps stay with the ported renderer and its tests.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speed {
    Slow,
    Normal,
    Fast,
    VeryFast,
}

impl Speed {
    /// How long a minimize takes, in milliseconds (MacDock `Durations`).
    pub fn minimize_ms(self) -> f64 {
        match self {
            Speed::Slow => 550.0,
            Speed::Fast => 280.0,
            Speed::VeryFast => 200.0,
            Speed::Normal => 380.0,
        }
    }

    /// How long a restore takes, in milliseconds; a little shorter than a minimize, as in MacDock.
    pub fn restore_ms(self) -> f64 {
        match self {
            Speed::Slow => 470.0,
            Speed::Fast => 240.0,
            Speed::VeryFast => 175.0,
            Speed::Normal => 330.0,
        }
    }
}

/// MacDock's smoothstep: 0 at 0, 1 at 1, flat at both ends.
pub fn ease(x: f64) -> f64 {
    let x = clamp01(x);
    x * x * (3.0 - 2.0 * x)
}

/// The time curve of the whole effect. macOS sucks the window in with an accelerating pull: a gentle start, fast into the icon.
/// A symmetric smoothstep would crawl at the end, so it is blended with an ease-in; f(0) = 0, f(1) = 1, f'(1) > 0.
pub fn pull(x: f64) -> f64 {
    let x = clamp01(x);
    0.35 * x * x * (3.0 - 2.0 * x) + 0.65 * x.powf(2.2)
}

fn clamp01(x: f64) -> f64 {
    x.clamp(0.0, 1.0)
}

/// One flight's fixed geometry: the on-screen part of the window and the centre of its icon, both in the plan (the frame
/// in which the dock is at the bottom; see [`Turn`]). The renderers turn the plan to reach the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flight {
    pub rest: Rect,
    pub icon: (i32, i32),
    pub turn: Turn,
}

impl Flight {
    pub fn new(rest: Rect, icon: (i32, i32), turn: Turn) -> Flight {
        Flight { rest, icon, turn }
    }

    /// The near edge of the icon's mouth in the plan: where the picture disappears (`icon.Y + IconSize / 2`).
    pub fn mouth(&self) -> f64 {
        self.icon.1 as f64 + ICON_SIZE / 2.0
    }

    /// How far the picture slides down on its way into the icon.
    pub fn travel(&self) -> f64 {
        (self.mouth() - self.rest.top as f64).max(0.0)
    }

    /// How much of the window lies below the mouth; it is shown whole at first and cut away as the picture slides.
    pub fn below(&self) -> f64 {
        (self.rest.bottom as f64 - self.mouth()).max(0.0)
    }

    pub fn width(&self) -> f64 {
        self.rest.width() as f64
    }

    pub fn height(&self) -> f64 {
        self.rest.height() as f64
    }

    pub fn icon_left(&self) -> f64 {
        self.icon.0 as f64 - ICON_SIZE / 2.0
    }

    pub fn icon_right(&self) -> f64 {
        self.icon.0 as f64 + ICON_SIZE / 2.0
    }

    pub fn icon_top(&self) -> f64 {
        self.icon.1 as f64 - ICON_SIZE / 2.0
    }

    /// The height over which the funnel's sides are computed; at least 40 px, as MacDock's `Sides` has it.
    pub fn side_span(&self) -> f64 {
        (self.icon_top() - self.rest.top as f64).max(40.0)
    }
}

/// The canvas a flight is drawn on (`GenieOverlay.StartPlaying`): the on-screen window with 8 px at each side, united with the
/// 120 x (icon to the window's top) box around the icon. The canvas is deliberately not cut to the screen: a window that reaches
/// past a screen edge keeps its real position and size, and Windows clips only what is off the monitors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Canvas {
    pub base: Rect,
    pub icon_box: Rect,
}

impl Canvas {
    pub fn of(rest: Rect, icon: (i32, i32)) -> Canvas {
        let height = (icon.1 + 88 - rest.top).max(0);
        let icon_box = Rect::from_xywh(icon.0 - 60, rest.top - 8, 120, height);
        let base = union(inflate(rest, 8, 0), icon_box);
        Canvas { base, icon_box }
    }
}

fn inflate(r: Rect, dx: i32, dy: i32) -> Rect {
    Rect::new(r.left - dx, r.top - dy, r.right + dx, r.bottom + dy)
}

fn union(a: Rect, b: Rect) -> Rect {
    Rect::new(a.left.min(b.left), a.top.min(b.top), a.right.max(b.right), a.bottom.max(b.bottom))
}

/// The effect at one position `p` (0 = window in place, 1 = inside the icon).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    /// Whether the funnel is used (otherwise `left`/`right`/`top`/`bottom` are the picture's rectangle).
    pub genie: bool,
    /// How far the sides have bent into the funnel, 0..1.
    pub bend: f64,
    /// How far the picture has slid towards the mouth, 0..1 (the squared slide).
    pub slide: f64,
    /// The slide in screen pixels.
    pub shift: f64,
    /// The screen row below which nothing of the picture is shown.
    pub clip: f64,
    /// The scale/fade time curve, 0..1.
    pub u: f64,
    /// The picture's left edge for scale/fade.
    pub left: f64,
    /// The picture's right edge for scale/fade.
    pub right: f64,
    /// The picture's top edge in screen pixels.
    pub top: f64,
    /// The picture's bottom edge in screen pixels.
    pub bottom: f64,
    /// The window's opacity, 0..255.
    pub alpha: u8,
}

impl Pose {
    /// The pose at `p` for a style and a flight (MacDock `GenieOverlay.Render` and `GenieGpu.Pose`/`ScalePose`).
    pub fn at(style: Style, p: f64, flight: &Flight) -> Pose {
        let p = clamp01(p);
        match style {
            Style::Genie => {
                let bend = ease(p / BEND_END);
                let slide = clamp01((p - SLIDE_START) / (1.0 - SLIDE_START));
                let slide = slide * slide;
                let shift = slide * flight.travel();
                let top = flight.rest.top as f64 + shift;
                let bottom = flight.rest.bottom as f64 + shift;
                // What has passed the mouth is gone; a window that reaches below it is shown whole at first.
                let clip = (flight.mouth() + flight.below() * (1.0 - slide)).min(bottom);
                Pose {
                    genie: true,
                    bend,
                    slide,
                    shift,
                    clip,
                    u: 0.0,
                    left: flight.rest.left as f64,
                    right: flight.rest.right as f64,
                    top,
                    bottom,
                    alpha: 255,
                }
            }
            Style::Scale => {
                let u = ease(pull(p));
                let cx = flight.rest.left as f64 + flight.width() / 2.0;
                let centre = cx + (flight.icon.0 as f64 - cx) * u;
                let half = flight.width() / 2.0 * (1.0 - 0.92 * u);
                let top = flight.rest.top as f64 + (flight.icon.1 as f64 - flight.rest.top as f64) * u;
                let bottom = flight.rest.bottom as f64 + (flight.icon.1 as f64 - flight.rest.bottom as f64) * u;
                let alpha = if u > FADE_FROM { (255.0 * (1.0 - u) / (1.0 - FADE_FROM)).round().clamp(0.0, 255.0) as u8 } else { 255 };
                Pose {
                    genie: false,
                    bend: 0.0,
                    slide: 0.0,
                    shift: 0.0,
                    clip: bottom,
                    u,
                    left: centre - half,
                    right: centre + half,
                    top,
                    bottom,
                    alpha,
                }
            }
            Style::Fade => {
                let u = ease(pull(p));
                let cx = flight.rest.left as f64 + flight.width() / 2.0;
                let mid = flight.rest.top as f64 + flight.height() / 2.0;
                let sc = 1.0 - 0.06 * u;
                let left = cx - flight.width() / 2.0 * sc;
                let right = cx + flight.width() / 2.0 * sc;
                let top = mid - flight.height() / 2.0 * sc;
                let bottom = mid + flight.height() / 2.0 * sc;
                Pose {
                    genie: false,
                    bend: 0.0,
                    slide: 0.0,
                    shift: 0.0,
                    clip: bottom,
                    u,
                    left,
                    right,
                    top,
                    bottom,
                    alpha: (255.0 * (1.0 - u)).round().clamp(0.0, 255.0) as u8,
                }
            }
        }
    }

    /// The funnel's two sides at plan height `y`: S-curves from the window's near corners to the icon (MacDock `Sides`).
    pub fn sides(&self, y: f64, flight: &Flight) -> (f64, f64) {
        let along = clamp01((y - flight.rest.top as f64) / flight.side_span());
        let curve = (1.0 - (std::f64::consts::PI * along).cos()) / 2.0 * self.bend;
        let left = flight.rest.left as f64 + (flight.icon_left() - flight.rest.left as f64) * curve;
        let right = flight.rest.right as f64 + (flight.icon_right() - flight.rest.right as f64) * curve;
        (left, right)
    }

    /// One plan row of the picture: which source row (or column, for a turned flight) it shows, where it starts and ends,
    /// and how soft its edges are. `None`: nothing of the picture is on this row (the renderer clears it).
    pub fn row(&self, y: f64, flight: &Flight, source_height: f64) -> Option<Row> {
        if y < self.top || y >= self.clip || self.bottom - self.top < 0.5 {
            return None;
        }
        let source = (y - self.top) / (self.bottom - self.top) * source_height;
        if self.genie {
            let (left, right) = self.sides(y, flight);
            let (left_before, right_before) = self.sides(y - 0.5, flight);
            let (left_after, right_after) = self.sides(y + 0.5, flight);
            Some(Row {
                source,
                left,
                right,
                soft_left: (left_after - left_before).abs().clamp(1.0, MAX_RAMP),
                soft_right: (right_after - right_before).abs().clamp(1.0, MAX_RAMP),
            })
        } else {
            Some(Row { source, left: self.left, right: self.right, soft_left: 1.0, soft_right: 1.0 })
        }
    }
}

/// One screen row of the picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    /// The row to sample from the copy.
    pub source: f64,
    pub left: f64,
    pub right: f64,
    /// How many pixels the left edge is spread over (a soft edge where the funnel runs nearly flat).
    pub soft_left: f64,
    /// How many pixels the right edge is spread over.
    pub soft_right: f64,
}

/// The part of the canvas a pose actually paints, after clipping to the canvas and cutting away what passed the mouth
/// (MacDock `GenieOverlay.Render`). An empty span is one clear pixel, so a reused buffer never shows the last effect's picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub top: i32,
    pub bottom: i32,
    pub left: i32,
    pub right: i32,
    pub alpha: u8,
}

impl Span {
    pub fn is_empty(&self) -> bool {
        self.bottom - self.top < 1 || self.right <= self.left || self.alpha == 0
    }
}

/// The canvas span the pose paints (MacDock `GenieOverlay.Render`, the half before the row loop).
pub fn span(pose: &Pose, flight: &Flight, base: Rect) -> Span {
    let mut min_x = pose.left;
    let mut max_x = pose.right;
    if pose.genie {
        let (left_top, right_top) = pose.sides(pose.top, flight);
        let (left_end, right_end) = pose.sides(pose.clip, flight);
        min_x = left_top.min(left_end);
        max_x = right_top.max(right_end);
    }
    let top = base.top.max(pose.top.floor() as i32);
    let bottom = base.bottom.min(pose.clip.ceil() as i32);
    let left = base.left.max((min_x - MAX_RAMP).floor() as i32);
    let right = base.right.min((max_x + MAX_RAMP).ceil() as i32);
    if bottom - top < 1 || right <= left || pose.alpha == 0 || pose.bottom - pose.top < 0.5 {
        Span { top: base.top, bottom: base.top + 1, left: base.left, right: base.left + 1, alpha: 0 }
    } else {
        Span { top, bottom, left, right, alpha: pose.alpha }
    }
}

/// How many strips a genie flight uses for a window `height` pixels tall; the scale/fade looks use one (MacDock `GenieGpu.Fly`).
pub fn strip_count(height: i32, style: Style) -> usize {
    if style.is_genie() {
        (height / STRIP_ROWS).clamp(1, MAX_STRIPS as i32) as usize
    } else {
        1
    }
}

/// The source rows strip `index` covers when `used` strips share the window's `height` (MacDock `GenieGpu.Fly`).
pub fn strip_rows(height: i32, index: usize, used: usize) -> (i32, i32) {
    let height = height as i64;
    let used = used.max(1) as i64;
    let index = index as i64;
    (((index * height) / used) as i32, (((index + 1) * height) / used) as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flight() -> Flight {
        Flight::new(Rect::new(100, 100, 500, 400), (800, 1000), Turn::None)
    }

    #[test]
    fn a_right_edge_flight_is_the_bottom_effect_turned() {
        // A window with a right-edge dock: the icon is to its right, at the middle of its height.
        let window = Rect::new(100, 100, 900, 700);
        let icon = (1900, 400);
        let turn = Turn::Quarter;
        let plan = turn.plan_rect(window);
        let at = turn.plan_point_i(icon);
        let f = Flight::new(plan, at, turn);
        // At 1 the funnel's mouth is the icon's outer edge, which for the right edge is screen x = icon.x + IconSize/2.
        let end = Pose::at(Style::Genie, 1.0, &f);
        assert_eq!((end.bend, end.slide), (1.0, 1.0));
        assert_eq!(end.sides(f.mouth(), &f), (f.icon_left(), f.icon_right()));
        assert_eq!(turn.point((0.0, f.mouth())).0, icon.0 as f64 + ICON_SIZE / 2.0);
        // The window itself does not move in the plan: the same rectangle turned back is the screen window.
        let start = Pose::at(Style::Genie, 0.0, &f);
        assert_eq!((start.top, start.bottom, start.clip), (f.rest.top as f64, f.rest.bottom as f64, f.rest.bottom as f64));
        assert_eq!(turn.rect(Rect::new(f.rest.left, f.rest.top, f.rest.right, f.rest.bottom)), window);
    }

    #[test]
    fn the_normal_pace_is_macdocks() {
        assert_eq!(Speed::Normal.minimize_ms(), 380.0);
        assert_eq!(Speed::Normal.restore_ms(), 330.0);
    }

    #[test]
    fn the_easing_curves_start_at_zero_and_end_at_one_without_jumping_back() {
        assert_eq!(ease(0.0), 0.0);
        assert_eq!(ease(1.0), 1.0);
        assert_eq!(pull(0.0), 0.0);
        assert_eq!(pull(1.0), 1.0);
        assert!(ease(-1.0) == 0.0 && ease(2.0) == 1.0, "clamped");
        let mut last = 0.0;
        for i in 0..=100 {
            let x = i as f64 / 100.0;
            let y = pull(x);
            assert!(y >= last - 1e-12, "pull is monotonic at {x}");
            last = y;
        }
    }

    #[test]
    fn the_canvas_is_the_window_and_the_icon_union_not_the_screen() {
        let c = Canvas::of(flight().rest, flight().icon);
        assert_eq!(c.icon_box, Rect::new(740, 92, 860, 1080));
        assert_eq!(c.base, Rect::new(92, 92, 860, 1080));
        // A window whose top is below the icon still gets a positive icon box.
        let c = Canvas::of(Rect::new(100, 1200, 500, 1400), (800, 1000));
        assert_eq!(c.icon_box, Rect::new(740, 1192, 860, 1192), "height 0");
    }

    #[test]
    fn at_zero_the_genie_is_the_window_and_at_one_it_is_inside_the_icon() {
        let f = flight();
        let start = Pose::at(Style::Genie, 0.0, &f);
        assert!(start.genie);
        assert_eq!((start.bend, start.slide, start.shift), (0.0, 0.0, 0.0));
        assert_eq!((start.top, start.bottom, start.clip), (100.0, 400.0, 400.0));
        assert_eq!(start.sides(100.0, &f), (100.0, 500.0), "the sides start at the window's edges");
        assert_eq!(start.alpha, 255);

        let end = Pose::at(Style::Genie, 1.0, &f);
        assert_eq!(end.bend, 1.0);
        assert_eq!(end.slide, 1.0);
        assert_eq!(end.shift, f.travel());
        assert_eq!(end.clip, f.mouth());
        assert_eq!(end.sides(f.mouth(), &f), (f.icon_left(), f.icon_right()));
        assert!(end.row(f.mouth(), &f, 300.0).is_none(), "nothing is shown past the mouth");
    }

    #[test]
    fn the_scale_look_shrinks_to_an_eighth_and_fades_at_the_end() {
        let f = flight();
        let start = Pose::at(Style::Scale, 0.0, &f);
        assert_eq!((start.left, start.right), (100.0, 500.0));
        assert_eq!((start.top, start.bottom), (100.0, 400.0));
        assert_eq!(start.alpha, 255);
        let end = Pose::at(Style::Scale, 1.0, &f);
        assert_eq!((end.left, end.right), (784.0, 816.0), "8% of the width around the icon");
        assert_eq!((end.top, end.bottom), (1000.0, 1000.0));
        assert_eq!(end.alpha, 0);
    }

    #[test]
    fn the_fade_look_shrinks_a_twentieth_and_fades_everywhere() {
        let f = flight();
        let end = Pose::at(Style::Fade, 1.0, &f);
        assert_eq!((end.left, end.right), (112.0, 488.0));
        assert_eq!((end.top, end.bottom), (109.0, 391.0));
        assert_eq!(end.alpha, 0);
        assert_eq!(Pose::at(Style::Fade, 0.0, &f).alpha, 255);
    }

    #[test]
    fn a_row_reads_the_picture_in_proportion_and_knows_its_soft_edges() {
        let f = flight();
        let pose = Pose::at(Style::Genie, 0.0, &f);
        let row = pose.row(250.0, &f, 300.0).expect("a row inside the picture");
        assert_eq!(row.source, 150.0);
        assert_eq!((row.left, row.right), (100.0, 500.0));
        assert_eq!((row.soft_left, row.soft_right), (1.0, 1.0));
        assert!(pose.row(99.0, &f, 300.0).is_none());
        assert!(pose.row(400.0, &f, 300.0).is_none());
    }

    #[test]
    fn the_span_is_cut_to_the_canvas_and_an_empty_pose_is_one_clear_pixel() {
        let f = flight();
        let base = Canvas::of(f.rest, f.icon).base;
        let start = span(&Pose::at(Style::Genie, 0.0, &f), &f, base);
        assert_eq!((start.top, start.bottom, start.left, start.right), (100, 400, 94, 506));
        assert_eq!(start.alpha, 255);
        let end = span(&Pose::at(Style::Genie, 1.0, &f), &f, base);
        assert_eq!((end.top, end.bottom), (base.top, base.top + 1));
        assert_eq!((end.left, end.right), (base.left, base.left + 1));
        assert_eq!(end.alpha, 0);
        assert!(end.is_empty());
    }

    #[test]
    fn the_strip_budget_is_macdocks_and_its_rows_share_the_height_exactly() {
        assert_eq!(strip_count(300, Style::Genie), 50);
        assert_eq!(strip_count(300, Style::Scale), 1);
        assert_eq!(strip_count(3, Style::Genie), 1);
        assert_eq!(strip_count(100_000, Style::Genie), MAX_STRIPS);
        assert_eq!(strip_rows(300, 0, 50), (0, 6));
        assert_eq!(strip_rows(300, 49, 50), (294, 300));
        assert_eq!(strip_rows(301, 1, 3), (100, 200));
    }
}
