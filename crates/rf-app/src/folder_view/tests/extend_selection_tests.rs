    use std::collections::HashSet;

    use super::{Entry, add_between, extend_range, patch_entries, remapped_place, restored_place, select_between};

    #[test]
    fn ctrl_shift_adds_a_second_run_to_the_first() {
        let visible: Vec<u32> = (0..20).collect();
        let mut sel = HashSet::new();
        select_between(&mut sel, &visible, 1, 3);
        sel.insert(8); // a Ctrl click, the anchor goes there
        let cursor = add_between(&mut sel, &visible, 8, 11);
        let mut out: Vec<u32> = sel.into_iter().collect();
        out.sort_unstable();
        assert_eq!(out, [1, 2, 3, 8, 9, 10, 11]);
        assert_eq!(cursor, 11);
    }

    fn selected(from: usize, to: usize, n: u32) -> (Vec<u32>, usize) {
        let visible: Vec<u32> = (0..n).collect();
        let mut sel = HashSet::new();
        let cursor = select_between(&mut sel, &visible, from, to);
        let mut out: Vec<u32> = sel.into_iter().collect();
        out.sort_unstable();
        (out, cursor)
    }

    #[test]
    fn shift_home_and_shift_end_take_the_anchor_to_the_start_or_the_end() {
        assert_eq!(selected(5, 0, 20), ((0..=5).collect(), 0), "the selection runs up to the current item, which keeps the keyboard");
        assert_eq!(selected(5, 19, 20), ((5..20).collect(), 19));
        assert_eq!(selected(0, 19, 20), ((0..20).collect(), 19), "everything, from the first item");
    }

    #[test]
    fn an_extending_move_with_nothing_selected_takes_the_whole_list_or_only_the_end_it_reaches() {
        // (no anchor and no item under the keyboard: the edge the move comes from is the side it stops on)
        assert_eq!(selected(0, 0, 20), ((0..=0).collect(), 0));
        assert_eq!(selected(19, 19, 20), ((19..=19).collect(), 19));
        // one item in the list
        assert_eq!(selected(0, 0, 1), ((0..=0).collect(), 0));
        // nothing to select at all
        assert_eq!(selected(0, 0, 0), (vec![], 0));
    }

    #[test]
    fn a_range_given_either_way_round_is_the_same_selection() {
        assert_eq!(extend_range(2, 6), extend_range(6, 2));
        assert_eq!(extend_range(2, 6).collect::<Vec<_>>(), vec![2, 3, 4, 5, 6]);
        assert_eq!(extend_range(3, 3).collect::<Vec<_>>(), vec![3]);
    }

    #[test]
    fn the_keyboard_place_follows_its_file_when_the_shown_order_changes() {
        // Issue 2130: the selected file stood last and a new order put it first. The old place stayed last so Down did nothing.
        assert_eq!(remapped_place(Some((2, Some(2))), &[2, 1, 0]), Some(0));
        assert_eq!(remapped_place(Some((0, Some(0))), &[2, 1, 0]), Some(2));
        assert_eq!(remapped_place(Some((2, Some(2))), &[0, 1]), Some(1));
        assert_eq!(remapped_place(Some((2, Some(2))), &[]), None);
        assert_eq!(remapped_place(None, &[0, 1]), None);
    }

    #[test]
    fn deleting_a_focused_file_keeps_the_pre_swap_row_instead_of_following_the_reused_entry_index() {
        // Issue 3659: `old_entries` is in disk order ("a.txt" at 0, "z.txt" at 1, "b.txt" at 2, "c.txt" at 3),
        // sorted by name as visible = [0 ("a.txt"), 2 ("b.txt"), 3 ("c.txt"), 1 ("z.txt")].
        // Removing "a.txt" shifts "z.txt" into entry index 0, which stands at the END of `new_visible`.
        let file = |name| Entry::new(name, rf_core::EntryKind::File, 1, 1, 0, 0);
        let old_entries = vec![file("a.txt"), file("z.txt"), file("b.txt"), file("c.txt")];
        let patch = patch_entries(&old_entries, vec![("a.txt".into(), None)], None);
        // Sorted by name after patch: "b.txt" (1), "c.txt" (2), "z.txt" (0).
        let new_visible = [1u32, 2, 0];
        // Looking up the old entry index (0) in `new_visible` via `remapped_place` jumps to the end (row 2, "z.txt").
        assert_eq!(remapped_place(Some((0, Some(0))), &new_visible), Some(2));
        // Restoring from the pre-swap row stays at row 0 ("b.txt").
        assert_eq!(restored_place(Some("a.txt"), Some(0), &patch.fresh, &new_visible), Some(0));
        // Deleting the last visible item clamps to the new last row.
        assert_eq!(restored_place(Some("removed.txt"), Some(3), &patch.fresh, &new_visible), Some(2));
        // A surviving item follows its name even when its row shifts.
        assert_eq!(restored_place(Some("z.txt"), Some(3), &patch.fresh, &new_visible), Some(2));
        assert_eq!(restored_place(Some("b.txt"), Some(1), &patch.fresh, &new_visible), Some(0));
        // Empty new list or absent prior cursor yields None.
        assert_eq!(restored_place(Some("a.txt"), Some(0), &patch.fresh, &[]), None);
        assert_eq!(restored_place(None, None, &patch.fresh, &new_visible), None);
    }

    #[test]
    fn shift_page_down_and_shift_page_up_take_a_page_of_items() {
        use super::PAGE_STEP;
        // (a page is what PageUp / PageDown move without Shift: 20 items)
        assert_eq!(PAGE_STEP, 20);
        assert_eq!(selected(5, 5 + PAGE_STEP as usize, 100), ((5..=25).collect(), 25), "the anchor and a page down, 21 items");
        assert_eq!(selected(50, 50 - PAGE_STEP as usize, 100), ((30..=50).collect(), 30));
        // near the end it stops at the last item rather than past it
        assert_eq!(selected(95, 99, 100), ((95..100).collect(), 99));
    }
