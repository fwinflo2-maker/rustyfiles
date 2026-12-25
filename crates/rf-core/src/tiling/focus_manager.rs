//! Spatial directional focus selection and focus-follows-cursor cooldown gating.

use super::layout_engine::{Direction, Placement, Rect, WindowId};

/// Manages directional focus navigation and focus-follows-cursor suppression.
#[derive(Clone, Debug, Default)]
pub struct FocusManager {
    pub active_window: Option<WindowId>,
    last_programmatic_focus_ms: u64,
    last_cursor_window: Option<WindowId>,
}

impl FocusManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_active(&mut self, window: Option<WindowId>) {
        self.active_window = window;
    }

    /// Notes that the WM moved focus via keyboard/command at `now_ms`, suppressing
    /// focus-follows-cursor briefly so pointer jitter doesn't steal focus right back.
    pub fn note_programmatic_focus(&mut self, window: WindowId, now_ms: u64) {
        self.active_window = Some(window);
        self.last_programmatic_focus_ms = now_ms;
        self.last_cursor_window = Some(window);
    }

    /// Returns `true` if focus-follows-cursor should focus `under_cursor` at `now_ms`.
    pub fn should_focus_under_cursor(&mut self, under_cursor: WindowId, now_ms: u64) -> bool {
        if self.active_window == Some(under_cursor) {
            self.last_cursor_window = Some(under_cursor);
            return false;
        }
        if self.last_cursor_window == Some(under_cursor) {
            return false;
        }
        // Grace period after keyboard-initiated focus changes.
        if now_ms.saturating_sub(self.last_programmatic_focus_ms) < 250 {
            return false;
        }
        self.last_cursor_window = Some(under_cursor);
        true
    }

    pub fn reset_cursor_hover(&mut self) {
        self.last_cursor_window = None;
    }
}

/// Picks the best candidate window in `dir` from `origin` among `candidates`.
pub fn find_neighbor(
    origin: WindowId,
    origin_rect: Rect,
    dir: Direction,
    candidates: &[(WindowId, Rect)],
) -> Option<WindowId> {
    let (ox, oy) = origin_rect.center();
    let mut best: Option<(i64, WindowId)> = None;

    for &(cand_id, cand_rect) in candidates {
        if cand_id == origin || !cand_rect.is_valid() {
            continue;
        }
        let (cx, cy) = cand_rect.center();
        let dx = cx - ox;
        let dy = cy - oy;

        let in_dir = match dir {
            Direction::Left => dx < 0,
            Direction::Right => dx > 0,
            Direction::Up => dy < 0,
            Direction::Down => dy > 0,
        };
        if !in_dir {
            continue;
        }

        // Strongly prefer windows whose orthogonal span overlaps `origin_rect`.
        let overlap = match dir {
            Direction::Left | Direction::Right => {
                let top = origin_rect.top.max(cand_rect.top);
                let bot = origin_rect.bottom.min(cand_rect.bottom);
                bot > top
            }
            Direction::Up | Direction::Down => {
                let left = origin_rect.left.max(cand_rect.left);
                let right = origin_rect.right.min(cand_rect.right);
                right > left
            }
        };

        let primary_dist = match dir {
            Direction::Left | Direction::Right => dx.abs() as i64,
            Direction::Up | Direction::Down => dy.abs() as i64,
        };
        let cross_dist = match dir {
            Direction::Left | Direction::Right => dy.abs() as i64,
            Direction::Up | Direction::Down => dx.abs() as i64,
        };

        let overlap_penalty = if overlap { 0 } else { 100_000 };
        let score = overlap_penalty + primary_dist + cross_dist * 3;
        if best.is_none_or(|(best_score, _)| score < best_score) {
            best = Some((score, cand_id));
        }
    }

    best.map(|(_, id)| id)
}

/// Convenience helper over [`Placement`] slices.
pub fn find_neighbor_in_placements(
    origin: WindowId,
    dir: Direction,
    placements: &[Placement],
) -> Option<WindowId> {
    let origin_rect = placements.iter().find(|p| p.window == origin)?.rect;
    let mut candidates = Vec::with_capacity(placements.len());
    for p in placements {
        candidates.push((p.window, p.rect));
    }
    find_neighbor(origin, origin_rect, dir, &candidates)
}
