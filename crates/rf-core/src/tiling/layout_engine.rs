//! Pure geometric layout engine for the auto-tiling window manager.
//!
//! All calculations operate in integer device pixels (`i32`) and write into caller-provided
//! buffers so frequent relayouts avoid unnecessary allocations.

use serde::{Deserialize, Serialize};

/// Stable opaque window identifier (matches Win32 `HWND as isize` on Windows).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct WindowId(pub isize);

/// Stable monitor identifier (0-based logical index or `HMONITOR` handle; device name is used for persistence).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct MonitorId(pub u32);

/// Workspace identifier (1-based index: 1..=N).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct WorkspaceId(pub u32);

/// Cardinal direction for focus navigation, window movement, and monitor traversal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

impl Direction {
    /// Returns the split axis affected by moving or resizing along this direction.
    pub const fn axis(self) -> SplitAxis {
        match self {
            Direction::Left | Direction::Right => SplitAxis::Vertical,
            Direction::Up | Direction::Down => SplitAxis::Horizontal,
        }
    }

    /// True for positive screen axis movement (`Right` or `Down`).
    pub const fn is_positive(self) -> bool {
        matches!(self, Direction::Right | Direction::Down)
    }
}

/// Split orientation of a container or BSP node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SplitAxis {
    /// Side-by-side split (left | right).
    Vertical,
    /// Stacked split (top / bottom).
    Horizontal,
}

impl SplitAxis {
    pub const fn flip(self) -> Self {
        match self {
            SplitAxis::Vertical => SplitAxis::Horizontal,
            SplitAxis::Horizontal => SplitAxis::Vertical,
        }
    }
}

/// Supported tiling layout algorithms.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayoutKind {
    #[default]
    Bsp,
    MasterStack,
    VerticalColumns,
    HorizontalRows,
    Grid,
    Monocle,
    Spiral,
}

impl LayoutKind {
    pub const ALL: [LayoutKind; 7] = [
        LayoutKind::Bsp,
        LayoutKind::MasterStack,
        LayoutKind::VerticalColumns,
        LayoutKind::HorizontalRows,
        LayoutKind::Grid,
        LayoutKind::Monocle,
        LayoutKind::Spiral,
    ];

    pub const fn slug(self) -> &'static str {
        match self {
            LayoutKind::Bsp => "bsp",
            LayoutKind::MasterStack => "master_stack",
            LayoutKind::VerticalColumns => "vertical_columns",
            LayoutKind::HorizontalRows => "horizontal_rows",
            LayoutKind::Grid => "grid",
            LayoutKind::Monocle => "monocle",
            LayoutKind::Spiral => "spiral",
        }
    }

    pub fn from_slug(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.slug().eq_ignore_ascii_case(s.trim()))
    }

    pub fn next(self) -> Self {
        let idx = Self::ALL.iter().position(|&k| k == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }

    pub fn prev(self) -> Self {
        let idx = Self::ALL.iter().position(|&k| k == self).unwrap_or(0);
        Self::ALL[(idx + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

/// Rectangle in device pixels with exclusive `right` and `bottom` edges.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self { left, top, right, bottom }
    }

    pub const fn from_xywh(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self {
            left: x,
            top: y,
            right: x.saturating_add(w),
            bottom: y.saturating_add(h),
        }
    }

    pub const fn width(self) -> i32 {
        self.right.saturating_sub(self.left)
    }

    pub const fn height(self) -> i32 {
        self.bottom.saturating_sub(self.top)
    }

    pub const fn is_valid(self) -> bool {
        self.right > self.left && self.bottom > self.top
    }

    pub const fn center(self) -> (i32, i32) {
        (self.left + self.width() / 2, self.top + self.height() / 2)
    }

    pub const fn contains(self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }

    pub const fn intersects(self, other: Self) -> bool {
        self.left < other.right && other.left < self.right && self.top < other.bottom && other.top < self.bottom
    }

    pub const fn covers(self, other: Self) -> bool {
        self.left <= other.left && self.top <= other.top && self.right >= other.right && self.bottom >= other.bottom
    }

    /// Shrinks each edge inward, clamping so `left <= right` and `top <= bottom`.
    pub fn inset(self, left: i32, top: i32, right: i32, bottom: i32) -> Self {
        let l = self.left.saturating_add(left);
        let t = self.top.saturating_add(top);
        let r = self.right.saturating_sub(right).max(l);
        let b = self.bottom.saturating_sub(bottom).max(t);
        Self { left: l, top: t, right: r, bottom: b }
    }

    /// Clamps this rectangle so its dimensions are at least `min` without exceeding `bounds`.
    pub fn clamp_min_size(self, min: MinSize, bounds: Rect) -> Self {
        let target_w = self.width().max(min.width).min(bounds.width().max(1));
        let target_h = self.height().max(min.height).min(bounds.height().max(1));
        let max_x = (bounds.right - target_w).max(bounds.left);
        let max_y = (bounds.bottom - target_h).max(bounds.top);
        let x = self.left.clamp(bounds.left, max_x);
        let y = self.top.clamp(bounds.top, max_y);
        Self::from_xywh(x, y, target_w, target_h)
    }

    /// Clamps a floating window inside `bounds` while keeping its current size (capped by `bounds`).
    pub fn fit_inside(self, bounds: Rect) -> Self {
        let w = self.width().max(1).min(bounds.width().max(1));
        let h = self.height().max(1).min(bounds.height().max(1));
        let x = self.left.clamp(bounds.left, (bounds.right - w).max(bounds.left));
        let y = self.top.clamp(bounds.top, (bounds.bottom - h).max(bounds.top));
        Self::from_xywh(x, y, w, h)
    }
}

/// Configurable inner gaps and outer screen margins (device pixels).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gaps {
    pub inner: i32,
    pub outer_top: i32,
    pub outer_bottom: i32,
    pub outer_left: i32,
    pub outer_right: i32,
    /// Omit gaps when only a single tiled window is visible on the workspace.
    pub smart_gaps: bool,
}

impl Default for Gaps {
    fn default() -> Self {
        Self {
            inner: 8,
            outer_top: 8,
            outer_bottom: 8,
            outer_left: 8,
            outer_right: 8,
            smart_gaps: false,
        }
    }
}

impl Gaps {
    pub fn uniform(inner: i32, outer: i32, smart_gaps: bool) -> Self {
        let inner = inner.max(0);
        let outer = outer.max(0);
        Self {
            inner,
            outer_top: outer,
            outer_bottom: outer,
            outer_left: outer,
            outer_right: outer,
            smart_gaps,
        }
    }
}

/// Minimum allowed tiled window dimensions (device pixels).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MinSize {
    pub width: i32,
    pub height: i32,
}

impl Default for MinSize {
    fn default() -> Self {
        Self { width: 200, height: 140 }
    }
}

/// Parameters passed to layout calculation functions.
#[derive(Clone, Copy, Debug)]
pub struct LayoutParams {
    pub area: Rect,
    pub gaps: Gaps,
    pub min_size: MinSize,
    pub master_ratio: f32,
    pub master_count: usize,
    pub spiral_ratio: f32,
    pub focused: Option<WindowId>,
}

/// Calculated target rectangle for one managed window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub window: WindowId,
    pub rect: Rect,
    pub focused: bool,
}

/// Returns the inner tiling area after applying outer margins (or full `area` when `smart_gaps` applies).
pub fn usable_area(area: Rect, gaps: Gaps, tiled_count: usize) -> Rect {
    if gaps.smart_gaps && tiled_count <= 1 {
        return area;
    }
    area.inset(
        gaps.outer_left.max(0),
        gaps.outer_top.max(0),
        gaps.outer_right.max(0),
        gaps.outer_bottom.max(0),
    )
}

/// Returns the effective inner gap for `tiled_count` windows.
pub fn effective_inner_gap(gaps: Gaps, tiled_count: usize) -> i32 {
    if gaps.smart_gaps && tiled_count <= 1 {
        0
    } else {
        gaps.inner.max(0)
    }
}

/// Distributes `total` pixels across `count` segments separated by `gap` pixels,
/// returning `(offset, size)` pairs into `out` with zero cumulative rounding drift.
pub fn distribute_span(start: i32, total: i32, count: usize, gap: i32, out: &mut Vec<(i32, i32)>) {
    out.clear();
    if count == 0 {
        return;
    }
    if count == 1 {
        out.push((start, total.max(1)));
        return;
    }
    let gaps_total = gap.max(0).saturating_mul((count - 1) as i32);
    let available = (total - gaps_total).max(count as i32);
    let base = available / count as i32;
    let rem = available % count as i32;
    let mut cursor = start;
    for i in 0..count {
        let size = base + if (i as i32) < rem { 1 } else { 0 };
        out.push((cursor, size.max(1)));
        cursor = cursor.saturating_add(size).saturating_add(gap.max(0));
    }
}

/// Splits `rect` along `axis` by `ratio` (`0.1..=0.9`) with `gap` between halves.
pub fn split_rect(rect: Rect, axis: SplitAxis, ratio: f32, gap: i32) -> (Rect, Rect) {
    let r = ratio.clamp(0.1, 0.9);
    let g = gap.max(0);
    match axis {
        SplitAxis::Vertical => {
            let avail = (rect.width() - g).max(2);
            let left_w = ((avail as f32) * r).round() as i32;
            let left_w = left_w.clamp(1, avail - 1);
            let left = Rect::from_xywh(rect.left, rect.top, left_w, rect.height());
            let right_x = left.right + g;
            let right = Rect::new(right_x, rect.top, rect.right.max(right_x + 1), rect.bottom);
            (left, right)
        }
        SplitAxis::Horizontal => {
            let avail = (rect.height() - g).max(2);
            let top_h = ((avail as f32) * r).round() as i32;
            let top_h = top_h.clamp(1, avail - 1);
            let top = Rect::from_xywh(rect.left, rect.top, rect.width(), top_h);
            let bot_y = top.bottom + g;
            let bottom = Rect::new(rect.left, bot_y, rect.right, rect.bottom.max(bot_y + 1));
            (top, bottom)
        }
    }
}

/// Computes placements for non-BSP linear/grid/monocle/spiral layouts into `out`.
pub fn compute_linear_layout(
    kind: LayoutKind,
    windows: &[WindowId],
    params: &LayoutParams,
    out: &mut Vec<Placement>,
) {
    out.clear();
    if windows.is_empty() || !params.area.is_valid() {
        return;
    }
    let count = windows.len();
    let area = usable_area(params.area, params.gaps, count);
    let gap = effective_inner_gap(params.gaps, count);
    let mut spans = Vec::with_capacity(count);

    match kind {
        LayoutKind::Monocle => {
            // Active window occupies the usable area; non-active windows keep valid hidden/background bounds or same rect.
            let active = params.focused.filter(|f| windows.contains(f)).unwrap_or(windows[0]);
            for &w in windows {
                let rect = area.clamp_min_size(params.min_size, params.area);
                out.push(Placement {
                    window: w,
                    rect,
                    focused: w == active,
                });
            }
        }
        LayoutKind::VerticalColumns => {
            distribute_span(area.left, area.width(), count, gap, &mut spans);
            for (&w, &(x, width)) in windows.iter().zip(spans.iter()) {
                let rect = Rect::from_xywh(x, area.top, width, area.height())
                    .clamp_min_size(params.min_size, params.area);
                out.push(Placement {
                    window: w,
                    rect,
                    focused: params.focused == Some(w),
                });
            }
        }
        LayoutKind::HorizontalRows => {
            distribute_span(area.top, area.height(), count, gap, &mut spans);
            for (&w, &(y, height)) in windows.iter().zip(spans.iter()) {
                let rect = Rect::from_xywh(area.left, y, area.width(), height)
                    .clamp_min_size(params.min_size, params.area);
                out.push(Placement {
                    window: w,
                    rect,
                    focused: params.focused == Some(w),
                });
            }
        }
        LayoutKind::MasterStack => {
            let masters = params.master_count.max(1).min(count);
            if masters == count {
                // Only masters exist: stack them vertically inside master area (or single full area).
                distribute_span(area.top, area.height(), masters, gap, &mut spans);
                for (&w, &(y, height)) in windows.iter().zip(spans.iter()) {
                    let rect = Rect::from_xywh(area.left, y, area.width(), height)
                        .clamp_min_size(params.min_size, params.area);
                    out.push(Placement {
                        window: w,
                        rect,
                        focused: params.focused == Some(w),
                    });
                }
            } else {
                let (master_area, stack_area) = split_rect(area, SplitAxis::Vertical, params.master_ratio, gap);
                distribute_span(master_area.top, master_area.height(), masters, gap, &mut spans);
                for (&w, &(y, height)) in windows[..masters].iter().zip(spans.iter()) {
                    let rect = Rect::from_xywh(master_area.left, y, master_area.width(), height)
                        .clamp_min_size(params.min_size, params.area);
                    out.push(Placement {
                        window: w,
                        rect,
                        focused: params.focused == Some(w),
                    });
                }
                let stack_count = count - masters;
                distribute_span(stack_area.top, stack_area.height(), stack_count, gap, &mut spans);
                for (&w, &(y, height)) in windows[masters..].iter().zip(spans.iter()) {
                    let rect = Rect::from_xywh(stack_area.left, y, stack_area.width(), height)
                        .clamp_min_size(params.min_size, params.area);
                    out.push(Placement {
                        window: w,
                        rect,
                        focused: params.focused == Some(w),
                    });
                }
            }
        }
        LayoutKind::Grid => {
            let cols = (count as f64).sqrt().ceil() as usize;
            let rows = count.div_ceil(cols);
            let mut row_spans = Vec::with_capacity(rows);
            distribute_span(area.top, area.height(), rows, gap, &mut row_spans);
            let mut idx = 0;
            for (r, &(ry, rh)) in row_spans.iter().enumerate() {
                let in_row = if r + 1 == rows { count - idx } else { cols };
                distribute_span(area.left, area.width(), in_row, gap, &mut spans);
                for &(cx, cw) in &spans {
                    let w = windows[idx];
                    let rect = Rect::from_xywh(cx, ry, cw, rh)
                        .clamp_min_size(params.min_size, params.area);
                    out.push(Placement {
                        window: w,
                        rect,
                        focused: params.focused == Some(w),
                    });
                    idx += 1;
                }
            }
        }
        LayoutKind::Spiral => {
            let mut rem = area;
            let ratio = params.spiral_ratio.clamp(0.2, 0.8);
            for (i, &w) in windows.iter().enumerate() {
                if i + 1 == count {
                    let rect = rem.clamp_min_size(params.min_size, params.area);
                    out.push(Placement {
                        window: w,
                        rect,
                        focused: params.focused == Some(w),
                    });
                } else {
                    let axis = if i % 2 == 0 { SplitAxis::Vertical } else { SplitAxis::Horizontal };
                    let flip = (i / 2) % 2 == 1;
                    let (a, b) = split_rect(rem, axis, if flip { 1.0 - ratio } else { ratio }, gap);
                    let (mine, next_rem) = if flip { (b, a) } else { (a, b) };
                    let rect = mine.clamp_min_size(params.min_size, params.area);
                    out.push(Placement {
                        window: w,
                        rect,
                        focused: params.focused == Some(w),
                    });
                    rem = next_rem;
                }
            }
        }
        LayoutKind::Bsp => {
            // Handled by `BspTree::compute_placements`; fallback to columns if called directly.
            compute_linear_layout(LayoutKind::VerticalColumns, windows, params, out);
        }
    }
}
