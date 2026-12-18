//! Arena-backed Binary Space Partitioning (BSP) tree for tiled windows.
//!
//! Uses a flat `Vec<Option<BspNode>>` arena with a free list so insertions, removals,
//! swaps, and split adjustments avoid heap pointer-chasing and full-tree rebuilds.

use serde::{Deserialize, Serialize};

use super::layout_engine::{
    Direction, LayoutParams, Placement, Rect, SplitAxis, WindowId, effective_inner_gap, split_rect, usable_area,
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
enum NodeKind {
    Leaf {
        window: WindowId,
    },
    Split {
        axis: SplitAxis,
        ratio: f32,
        left: usize,
        right: usize,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct BspNode {
    parent: Option<usize>,
    kind: NodeKind,
}

/// Persistent Binary Space Partitioning tree.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BspTree {
    nodes: Vec<Option<BspNode>>,
    free: Vec<usize>,
    root: Option<usize>,
    count: usize,
}

impl BspTree {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub fn contains(&self, window: WindowId) -> bool {
        self.find_leaf(window).is_some()
    }

    /// Collects all leaf `WindowId`s in left-to-right tree traversal order.
    pub fn collect_windows(&self, out: &mut Vec<WindowId>) {
        out.clear();
        if let Some(root) = self.root {
            self.collect_rec(root, out);
        }
    }

    fn collect_rec(&self, idx: usize, out: &mut Vec<WindowId>) {
        let Some(node) = self.nodes.get(idx).and_then(|n| n.as_ref()) else {
            return;
        };
        match node.kind {
            NodeKind::Leaf { window } => out.push(window),
            NodeKind::Split { left, right, .. } => {
                self.collect_rec(left, out);
                self.collect_rec(right, out);
            }
        }
    }

    fn alloc_node(&mut self, node: BspNode) -> usize {
        if let Some(slot) = self.free.pop() {
            self.nodes[slot] = Some(node);
            slot
        } else {
            let slot = self.nodes.len();
            self.nodes.push(Some(node));
            slot
        }
    }

    fn free_node(&mut self, idx: usize) {
        if idx < self.nodes.len() && self.nodes[idx].is_some() {
            self.nodes[idx] = None;
            self.free.push(idx);
        }
    }

    fn find_leaf(&self, window: WindowId) -> Option<usize> {
        self.nodes.iter().enumerate().find_map(|(i, slot)| match slot {
            Some(BspNode {
                kind: NodeKind::Leaf { window: w },
                ..
            }) if *w == window => Some(i),
            _ => None,
        })
    }

    /// Inserts `window` by splitting `anchor` (or the focused/first leaf if `anchor` is `None`/absent).
    /// Chooses split axis from `axis_hint`, or automatically from the target cell's aspect ratio.
    pub fn insert(
        &mut self,
        window: WindowId,
        anchor: Option<WindowId>,
        axis_hint: Option<SplitAxis>,
        area: Rect,
    ) -> bool {
        if self.contains(window) {
            return false;
        }
        let Some(root_idx) = self.root else {
            let idx = self.alloc_node(BspNode {
                parent: None,
                kind: NodeKind::Leaf { window },
            });
            self.root = Some(idx);
            self.count = 1;
            return true;
        };

        let target_idx = anchor
            .and_then(|a| self.find_leaf(a))
            .unwrap_or_else(|| self.first_leaf(root_idx));
        let Some(target_win) = (match self.nodes.get(target_idx).and_then(|n| n.as_ref()) {
            Some(BspNode {
                kind: NodeKind::Leaf { window: w },
                ..
            }) => Some(*w),
            _ => None,
        }) else {
            return false;
        };

        let axis = axis_hint.unwrap_or_else(|| {
            let cell = self.leaf_rect(target_idx, area).unwrap_or(area);
            if cell.width() >= cell.height() {
                SplitAxis::Vertical
            } else {
                SplitAxis::Horizontal
            }
        });

        let parent = self.nodes[target_idx].as_ref().and_then(|n| n.parent);
        let left_idx = self.alloc_node(BspNode {
            parent: Some(target_idx),
            kind: NodeKind::Leaf { window: target_win },
        });
        let right_idx = self.alloc_node(BspNode {
            parent: Some(target_idx),
            kind: NodeKind::Leaf { window },
        });
        self.nodes[target_idx] = Some(BspNode {
            parent,
            kind: NodeKind::Split {
                axis,
                ratio: 0.5,
                left: left_idx,
                right: right_idx,
            },
        });
        self.count += 1;
        true
    }

    /// Removes `window`, promoting its sibling directly into its parent's slot.
    pub fn remove(&mut self, window: WindowId) -> bool {
        let Some(leaf_idx) = self.find_leaf(window) else {
            return false;
        };
        let parent_idx = self.nodes[leaf_idx].as_ref().and_then(|n| n.parent);
        let Some(parent_idx) = parent_idx else {
            // Removing the sole root leaf.
            self.free_node(leaf_idx);
            self.root = None;
            self.count = 0;
            return true;
        };

        let (sibling_idx, grandparent_idx) = match self.nodes[parent_idx].as_ref() {
            Some(BspNode {
                parent,
                kind: NodeKind::Split { left, right, .. },
            }) => {
                let sib = if *left == leaf_idx { *right } else { *left };
                (sib, *parent)
            }
            _ => return false,
        };

        // Free leaf and split parent; promote sibling into grandparent (or root).
        self.free_node(leaf_idx);
        self.free_node(parent_idx);
        if let Some(sib) = self.nodes[sibling_idx].as_mut() {
            sib.parent = grandparent_idx;
        }
        match grandparent_idx {
            Some(gp_idx) => {
                if let Some(BspNode {
                    kind: NodeKind::Split { left, right, .. },
                    ..
                }) = self.nodes[gp_idx].as_mut()
                {
                    if *left == parent_idx {
                        *left = sibling_idx;
                    } else if *right == parent_idx {
                        *right = sibling_idx;
                    }
                }
            }
            None => {
                self.root = Some(sibling_idx);
            }
        }
        self.count = self.count.saturating_sub(1);
        true
    }

    /// Swaps the positions of two windows in the tree without altering split ratios.
    pub fn swap(&mut self, a: WindowId, b: WindowId) -> bool {
        if a == b {
            return false;
        }
        let (Some(ia), Some(ib)) = (self.find_leaf(a), self.find_leaf(b)) else {
            return false;
        };
        if let Some(BspNode {
            kind: NodeKind::Leaf { window },
            ..
        }) = self.nodes[ia].as_mut()
        {
            *window = b;
        }
        if let Some(BspNode {
            kind: NodeKind::Leaf { window },
            ..
        }) = self.nodes[ib].as_mut()
        {
            *window = a;
        }
        true
    }

    /// Toggles the split axis of `window`'s immediate parent split.
    pub fn toggle_split(&mut self, window: WindowId) -> bool {
        let Some(leaf_idx) = self.find_leaf(window) else {
            return false;
        };
        let Some(parent_idx) = self.nodes[leaf_idx].as_ref().and_then(|n| n.parent) else {
            return false;
        };
        if let Some(BspNode {
            kind: NodeKind::Split { axis, .. },
            ..
        }) = self.nodes[parent_idx].as_mut()
        {
            *axis = axis.flip();
            return true;
        }
        false
    }

    /// Adjusts the split ratio of the nearest ancestor split matching `dir.axis()`.
    pub fn resize(&mut self, window: WindowId, dir: Direction, delta: f32) -> bool {
        let Some(mut cur) = self.find_leaf(window) else {
            return false;
        };
        let target_axis = dir.axis();
        while let Some(parent_idx) = self.nodes[cur].as_ref().and_then(|n| n.parent) {
            if let Some(BspNode {
                kind: NodeKind::Split { axis, ratio, left, .. },
                ..
            }) = self.nodes[parent_idx].as_mut()
            {
                if *axis == target_axis {
                    // Expanding toward Right/Down increases left ratio when `cur` is left,
                    // or decreases left ratio when `cur` is right (and vice versa for Left/Up).
                    let is_left = *left == cur;
                    let signed = match (is_left, dir.is_positive()) {
                        (true, true) => delta,
                        (true, false) => -delta,
                        (false, true) => -delta,
                        (false, false) => delta,
                    };
                    let next = (*ratio + signed).clamp(0.15, 0.85);
                    if (next - *ratio).abs() > f32::EPSILON {
                        *ratio = next;
                        return true;
                    }
                    return false;
                }
            }
            cur = parent_idx;
        }
        false
    }

    /// Resets every split ratio in the tree to 0.5.
    pub fn balance(&mut self) -> bool {
        let mut changed = false;
        for node in self.nodes.iter_mut().flatten() {
            if let NodeKind::Split { ratio, .. } = &mut node.kind {
                if (*ratio - 0.5).abs() > f32::EPSILON {
                    *ratio = 0.5;
                    changed = true;
                }
            }
        }
        changed
    }

    /// Computes exact screen rectangles for all leaves in the tree into `out`.
    pub fn compute_placements(&self, params: &LayoutParams, out: &mut Vec<Placement>) {
        out.clear();
        let Some(root) = self.root else {
            return;
        };
        if !params.area.is_valid() {
            return;
        }
        let area = usable_area(params.area, params.gaps, self.count);
        let gap = effective_inner_gap(params.gaps, self.count);
        self.place_rec(root, area, gap, params, out);
    }

    fn place_rec(
        &self,
        idx: usize,
        rect: Rect,
        gap: i32,
        params: &LayoutParams,
        out: &mut Vec<Placement>,
    ) {
        let Some(node) = self.nodes.get(idx).and_then(|n| n.as_ref()) else {
            return;
        };
        match node.kind {
            NodeKind::Leaf { window } => {
                out.push(Placement {
                    window,
                    rect: rect.clamp_min_size(params.min_size, params.area),
                    focused: params.focused == Some(window),
                });
            }
            NodeKind::Split {
                axis,
                ratio,
                left,
                right,
            } => {
                let (l_rect, r_rect) = split_rect(rect, axis, ratio, gap);
                self.place_rec(left, l_rect, gap, params, out);
                self.place_rec(right, r_rect, gap, params, out);
            }
        }
    }

    fn first_leaf(&self, idx: usize) -> usize {
        let mut cur = idx;
        while let Some(BspNode {
            kind: NodeKind::Split { left, .. },
            ..
        }) = self.nodes.get(cur).and_then(|n| n.as_ref())
        {
            cur = *left;
        }
        cur
    }

    /// Computes the approximate rectangle of `target_idx` for aspect-ratio split decisions.
    fn leaf_rect(&self, target_idx: usize, root_area: Rect) -> Option<Rect> {
        let root = self.root?;
        self.find_rect_rec(root, target_idx, root_area)
    }

    fn find_rect_rec(&self, idx: usize, target: usize, rect: Rect) -> Option<Rect> {
        if idx == target {
            return Some(rect);
        }
        let node = self.nodes.get(idx)?.as_ref()?;
        match node.kind {
            NodeKind::Leaf { .. } => None,
            NodeKind::Split {
                axis,
                ratio,
                left,
                right,
            } => {
                let (l, r) = split_rect(rect, axis, ratio, 0);
                self.find_rect_rec(left, target, l)
                    .or_else(|| self.find_rect_rec(right, target, r))
            }
        }
    }

    /// Rebuilds the BSP tree cleanly from a linear list of windows (used when switching
    /// from another layout into BSP if the tree was out of sync).
    pub fn sync_windows(&mut self, windows: &[WindowId], area: Rect) {
        // Remove stale leaves first to preserve existing user split ratios.
        let mut existing = Vec::with_capacity(self.count);
        self.collect_windows(&mut existing);
        for w in existing {
            if !windows.contains(&w) {
                self.remove(w);
            }
        }
        // Insert any new windows.
        for &w in windows {
            if !self.contains(w) {
                let anchor = self.root.map(|r| {
                    let mut list = Vec::new();
                    self.collect_rec(r, &mut list);
                    list.last().copied()
                }).flatten();
                self.insert(w, anchor, None, area);
            }
        }
    }
}
