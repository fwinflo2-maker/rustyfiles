    use super::same_type_key;

    #[test]
    fn the_same_type_is_the_extension_in_any_case_and_folders_are_one_kind() {
        assert_eq!(same_type_key("a.JPG", false), same_type_key("b.jpg", false));
        assert_ne!(same_type_key("a.jpg", false), same_type_key("a.jpeg", false));
        assert_eq!(same_type_key("Makefile", false), Some(String::new()));
        assert_eq!(same_type_key("photos.2024", true), None, "a folder's dot is no extension");
        assert_eq!(same_type_key("archive.tar.gz", false), Some("gz".into()));
    }
