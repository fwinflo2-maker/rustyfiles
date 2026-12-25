    use super::{
        CONTENT_BORDER_W, CONTENT_CARD_RIGHT_MARGIN_W, NARROW_PREVIEW_LIST_MIN_W, SESSION_LABEL_MAX_W, SHELF_MIN_W,
        SHELF_W, STATUS_CENTER_BUTTON_W, TAB_MIN_W, TITLEBAR_LEAD, TITLEBAR_NEW_TAB_SIZE, TITLEBAR_WINDOW_BUTTONS_W, VTAB_COLLAPSED_W,
        PREVIEW_MIN, preview_drag_max, docked_right_preview_width, normal_narrow_preview_fits, session_label_max_width, session_text_width, shelf_width,
        should_scroll_active_tab, titlebar_content_width, TITLEBAR_DRAG_W, titlebar_session_label_max_width, titlebar_tabs_width, toolbar_chrome,
    };

    #[test]
    fn pressing_preview_when_hidden_opens_it_once_then_closes_it() {
        use crate::settings::NarrowPreviewMode::{Float, Hide, Normal};
        use super::toggle_right_preview;
        for open in [false, true] {
            assert_eq!(toggle_right_preview(open, true, Hide), (true, true));
            assert_eq!(toggle_right_preview(open, false, Hide), (!open, false));
            for mode in [Float, Normal] {
                assert_eq!(toggle_right_preview(open, true, mode), (!open, false));
            }
        }
    }

    #[test]
    fn shelf_leaves_the_minimum_list_width_and_returns_when_the_window_expands() {
        let content_row_at_320 = 320. - 8. - CONTENT_BORDER_W - CONTENT_CARD_RIGHT_MARGIN_W - CONTENT_BORDER_W;
        let content_row_at_min_shelf = 558. - 8. - CONTENT_BORDER_W - CONTENT_CARD_RIGHT_MARGIN_W - CONTENT_BORDER_W;
        let content_row_at_full_shelf = 658. - 8. - CONTENT_BORDER_W - CONTENT_CARD_RIGHT_MARGIN_W - CONTENT_BORDER_W;

        assert_eq!(shelf_width(true, content_row_at_320, 0.), None);
        assert_eq!(shelf_width(true, content_row_at_min_shelf, 0.), Some(SHELF_MIN_W));
        assert_eq!(shelf_width(true, content_row_at_full_shelf, 0.), Some(SHELF_W));
        assert_eq!(shelf_width(false, content_row_at_full_shelf, 0.), None);
    }

    #[test]
    fn a_floating_preview_pane_is_dragged_as_far_as_it_is_drawn() {
        // issue 3408: a 900 px row floats the pane up to 860 px; a docked one stops where the list keeps its minimum
        assert_eq!(preview_drag_max(Some(900.), 1100., 200.), 860.);
        assert_eq!(preview_drag_max(None, 1100., 200.), (1100. - 200. - rf_core::previewpane::LIST_MIN_W).max(PREVIEW_MIN));
    }

    #[test]
    fn shelf_accounts_for_docked_and_floating_narrow_preview_modes() {
        assert_eq!(shelf_width(true, 640., 100.), Some(SHELF_MIN_W));
        assert_eq!(shelf_width(true, 639., 100.), None);
        assert_eq!(docked_right_preview_width(true, false, true, false, 300., 560.), 0.);
        assert_eq!(shelf_width(true, 560., docked_right_preview_width(true, false, true, false, 300., 560.)), Some(180.));
        assert!(normal_narrow_preview_fits(false, false, 560.));
        let forced_preview_w = docked_right_preview_width(true, false, false, true, 300., 560.);
        assert_eq!(forced_preview_w, 300.);
        assert!(560. - forced_preview_w >= NARROW_PREVIEW_LIST_MIN_W);
        assert_eq!(shelf_width(true, 560., forced_preview_w), None);
        let narrow_row_at_320_vtabs = 320. - VTAB_COLLAPSED_W - 2. * CONTENT_BORDER_W - CONTENT_CARD_RIGHT_MARGIN_W;
        assert!(!normal_narrow_preview_fits(false, false, narrow_row_at_320_vtabs));
        assert_eq!(docked_right_preview_width(false, false, false, false, 300., narrow_row_at_320_vtabs), 0.);
    }

    #[test]
    fn a_saved_preview_width_wider_than_the_window_is_clamped_to_the_room() {
        // issue 4479: the saved width came from a wider window
        assert_eq!(docked_right_preview_width(true, false, false, false, 1152., 1267.), 887.);
        assert_eq!(docked_right_preview_width(true, false, false, false, 300., 1000.), 300.);
    }

    #[test]
    fn toolbar_fits_at_320_with_vertical_tabs_and_explorer_theme() {
        for explorer_look in [false, true] {
            for has_settings in [false, true] {
                for vtab_w in [0., VTAB_COLLAPSED_W] {
                    let available = 320. - vtab_w;
                    let chrome = toolbar_chrome(available, explorer_look, has_settings);
                    assert_eq!(chrome.mode_button_px, gpui::px(24.));
                    let nav_count = 4. + if has_settings { 1. } else { 0. };
                    let gap_count = nav_count + 1.;
                    let outer = 2. * chrome.pad_x_px
                        + nav_count * chrome.nav_button_px
                        + STATUS_CENTER_BUTTON_W
                        + gap_count * chrome.gap_px
                        + 2. * chrome.omnibar_margin_x_px;
                    let omnibar_room = available - outer;
                    assert!(omnibar_room >= 92., "omnibar room {omnibar_room} at available={available}");
                    assert!(omnibar_room >= chrome.omnibar_min_w_px);
                }
                let wide = toolbar_chrome(700., explorer_look, has_settings);
                assert!(!wide.compact);
                assert_eq!(wide.nav_button_px, 32.);
                assert_eq!(wide.mode_button_px, gpui::px(28.));
                assert_eq!(wide.omnibar_min_w_px, 160.);
            }
        }
    }

    #[test]
    fn narrower_tab_strip_scrolls_the_same_active_tab_and_widening_keeps_manual_position() {
        assert!(should_scroll_active_tab(Some(2), 2, 112., 72.));
        assert!(!should_scroll_active_tab(Some(2), 2, 72., 112.));
        assert!(!should_scroll_active_tab(Some(2), 2, 72., 72.));
        assert!(should_scroll_active_tab(Some(1), 2, 72., 72.));
    }

    #[test]
    fn long_session_label_keeps_the_plus_and_minimum_tab_viewport_at_320_pixels() {
        let label_max_width = session_label_max_width(320., 4.);
        assert_eq!(label_max_width, 30.);
        assert_eq!(session_label_max_width(1000., 4.), SESSION_LABEL_MAX_W);
        assert_eq!(titlebar_tabs_width(320., Some(label_max_width), 4.), TAB_MIN_W);
        assert_eq!(titlebar_content_width(320., VTAB_COLLAPSED_W), 320. - VTAB_COLLAPSED_W - TITLEBAR_WINDOW_BUTTONS_W);
        assert_eq!(
            titlebar_session_label_max_width(320., VTAB_COLLAPSED_W, true, 4.),
            320. - VTAB_COLLAPSED_W - TITLEBAR_WINDOW_BUTTONS_W - TITLEBAR_LEAD - 4.,
        );
    }

    #[test]
    fn titlebar_tab_width_accounts_for_the_new_tab_button_with_its_padding() {
        for margin in [3., 4., 6.] {
            let tabs = titlebar_tabs_width(1000., None, margin);
            assert_eq!(tabs + TITLEBAR_LEAD + TITLEBAR_NEW_TAB_SIZE + margin + TITLEBAR_DRAG_W + TITLEBAR_WINDOW_BUTTONS_W, 1000.);
        }
    }

    #[test]
    fn two_equal_tabs_and_a_measured_session_label_fit_at_both_text_sizes() {
        for (margin, padding, gap, expected_label) in [(4., 8., 6., 117.), (5., 10., 7.5, 122.5)] {
            let label = super::session_label_natural_width(80., padding, gap);
            assert_eq!(label, expected_label);
            let strip = titlebar_tabs_width(600., Some(label), margin);
            let tabs = 2. * (super::equal_tab_width(strip, 2, margin) + margin);
            assert_eq!(tabs + margin + label + TITLEBAR_LEAD + margin + TITLEBAR_NEW_TAB_SIZE + TITLEBAR_DRAG_W + TITLEBAR_WINDOW_BUTTONS_W, 600.);
        }
    }

    #[test]
    fn session_text_is_measured_only_when_shaping_inputs_change() {
        use gpui::{font, px, FontWeight};
        let regular = font("Segoe UI");
        let mut bold = regular.clone();
        bold.weight = FontWeight::BOLD;
        let mut cached = None;
        let mut measurements = 0;
        for (name, font, size, expected) in [
            ("One", &regular, 12., 1), ("One", &regular, 12., 1), ("Two", &regular, 12., 2),
            ("Two", &regular, 14., 3), ("Two", &bold, 14., 4), ("Two", &bold, 14., 4),
        ] {
            let width = session_text_width(&mut cached, name, font, px(size), || {
                measurements += 1;
                measurements as f32
            });
            assert_eq!(width, expected as f32);
        }
        assert_eq!(measurements, 4);
    }
