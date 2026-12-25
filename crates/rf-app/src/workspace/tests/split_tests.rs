    use super::{SPLIT_MAX, SPLIT_MIN, split_share};

    #[test]
    fn the_divider_follows_the_pointer_and_stops_before_a_pane_is_gone() {
        assert_eq!(split_share(600.0, 100.0, 1000.0), 0.5);
        assert_eq!(split_share(350.0, 100.0, 1000.0), 0.25);
        assert_eq!(split_share(0.0, 100.0, 1000.0), SPLIT_MIN);
        assert_eq!(split_share(5000.0, 100.0, 1000.0), SPLIT_MAX);
        assert_eq!(split_share(10.0, 0.0, 0.0), 0.5, "a tab with no size yet");
    }
