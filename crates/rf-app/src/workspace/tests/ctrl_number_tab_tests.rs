    use super::tab_index_for_number;

    #[test]
    fn disabled_returns_none_for_all_numbers() {
        for num in 1..=9 {
            assert_eq!(tab_index_for_number(num, 12, false, true), None);
            assert_eq!(tab_index_for_number(num, 12, false, false), None);
        }
    }

    #[test]
    fn numbers_one_to_eight_jump_to_matching_tab_when_in_range() {
        for num in 1..=8 {
            assert_eq!(tab_index_for_number(num, 8, true, true), Some(num - 1));
            assert_eq!(tab_index_for_number(num, 8, true, false), Some(num - 1));
        }
        assert_eq!(tab_index_for_number(4, 3, true, true), None);
        assert_eq!(tab_index_for_number(8, 5, true, false), None);
    }

    #[test]
    fn ctrl_9_respects_last_tab_option() {
        assert_eq!(tab_index_for_number(9, 3, true, true), Some(2));
        assert_eq!(tab_index_for_number(9, 12, true, true), Some(11));
        assert_eq!(tab_index_for_number(9, 5, true, false), None);
        assert_eq!(tab_index_for_number(9, 8, true, false), None);
        assert_eq!(tab_index_for_number(9, 9, true, false), Some(8));
        assert_eq!(tab_index_for_number(9, 12, true, false), Some(8));
    }

    #[test]
    fn edge_cases_return_none() {
        assert_eq!(tab_index_for_number(1, 0, true, true), None);
        assert_eq!(tab_index_for_number(0, 5, true, true), None);
        assert_eq!(tab_index_for_number(10, 12, true, true), None);
    }
