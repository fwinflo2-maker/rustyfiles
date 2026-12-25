    use super::{CtrlDouble, FirstClick, completes_double, ctrl_double_action, is_second_click};

    #[test]
    fn quick_clicks_pair_up_as_windows_counts_them() {
        assert_eq!((1..=6).map(is_second_click).collect::<Vec<_>>(), [false, true, false, true, false, true]);
    }

    fn first(load: u64, name: Option<&str>) -> FirstClick {
        FirstClick { load, name: name.map(Into::into) }
    }

    #[test]
    fn a_double_click_is_two_clicks_on_the_same_thing_in_the_same_listing() {
        let on_msi = first(7, Some("MSI"));
        assert!(completes_double(Some(&on_msi), 7, Some("MSI")));
        // the first click was made before this listing was shown (it opened the drive from the Home page)
        assert!(!completes_double(Some(&on_msi), 8, Some("MSI")));
        assert!(!completes_double(None, 8, Some("MSI")), "no first click here at all");
        // the same listing, another entry (the list moved under the pointer between the clicks)
        assert!(!completes_double(Some(&on_msi), 7, Some("Program Files")));
        // the empty area: both clicks on it, in this listing
        let on_empty = first(7, None);
        assert!(completes_double(Some(&on_empty), 7, None));
        assert!(!completes_double(Some(&on_empty), 8, None), "the folder was just opened: it is not left again");
        assert!(!completes_double(Some(&on_msi), 7, None) && !completes_double(Some(&on_empty), 7, Some("MSI")), "a row and the empty area are not the same thing");
    }

    #[test]
    fn ctrl_double_on_a_folder_opens_a_new_tab_discussion_3256() {
        assert_eq!(ctrl_double_action(true, true, true, false, true), CtrlDouble::NewTab, "discussion 3256: Ctrl+double-click on a folder opens a new tab");
    }

    #[test]
    fn ctrl_double_on_a_file_falls_through_to_the_ordinary_open_discussion_3256() {
        assert_eq!(ctrl_double_action(true, true, true, false, false), CtrlDouble::OpenEntry, "discussion 3256: Ctrl+double-click on a file is the ordinary open");
    }

    #[test]
    fn ctrl_double_in_a_picker_is_not_intercepted_discussion_3256() {
        assert_eq!(ctrl_double_action(true, true, true, true, true), CtrlDouble::Ordinary, "discussion 3256: an Open/Save picker keeps its ordinary behaviour");
        assert_eq!(ctrl_double_action(true, true, true, true, false), CtrlDouble::Ordinary, "discussion 3256: an Open/Save picker keeps its ordinary behaviour");
    }

    #[test]
    fn without_ctrl_there_is_no_ctrl_double_gesture_discussion_3256() {
        assert_eq!(ctrl_double_action(true, false, true, false, true), CtrlDouble::Ordinary, "discussion 3256: a plain double-click is not a Ctrl gesture");
        assert_eq!(ctrl_double_action(true, false, true, false, false), CtrlDouble::Ordinary, "discussion 3256: a plain double-click is not a Ctrl gesture");
    }

    #[test]
    fn ctrl_double_needs_the_second_click_a_single_ctrl_click_only_picks_discussion_3256() {
        assert_eq!(ctrl_double_action(true, true, false, false, true), CtrlDouble::Ordinary, "discussion 3256: Ctrl alone only picks items, as in Explorer");
        assert_eq!(ctrl_double_action(true, true, false, false, false), CtrlDouble::Ordinary, "discussion 3256: Ctrl alone only picks items, as in Explorer");
    }

    #[test]
    fn ctrl_double_turned_off_in_settings_is_no_gesture_discussion_3256() {
        assert_eq!(ctrl_double_action(false, true, true, false, true), CtrlDouble::Ordinary, "discussion 3256: with the gesture off, Ctrl+double-click on a folder only picks, as in Explorer");
        assert_eq!(ctrl_double_action(false, true, true, false, false), CtrlDouble::Ordinary, "discussion 3256: with the gesture off, Ctrl+double-click on a file is not intercepted either");
    }
