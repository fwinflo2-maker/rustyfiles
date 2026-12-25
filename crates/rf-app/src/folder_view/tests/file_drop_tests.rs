    use super::valid_item_drop;
    use std::path::{Path, PathBuf};

    #[test]
    fn a_child_folder_or_program_accepts_a_file_but_never_itself() {
        let file = PathBuf::from(r"C:\files\report.txt");
        let folder = Path::new(r"C:\files\sub");
        let program = Path::new(r"C:\files\sign.EXE");
        assert!(valid_item_drop(std::slice::from_ref(&file), folder, true));
        assert!(valid_item_drop(&[file], program, false));
        assert!(!valid_item_drop(&[folder.to_path_buf()], folder, true));
        assert!(!valid_item_drop(&[PathBuf::from(r"c:\files\SIGN.exe")], program, false));
    }
