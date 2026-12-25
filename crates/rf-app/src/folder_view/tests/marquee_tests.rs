    use super::{can_marquee, marquee_reach, marquee_scroll_speed};

    #[test]
    fn an_empty_or_failed_listing_has_no_selection_box() {
        assert!(!can_marquee(false, 0));
        assert!(!can_marquee(true, 0));
        assert!(!can_marquee(true, 3));
        assert!(can_marquee(false, 1));
    }

    const AREA: (f32, f32, f32, f32) = (240., 130., 1000., 650.);

    #[test]
    fn inside_the_list_the_box_reaches_the_pointer_and_nothing_scrolls() {
        assert_eq!(marquee_reach((500., 300.), AREA), ((500., 300.), 0.));
        assert_eq!(marquee_scroll_speed(0.), 0.);
    }

    #[test]
    fn beside_the_list_the_box_stops_at_its_edge() {
        // over the sidebar, and right of the window
        assert_eq!(marquee_reach((40., 300.), AREA), ((240., 300.), 0.));
        assert_eq!(marquee_reach((1900., 300.), AREA), ((1000., 300.), 0.));
    }

    #[test]
    fn above_and_below_the_list_it_stops_at_the_edge_and_the_list_scrolls_that_way() {
        let (at, over) = marquee_reach((500., 100.), AREA);
        assert_eq!((at, over), ((500., 130.), -30.));
        assert!(marquee_scroll_speed(over) < 0., "up");
        let (at, over) = marquee_reach((-20., 900.), AREA);
        assert_eq!((at, over), ((240., 650.), 250.));
        assert!(marquee_scroll_speed(over) > 0., "down");
        // quicker the further out, within limits
        assert!(marquee_scroll_speed(200.) > marquee_scroll_speed(30.));
        assert_eq!(marquee_scroll_speed(1.), 240.);
        assert_eq!(marquee_scroll_speed(-5000.), -3000.);
    }
