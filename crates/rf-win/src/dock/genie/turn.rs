//! The turn between the genie's own frame and the screen.
//!
//! The motion (`motion.rs`) is MacDock's, written for a dock at the bottom: the icon below the window, the funnel narrowing
//! downward, the picture sliding down into it. A dock on another edge is that same motion turned, not a second animation, so
//! the geometry and both renderers stay one piece of code and this module is the only place that knows which edge is which.
//!
//! The motion works in the **plan**: a frame in which the dock is always at the bottom, the plan's x across the funnel and
//! its y running from the window towards the icon. Every turn is a rotation about the screen origin (no mirroring), so a
//! rectangle stays a rectangle and the screen copy can be read down its columns instead of across its rows.

use crate::dock::layout::{DockEdge, Rect};

/// How the plan is turned to reach the screen. Bottom is not turned; Right is a quarter turn counterclockwise (the plan's
/// downward becomes screen right); Top is half; Left is three quarters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    None,
    Quarter,
    Half,
    ThreeQuarters,
}

impl Turn {
    /// The turn that puts the dock on the plan's bottom. Top and Left have no [`DockEdge`] yet; when the dock gains them
    /// they are `Half` and `ThreeQuarters`, and the compiler points here.
    pub fn of(edge: DockEdge) -> Turn {
        match edge {
            DockEdge::Bottom => Turn::None,
            DockEdge::Right => Turn::Quarter,
        }
    }

    /// Whether the plan's axes are the screen's swapped (the screen copy is read down its columns).
    pub fn swaps(self) -> bool {
        matches!(self, Turn::Quarter | Turn::ThreeQuarters)
    }

    /// A plan point (`x` across the funnel, `y` towards the icon) in screen pixels.
    pub fn point(self, (x, y): (f64, f64)) -> (f64, f64) {
        match self {
            Turn::None => (x, y),
            Turn::Quarter => (y, -x),
            Turn::Half => (-x, -y),
            Turn::ThreeQuarters => (-y, x),
        }
    }

    /// A plan pixel in the screen's (the plan's pixel centres sit at `n + 0.5`, as the screen's do).
    pub fn pixel(self, (x, y): (i32, i32)) -> (i32, i32) {
        match self {
            Turn::None => (x, y),
            Turn::Quarter => (y, -x - 1),
            Turn::Half => (-x - 1, -y - 1),
            Turn::ThreeQuarters => (-y - 1, x),
        }
    }

    /// A screen point in the plan.
    pub fn plan_point(self, (x, y): (f64, f64)) -> (f64, f64) {
        match self {
            Turn::None => (x, y),
            Turn::Quarter => (-y, x),
            Turn::Half => (-x, -y),
            Turn::ThreeQuarters => (y, -x),
        }
    }

    /// A screen pixel in the plan's (the integer form of [`Turn::plan_point`]).
    pub fn plan_point_i(self, (x, y): (i32, i32)) -> (i32, i32) {
        match self {
            Turn::None => (x, y),
            Turn::Quarter => (-y, x),
            Turn::Half => (-x, -y),
            Turn::ThreeQuarters => (y, -x),
        }
    }

    /// A screen rectangle in the plan's.
    pub fn plan_rect(self, r: Rect) -> Rect {
        rect_of(r, |x, y| self.plan_point((x, y)))
    }

    /// A plan rectangle in the screen's.
    pub fn rect(self, r: Rect) -> Rect {
        rect_of(r, |x, y| self.point((x, y)))
    }

    /// One step along the plan's cross axis, in screen pixels.
    pub fn cross_step(self) -> (i32, i32) {
        match self {
            Turn::None => (1, 0),
            Turn::Quarter => (0, -1),
            Turn::Half => (-1, 0),
            Turn::ThreeQuarters => (0, 1),
        }
    }

    /// Where a plan picture pixel is in the screen copy, whose size is `copy`. The plan's picture is the copy turned; the
    /// renderers read the copy without turning its pixels.
    pub fn copy_point(self, cross: f64, along: f64, copy: (i32, i32)) -> (f64, f64) {
        let (w, h) = (copy.0 as f64, copy.1 as f64);
        match self {
            Turn::None => (cross, along),
            Turn::Quarter => (along, h - cross),
            Turn::Half => (w - cross, h - along),
            Turn::ThreeQuarters => (w - along, cross),
        }
    }

    /// How far the screen copy's read point moves per plan cross step: the same quarter turn, as a vector.
    pub fn copy_step(self) -> (f64, f64) {
        let (x, y) = self.cross_step();
        (x as f64, y as f64)
    }

    /// The surface brush matrix that reads the screen copy for a strip whose plan rows start at `top`, as
    /// `[M11, M12, M21, M22, M31, M32]` (the row-vector layout of `Matrix3x2`).
    pub fn brush(self, top: f32, copy: (i32, i32)) -> [f32; 6] {
        let (w, h) = (copy.0 as f32, copy.1 as f32);
        match self {
            Turn::None => [1.0, 0.0, 0.0, 1.0, 0.0, -top],
            Turn::Quarter => [0.0, 1.0, -1.0, 0.0, h, -top],
            Turn::Half => [-1.0, 0.0, 0.0, -1.0, w, h - top],
            Turn::ThreeQuarters => [0.0, -1.0, 1.0, 0.0, 0.0, w - top],
        }
    }
}

fn rect_of(r: Rect, at: impl Fn(f64, f64) -> (f64, f64)) -> Rect {
    let (x0, y0) = at(r.left as f64, r.top as f64);
    let (x1, y1) = at(r.right as f64, r.bottom as f64);
    Rect::new(x0.min(x1) as i32, y0.min(y1) as i32, x0.max(x1) as i32, y0.max(y1) as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Turn; 4] = [Turn::None, Turn::Quarter, Turn::Half, Turn::ThreeQuarters];

    #[test]
    fn the_dock_sits_below_the_plan_whatever_the_edge() {
        // The screen direction the plan's downward becomes: bottom, right, top, left.
        let want = [(0.0, 1.0), (1.0, 0.0), (0.0, -1.0), (-1.0, 0.0)];
        for (turn, want) in ALL.into_iter().zip(want) {
            assert_eq!(turn.point((0.0, 1.0)), want, "{turn:?}");
            let (x, y) = turn.pixel((0, 0));
            let (nx, ny) = turn.pixel((1, 0));
            assert_eq!((nx - x, ny - y), turn.cross_step(), "{turn:?}");
        }
    }

    #[test]
    fn a_point_and_a_rectangle_come_back_from_the_screen() {
        for turn in ALL {
            let p = (37.0, -19.0);
            assert_eq!(turn.plan_point(turn.point(p)), p, "{turn:?}");
            let r = Rect::new(-40, 10, 120, 80);
            assert_eq!(turn.plan_rect(turn.rect(r)), r, "{turn:?}");
        }
    }

    #[test]
    fn a_plan_pixel_and_its_cross_step_land_on_the_following_screen_pixels() {
        for turn in ALL {
            // Plan pixel (cross 3, along 7); one cross step moves it to cross 4.
            let (x, y) = turn.pixel((3, 7));
            let (sx, sy) = turn.cross_step();
            assert_eq!(turn.pixel((4, 7)), (x + sx, y + sy), "{turn:?}");
            // A pixel's centre is a plan point's centre: the integer index is what the continuous point's centre falls in.
            let (px, py) = turn.point((3.5, 7.5));
            assert_eq!((x, y), (px.floor() as i32, py.floor() as i32), "{turn:?}");
        }
    }

    #[test]
    fn the_picture_is_read_down_the_columns_where_the_turn_swaps_the_axes() {
        let copy = (100, 50);
        // A plan picture is the copy turned: its width is the copy's height for a quarter turn.
        assert_eq!(Turn::None.copy_point(10.0, 20.0, copy), (10.0, 20.0));
        assert_eq!(Turn::Quarter.copy_point(10.0, 20.0, copy), (20.0, 40.0));
        assert_eq!(Turn::Half.copy_point(10.0, 20.0, copy), (90.0, 30.0));
        assert_eq!(Turn::ThreeQuarters.copy_point(10.0, 20.0, copy), (80.0, 10.0));
        assert!(!Turn::None.swaps() && !Turn::Half.swaps());
        assert!(Turn::Quarter.swaps() && Turn::ThreeQuarters.swaps());
    }

    #[test]
    fn the_brush_matrix_reads_the_copy_at_the_plan_point_it_belongs_to() {
        let copy = (100, 50);
        let top = 6.0f32;
        for turn in ALL {
            let [a, b, c, d, e, f] = turn.brush(top, copy);
            for (cross, along) in [(0.0, 0.0), (12.0, 4.0), (44.0, 20.0)] {
                // A strip's local point (cross, along - top) belongs to the plan picture point below `top`.
                let local = (cross, along);
                let (u, v) = turn.copy_point(local.0, local.1 + top as f64, copy);
                let lx = a * u as f32 + c * v as f32 + e;
                let ly = b * u as f32 + d * v as f32 + f;
                assert!((lx - local.0 as f32).abs() < 1e-4 && (ly - local.1 as f32).abs() < 1e-4, "{turn:?} at {local:?}");
            }
        }
    }

    #[test]
    fn every_edges_icon_is_below_the_plan_window_and_across_it() {
        let window = Rect::new(100, 100, 500, 400);
        // One icon just outside each edge, centred on the window's other axis.
        let icons = [(300, 1000), (800, 250), (300, -600), (-600, 250)];
        for (turn, icon) in ALL.into_iter().zip(icons) {
            let plan = turn.plan_rect(window);
            let at = turn.plan_point((icon.0 as f64, icon.1 as f64));
            assert!(at.1 > plan.bottom as f64, "{turn:?}: the icon is below the plan's window");
            let (left, right) = (plan.left as f64, plan.right as f64);
            assert!(at.0 > left && at.0 < right, "{turn:?}: the icon is across the plan's window");
        }
    }
}
