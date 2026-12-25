    use super::{Ring, next_ring, sidebar_step, tabbar_step};

    #[test]
    fn tab_goes_round_the_tab_bar_the_tree_and_both_panes() {
        let fwd = |r| next_ring(r, true, true, true, true, true);
        assert_eq!(fwd(Ring::Tabs), Ring::Tree);
        assert_eq!(fwd(Ring::Tree), Ring::Left);
        assert_eq!(fwd(Ring::Left), Ring::Right);
        assert_eq!(fwd(Ring::Right), Ring::Tabs);
        assert_eq!(next_ring(Ring::Tabs, false, true, true, true, true), Ring::Right, "Shift+Tab goes the other way");
        // what is not there is skipped: no sidebar, no second pane, the tabs in the column at the left
        assert_eq!(next_ring(Ring::Tabs, true, true, false, false, false), Ring::Left);
        assert_eq!(next_ring(Ring::Left, true, true, false, false, false), Ring::Tabs);
        assert_eq!(next_ring(Ring::Left, true, false, false, false, false), Ring::Left, "the list alone: Tab stays there");
        assert_eq!(next_ring(Ring::Right, true, true, true, true, false), Ring::Tabs, "a pane closed meanwhile: on from where it was");
    }

    #[test]
    fn with_the_tree_off_the_sidebars_places_are_the_stop() {
        let fwd = |r| next_ring(r, true, true, false, true, true);
        assert_eq!(fwd(Ring::Tabs), Ring::Places);
        assert_eq!(fwd(Ring::Places), Ring::Left);
        assert_eq!(next_ring(Ring::Left, false, true, false, true, true), Ring::Places, "Shift+Tab from the list");
        // the tree shown: it is the sidebar's stop, not the places
        assert_eq!(next_ring(Ring::Tabs, true, true, true, true, false), Ring::Tree);
        // Up and Down stop at the ends, Home and End go there
        assert_eq!(sidebar_step(0, 5, "up"), Some(0));
        assert_eq!(sidebar_step(0, 5, "down"), Some(1));
        assert_eq!(sidebar_step(4, 5, "down"), Some(4));
        assert_eq!(sidebar_step(2, 5, "home"), Some(0));
        assert_eq!(sidebar_step(2, 5, "end"), Some(4));
        assert_eq!(sidebar_step(9, 5, "up"), Some(3), "a row past the last one (the sidebar got shorter) starts from the last");
        assert_eq!(sidebar_step(0, 0, "down"), None);
        assert_eq!(sidebar_step(0, 5, "left"), None);
    }

    #[test]
    fn the_tab_bars_ring_moves_round_the_tabs() {
        assert_eq!(tabbar_step(1, 4, "left"), Some(0));
        assert_eq!(tabbar_step(0, 4, "left"), Some(3));
        assert_eq!(tabbar_step(3, 4, "right"), Some(0));
        assert_eq!(tabbar_step(2, 4, "home"), Some(0));
        assert_eq!(tabbar_step(0, 4, "end"), Some(3));
        assert_eq!(tabbar_step(9, 4, "left"), Some(2), "a ring past the last tab (one closed) starts from the last");
        assert_eq!(tabbar_step(0, 4, "up"), None);
        assert_eq!(tabbar_step(0, 0, "right"), None);
    }
