    use super::{Pane, next_pane};

    #[test]
    fn tab_goes_round_the_address_bar_the_tree_and_the_list() {
        assert_eq!(next_pane(Pane::List, true, true, false), Pane::Address);
        assert_eq!(next_pane(Pane::Address, true, true, false), Pane::Tree);
        assert_eq!(next_pane(Pane::Tree, true, true, false), Pane::List);
        assert_eq!(next_pane(Pane::List, false, true, false), Pane::Tree);
        assert_eq!(next_pane(Pane::Address, false, true, false), Pane::List);
        assert_eq!(next_pane(Pane::Address, true, false, false), Pane::List, "no tree on screen: it is skipped");
        assert_eq!(next_pane(Pane::List, false, false, false), Pane::Address);
    }

    /// The Open / Save dialog: from the list Tab goes to the name box, as in Windows' own dialog, and Shift+Tab from the box back to
    /// the list.
    #[test]
    fn in_the_dialog_tab_from_the_list_reaches_the_name_box() {
        assert_eq!(next_pane(Pane::List, true, true, true), Pane::Name);
        assert_eq!(next_pane(Pane::List, true, false, true), Pane::Name);
        assert_eq!(next_pane(Pane::Name, false, true, true), Pane::List);
        assert_eq!(next_pane(Pane::Name, true, false, true), Pane::Address, "the box is the last stop: it goes round");
        assert_eq!(next_pane(Pane::Address, false, true, true), Pane::Name);
    }
