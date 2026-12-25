    use super::{Path, tagged_hit};
    use rf_core::EntryKind;

    #[test]
    fn unc_share_roots_show_the_share_without_adding_a_path_component() {
        for path in [
            r"\\server\share",
            r"\\server\share\",
            r"\\?\UNC\server\share",
            r"\\?\UNC\server\share\",
        ] {
            let path = Path::new(path);
            let (entry, parent) = tagged_hit(path, EntryKind::Dir, 0, 0, 0, 0);
            assert_eq!(entry.shown(), "share", "{path:?}");
            assert!(entry.name.is_empty(), "{path:?}");
            assert_eq!(parent.as_os_str(), path.as_os_str());
        }
    }

    #[test]
    fn tagged_items_with_a_filename_keep_it() {
        for (path, name) in [(r"\\server\share\reports", "reports"), (r"D:\reports", "reports")] {
            let path = Path::new(path);
            let (entry, parent) = tagged_hit(path, EntryKind::Dir, 0, 0, 0, 0);
            assert_eq!(entry.shown(), name);
            assert!(entry.label.is_none());
            assert_eq!(parent.join(&*entry.name), path);
        }
    }
