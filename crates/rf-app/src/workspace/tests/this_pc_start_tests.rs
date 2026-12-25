    use super::{WIN_E_PLACE, names_no_folder_for};

    #[test]
    fn a_request_for_this_pc_names_no_folder_when_this_pc_opens_home() {
        let this_pc = [WIN_E_PLACE, "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}", "shell:::{20D04FE0-3AEA-1069-A2D8-08002B30309D}"];
        for m in this_pc {
            assert!(names_no_folder_for(m, true), "{m:?}: This PC is Home, the open window shows it");
            assert!(!names_no_folder_for(m, false), "{m:?}: This PC stays a place of its own: a tab, as before");
        }
        for m in ["", "--win-e", "shell:Home"] {
            assert_eq!(names_no_folder_for(m, true), names_no_folder_for(m, false), "{m:?}");
        }
        for m in ["C:/Users", "shell:RecycleBinFolder", "--quick-search"] {
            assert!(!names_no_folder_for(m, true), "{m:?}");
        }
    }
