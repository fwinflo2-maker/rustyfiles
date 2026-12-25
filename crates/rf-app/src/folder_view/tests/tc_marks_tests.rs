    use super::{cursor_outline, space_target, toggle_all, toggle_mark};
    use std::collections::HashSet;

    #[test]
    fn star_marks_all_then_all_off() {
        let visible = [3u32, 5, 8];
        let mut s: HashSet<u32> = HashSet::new();
        toggle_all(&visible, &mut s);
        assert_eq!(s.len(), 3, "nothing marked: all");
        toggle_all(&visible, &mut s);
        assert!(s.is_empty(), "all marked: none");
        s.insert(5);
        toggle_all(&visible, &mut s);
        assert_eq!(s.len(), 3, "some marked: all");
        // a mark of an item the filter hides does not count; the result is the shown ones
        let mut s: HashSet<u32> = [3, 5, 8, 99].into_iter().collect();
        toggle_all(&visible, &mut s);
        assert!(s.is_empty());
        let mut s: HashSet<u32> = HashSet::new();
        toggle_all(&[], &mut s);
        assert!(s.is_empty(), "an empty list stays empty");
    }

    #[test]
    fn space_toggles_only_the_item_under_the_cursor() {
        let mut s: HashSet<u32> = [1, 2].into_iter().collect();
        toggle_mark(&mut s, 2);
        assert_eq!(s, [1].into_iter().collect(), "the one is unmarked, the other stays");
        toggle_mark(&mut s, 4);
        assert_eq!(s.len(), 2);
        assert_eq!(space_target(Some(2), 5), Some(2));
        assert_eq!(space_target(None, 5), Some(0), "nothing under the keyboard: the first");
        assert_eq!(space_target(Some(9), 3), Some(2));
        assert_eq!(space_target(None, 0), None);
    }

    #[test]
    fn the_cursor_has_an_outline_on_a_marked_row_only_in_total_commanders_keys() {
        assert!(cursor_outline(true, true, 1, true, true), "TC: the cursor on the one marked item");
        assert!(!cursor_outline(true, true, 1, true, false), "upstream: one item selected, no outline");
        assert!(cursor_outline(true, true, 3, false, false), "several marked: as always");
        assert!(cursor_outline(true, false, 2, true, false), "a walk onto an unmarked item");
        assert!(!cursor_outline(false, true, 3, true, true), "not the cursor's row");
    }
