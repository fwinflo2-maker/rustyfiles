    use super::join_description;

    #[test]
    fn leaves_out_what_is_missing_or_empty() {
        let d = join_description(&[Some("JPEG image".into()), Some("2 MB".into()), Some(String::new())]);
        assert_eq!(d, "JPEG image, 2 MB");
        // a folder whose size is not measured says nothing of size
        let d = join_description(&[Some("File folder".into()), None, Some("1/2/2026".into())]);
        assert_eq!(d, "File folder, 1/2/2026");
        assert_eq!(join_description(&[None, Some(String::new())]), "");
    }
