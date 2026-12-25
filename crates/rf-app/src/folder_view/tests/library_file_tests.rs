    // (no `use super::*`: it brings gpui's own `test` attribute in and `#[test]` then recurses)
    use super::is_library_file;
    use std::path::Path;

    #[cfg(windows)]
    #[test]
    fn shortcut_to_a_saved_search_opens_the_shell_folder() {
        let dir = std::env::temp_dir().join(format!("rf-saved-search-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        // (the temp folder can be given in its short form, C:\Users\RUNNER~1, while a shortcut's target comes back long: CI's runner)
        let dir = rf_win::wide::long_names(&[dir]).remove(0);
        let search = dir.join("Pictures.search-ms");
        let text = dir.join("note.txt");
        let link = dir.join("target.lnk");
        std::fs::write(&search, b"<persistedQuery version=\"1.0\"><query/></persistedQuery>").unwrap();
        std::fs::write(&text, b"note").unwrap();
        rf_win::shortcut::create(&link, &search).unwrap();
        assert_eq!(super::shortcut_navigation(&link), rf_core::Location::from_saved_search_file(&search));
        rf_win::shortcut::create(&link, &dir).unwrap();
        assert_eq!(super::shortcut_navigation(&link), Some(rf_core::Location::Path(dir.clone())));
        rf_win::shortcut::create(&link, &text).unwrap();
        assert_eq!(super::shortcut_navigation(&link), None);
        for f in [&search, &text, &link] {
            std::fs::remove_file(f).unwrap();
        }
        std::fs::remove_dir(dir).unwrap();
    }

    /// Issue 3280: a library file opens as the library, whatever the case of its name; other files do not.
    #[test]
    fn a_library_file_is_known_by_its_extension() {
        assert!(is_library_file(Path::new(r"C:\Users\x\AppData\Roaming\Microsoft\Windows\Libraries\Documents.library-ms")));
        assert!(is_library_file(Path::new("Pictures.LIBRARY-MS")));
        assert!(!is_library_file(Path::new("Documents.library-ms.txt")));
        assert!(!is_library_file(Path::new("library-ms")));
    }
