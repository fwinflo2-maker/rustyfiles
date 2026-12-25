    #[test]
    fn the_bug_form_comes_with_the_version_and_the_setup_filled_in() {
        let setup = super::setup_line(true, 26300, "x86_64", 150, "shell mode", "Glass", "tr");
        assert_eq!(setup, "Windows 11, build 26300, x86_64, 150 %, shell mode, Glass, tr");
        let url = super::bug_report_url_with("1.3.4-beta.1 · e19b908 · 2026.12.23 05:10", &setup);
        assert!(url.starts_with("https://github.com/gelenmedya/rustyfiles/issues/new?template=bug_report.yml&version=1.3.4-beta.1%20%C2%B7%20e19b908"), "{url}");
        assert!(url.contains("&windows=Windows%2011%2C%20build%2026300%2C%20x86_64%2C%20150%20%25%2C%20shell%20mode"), "{url}");
        assert!(!url.contains(' ') && !url.contains('·'), "everything is encoded: {url}");
        assert_eq!(super::query_value("a-b_c.d~e"), "a-b_c.d~e");
    }
