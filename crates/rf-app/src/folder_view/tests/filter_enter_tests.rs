    use super::{FilterEnter, filter_enter_target, hand_cursor, home_tile_opens_on_single_click};
    use crate::settings::ClickPref;
    use std::collections::HashSet;

    #[test]
    fn enter_without_arrows_selects_first_result_not_old_selection() {
        let visible = [12, 4, 9];
        for selected in [HashSet::new(), HashSet::from([4]), HashSet::from([99])] {
            assert_eq!(filter_enter_target(&visible, &selected, false, |_| false), Some(FilterEnter::SelectFirst));
        }
    }

    #[test]
    fn enter_after_arrows_opens_the_single_visible_selection() {
        let visible = [12, 4, 9];
        assert_eq!(filter_enter_target(&visible, &HashSet::from([4]), true, |_| false), Some(FilterEnter::OpenSelected(4)));
        assert_eq!(filter_enter_target(&visible, &HashSet::from([12]), true, |_| false), Some(FilterEnter::OpenSelected(12)));
    }

    #[test]
    fn enter_after_arrows_falls_back_if_selection_is_not_single_and_visible() {
        let visible = [12, 4, 9];
        for selected in [HashSet::new(), HashSet::from([99]), HashSet::from([4, 9])] {
            assert_eq!(filter_enter_target(&visible, &selected, true, |_| false), Some(FilterEnter::SelectFirst));
            assert_eq!(filter_enter_target(&visible, &selected, true, |_| true), Some(FilterEnter::OpenFirst(12)));
        }
    }

    #[test]
    fn enter_with_no_results_does_nothing_even_after_arrows() {
        for arrow_used in [false, true] {
            assert_eq!(filter_enter_target(&[], &HashSet::new(), arrow_used, |_| panic!("no result")), None);
            assert_eq!(filter_enter_target(&[], &HashSet::from([4]), arrow_used, |_| panic!("no result")), None);
        }
    }

    #[test]
    fn enter_without_arrows_respects_single_click_for_the_first_item() {
        let visible = [12, 4, 9];
        let selected = HashSet::from([4]);
        // The predicate is the existing single-click policy for this entry.
        assert_eq!(filter_enter_target(&visible, &selected, false, |ei| ei == 12), Some(FilterEnter::OpenFirst(12)));
        assert_eq!(filter_enter_target(&visible, &selected, false, |ei| ei == 4), Some(FilterEnter::SelectFirst));
    }

    #[test]
    fn second_enter_opens_the_first_result_the_first_enter_selected() {
        let visible = [12, 4, 9];
        assert_eq!(filter_enter_target(&visible, &HashSet::new(), false, |_| false), Some(FilterEnter::SelectFirst));
        // the workspace then treats the first result as chosen, as after the arrows
        assert_eq!(filter_enter_target(&visible, &HashSet::from([12]), true, |_| false), Some(FilterEnter::OpenSelected(12)));
    }

    #[test]
    fn the_hand_shows_only_where_one_click_opens() {
        assert!(!hand_cursor(ClickPref::Never, true));
        assert!(!hand_cursor(ClickPref::Never, false));
        assert!(hand_cursor(ClickPref::Folders, true));
        assert!(!hand_cursor(ClickPref::Folders, false));
        assert!(hand_cursor(ClickPref::Always, true));
        assert!(hand_cursor(ClickPref::Always, false));
        // Home only (issue 3544): folder views stay double click, Home tiles open on one click.
        assert!(!hand_cursor(ClickPref::Home, true));
        assert!(!hand_cursor(ClickPref::Home, false));
        assert!(home_tile_opens_on_single_click(ClickPref::Home));
        assert!(home_tile_opens_on_single_click(ClickPref::Folders));
        assert!(home_tile_opens_on_single_click(ClickPref::Always));
        assert!(!home_tile_opens_on_single_click(ClickPref::Never));
    }

    #[test]
    fn only_an_open_ends_the_filter_session() {
        assert!(!FilterEnter::SelectFirst.opens());
        assert!(FilterEnter::OpenFirst(12).opens());
        assert!(FilterEnter::OpenSelected(4).opens());
    }
