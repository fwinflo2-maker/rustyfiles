    use super::same_root;
    use std::path::Path;

    /// Issue 1432: a tab at a drive's root takes the drive's name; only the root itself, not a folder on it.
    #[test]
    fn only_a_drive_root_is_named_after_its_drive() {
        assert!(same_root(Path::new(r"D:\"), Path::new(r"D:\")));
        assert!(same_root(Path::new(r"D:\"), Path::new("d:")));
        assert!(!same_root(Path::new(r"D:\"), Path::new(r"D:\Backup")));
        assert!(!same_root(Path::new(r"D:\"), Path::new(r"E:\")));
    }
