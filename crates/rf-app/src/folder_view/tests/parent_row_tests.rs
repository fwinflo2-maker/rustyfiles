    use super::{parent_row_holds_keyboard, shows_parent_row};
    use rf_core::Location;
    use std::path::PathBuf;

    #[test]
    fn the_parent_row_is_shown_only_in_a_folder_with_somewhere_to_go_up_to() {
        let folder = Location::Path(PathBuf::from(r"C:\Users\me\Documents"));
        assert!(shows_parent_row(true, &folder));
        assert!(!shows_parent_row(false, &folder), "off by default: the setting decides");
        // a drive's root goes up to This PC, as the Up button does
        assert!(shows_parent_row(true, &Location::Path(PathBuf::from(r"C:\"))));
        assert!(!shows_parent_row(true, &Location::Home));
        assert!(!shows_parent_row(true, &Location::RecycleBin));
        let search = Location::Search { root: PathBuf::from(r"C:\Users"), query: "x".into() };
        assert!(!shows_parent_row(true, &search), "search results are no folder");
    }

    /// With Total Commander's keys, Up from the first item puts the keyboard on ".." although items are marked (the marks stay);
    /// without them a selection still means the keyboard is on items.
    #[test]
    fn the_parent_row_keeps_the_keyboard_over_marks_only_in_total_commanders_keys() {
        // put there, no cursor, nothing marked: held with or without the keys
        assert!(parent_row_holds_keyboard(true, true, true, false, true));
        assert!(parent_row_holds_keyboard(true, true, true, true, true));
        // items marked: held in Total Commander's keys, not otherwise
        assert!(parent_row_holds_keyboard(true, true, false, true, true));
        assert!(!parent_row_holds_keyboard(true, true, false, false, true));
        // an item with the cursor, a rename, or never put there: not held
        assert!(!parent_row_holds_keyboard(true, false, false, true, true));
        assert!(!parent_row_holds_keyboard(true, true, true, true, false));
        assert!(!parent_row_holds_keyboard(false, true, true, true, true));
    }
