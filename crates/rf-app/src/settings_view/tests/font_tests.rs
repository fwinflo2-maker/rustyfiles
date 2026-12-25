    use super::sort_font_names;

    #[test]
    fn the_recommendation_keeps_its_family_name_and_the_default_stays_available() {
        let choices = |names: &[&str]| super::interface_fonts(names.iter().map(|s| s.to_string()).collect()).collect::<Vec<_>>();
        assert_eq!(choices(&["Inal Sans", "Arial"]), ["Inal Sans", "", "Arial"]);
        assert_eq!(choices(&["Arial"]), ["", "Arial"]);
        assert_eq!(choices(&[]), [""]);
    }

    #[test]
    fn the_built_in_font_heads_the_font_list() {
        let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(super::built_in_first(names(&["Arial", "Inal Sans", "Segoe UI"])), names(&["Inal Sans", "Arial", "Segoe UI"]));
        assert_eq!(super::built_in_first(names(&["Arial", "Segoe UI"])), names(&["Arial", "Segoe UI"]), "a list without it is left alone");
    }

    #[test]
    fn font_names_are_filtered_deduped_and_alphabetical() {
        let names = vec![
            "Tahoma".into(),
            ".SystemUIFont".into(),
            "@Yu Gothic".into(),
            "   ".into(),
            "".into(),
            "arial".into(),
            "Arial".into(),
            "Arial".into(),
            "BIZ UDGothic".into(),
            "游ゴシック".into(),
            "Consolas".into(),
            " @Vertical".into(),
        ];
        assert_eq!(
            sort_font_names(names),
            vec!["Arial", "arial", "BIZ UDGothic", "Consolas", "Tahoma", "游ゴシック"]
        );
    }
