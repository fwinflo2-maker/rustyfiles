    use super::name_initial;

    /// Issue 1372: grouped by name, "india.vhdx" went under "İ" in every language. The dotted capital is Turkish only; the dotless
    /// "ı" is a Turkish letter whose capital is "I".
    #[test]
    fn the_dotted_capital_i_is_turkish_only() {
        assert_eq!(name_initial('i', false), "I");
        assert_eq!(name_initial('I', false), "I");
        assert_eq!(name_initial('i', true), "İ");
        assert_eq!(name_initial('ı', true), "I");
        assert_eq!(name_initial('ñ', false), "Ñ");
    }
