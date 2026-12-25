    // (not `use super::*` nor `use gpui::*`: either brings gpui's `test` attribute in, and `#[test]` expands into itself)
    use super::{bar_menu_pos, button_name, crumb_width};
    use gpui::{Bounds, point, px, size};

    #[test]
    fn toolbar_names_leave_the_shortcut_in_the_hint() {
        assert_eq!(button_name("Çift panel  (Ctrl+Shift+D)"), "Çift panel");
        assert_eq!(button_name("لوحة المعاينة  (Alt+P)"), "لوحة المعاينة");
        assert_eq!(button_name("Filter (active)"), "Filter (active)");
    }

    /// Issue 1876: the menu of the bar's "More" and "New" buttons used to open where the cursor was, so clicking the button's right
    /// end put the menu there. It stands on the button's left edge, so the same button always opens the menu in the same place.
    #[test]
    fn a_command_bar_menu_opens_on_its_buttons_left_edge() {
        let more = Bounds::new(point(px(512.), px(100.)), size(px(46.), px(32.)));
        assert_eq!(f32::from(bar_menu_pos(more, false).x), 512., "the menu's left edge is the button's, not the click's");
        // (a button further right, and the bar's other look: still its own left edge, under the bar)
        let new = Bounds::new(point(px(96.), px(100.)), size(px(84.), px(32.)));
        assert_eq!(f32::from(bar_menu_pos(new, true).x), 96., "each button opens its own menu on its own edge");
    }

    /// Issue 895: a folder name is measured as drawn, so a name of wide letters takes its real room in the address bar.
    #[test]
    fn a_crumb_takes_its_measured_name_and_its_chevron() {
        assert_eq!(crumb_width(84.), 114.);
        assert_eq!(crumb_width(0.), 30.);
    }
