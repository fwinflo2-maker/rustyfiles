    use super::is_hyperdownload_part;

    #[test]
    fn unicode_names_are_safe_and_hyperdownload_suffix_is_case_insensitive() {
        assert!(!is_hyperdownload_part("شارع 28"));
        assert!(!is_hyperdownload_part("الصالون"));
        assert!(is_hyperdownload_part("segment.hdpart"));
        assert!(is_hyperdownload_part("الصالون.HDPART"));
        assert!(!is_hyperdownload_part("x"));
    }
