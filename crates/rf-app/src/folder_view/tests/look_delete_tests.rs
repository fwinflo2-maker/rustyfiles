    use super::{file_after_delete, look_delete_plan, row_of_path};
    use std::path::PathBuf;

    #[test]
    fn after_a_delete_from_the_preview_the_next_file_shows() {
        // folder, file, file, folder, file
        let files = [false, true, true, false, true];
        assert_eq!(file_after_delete(&files, 1), Some(2), "the next file");
        assert_eq!(file_after_delete(&files, 2), Some(4), "a folder between is passed over");
        assert_eq!(file_after_delete(&files, 4), Some(2), "the last file: the one before it");
        assert_eq!(file_after_delete(&[false, true, false], 1), None, "no other file: the preview closes");
        assert_eq!(file_after_delete(&[true], 0), None);
        assert_eq!(file_after_delete(&[], 0), None);
    }

    #[test]
    fn same_named_files_in_search_results_are_told_apart_by_their_path() {
        // search results: two files named a.jpg in different folders, then another file
        let a1 = PathBuf::from(r"C:\one\a.jpg");
        let a2 = PathBuf::from(r"C:\two\a.jpg");
        let b = PathBuf::from(r"C:\two\b.jpg");
        let rows = vec![(Some(a1.clone()), false), (Some(a2.clone()), false), (Some(b.clone()), false)];
        // Delete on the second a.jpg acts on it (the cursor is on it) and DirectLook goes on to the row after it
        assert_eq!(look_delete_plan(&rows, 1, &a2), Some(Some(b.clone())));
        // ... and not when the cursor is on the first a.jpg: that is another file of the same name
        assert_eq!(look_delete_plan(&rows, 0, &a2), None);
        // the path is compared as Windows does: case and slashes do not matter
        #[cfg(windows)]
        assert_eq!(look_delete_plan(&rows, 1, std::path::Path::new("c:/TWO/A.jpg")), Some(Some(b.clone())));
        // the last row: the file before it is shown, the second a.jpg's own row, not the first a.jpg
        assert_eq!(look_delete_plan(&rows, 2, &b), Some(Some(a2.clone())));
        // after the delete the cursor goes to the row of that path, not to the first row of that name
        assert_eq!(row_of_path(&a2, rows.iter().map(|r| r.0.clone())), Some(1));
        assert_eq!(row_of_path(&a1, rows.iter().map(|r| r.0.clone())), Some(0));
        assert_eq!(row_of_path(std::path::Path::new(r"C:\three\a.jpg"), rows.iter().map(|r| r.0.clone())), None);
        // a folder under the cursor is never deleted from the preview
        assert_eq!(look_delete_plan(&[(Some(a1.clone()), true)], 0, &a1), None);
    }
