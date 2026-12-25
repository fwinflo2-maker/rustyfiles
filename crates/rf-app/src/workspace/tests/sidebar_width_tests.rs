use super::{pane_drag_width, SIDEBAR_MIN, VTAB_COLLAPSED_W, main_sidebar_visible, vertical_tabs_layout, wide_sidebar_fits};
use rf_core::previewpane::LIST_MIN_W;

#[test]
fn a_pane_is_measured_from_the_end_of_the_row_it_stands_at() {
    // issue 5875: right to left the sidebar stands at the right, and a drag 14 px into it from the window's edge is 14 px
    assert_eq!(pane_drag_width(220., 0., 1134., false), 220.);
    assert_eq!(pane_drag_width(914., 0., 1134., true), 220.);
}

#[test]
fn the_rail_is_not_dragged_wide_where_the_wide_sidebar_would_be_hidden() {
    // issue 5874: 504 px has room for the rail beside the list, not for the wide sidebar
    assert!(main_sidebar_visible(true, false, 504., super::RAIL_W, 0.));
    assert!(!wide_sidebar_fits(504., 0.));
    assert!(wide_sidebar_fits(SIDEBAR_MIN + LIST_MIN_W, 0.));
    assert!(!wide_sidebar_fits(SIDEBAR_MIN + LIST_MIN_W, VTAB_COLLAPSED_W));
}

#[test]
fn narrow_main_window_hides_sidebar_and_restores_it_when_widened() {
    let saved_sidebar_width = 232.;
    let minimum_test_width = 320.;

    assert!(!main_sidebar_visible(true, false, minimum_test_width, saved_sidebar_width, 0.));
    assert!(main_sidebar_visible(true, false, saved_sidebar_width + LIST_MIN_W, saved_sidebar_width, 0.));
    assert!(!main_sidebar_visible(true, false, saved_sidebar_width + LIST_MIN_W, saved_sidebar_width, VTAB_COLLAPSED_W));
    assert!(main_sidebar_visible(
        true,
        false,
        saved_sidebar_width + VTAB_COLLAPSED_W + LIST_MIN_W,
        saved_sidebar_width,
        VTAB_COLLAPSED_W,
    ));
}

#[test]
fn compact_mode_keeps_the_sidebar_hidden_at_wide_sizes() {
    let saved_sidebar_width = 232.;
    let expanded_width = saved_sidebar_width + LIST_MIN_W;

    assert!(!main_sidebar_visible(true, true, expanded_width, saved_sidebar_width, 0.));
}

#[test]
fn vertical_tabs_auto_collapse_in_narrow_snap_windows_and_restore_when_widened() {
    assert_eq!(vertical_tabs_layout(360., false, 320.), (VTAB_COLLAPSED_W, true, false));
    assert_eq!(vertical_tabs_layout(200., false, 320.), (VTAB_COLLAPSED_W, true, false));
    assert_eq!(vertical_tabs_layout(200., false, 200. + LIST_MIN_W), (200., false, true));
    assert_eq!(vertical_tabs_layout(200., true, 200. + LIST_MIN_W), (VTAB_COLLAPSED_W, true, true));
}
