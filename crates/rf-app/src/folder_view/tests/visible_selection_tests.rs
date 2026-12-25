use super::retain_visible_selection;
use std::collections::HashSet;

#[test]
fn a_single_selected_entry_is_kept_only_when_visible() {
    for visible in [&[][..], &[1, 3, 9][..], &[9, 5, 3, 5][..], &[5][..]] {
        let mut selected = HashSet::from([5]);
        retain_visible_selection(&mut selected, visible);
        assert_eq!(selected, visible.iter().copied().filter(|&i| i == 5).collect());
    }
    let mut selected = HashSet::from([u32::MAX]);
    retain_visible_selection(&mut selected, &[0, 5, 7]);
    assert!(selected.is_empty());
}

#[test]
fn no_selection_and_multiple_selections_keep_the_old_intersection() {
    let mut selected = HashSet::new();
    retain_visible_selection(&mut selected, &[1, 2]);
    assert!(selected.is_empty());
    let mut selected = HashSet::from([1, 5, 7, u32::MAX]);
    retain_visible_selection(&mut selected, &[9, 5, 1, 5]);
    assert_eq!(selected, HashSet::from([1, 5]));
}

#[test]
fn a_large_selection_keeps_only_what_is_visible() {
    let visible: Vec<u32> = (0..20_000).map(|i| i * 2).collect();
    let mut selected: HashSet<u32> = (0..30_000).filter(|i| i % 3 == 0).collect();
    let expected: HashSet<u32> = selected.iter().copied().filter(|e| visible.contains(e)).collect();
    retain_visible_selection(&mut selected, &visible);
    assert_eq!(selected, expected);
    // an out-of-range index (and u32::MAX) is dropped without growing a huge buffer
    let mut selected = HashSet::from([1, 2, 3, 4, 5, 6, 7, 8, 9, u32::MAX]);
    retain_visible_selection(&mut selected, &[1, 3, 5, 7, 9]);
    assert_eq!(selected, HashSet::from([1, 3, 5, 7, 9]));
    let mut selected: HashSet<u32> = (0..20).collect();
    retain_visible_selection(&mut selected, &[]);
    assert!(selected.is_empty());
}
