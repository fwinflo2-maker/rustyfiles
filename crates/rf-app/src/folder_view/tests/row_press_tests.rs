    #[test]
    fn details_blank_right_click_follows_names_only() {
        use super::details_right_click_hits_item;
        for renaming in [false, true] {
            for hits_name in [false, true] {
                assert!(
                    details_right_click_hits_item(false, renaming, hits_name),
                    "with full-row selection the whole row opens the item menu",
                );
            }
        }
        assert!(!details_right_click_hits_item(true, false, false));
        assert!(details_right_click_hits_item(true, false, true));
        assert!(details_right_click_hits_item(true, true, false));
        assert!(details_right_click_hits_item(true, true, true));
    }

    #[test]
    fn details_middle_click_up_only_outside_name_when_enabled() {
        use super::details_middle_click_goes_up;
        for names_only in [false, true] {
            for hit_name in [false, true] {
                assert!(
                    !details_middle_click_goes_up(names_only, hit_name, false),
                    "off by default: middle click never goes up when the setting is off",
                );
            }
        }
        assert!(!details_middle_click_goes_up(false, false, true), "full-row selection targets the item");
        assert!(!details_middle_click_goes_up(false, true, true), "full-row selection targets the item");
        assert!(!details_middle_click_goes_up(true, true, true), "middle-click on the name still opens the item");
        assert!(details_middle_click_goes_up(true, false, true), "outside the name in name-only Details mode goes up");
    }

    #[test]
    fn details_box_must_reach_the_icon_or_the_visible_label() {
        use super::{Bounds, NameTargets, point, px};
        let rect = |x, y, r, b| Bounds::from_corners(point(px(x), px(y)), point(px(r), px(b)));
        let targets = NameTargets { icon: Some(rect(18., 7., 34., 23.)), label: Some(rect(42., 5., 93., 25.)) };
        assert!(targets.touches(rect(20., 10., 20., 10.)));
        assert!(targets.touches(rect(92., 0., 120., 90.)));
        assert!(!targets.touches(rect(35., 0., 41., 90.)));
        assert!(!targets.touches(rect(94., 0., 400., 90.)));
        assert!(!targets.touches(rect(0., 0., 400., 4.)));
    }

    use super::{ViewMode, row_press_band};

    #[test]
    fn a_row_is_dragged_by_its_item_and_starts_a_box_from_its_empty_space() {
        for mode in [ViewMode::Details, ViewMode::Columns] {
            assert_eq!(row_press_band(mode, true, false, true, true), None, "a press on the name, the icon or a cell's text drags the item");
            assert_eq!(row_press_band(mode, false, false, true, true), Some(false), "a press on an unselected row's empty space starts a box");
            assert_eq!(row_press_band(mode, false, false, true, false), Some(true), "with Ctrl or Shift the box adds to the selection");
            assert_eq!(row_press_band(mode, false, false, false, true), None, "with the setting off the whole row drags");
            assert_eq!(row_press_band(mode, false, false, false, false), None);
            // issue 393: a selected row is dragged from anywhere on it, as in Explorer
            assert_eq!(row_press_band(mode, false, true, true, true), None, "a selected row's empty space drags the selection");
            assert_eq!(row_press_band(mode, false, true, true, false), None, "with Ctrl too: a Ctrl drag of the selection copies it");
        }
        // (a tile has empty space around it: a press on the tile always takes the item)
        assert_eq!(row_press_band(ViewMode::Grid, false, false, true, true), None);
    }
