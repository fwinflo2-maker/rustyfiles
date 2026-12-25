    use super::{Location, can_sort_or_filter, dual_pane_allowed, filter_button_enabled, should_probe_sidebar_path};
    use std::path::{Path, PathBuf};

    #[test]
    fn dual_pane_is_disallowed_in_picker_and_settings() {
        assert!(dual_pane_allowed(false, false));
        assert!(!dual_pane_allowed(true, false));
        assert!(!dual_pane_allowed(false, true));
        assert!(!dual_pane_allowed(true, true));
    }

    #[test]
    fn shell_and_disk_folders_allow_sort_and_filter() {
        let phone = Location::Shell { parsing: r"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\\\?\usb#phone".into(), name: "Phone".into() };
        assert!(can_sort_or_filter(&phone));
        assert!(can_sort_or_filter(&Location::Path(PathBuf::from(r"C:\Photos"))));
        assert!(can_sort_or_filter(&Location::Search { root: PathBuf::from(r"C:\Photos"), query: "jpg".into() }));
        assert!(!can_sort_or_filter(&Location::Search { root: PathBuf::new(), query: "jpg".into() }));
        assert!(!can_sort_or_filter(&Location::Home));
        assert!(!can_sort_or_filter(&Location::RecycleBin));
        assert!(!can_sort_or_filter(&Location::Settings));
        assert!(!can_sort_or_filter(&Location::Downloads));

        assert!(!filter_button_enabled(false, &Location::Home));
        assert!(filter_button_enabled(true, &Location::Home));
        assert!(filter_button_enabled(false, &phone));
    }

    #[test]
    fn wsl_paths_are_not_probed_for_sidebar_icons() {
        assert!(!should_probe_sidebar_path(Path::new(r"\\wsl.localhost\Ubuntu")));
        assert!(!should_probe_sidebar_path(Path::new(r"\\wsl$\Debian\home")));
        assert!(should_probe_sidebar_path(Path::new(r"C:\Users\me\Documents")));
    }

    #[test]
    fn tab_drag_popup_rect_clamps_grab_offset_to_pill() {
        use super::tab_drag_popup_rect;
        use gpui::{Point, px, size};

        let pill = size(px(80.), px(34.));
        // Grabbed near middle at 1x scale.
        let r = tab_drag_popup_rect((500, 10), Point::new(px(40.), px(16.)), pill, 1.0);
        assert_eq!((r.left, r.top, r.right - r.left, r.bottom - r.top), (460, -6, 80, 34));
        // Grabbed past pill width on a wide tab: clamped to pill's right edge so pill stays under cursor.
        let r = tab_drag_popup_rect((500, 100), Point::new(px(160.), px(10.)), pill, 1.5);
        assert_eq!((r.left, r.top, r.right - r.left, r.bottom - r.top), (380, 85, 120, 51));
    }

    #[test]
    fn tab_drag_move_allowed_throttles_only_in_performance_mode() {
        use super::tab_drag_move_allowed;
        use std::time::{Duration, Instant};

        let t0 = Instant::now();
        assert!(tab_drag_move_allowed(false, Some(t0), t0 + Duration::from_millis(4)));
        assert!(!tab_drag_move_allowed(true, Some(t0), t0 + Duration::from_millis(8)));
        assert!(tab_drag_move_allowed(true, Some(t0), t0 + Duration::from_millis(16)));
        assert!(tab_drag_move_allowed(true, None, t0));
    }

    #[test]
    fn tab_bar_snap_hit_and_slot_cover_enter_hysteresis_and_pinned() {
        use super::{TITLEBAR_LEAD, tab_bar_snap_hit, tab_snap_slot_from_widths};

        let r = [100, 50, 900, 650];
        // Entering: inside top 44px band hits, below it does not.
        assert!(tab_bar_snap_hit((300, 70), r, 1.0, false));
        assert!(!tab_bar_snap_hit((300, 100), r, 1.0, false));
        // Already snapped: hysteresis keeps it snapped at +56px, tears out at +70px.
        assert!(tab_bar_snap_hit((300, 106), r, 1.0, true));
        assert!(!tab_bar_snap_hit((300, 120), r, 1.0, true));
        // Slot stays after pinned tabs and uses real tab midpoints without oscillating.
        let base = 12.0 + TITLEBAR_LEAD + 4.0;
        let ws = [36.0, 36.0, 140.0, 80.0];
        assert_eq!(tab_snap_slot_from_widths(base + 10.0, &ws, None, 2, 0.0), 2);
        // Currently at index 2 (140px); neighbor 3 (80px) starts at base + 36+4 + 36+4 + 140+4 = base + 224, midpoint = base + 264.
        assert_eq!(tab_snap_slot_from_widths(base + 250.0, &ws, Some(2), 2, 0.0), 2);
        assert_eq!(tab_snap_slot_from_widths(base + 270.0, &ws, Some(2), 2, 0.0), 3);
    }

    #[test]
    fn a_tab_let_go_of_over_a_rustyfiles_window_on_top_of_its_own_goes_there() {
        use super::tab_release_goes_elsewhere;
        let (own, other, foreign) = (10, 20, 30);
        // its own window is on top there: its drop targets take the tab
        assert!(!tab_release_goes_elsewhere(false, own, own, &[other]));
        // another rustyfiles window lies on top there: that window takes it
        assert!(tab_release_goes_elsewhere(false, other, own, &[other]));
        // it shows snapped into another window: it stays there, whichever window is under the pointer
        assert!(tab_release_goes_elsewhere(true, own, own, &[other]));
        assert!(tab_release_goes_elsewhere(true, 0, own, &[]));
        // another program's window, or none found: as before
        assert!(!tab_release_goes_elsewhere(false, foreign, own, &[other]));
        assert!(!tab_release_goes_elsewhere(false, 0, own, &[other]));
    }

    #[test]
    fn a_tab_snaps_into_a_column_of_tabs_where_the_pointer_is_along_it() {
        use super::{VTAB_ROW_H, tab_column_snap_hit, vtab_snap_slot};

        let r = [100, 50, 900, 650];
        // Entering: anywhere down a 200 px column; not right of it, and not the top band, which has no tabs in such a window.
        assert!(tab_column_snap_hit((150, 600), r, 1.0, 200.0, false));
        assert!(!tab_column_snap_hit((310, 100), r, 1.0, 200.0, false));
        assert!(!tab_column_snap_hit((600, 60), r, 1.0, 200.0, false));
        // Already snapped: kept 10 px into the file list, torn out at 30 px.
        assert!(tab_column_snap_hit((310, 100), r, 1.0, 200.0, true));
        assert!(!tab_column_snap_hit((330, 100), r, 1.0, 200.0, true));
        // At 150 % the column is 300 device px wide.
        assert!(tab_column_snap_hit((390, 100), r, 1.5, 200.0, false));

        // A 40 px header and the "+" row (32 and a 4 px margin): the first row's middle is at 92, the next ones 36 px apart.
        let mid = |i: f32| 40.0 + VTAB_ROW_H + 4.0 + i * (VTAB_ROW_H + 4.0) + VTAB_ROW_H / 2.0;
        assert_eq!(vtab_snap_slot(80.0, 40.0, 4, None, 0, 0.0), 0);
        assert_eq!(vtab_snap_slot(mid(1.0) + 1.0, 40.0, 4, None, 0, 0.0), 2);
        assert_eq!(vtab_snap_slot(600.0, 40.0, 4, None, 0, 0.0), 4);
        // Two pinned tabs: never before them, and the line after them moves the other rows 13 px down.
        assert_eq!(vtab_snap_slot(80.0, 40.0, 4, None, 2, 0.0), 2);
        assert_eq!(vtab_snap_slot(mid(2.0) + 12.0, 40.0, 4, None, 2, 0.0), 2);
        assert_eq!(vtab_snap_slot(mid(2.0) + 14.0, 40.0, 4, None, 2, 0.0), 3);
        // The list scrolled one row down: the same height is one row further.
        assert_eq!(vtab_snap_slot(mid(1.0) + 1.0, 40.0, 4, None, 0, -36.0), 3);
        // Snapped in at 1: it swaps only once the pointer passes a neighbour's middle, and never above the pinned tabs.
        assert_eq!(vtab_snap_slot(mid(2.0) - 1.0, 40.0, 5, Some(1), 0, 0.0), 1);
        assert_eq!(vtab_snap_slot(mid(2.0) + 1.0, 40.0, 5, Some(1), 0, 0.0), 2);
        assert_eq!(vtab_snap_slot(mid(0.0) - 1.0, 40.0, 5, Some(1), 0, 0.0), 0);
        assert_eq!(vtab_snap_slot(80.0, 40.0, 5, Some(2), 2, 0.0), 2);
        // A window with no tabs yet takes it first.
        assert_eq!(vtab_snap_slot(80.0, 40.0, 0, None, 0, 0.0), 0);
    }

    #[test]
    fn toggle_single_click_switches_between_never_and_always() {
        use crate::settings::ClickPref;
        assert_eq!(super::next_click_pref(ClickPref::Never), ClickPref::Always);
        assert_eq!(super::next_click_pref(ClickPref::Always), ClickPref::Never);
        assert_eq!(super::next_click_pref(ClickPref::Folders), ClickPref::Never);
        assert_eq!(super::next_click_pref(ClickPref::Home), ClickPref::Never);
    }

    #[test]
    fn a_restored_tab_of_the_place_win_e_asks_for_is_not_added_again() {
        use super::same_place;
        let this_pc = Location::this_pc();
        let folder = Location::Path(PathBuf::from("C:/Users"));
        assert!(same_place(&Location::Home, &Location::Home, false));
        assert!(same_place(&this_pc, &this_pc, false));
        assert!(!same_place(&this_pc, &Location::Home, false), "two places while This PC stays This PC");
        assert!(same_place(&this_pc, &Location::Home, true), "This PC opens Home: the restored Home tab is the one");
        assert!(same_place(&Location::Home, &this_pc, true));
        assert!(!same_place(&folder, &Location::Home, true));
        assert!(!same_place(&folder, &this_pc, true));
    }

    #[test]
    fn a_click_opens_a_tab_only_with_the_setting_and_for_a_place_not_in_front() {
        let (here, there) = (Location::Path(PathBuf::from(r"C:\Users")), Location::Path(PathBuf::from(r"D:\Work")));
        assert!(super::click_opens_tab(true, false, &here, &there, false));
        assert!(!super::click_opens_tab(false, false, &here, &there, false), "the setting is off");
        assert!(!super::click_opens_tab(true, true, &here, &there, false), "an Open / Save dialog goes there");
        assert!(!super::click_opens_tab(true, false, &here, &here, false), "the place in front");
        assert!(super::click_opens_tab(true, false, &here, &Location::Home, false));
        for page in [Location::Settings, Location::RecycleBin, Location::Downloads, Location::WhatsNew] {
            assert!(!super::click_opens_tab(true, false, &here, &page, false));
        }
    }

    #[test]
    fn should_reuse_tab_respects_setting_and_keeps_one_tab_pages() {
        let folder = Location::Path(PathBuf::from(r"C:\Users"));
        assert!(!super::should_reuse_tab(&folder, false));
        assert!(super::should_reuse_tab(&folder, true));
        assert!(!super::should_reuse_tab(&Location::Home, false));
        assert!(!super::should_reuse_tab(&Location::Home, true));
        for page in [Location::Settings, Location::RecycleBin, Location::Downloads, Location::WhatsNew] {
            assert!(super::should_reuse_tab(&page, false));
            assert!(super::should_reuse_tab(&page, true));
        }
    }

    #[test]
    fn a_new_tab_asked_for_goes_to_the_one_that_is_still_new() {
        let at = |p: &str| Location::Path(PathBuf::from(p));
        let find = |tabs: &[Vec<Location>], active, start: &Location| super::untouched_new_tab(tabs, active, start, false);
        let tabs = vec![vec![at(r"C:\a")], vec![Location::Home], vec![Location::Home]];
        assert_eq!(find(&tabs, 0, &Location::Home), Some(1), "the first one");
        assert_eq!(find(&tabs, 2, &Location::Home), Some(2), "the one in front stays in front");
        assert_eq!(find(&tabs, 0, &at(r"D:\new")), None, "new tabs open a folder that no tab shows");
        assert_eq!(find(&tabs, 1, &at(r"C:\a")), Some(0), "and one that a tab shows");
        // two panes: new only while both show it
        assert_eq!(find(&[vec![Location::Home, at(r"C:\a")]], 0, &Location::Home), None);
        assert_eq!(find(&[vec![Location::Home, Location::Home]], 0, &Location::Home), Some(0));
        assert_eq!(find(&[], 0, &Location::Home), None);
    }
