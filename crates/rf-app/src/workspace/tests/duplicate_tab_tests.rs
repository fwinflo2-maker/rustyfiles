    use super::duplicate_tabs;

    #[test]
    fn of_tabs_that_show_the_same_the_one_in_front_or_the_first_stays() {
        assert_eq!(duplicate_tabs(&["a", "b", "a", "c", "a"], 3), vec![2, 4]);
        assert_eq!(duplicate_tabs(&["a", "b", "a", "c", "a"], 2), vec![0, 4], "the tab in front stays");
        assert!(duplicate_tabs(&["a", "b", "c"], 0).is_empty());
        assert_eq!(duplicate_tabs(&[("a", None), ("a", Some("b")), ("a", None)], 1), vec![2], "a dual tab differs from a single one");
    }
