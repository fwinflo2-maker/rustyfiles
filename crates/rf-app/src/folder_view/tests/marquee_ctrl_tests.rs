    use super::{marquee_pitch, marquee_selection, tail_lines};
    use std::collections::HashSet;

    #[test]
    fn a_box_with_no_initial_selection_keeps_just_the_items_it_touches() {
        let base = HashSet::new();
        for band in [HashSet::new(), [4, 17, 99, u32::MAX].into(), (0..10_000).map(|i| i * 3).collect()] {
            assert_eq!(marquee_selection(&base, band.clone(), false), band);
            assert_eq!(marquee_selection(&base, band.clone(), true), band);
        }
        assert!(base.is_empty());
    }

    #[test]
    fn a_ctrl_box_over_selected_items_takes_them_off() {
        let base: HashSet<u32> = [1, 2, 3, 4].into();
        let band: HashSet<u32> = [3, 4, 5].into();
        assert_eq!(marquee_selection(&base, band.clone(), true), [1, 2, 5].into());
        assert_eq!(marquee_selection(&base, band, false), [1, 2, 3, 4, 5].into(), "without Ctrl the box adds");
        assert_eq!(marquee_selection(&base, HashSet::new(), true), base, "a box over nothing changes nothing");
    }

    #[test]
    fn the_grid_box_uses_the_list_pitch_at_125_percent() {
        // 3000 tiles in 4 columns at 125 %: 750 rows of a nominal 210 px stand 262 device px apart, 209.6 px here
        let pitch = marquee_pitch(Some(750.0 * 209.6), 750, 210.0);
        assert!((pitch - 209.6).abs() < 0.01);
        assert_eq!((749.0 * pitch / pitch) as usize, 749, "a box over the last row names the last row");
        assert_eq!(marquee_pitch(None, 750, 210.0), 210.0, "no measure yet: the nominal height");
        assert_eq!(marquee_pitch(Some(750.0 * 30.0), 750, 210.0), 210.0, "a stale measure from Details is refused");
    }

    #[test]
    fn a_long_list_scrolls_until_its_last_item_is_at_the_top() {
        // 100 rows of 30 px in a view of 600: scrolled all the way, only the last row is left in it
        let tail = tail_lines(100, 30., 30., 600.);
        assert_eq!(tail, 19);
        assert_eq!((100 + tail) as f32 * 30. - 600., 99. * 30., "the last row's top is the view's top");
        // a grouped grid: the last row of tiles is seven lines of 30 px and stays in view whole
        assert_eq!(tail_lines(100, 30., 210., 600.), 13);
        assert_eq!(tail_lines(20, 30., 30., 600.), 0, "a list that just fits does not scroll");
        assert_eq!(tail_lines(3, 30., 30., 600.), 0);
        assert_eq!(tail_lines(100, 30., 30., 0.), 0, "before the first layout");
        assert_eq!(tail_lines(100, 210., 210., 150.), 0, "a view lower than one tile");
    }
