    use super::recent_time_width;

    #[test]
    fn keeps_stock_minimum_for_short_or_empty_timestamps() {
        assert_eq!(recent_time_width(0.), 130.);
        assert_eq!(recent_time_width(95.4), 130.);
        assert_eq!(recent_time_width(126.), 130.);
        assert_eq!(recent_time_width(f32::NAN), 130.);
    }

    #[test]
    fn grows_for_wider_locale_timestamps_with_rounding_margin() {
        assert_eq!(recent_time_width(126.1), 131.);
        assert_eq!(recent_time_width(148.2), 153.);
        assert_eq!(recent_time_width(195.0), 199.);
    }

    #[test]
    fn caps_extreme_timestamps() {
        assert_eq!(recent_time_width(256.0), 260.);
        assert_eq!(recent_time_width(400.0), 260.);
    }
