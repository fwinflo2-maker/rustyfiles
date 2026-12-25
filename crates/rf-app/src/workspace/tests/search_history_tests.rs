    use super::search_history_step;

    #[test]
    fn the_arrow_keys_walk_the_previous_searches_and_wrap() {
        // three searches and the clear row
        assert_eq!(search_history_step(None, 4, true), Some(0), "down starts at the first search");
        assert_eq!(search_history_step(None, 4, false), Some(3), "up starts at the clear row");
        assert_eq!(search_history_step(Some(0), 4, true), Some(1));
        assert_eq!(search_history_step(Some(3), 4, true), Some(0), "down past the clear row wraps to the top");
        assert_eq!(search_history_step(Some(0), 4, false), Some(3), "up past the first search wraps to the clear row");
        assert_eq!(search_history_step(Some(2), 4, false), Some(1));
        assert_eq!(search_history_step(None, 0, true), None, "no list, no highlight");
    }
