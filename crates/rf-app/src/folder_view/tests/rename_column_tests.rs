    use super::{LIST_COL_MAX, LIST_COL_MIN, rename_column_width};

    #[test]
    fn folders_follow_the_direction_only_when_asked() {
        use super::{folder_order, folders_follow};
        use rf_core::{SortDir, SortKey, SortSpec};
        let mut s = crate::settings::Settings::default();
        let (up, down) = (SortSpec::default(), SortSpec { dir: SortDir::Desc, ..SortSpec::default() });
        assert_eq!(folders_follow(down, &s), down, "off by default: the folders stay at the top");
        s.folders_follow_sort = true;
        let turned = folders_follow(down, &s);
        assert!(turned.files_first && !turned.dirs_first, "Z to A: at the end");
        assert_eq!(folders_follow(SortSpec { dir: SortDir::Asc, ..turned }, &s), up, "and back at the top");
        // File Explorer goes by the direction alone: the newest first has the folders at the end too
        assert!(folders_follow(up.with_key(SortKey::Modified), &s).files_first);
        let mixed = SortSpec { dirs_first: false, files_first: false, ..down };
        assert_eq!(folders_follow(mixed, &s), mixed, "a folder that mixes them stays mixed");
        (s.folders_first, s.files_first) = (false, true);
        assert_eq!((folder_order(&s, false), folder_order(&s, true)), ((false, true), (true, false)), "files first: the other way round");
        s.files_first = false;
        assert_eq!(folder_order(&s, true), (false, false));
        assert!(folders_follow(down, &s).files_first, "mixed in Settings, folders first in this folder");
    }

    /// Issue 4639: renaming a short name in the List kept the narrow column, so the longer new name was cut off.
    #[test]
    fn the_arrows_in_the_rename_box_stop_at_the_ends_and_leave_grids_alone() {
        let to = |vi, step, forward| super::arrow_has_neighbour(vi, 3, step, forward);
        assert!(to(0, 1, true) && to(1, 1, true) && to(1, 1, false) && to(2, 1, false));
        assert!(!to(2, 1, true), "no item below the last");
        assert!(!to(0, 1, false), "none above the first");
        assert!(!to(0, 4, true), "in a grid the next item is beside this one");
    }

    #[test]
    fn the_rename_column_grows_with_the_typed_name() {
        let chrome = 56.;
        // a short name in the narrowest column: typing past it widens the column to the typed name
        assert_eq!(rename_column_width(LIST_COL_MIN, 200., chrome), 256.);
        // a typed name that still fits leaves the column as its names made it
        assert_eq!(rename_column_width(300., 100., chrome), 300.);
        // and the widest a column stands is still the limit, however long the typed name gets
        assert_eq!(rename_column_width(LIST_COL_MIN, 900., chrome), LIST_COL_MAX);
    }
