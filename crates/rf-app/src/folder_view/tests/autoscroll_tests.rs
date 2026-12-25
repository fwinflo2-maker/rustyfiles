    #[test]
    fn the_list_stands_still_near_the_spot_and_runs_faster_farther_away() {
        assert_eq!(super::autoscroll_speed(0.), 0.);
        assert_eq!(super::autoscroll_speed(10.), 0.);
        assert_eq!(super::autoscroll_speed(-10.), 0.);
        assert_eq!(super::autoscroll_speed(15.), 0., "the edge of the circle");
        let (near, far) = (super::autoscroll_speed(40.), super::autoscroll_speed(200.));
        assert!(near > 0. && far > near, "{near} {far}");
        assert_eq!(super::autoscroll_speed(-200.), -far, "above: the same speed upwards");
        // no ceiling: the window's edge has to fly, as it does in a browser
        assert!(super::autoscroll_speed(5000.) > super::autoscroll_speed(500.) * 10.);
    }

    /// 2026-12-07: the wheel click's scroll was not smooth - it stepped on a timer instead of a frame. A frame's step is the same
    /// number of pixels a second at any refresh rate, and a late frame is still one step of that speed, not a jump.
    #[test]
    fn the_auto_scroll_keeps_its_speed_whatever_the_frame_rate() {
        use std::time::Duration;
        let speed = |dt: Duration| super::autoscroll_frame_step(200., dt) / dt.as_secs_f32();
        let (at_60, at_144) = (speed(Duration::from_secs_f32(1. / 60.)), speed(Duration::from_secs_f32(1. / 144.)));
        assert!((at_60 - at_144).abs() < 1., "{at_60} {at_144} pixels a second");
        // a frame that took half a second waits no longer than a 50 ms one
        assert_eq!(super::autoscroll_frame_step(200., Duration::from_millis(50)), super::autoscroll_frame_step(200., Duration::from_millis(500)));
    }

    #[test]
    fn downloads_are_kept_only_on_their_own_page() {
        use std::path::PathBuf;
        assert!(super::downloads_kept(&super::Location::Downloads));
        assert!(!super::downloads_kept(&super::Location::DiskUsage(PathBuf::from("C:\\"))));
        assert!(!super::downloads_kept(&super::Location::Home));
        assert!(!super::downloads_kept(&super::Location::Path(PathBuf::from("C:\\"))));
    }

    /// Discord, 2026-12-04: a drag near the list's top or bottom edge scrolls it, faster nearer the edge; the middle stays still.
    #[test]
    fn a_drag_near_an_edge_scrolls_the_list_and_the_middle_does_not() {
        let h = 600.;
        assert_eq!(super::drag_edge_speed(300., h), 0., "the middle");
        assert!(super::drag_edge_speed(2., h) < 0., "the top edge scrolls up");
        assert!(super::drag_edge_speed(598., h) > 0., "the bottom edge scrolls down");
        assert!(super::drag_edge_speed(2., h).abs() > super::drag_edge_speed(40., h).abs(), "faster nearer the edge");
        assert_eq!(super::drag_edge_speed(60., h), 0., "outside the band");
        // a short list keeps a middle that takes a drop
        assert_eq!(super::drag_edge_speed(50., 100.), 0.);
    }
