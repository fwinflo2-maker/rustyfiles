    use super::{PaneCard, pane_card_on_hover};

    #[test]
    fn the_card_folds_out_once_and_follows_the_pointer_along_the_tabs() {
        let a = pane_card_on_hover(None, 1, true, 1);
        assert_eq!(a, Some(PaneCard { tab: 1, open: true, grow: true, serial: 1 }), "from outside: it folds out");
        // onto the tab beside it: the same card moves over without folding out again (no flicker)
        let b = pane_card_on_hover(a, 2, true, 2);
        assert_eq!(b, Some(PaneCard { tab: 2, open: true, grow: false, serial: 2 }));
        // the late "left" of the first tab changes nothing
        assert_eq!(pane_card_on_hover(b, 1, false, 3), b);
        // leaving the tab whose card is open folds it away; coming back while it folds takes it up again at once
        let closing = pane_card_on_hover(b, 2, false, 4);
        assert_eq!(closing, Some(PaneCard { tab: 2, open: false, grow: false, serial: 4 }));
        assert_eq!(pane_card_on_hover(closing, 3, true, 5), Some(PaneCard { tab: 3, open: true, grow: false, serial: 5 }));
        assert_eq!(pane_card_on_hover(None, 3, false, 6), None, "no card: leaving opens none");
    }
