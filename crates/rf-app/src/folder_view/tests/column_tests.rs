    use std::path::{Path, PathBuf};

    use super::{ColumnsStart, column_ancestors};

    #[test]
    fn divider_width_is_bounded() {
        use super::{folder_width, px};
        assert_eq!(folder_width(px(-100.)), px(140.));
        assert_eq!(folder_width(px(412.)), px(412.));
        assert_eq!(folder_width(px(4000.)), px(1200.));
    }

    fn dirs(cur: &str, root: Option<&str>) -> Vec<PathBuf> {
        column_ancestors(Path::new(cur), root.map(Path::new))
    }

    fn paths(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn refresh_discards_a_side_column_read_from_before_an_external_rename() {
        let dir = std::env::temp_dir().join(format!("rf-column-{}-{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let old = dir.join("培训");
        let new = dir.join("公众号推文");
        let child = "20261209 思考深度和上下文怎么选";
        let names = |path: &Path| {
            let mut names = Vec::new();
            rf_win::list_dir(path, 4096, &|| false, &mut |batch| {
                names.extend(batch.into_iter().map(|e| e.name.to_string()));
            }).unwrap();
            names
        };
        std::fs::create_dir(&dir).unwrap();
        std::fs::create_dir(&old).unwrap();
        let mut reads = super::ColumnReads::default();
        let before = reads.start(&dir).unwrap();
        let stale = names(&dir);
        std::fs::rename(&old, &new).unwrap();
        std::fs::create_dir(new.join(child)).unwrap();

        // F5 while the old result is still on its way to the UI.
        reads.invalidate();
        let after = reads.start(&dir).unwrap();
        assert_eq!(stale, ["培训"]);
        assert!(!reads.finish(&dir, before));
        assert!(reads.start(&dir).is_none(), "the new read is still pending");
        assert!(reads.finish(&dir, after));
        assert_eq!(names(&dir), ["公众号推文"]);
        assert_eq!(names(&new), [child]);
        std::fs::remove_dir(new.join(child)).unwrap();
        std::fs::remove_dir(new).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn column_reads_forget_only_the_updated_folder() {
        let mut reads = super::ColumnReads::default();
        let a = PathBuf::from("a");
        let b = PathBuf::from("b");
        let stale_a = reads.start(&a).unwrap();
        let keep_b = reads.start(&b).unwrap();

        reads.forget(&a);
        assert!(!reads.finish(&a, stale_a));
        let fresh_a = reads.start(&a).unwrap();
        assert!(reads.finish(&b, keep_b));
        assert!(reads.finish(&a, fresh_a));
    }

    #[test]
    fn two_folders_above_the_lists_own_where_no_column_stands_yet() {
        assert_eq!(dirs("C:/a/b/c/d", None), paths(&["C:/a/b", "C:/a/b/c"]));
        assert_eq!(dirs("C:/a", None), paths(&["C:/"]));
        assert_eq!(dirs("C:/", None), paths(&[]));
        assert_eq!(dirs("C:/a/b/c/d", Some("D:/x")), paths(&["C:/a/b", "C:/a/b/c"]), "another place");
    }

    #[test]
    fn the_leftmost_column_stays_while_the_list_is_in_it_or_under_it() {
        // a click in the first column: its folder is the list's now, and it is still the first column
        assert_eq!(dirs("C:/a/b", Some("C:/a/b")), paths(&[]));
        // a click in the second one
        assert_eq!(dirs("C:/a/b/c", Some("C:/a/b")), paths(&["C:/a/b"]));
        // going deeper adds columns on the right
        assert_eq!(dirs("C:/a/b/c/d/e", Some("C:/a/b")), paths(&["C:/a/b", "C:/a/b/c", "C:/a/b/c/d"]));
        // going up past it starts again
        assert_eq!(dirs("C:/a", Some("C:/a/b")), paths(&["C:/"]));
    }

    #[test]
    fn far_under_the_leftmost_column_the_columns_start_again() {
        assert_eq!(dirs("C:/1/2/3/4/5/6", Some("C:/")).len(), 6);
        assert_eq!(dirs("C:/1/2/3/4/5/6/7", Some("C:/")), paths(&["C:/1/2/3/4/5", "C:/1/2/3/4/5/6"]));
    }

    /// The columns left of `cur`'s with Settings → `column_view_start_at_folder` on (issue 5478).
    fn at_folder(start: &mut ColumnsStart, cur: &str) -> Vec<PathBuf> {
        start.ancestors(Path::new(cur), true)
    }

    #[test]
    fn the_columns_can_start_at_the_opened_folder() {
        let mut s = ColumnsStart::default();
        assert_eq!(at_folder(&mut s, "C:/u/me/Downloads"), paths(&[]), "no parents before it");
        // folders opened from there keep the columns they came from, and a click in the first column goes back to it alone
        assert_eq!(at_folder(&mut s, "C:/u/me/Downloads/a"), paths(&["C:/u/me/Downloads"]));
        assert_eq!(at_folder(&mut s, "C:/u/me/Downloads/a/b"), paths(&["C:/u/me/Downloads", "C:/u/me/Downloads/a"]));
        assert_eq!(at_folder(&mut s, "C:/u/me/Downloads"), paths(&[]));
        // Up from the first column: the folder above is the first one now
        assert_eq!(at_folder(&mut s, "C:/u/me"), paths(&[]));
    }

    #[test]
    fn a_folder_opened_from_outside_is_the_first_column_also_under_the_one_that_was() {
        // the tab stood at the drive: Downloads from the sidebar came after C:, u and me
        let mut s = ColumnsStart::default();
        at_folder(&mut s, "C:/");
        s.opened();
        assert_eq!(at_folder(&mut s, "C:/u/me/Downloads"), paths(&[]));
    }

    #[test]
    fn back_and_forward_show_a_folder_with_the_columns_it_had() {
        let mut s = ColumnsStart::default();
        at_folder(&mut s, "C:/u/me/Downloads");
        at_folder(&mut s, "C:/u/me/Downloads/a");
        s.opened();
        at_folder(&mut s, "C:/u/me/Documents");
        s.went_back_to(Some(Path::new("C:/u/me/Downloads/a")));
        assert_eq!(at_folder(&mut s, "C:/u/me/Downloads/a"), paths(&["C:/u/me/Downloads"]));
        // Home has no columns: a folder opened there is the first one
        s.went_back_to(None);
        assert_eq!(at_folder(&mut s, "C:/u/me/Downloads/a"), paths(&[]));
    }

    #[test]
    fn far_under_the_opened_folder_the_nearest_columns_stay() {
        let mut s = ColumnsStart::default();
        let mut shown = Vec::new();
        for cur in ["C:/1", "C:/1/2", "C:/1/2/3", "C:/1/2/3/4", "C:/1/2/3/4/5", "C:/1/2/3/4/5/6", "C:/1/2/3/4/5/6/7", "C:/1/2/3/4/5/6/7/8"] {
            shown = at_folder(&mut s, cur);
        }
        assert_eq!((shown.len(), shown.first()), (6, Some(&PathBuf::from("C:/1/2"))));
    }

    #[test]
    fn switching_the_setting_starts_the_columns_again_and_off_is_as_it_was() {
        let mut s = ColumnsStart::default();
        let downloads = Path::new("C:/u/me/Downloads");
        assert_eq!(s.ancestors(downloads, false), paths(&["C:/u", "C:/u/me"]));
        assert_eq!(s.ancestors(downloads, true), paths(&[]), "switched on");
        assert_eq!(s.ancestors(downloads, false), paths(&["C:/u", "C:/u/me"]), "switched off");
        // off, a folder under the leftmost column keeps the columns wherever it was opened from
        s.ancestors(Path::new("C:/"), false);
        s.opened();
        assert_eq!(s.ancestors(downloads, false), paths(&["C:/", "C:/u", "C:/u/me"]));
    }
