//! Pure mesh, easing and hit-test math for macOS-style Genie and Scale minimize/restore animations.

use crate::dock::layout::DockEdge;

pub const GENIE_MS: f32 = 340.0;
pub const GENIE_RESTORE_MS: f32 = 300.0;
pub const SCALE_MS: f32 = 260.0;
pub const SCALE_RESTORE_MS: f32 = 240.0;
pub const GENIE_ROWS: usize = 48;
pub const GENIE_MAX_VERTICES: usize = GENIE_ROWS * 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Off,
    Genie,
    Scale,
}

impl Style {
    pub fn to_u8(self) -> u8 {
        match self {
            Style::Off => 0,
            Style::Genie => 1,
            Style::Scale => 2,
        }
    }

    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Style::Genie,
            2 => Style::Scale,
            _ => Style::Off,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Minimize,
    Restore,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RectF {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl RectF {
    pub fn from_i32(r: [i32; 4]) -> Self {
        Self { left: r[0] as f32, top: r[1] as f32, right: r[2] as f32, bottom: r[3] as f32 }
    }

    pub fn width(self) -> f32 {
        (self.right - self.left).max(1.0)
    }

    pub fn height(self) -> f32 {
        (self.bottom - self.top).max(1.0)
    }

    pub fn transpose(self) -> Self {
        Self { left: self.top, top: self.left, right: self.bottom, bottom: self.right }
    }

    pub fn lerp(a: Self, b: Self, t: f32) -> Self {
        Self {
            left: lerp(a.left, b.left, t),
            top: lerp(a.top, b.top, t),
            right: lerp(a.right, b.right, t),
            bottom: lerp(a.bottom, b.bottom, t),
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    pub pos: [f32; 2],
    pub uv: [f32; 2],
}

pub fn duration_ms(style: Style, dir: Direction) -> f32 {
    match (style, dir) {
        (Style::Genie, Direction::Minimize) => GENIE_MS,
        (Style::Genie, Direction::Restore) => GENIE_RESTORE_MS,
        (Style::Scale, Direction::Minimize) => SCALE_MS,
        (Style::Scale, Direction::Restore) => SCALE_RESTORE_MS,
        (Style::Off, _) => 0.0,
    }
}

/// Fallback icon target when the window has no entry in `MIN_TARGETS`.
pub fn fallback_target(monitor: RectF, edge: DockEdge) -> RectF {
    let icon = 52.0;
    let margin = 8.0;
    match edge {
        DockEdge::Bottom => {
            let cx = 0.5 * (monitor.left + monitor.right);
            let bottom = monitor.bottom - margin;
            RectF { left: cx - icon * 0.5, top: bottom - icon, right: cx + icon * 0.5, bottom }
        }
        DockEdge::Right => {
            let cy = 0.5 * (monitor.top + monitor.bottom);
            let right = monitor.right - margin;
            RectF { left: right - icon, top: cy - icon * 0.5, right, bottom: cy + icon * 0.5 }
        }
    }
}

/// True when `cursor` lies inside `win`'s upper titlebar/caption strip where a minimize button click may begin.
pub fn is_titlebar_hit(cursor: (i32, i32), win: RectF, dpi_scale: f32) -> bool {
    let scale = dpi_scale.max(0.5);
    let band = 64.0 * scale;
    let cx = cursor.0 as f32;
    let cy = cursor.1 as f32;
    cx >= win.left && cx <= win.right && cy >= win.top && cy <= (win.top + band).min(win.bottom)
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

#[inline]
fn ease_in_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) * 0.5 }
}

#[inline]
fn smoothstep_quint(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

#[inline]
fn to_ndc(sx: f32, sy: f32, monitor: RectF) -> [f32; 2] {
    let mw = monitor.width();
    let mh = monitor.height();
    let nx = ((sx - monitor.left) / mw) * 2.0 - 1.0;
    let ny = 1.0 - ((sy - monitor.top) / mh) * 2.0;
    [nx, ny]
}

/// Populates `out` with screen-space-to-NDC triangles for `progress` in `0.0..=1.0` (`0.0` = full source window,
/// `1.0` = collapsed into `dst`), returning the frame opacity in `0.0..=1.0`.
pub fn build_mesh(
    style: Style,
    edge: DockEdge,
    src: RectF,
    dst: RectF,
    monitor: RectF,
    progress: f32,
    out: &mut Vec<Vertex>,
) -> f32 {
    out.clear();
    let p = progress.clamp(0.0, 1.0);
    match style {
        Style::Off => 0.0,
        Style::Scale => {
            let e = smoothstep_quint(p);
            let cur = RectF::lerp(src, dst, e);
            let tl = Vertex { pos: to_ndc(cur.left, cur.top, monitor), uv: [0.0, 0.0] };
            let tr = Vertex { pos: to_ndc(cur.right, cur.top, monitor), uv: [1.0, 0.0] };
            let bl = Vertex { pos: to_ndc(cur.left, cur.bottom, monitor), uv: [0.0, 1.0] };
            let br = Vertex { pos: to_ndc(cur.right, cur.bottom, monitor), uv: [1.0, 1.0] };
            out.extend_from_slice(&[tl, tr, bl, tr, br, bl]);
            if p >= 1.0 { 0.0 } else if p <= 0.85 { 1.0 } else { (1.0 - (p - 0.85) / 0.15).clamp(0.0, 1.0) }
        }
        Style::Genie => {
            let transposed = edge == DockEdge::Right;
            let s = if transposed { src.transpose() } else { src };
            let d = if transposed { dst.transpose() } else { dst };

            let y_target = d.bottom.max(s.top + 1.0);
            let p_pinch = smoothstep(0.0, 0.48, p);
            let p_bot = ease_out_cubic((p / 0.42).clamp(0.0, 1.0));
            let p_top = ease_in_out_cubic(((p - 0.18) / 0.82).clamp(0.0, 1.0));

            let y_top = lerp(s.top, y_target, p_top);
            let y_bot = lerp(s.bottom, y_target, p_bot);
            let span = (y_target - s.top).max(1.0);

            let emit = |a: f32, b: f32, u: f32, v: f32| -> Vertex {
                let (sx, sy, uv) = if transposed { (b, a, [v, u]) } else { (a, b, [u, v]) };
                Vertex { pos: to_ndc(sx, sy, monitor), uv }
            };

            let row_verts = |i: usize| -> (Vertex, Vertex) {
                let v = i as f32 / GENIE_ROWS as f32;
                let y = lerp(y_top, y_bot, v);
                let h = ((y - s.top) / span).clamp(0.0, 1.0);
                let curve = 0.5 * (1.0 - (std::f32::consts::PI * h).cos());
                let xl = lerp(s.left, d.left, curve * p_pinch);
                let xr = lerp(s.right, d.right, curve * p_pinch);
                (emit(xl, y, 0.0, v), emit(xr, y, 1.0, v))
            };

            let (mut prev_l, mut prev_r) = row_verts(0);
            for i in 1..=GENIE_ROWS {
                let (cur_l, cur_r) = row_verts(i);
                out.extend_from_slice(&[prev_l, prev_r, cur_l, prev_r, cur_r, cur_l]);
                prev_l = cur_l;
                prev_r = cur_r;
            }
            if p >= 1.0 { 0.0 } else if p <= 0.88 { 1.0 } else { (1.0 - (p - 0.88) / 0.12).clamp(0.0, 1.0) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MON: RectF = RectF { left: 0.0, top: 0.0, right: 1920.0, bottom: 1080.0 };
    const SRC: RectF = RectF { left: 200.0, top: 100.0, right: 1000.0, bottom: 700.0 };
    const DST: RectF = RectF { left: 930.0, top: 1012.0, right: 990.0, bottom: 1072.0 };

    fn from_ndc(p: [f32; 2], mon: RectF) -> (f32, f32) {
        let x = (p[0] + 1.0) * 0.5 * mon.width() + mon.left;
        let y = (1.0 - p[1]) * 0.5 * mon.height() + mon.top;
        (x, y)
    }

    #[test]
    fn genie_at_zero_matches_source_rect_exactly() {
        let mut verts = Vec::new();
        let alpha = build_mesh(Style::Genie, DockEdge::Bottom, SRC, DST, MON, 0.0, &mut verts);
        assert_eq!(alpha, 1.0);
        assert_eq!(verts.len(), GENIE_MAX_VERTICES);
        let top_left = from_ndc(verts[0].pos, MON);
        let top_right = from_ndc(verts[1].pos, MON);
        let bot_left = from_ndc(verts[verts.len() - 1].pos, MON);
        let bot_right = from_ndc(verts[verts.len() - 2].pos, MON);
        assert!((top_left.0 - SRC.left).abs() < 1e-3 && (top_left.1 - SRC.top).abs() < 1e-3);
        assert!((top_right.0 - SRC.right).abs() < 1e-3 && (top_right.1 - SRC.top).abs() < 1e-3);
        assert!((bot_left.0 - SRC.left).abs() < 1e-3 && (bot_left.1 - SRC.bottom).abs() < 1e-3);
        assert!((bot_right.0 - SRC.right).abs() < 1e-3 && (bot_right.1 - SRC.bottom).abs() < 1e-3);
    }

    #[test]
    fn genie_mid_flight_pinches_bottom_narrower_than_top() {
        let mut verts = Vec::new();
        let alpha = build_mesh(Style::Genie, DockEdge::Bottom, SRC, DST, MON, 0.4, &mut verts);
        assert_eq!(alpha, 1.0);
        let tl = from_ndc(verts[0].pos, MON);
        let tr = from_ndc(verts[1].pos, MON);
        let bl = from_ndc(verts[verts.len() - 1].pos, MON);
        let br = from_ndc(verts[verts.len() - 2].pos, MON);
        let top_w = tr.0 - tl.0;
        let bot_w = br.0 - bl.0;
        assert!(bot_w < top_w, "bottom width ({bot_w}) must pinch narrower than top width ({top_w})");
        assert!(bot_w < SRC.width() * 0.5, "bottom should already be pulled toward icon width ({bot_w})");
    }

    #[test]
    fn genie_at_one_collapses_into_target_and_fades_out() {
        let mut verts = Vec::new();
        let alpha = build_mesh(Style::Genie, DockEdge::Bottom, SRC, DST, MON, 1.0, &mut verts);
        assert_eq!(alpha, 0.0);
        for v in &verts {
            let (x, y) = from_ndc(v.pos, MON);
            assert!(x >= DST.left - 1e-2 && x <= DST.right + 1e-2, "x={x} outside target {DST:?}");
            assert!((y - DST.bottom).abs() < 1e-2, "y={y} did not collapse to target bottom");
        }
    }

    #[test]
    fn genie_right_edge_transposes_funnel_horizontally() {
        let mut verts = Vec::new();
        let dst_r = RectF { left: 1852.0, top: 510.0, right: 1912.0, bottom: 570.0 };
        let alpha = build_mesh(Style::Genie, DockEdge::Right, SRC, dst_r, MON, 0.4, &mut verts);
        assert_eq!(alpha, 1.0);
        let near_tl = from_ndc(verts[0].pos, MON);
        let near_bl = from_ndc(verts[1].pos, MON);
        let tip_tr = from_ndc(verts[verts.len() - 1].pos, MON);
        let tip_br = from_ndc(verts[verts.len() - 2].pos, MON);
        let left_h = near_bl.1 - near_tl.1;
        let right_h = tip_br.1 - tip_tr.1;
        assert!(right_h < left_h, "right edge ({right_h}) must pinch vertically narrower than left edge ({left_h})");
    }

    #[test]
    fn scale_interpolates_uniformly_between_src_and_dst() {
        let mut verts = Vec::new();
        assert_eq!(build_mesh(Style::Scale, DockEdge::Bottom, SRC, DST, MON, 0.0, &mut verts), 1.0);
        assert_eq!(verts.len(), 6);
        let tl0 = from_ndc(verts[0].pos, MON);
        assert!((tl0.0 - SRC.left).abs() < 1e-3 && (tl0.1 - SRC.top).abs() < 1e-3);

        let mid_alpha = build_mesh(Style::Scale, DockEdge::Bottom, SRC, DST, MON, 0.5, &mut verts);
        assert_eq!(mid_alpha, 1.0);
        let tl_mid = from_ndc(verts[0].pos, MON);
        let br_mid = from_ndc(verts[4].pos, MON);
        assert!((tl_mid.0 - (SRC.left + DST.left) * 0.5).abs() < 1e-2);
        assert!((br_mid.1 - (SRC.bottom + DST.bottom) * 0.5).abs() < 1e-2);

        let end_alpha = build_mesh(Style::Scale, DockEdge::Bottom, SRC, DST, MON, 1.0, &mut verts);
        assert_eq!(end_alpha, 0.0);
        let tl1 = from_ndc(verts[0].pos, MON);
        assert!((tl1.0 - DST.left).abs() < 1e-3 && (tl1.1 - DST.top).abs() < 1e-3);
    }

    #[test]
    fn titlebar_hit_test_scales_with_dpi() {
        assert!(is_titlebar_hit((980, 110), SRC, 1.0));
        assert!(!is_titlebar_hit((980, 200), SRC, 1.0));
        // at 200% DPI, a 64 logical px caption band reaches 128 physical px below top
        assert!(is_titlebar_hit((980, 200), SRC, 2.0));
        assert!(!is_titlebar_hit((100, 110), SRC, 1.0));
    }
}
