    use super::{Row, display_row_selected};

    #[test]
    fn a_header_breaks_a_run_of_selected_rows() {
        // "Today": two items, then "Earlier": one item (all three selected)
        let rows = vec![
            Row::Header("Today".into(), 2),
            Row::Item(0),
            Row::Item(1),
            Row::Header("Earlier".into(), 1),
            Row::Item(2),
        ];
        let visible = [10, 11, 12];
        let selected: std::collections::HashSet<u32> = [10, 11, 12].into_iter().collect();
        assert!(!display_row_selected(&rows, &visible, &selected, true, 0), "the heading is not a selected item");
        assert!(display_row_selected(&rows, &visible, &selected, true, 1));
        assert!(display_row_selected(&rows, &visible, &selected, true, 2));
        assert!(!display_row_selected(&rows, &visible, &selected, true, 3), "the next group's heading breaks the run");
        assert!(display_row_selected(&rows, &visible, &selected, true, 4));
    }

    #[test]
    fn ungrouped_rows_are_adjacent_by_visible_index() {
        let visible = [3, 7, 9];
        let selected: std::collections::HashSet<u32> = [3, 7].into_iter().collect();
        assert!(display_row_selected(&[], &visible, &selected, false, 0));
        assert!(display_row_selected(&[], &visible, &selected, false, 1));
        assert!(!display_row_selected(&[], &visible, &selected, false, 2));
        assert!(!display_row_selected(&[], &visible, &selected, false, 3));
    }
