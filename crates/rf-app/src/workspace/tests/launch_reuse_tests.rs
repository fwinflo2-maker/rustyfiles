    use super::{WIN_E_ARG, names_no_folder};
    use std::path::PathBuf;

    #[test]
    fn a_window_asked_to_close_counts_as_going_for_half_a_minute() {
        use super::{CLOSING_TTL, closing_has};
        use std::time::{Duration, Instant};
        let now = Instant::now();
        let list = vec![(10isize, now - Duration::from_secs(1)), (20, now - CLOSING_TTL - Duration::from_secs(1))];
        assert!(closing_has(&list, 10, now));
        assert!(!closing_has(&list, 20, now), "a handle that was asked long ago may be another window now");
        assert!(!closing_has(&list, 30, now));
        assert!(!closing_has(&list, 0, now));
    }

    #[test]
    fn a_request_without_a_folder_is_a_plain_start_win_e_or_home() {
        for m in ["", "  ", "\n", WIN_E_ARG, rf_core::history::HOME_SHELL_PARSING] {
            assert!(names_no_folder(m), "{m:?}");
        }
        for m in [r"C:\Users", "shell:RecycleBinFolder", "--quick-search", "\u{1}select:C:/a.txt"] {
            assert!(!names_no_folder(m), "{m:?}");
        }
    }

    #[test]
    fn drop_extract_labels_detects_single_multi_mixed_and_non_archives() {
        use super::drop_extract_labels;
        use crate::t;

        let dir = std::env::temp_dir();

        // Single archive: "Extract here" + "Extract to <stem>\"
        let single = drop_extract_labels(&[PathBuf::from("demo.zip")], &dir);
        let (here, named) = single.expect("single archive should offer extraction");
        assert_eq!(here, t!("Buraya çıkar"));
        assert!(named.contains("demo\\"), "expected stem in {named:?}");

        // Compound archive extension (e.g. .tar.gz) strips both suffixes.
        let (_, tar_named) = drop_extract_labels(&[PathBuf::from("photos.tar.gz")], &dir).expect("tar.gz should offer extraction");
        assert!(tar_named.contains("photos\\"), "expected photos stem in {tar_named:?}");

        // Multiple archives: "Extract here" + "Extract each to its own folder"
        let multi = drop_extract_labels(&[PathBuf::from("a.zip"), PathBuf::from("b.7z")], &dir);
        let (here_m, named_m) = multi.expect("multiple archives should offer extraction");
        assert_eq!(here_m, t!("Buraya çıkar"));
        assert_eq!(named_m, t!("Her birini kendi klasörüne çıkar"));

        // Mixed archive + regular file: no extraction items.
        assert!(drop_extract_labels(&[PathBuf::from("a.zip"), PathBuf::from("notes.txt")], &dir).is_none());

        // Non-archive files or empty list: no extraction items.
        assert!(drop_extract_labels(&[PathBuf::from("notes.txt")], &dir).is_none());
        assert!(drop_extract_labels(&[], &dir).is_none());

        assert!(drop_extract_labels(&[PathBuf::from("demo.zip")], &std::env::current_exe().unwrap()).is_none());
        assert!(drop_extract_labels(&[PathBuf::from("demo.zip")], std::path::Path::new("ftp://host/folder")).is_none());
    }
