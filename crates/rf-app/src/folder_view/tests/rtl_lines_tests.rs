    // (no `use super::*`: it brings gpui's own `test` attribute in and `#[test]` then recurses)
    use super::rtl_lines;
    use gpui::px;

    /// Issue 3315: a right-to-left name takes as many lines as the grid gives a name, not two whatever the setting says.
    #[test]
    fn a_right_to_left_name_uses_every_line_the_grid_gives() {
        // every character 10 px wide, a tile 100 px wide: ten characters a line
        let width = |s: &str| px(10. * s.chars().count() as f32);
        let name = "اب جد هوز حطي كلمن سعفص قرشت ثخذ ضظغ";
        let two = rtl_lines(name, px(100.), 2, &width);
        assert_eq!(two.len(), 2, "{two:?}");
        assert_eq!(two[0], "اب جد هوز");
        assert!(two[1].contains('…'), "what is left does not fit the second line: {two:?}");
        let four = rtl_lines(name, px(100.), 4, &width);
        assert_eq!(four, ["اب جد هوز", "حطي كلمن", "سعفص قرشت", "ثخذ ضظغ"]);
        assert!(four.iter().all(|l| width(l) <= px(100.)));
        // a name that fits is one line, and so is one with no space to split at (cut)
        assert_eq!(rtl_lines("اب جد", px(100.), 4, &width), ["اب جد"]);
        let unbroken = rtl_lines("ابجدهوزحطيكلمنسعفص", px(100.), 4, &width);
        assert_eq!(unbroken.len(), 1);
        assert!(unbroken[0].contains('…'));
        // a word wider than the tile in the middle ends the splitting there: it and the rest are the last line
        let stuck = rtl_lines("اب ابجدهوزحطيكلمنسعفص جد", px(100.), 4, &width);
        assert_eq!(stuck.len(), 2, "{stuck:?}");
        assert_eq!(stuck[0], "اب");
    }

    /// Issue 3462: the hover card gives a long right-to-left name three lines, in reading order, the
    /// beginning of the name on the first row (GPUI's own wrapping put the end there).
    #[test]
    fn a_hover_card_name_keeps_its_lines_in_reading_order() {
        let width = |s: &str| px(10. * s.chars().count() as f32);
        let name = "اب جد هوز حطي كلمن سعفص قرشت";
        assert_eq!(rtl_lines(name, px(100.), 3, &width), ["اب جد هوز", "حطي كلمن", "سعفص قرشت"]);
    }
