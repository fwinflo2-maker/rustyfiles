    use super::{LocationWay, location_way};

    #[test]
    fn ctrl_opens_a_new_tab_shift_a_new_window_and_nothing_here() {
        assert_eq!(location_way(false, false), LocationWay::Here);
        assert_eq!(location_way(true, false), LocationWay::NewTab);
        assert_eq!(location_way(false, true), LocationWay::NewWindow);
        assert_eq!(location_way(true, true), LocationWay::NewWindow, "Shift wins");
    }
