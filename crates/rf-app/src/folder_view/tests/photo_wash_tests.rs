    use super::photo_wash;
    use gpui::Hsla;

    #[test]
    fn a_solid_theme_selection_lets_the_picture_show_and_a_light_one_is_kept() {
        let solid = Hsla { h: 0.6, s: 0.2, l: 0.2, a: 1.0 };
        assert_eq!(photo_wash(solid), Hsla { a: 0.45, ..solid });
        let light = Hsla { h: 0.0, s: 0.0, l: 1.0, a: 0.085 };
        assert_eq!(photo_wash(light), light);
    }
