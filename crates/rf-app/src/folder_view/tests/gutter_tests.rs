    use super::details_gutter;

    #[test]
    fn the_strip_grows_with_the_list_between_its_two_ends() {
        assert_eq!(details_gutter(0.), 20.);
        assert_eq!(details_gutter(740.), 20., "a 1300 px window with the sidebar and the preview pane");
        assert_eq!(details_gutter(1000.), 20.);
        assert_eq!(details_gutter(1200.), 24.);
        assert_eq!(details_gutter(1600.), 32., "the list of the picture in issue 25 (a 2560 px window)");
        assert_eq!(details_gutter(1800.), 36.);
        assert_eq!(details_gutter(4000.), 36.);
    }

    #[test]
    fn it_never_shrinks_while_the_list_widens() {
        let mut last = 0.;
        for w in (0..4000).step_by(10) {
            let g = details_gutter(w as f32);
            assert!(g >= last, "{w}");
            last = g;
        }
    }
