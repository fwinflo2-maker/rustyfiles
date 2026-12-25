// (no `use super::*`: it brings gpui's own `test` attribute in and `#[test]` then recurses)
use super::SelectionSummaryCache;
use rf_core::entry::{Entry, EntryKind};
use std::collections::HashSet;

fn fake_entry(name: &str, size: u64, is_dir: bool) -> Entry {
    let kind = if is_dir { EntryKind::Dir } else { EntryKind::File };
    Entry::new(name, kind, size, 0, 0, 0)
}

#[test]
fn selection_summary_cache_reuses_and_invalidates_on_gen_changes() {
    let mut entries = vec![
        fake_entry("a.txt", 100, false),
        fake_entry("b.txt", 250, false),
        fake_entry("dir", 0, true),
    ];
    let cache = SelectionSummaryCache::default();
    let mut selected = HashSet::new();

    // Empty selection returns zeroed summary without touching entries.
    assert_eq!(cache.get_or_compute(0, 0, &selected, &entries), (0, 0, false));

    // Initial selection computes exact totals and caches them.
    selected.insert(0);
    assert_eq!(cache.get_or_compute(1, 0, &selected, &entries), (1, 100, false));

    // Same (selection_gen, entries_gen) returns cached value without rescanning entries.
    entries[0].size = 999;
    assert_eq!(cache.get_or_compute(1, 0, &selected, &entries), (1, 100, false));

    // Bumping entries_gen invalidates cache (e.g. after apply_dir_sizes updates sizes).
    assert_eq!(cache.get_or_compute(1, 1, &selected, &entries), (1, 999, false));

    // 1-for-1 replacement keeps selected.len() == 1; bumping selection_gen must invalidate.
    selected.remove(&0);
    selected.insert(2);
    assert_eq!(cache.get_or_compute(2, 1, &selected, &entries), (1, 0, true));

    // Multi-item selection sums sizes and reports has_dir accurately.
    selected.insert(1);
    assert_eq!(cache.get_or_compute(3, 1, &selected, &entries), (2, 250, true));
}
