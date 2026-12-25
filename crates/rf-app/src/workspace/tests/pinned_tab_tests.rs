    use super::{beside_slot, drag_destination, marks_to_restore, others_to_close, pin_destination, side_to_close, tab_after_close, tab_marks};
    use crate::settings::{SessionTabMark, Settings};

    /// Applies what `set_tab_pinned` does to a list of flags (the tab at `ix` moves to its destination with the flag flipped).
    fn flip(flags: &[bool], ix: usize) -> Vec<bool> {
        let to = pin_destination(flags, ix);
        let mut v = flags.to_vec();
        let was = v.remove(ix);
        v.insert(to, !was);
        v
    }

    #[test]
    fn pinning_a_tab_puts_it_behind_the_other_pinned_ones() {
        assert_eq!(pin_destination(&[true, true, false, false, false], 3), 2);
        assert_eq!(flip(&[true, true, false, false, false], 3), vec![true, true, true, false, false]);
        assert_eq!(pin_destination(&[false, false, false], 2), 0, "the first pinned tab goes to the left end");
        assert_eq!(pin_destination(&[false, false, false], 0), 0);
    }

    #[test]
    fn unpinning_a_tab_puts_it_in_front_of_the_unpinned_ones() {
        assert_eq!(pin_destination(&[true, true, true, false], 0), 2);
        assert_eq!(flip(&[true, true, true, false], 0), vec![true, true, false, false]);
        assert_eq!(pin_destination(&[true, false, false], 0), 0);
    }

    #[test]
    fn a_dragged_tab_cannot_cross_the_pinned_line() {
        let f = [true, true, false, false, false];
        assert_eq!(drag_destination(&f, 3, 0), 2, "an unpinned tab dropped among pinned ones lands in front of the unpinned");
        assert_eq!(drag_destination(&f, 3, 4), 4);
        assert_eq!(drag_destination(&f, 0, 4), 1, "a pinned tab stays among the pinned");
        assert_eq!(drag_destination(&f, 1, 0), 0);
        assert_eq!(drag_destination(&[false, false, false], 0, 2), 2, "no pinned tab, no limit");
    }

    #[test]
    fn a_tab_opened_beside_the_current_one_keeps_the_order_it_was_opened_in() {
        let none = [None::<u32>; 4];
        assert_eq!(beside_slot(&[false; 4], &none, 1, &7), 2);
        assert_eq!(beside_slot(&[false; 4], &none, 3, &7), 4, "the last tab: at the end");
        // two opened from tab 7 (at 1) and not looked at yet: the third goes after them
        assert_eq!(beside_slot(&[false; 5], &[None, None, Some(7), Some(7), None], 1, &7), 4);
        assert_eq!(beside_slot(&[false; 5], &[None, None, None, Some(7), None], 1, &7), 2, "the first one was looked at");
        assert_eq!(beside_slot(&[false; 4], &[None, None, Some(8), None], 1, &7), 2, "opened from another tab");
        assert_eq!(beside_slot(&[true, true, true, false], &none, 0, &7), 3, "after the pinned tabs");
        assert_eq!(beside_slot(&[true, true, false, false], &[None, None, Some(7), None], 0, &7), 3);
    }

    #[test]
    fn closing_a_page_tab_of_its_own_brings_back_the_tab_it_came_from() {
        // (as before: the tab that took its place, the one before it at the end, the one in front when another closed)
        assert_eq!(tab_after_close(1, 1, 3, None), 1);
        assert_eq!(tab_after_close(3, 3, 3, None), 2, "the last tab closed: the one before it");
        assert_eq!(tab_after_close(2, 0, 3, None), 1, "a tab before the one in front closed: the same tab stays in front");
        assert_eq!(tab_after_close(0, 2, 3, None), 0);
        // Settings opened at the end from tab 0 (design 4.15): closing it brings tab 0 back, not its neighbour
        assert_eq!(tab_after_close(4, 4, 4, Some(0)), 0);
        assert_eq!(tab_after_close(2, 2, 4, Some(1)), 1);
        assert_eq!(tab_after_close(1, 1, 1, Some(5)), 0, "a tab that is gone is not asked for");
    }

    #[test]
    fn close_others_and_close_to_the_side_leave_pinned_tabs() {
        let f = [true, false, false, true, false];
        assert_eq!(others_to_close(&f, 2), vec![1, 4]);
        assert_eq!(others_to_close(&f, 0), vec![1, 2, 4]);
        assert_eq!(side_to_close(&f, 1, true), vec![2, 4]);
        assert_eq!(side_to_close(&f, 4, false), vec![1, 2]);
        assert!(side_to_close(&[true, true, false], 2, false).is_empty(), "nothing to close when only pinned tabs are on that side");
        assert!(others_to_close(&[true, false], 1).is_empty());
    }

    #[test]
    fn marks_round_trip_and_a_pin_behind_an_unpinned_tab_is_dropped() {
        let tabs = vec![(true, Some("Work".to_string())), (true, None), (false, Some("Misc".to_string())), (false, None)];
        let marks = tab_marks(&tabs);
        assert_eq!(marks.len(), 3, "a tab with neither mark is not written");
        assert_eq!(marks_to_restore(&marks, 4), tabs);
        // pinned tabs are a group at the left end: a pinned mark after an unpinned tab does not count; a blank name is no name
        let odd = [
            SessionTabMark { tab: 0, pinned: false, name: String::new() },
            SessionTabMark { tab: 1, pinned: true, name: "  ".into() },
            SessionTabMark { tab: 9, pinned: true, name: "gone".into() },
        ];
        assert_eq!(marks_to_restore(&odd, 3), vec![(false, None); 3]);
    }

    #[test]
    fn a_settings_file_from_before_pinned_tabs_still_loads() {
        let old: Settings = toml::from_str("session_tabs = [\"C:\\\\\"]\nsession_active = 0\n[[saved_sessions]]\nname = \"Work\"\ntabs = [\"D:\\\\\"]\n").unwrap();
        assert!(old.session_tab_marks.is_empty());
        assert!(old.saved_sessions[0].marks.is_empty());
        // an entry that names only its tab reads with the rest at their defaults
        let part: Settings = toml::from_str("[[session_tab_marks]]\ntab = 1\npinned = true\n").unwrap();
        assert_eq!(part.session_tab_marks, [SessionTabMark { tab: 1, pinned: true, name: String::new() }]);
        let marks = vec![SessionTabMark { tab: 0, pinned: true, name: "Work".into() }, SessionTabMark { tab: 3, pinned: false, name: "Misc".into() }];
        let s = Settings { session_tab_marks: marks.clone(), ..Default::default() };
        let back: Settings = toml::from_str(&toml::to_string_pretty(&s).unwrap()).unwrap();
        assert_eq!(back.session_tab_marks, marks);
    }
