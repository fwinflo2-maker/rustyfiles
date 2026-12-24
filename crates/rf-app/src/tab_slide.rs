//! Where a dragged tab and its neighbours go while it slides along the strip (or down the column). Lengths are along that one axis, the
//! first tab starting at 0.

/// Where the tab at `ix` starts.
pub fn start_of(lens: &[f32], gap: f32, ix: usize) -> f32 {
    lens.iter().take(ix).map(|w| w + gap).sum()
}

/// The places the tab at `current` may take: pinned tabs stay among themselves at the front.
fn group(len: usize, current: usize, pinned: usize) -> std::ops::Range<usize> {
    if current < pinned { 0..pinned.min(len) } else { pinned.min(len)..len }
}

/// The slot for the dragged tab whose centre is at `center`: the one whose own centre would be nearest. Worked out from where the tab
/// itself would rest, not from its neighbours, so tabs of different widths never swap back and forth under a still pointer.
pub fn slot_at(center: f32, lens: &[f32], gap: f32, current: usize, pinned: usize) -> usize {
    let Some(&own) = lens.get(current) else { return current };
    let mut others = lens.to_vec();
    others.remove(current);
    let distance = |slot: usize| (start_of(&others, gap, slot) + own / 2. - center).abs();
    group(lens.len(), current, pinned).min_by(|&a, &b| distance(a).total_cmp(&distance(b))).unwrap_or(current)
}

/// How far from its place in the row the dragged tab is drawn, so that the point `grab` inside it stays under `pointer`, without
/// leaving its group.
pub fn clamped_offset(pointer: f32, grab: f32, lens: &[f32], gap: f32, current: usize, pinned: usize) -> f32 {
    let range = group(lens.len(), current, pinned);
    let Some(&own) = lens.get(current) else { return 0. };
    let min = start_of(lens, gap, range.start);
    let max = (start_of(lens, gap, range.end) - gap - own).max(min);
    (pointer - grab).clamp(min, max) - start_of(lens, gap, current)
}

/// For a move of the tab at `from` to `to`: each neighbour that moves, at its new index, and how far its old place is from the new one.
pub fn shifts(lens: &[f32], gap: f32, from: usize, to: usize) -> Vec<(usize, f32)> {
    if from >= lens.len() || to >= lens.len() {
        return Vec::new();
    }
    let mut after = lens.to_vec();
    let own = after.remove(from);
    after.insert(to, own);
    let moved = if from < to { from..to } else { to + 1..from + 1 };
    moved
        .map(|new| {
            let old = if from < to { new + 1 } else { new - 1 };
            (new, start_of(lens, gap, old) - start_of(&after, gap, new))
        })
        .collect()
}

/// The tab at `ix` left the strip: each tab behind it, at its new index, and how far its old place is from the new one.
pub fn gap_shifts(lens: &[f32], gap: f32, ix: usize) -> Vec<(usize, f32)> {
    let Some(&own) = lens.get(ix) else { return Vec::new() };
    (ix..lens.len() - 1).map(|new| (new, own + gap)).collect()
}

/// Whether the pointer has pulled a held tab out of the strip (`column_w`: out of the column) of a window of `size`, `margin` past it
/// so that a shaky hand does not tear it off.
pub fn left_strip((x, y): (f32, f32), (width, height): (f32, f32), strip_h: f32, column_w: Option<f32>, margin: f32) -> bool {
    let (right, bottom) = match column_w {
        Some(w) => (w, height),
        None => (width, strip_h),
    };
    x < -margin || y < -margin || x > right + margin || y > bottom + margin
}

/// Whether a dragged window's pointer is over the place where this window's tabs are.
pub fn over_strip((x, y): (f32, f32), strip_h: f32, column_w: Option<f32>) -> bool {
    match column_w {
        Some(w) => x < w,
        None => y < strip_h,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swaps_half_way_to_the_neighbours_place() {
        let w = [100.; 3];
        assert_eq!(slot_at(101., &w, 4., 0, 0), 0);
        assert_eq!(slot_at(103., &w, 4., 0, 0), 1);
    }

    #[test]
    fn a_fast_drag_skips_several_slots() {
        assert_eq!(slot_at(300., &[100.; 3], 4., 0, 0), 2);
    }

    #[test]
    fn unequal_widths_do_not_flip_back() {
        assert_eq!(slot_at(125., &[200., 40.], 4., 0, 0), 1);
        assert_eq!(slot_at(125., &[40., 200.], 4., 1, 0), 1);
    }

    #[test]
    fn pinned_and_unpinned_keep_apart() {
        assert_eq!(slot_at(0., &[40., 100., 100.], 4., 2, 1), 1);
        assert_eq!(slot_at(900., &[40., 100., 100.], 4., 0, 1), 0);
    }

    #[test]
    fn offset_stops_at_the_strips_ends() {
        assert_eq!(clamped_offset(-500., 10., &[100.; 3], 4., 1, 0), -104.);
        assert_eq!(clamped_offset(5000., 10., &[100.; 3], 4., 1, 0), 104.);
    }

    #[test]
    fn passed_neighbours_slide_by_the_dragged_width() {
        assert_eq!(shifts(&[100., 60., 80.], 4., 0, 2), vec![(0, 104.), (1, 104.)]);
        assert_eq!(shifts(&[100., 60., 80.], 4., 2, 0), vec![(1, -84.), (2, -84.)]);
    }

    #[test]
    fn the_tabs_behind_one_that_left_close_the_gap() {
        assert_eq!(gap_shifts(&[100., 60., 80., 50.], 4., 1), vec![(1, 64.), (2, 64.)]);
        assert_eq!(gap_shifts(&[100., 60.], 4., 1), vec![]);
        assert_eq!(gap_shifts(&[100.], 4., 3), vec![]);
    }

    #[test]
    fn a_tab_tears_off_only_well_past_the_strip() {
        let win = (800., 600.);
        assert!(!left_strip((400., 60.), win, 40., None, 24.));
        assert!(left_strip((400., 65.), win, 40., None, 24.));
        assert!(left_strip((-25., 10.), win, 40., None, 24.));
        assert!(!left_strip((220., 500.), win, 40., Some(200.), 24.));
        assert!(left_strip((225., 500.), win, 40., Some(200.), 24.));
    }

    #[test]
    fn a_dragged_window_docks_only_over_the_strip_itself() {
        assert!(over_strip((400., 39.), 40., None));
        assert!(!over_strip((400., 41.), 40., None));
        assert!(over_strip((150., 500.), 40., Some(200.)));
        assert!(!over_strip((250., 20.), 40., Some(200.)));
    }
}
