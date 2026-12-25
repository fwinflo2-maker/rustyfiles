    use super::{recycle_drop_items, reordered_sidebar_pins, sidebar_bin_layout, SidebarBinLayout};
    use crate::settings::SidebarRecyclePlace;
    use std::path::{Path, PathBuf};

    #[test]
    fn recycle_bin_appears_in_exactly_one_place_or_nowhere_when_hidden() {
        assert_eq!(
            sidebar_bin_layout(SidebarRecyclePlace::Bottom, true, true, false),
            SidebarBinLayout { recycle_in_pinned: false, recycle_in_list: false, recycle_at_bottom: true, hd_in_list: false, hd_at_bottom: true },
        );
        assert_eq!(
            sidebar_bin_layout(SidebarRecyclePlace::List, true, true, false),
            SidebarBinLayout { recycle_in_pinned: false, recycle_in_list: true, recycle_at_bottom: false, hd_in_list: true, hd_at_bottom: false },
        );
        assert_eq!(
            sidebar_bin_layout(SidebarRecyclePlace::Pinned, true, true, false),
            SidebarBinLayout { recycle_in_pinned: true, recycle_in_list: false, recycle_at_bottom: false, hd_in_list: false, hd_at_bottom: true },
        );
        assert_eq!(
            sidebar_bin_layout(SidebarRecyclePlace::Pinned, true, false, false),
            SidebarBinLayout { recycle_in_pinned: true, recycle_in_list: false, recycle_at_bottom: false, hd_in_list: false, hd_at_bottom: false },
        );
        for place in [SidebarRecyclePlace::Bottom, SidebarRecyclePlace::List, SidebarRecyclePlace::Pinned] {
            let layout = sidebar_bin_layout(place, false, true, true);
            assert!(!layout.recycle_in_pinned && !layout.recycle_in_list && !layout.recycle_at_bottom);
            assert!(!layout.hd_in_list && !layout.hd_at_bottom);
        }
    }

    #[test]
    fn a_drop_on_the_bin_takes_local_items_only() {
        let paths = vec![
            PathBuf::from(r"C:\Users\a\Desktop\report.txt"),
            PathBuf::from("ftp://example.com/report.txt"),
            PathBuf::from(r"C:\$Recycle.Bin\S-1-5-21\$RABC123.txt"),
        ];
        assert_eq!(recycle_drop_items(&paths), [PathBuf::from(r"C:\Users\a\Desktop\report.txt")]);
        assert!(recycle_drop_items(&[]).is_empty());
    }

    #[test]
    fn recycle_bin_moves_to_top_middle_and_back_to_bottom() {
        let pins: Vec<_> = ["A", "B", "C"].into_iter().map(PathBuf::from).collect();
        let (same, top) = reordered_sidebar_pins(&pins, true, None, None, Some(Path::new("A"))).unwrap();
        assert_eq!(same, pins);
        assert_eq!(top, Some(0));
        let (same, middle) = reordered_sidebar_pins(&pins, true, top, None, Some(Path::new("B"))).unwrap();
        assert_eq!(same, pins);
        assert_eq!(middle, Some(2));
        let (same, bottom) = reordered_sidebar_pins(&pins, true, middle, None, Some(Path::new("C"))).unwrap();
        assert_eq!(same, pins);
        assert_eq!(bottom, None);
    }

    #[test]
    fn folders_can_move_across_or_onto_the_bin() {
        let pins: Vec<_> = ["A", "B", "C"].into_iter().map(PathBuf::from).collect();
        let (moved, position) = reordered_sidebar_pins(&pins, true, Some(1), Some(Path::new("A")), Some(Path::new("C"))).unwrap();
        assert_eq!(moved, [PathBuf::from("B"), PathBuf::from("C"), PathBuf::from("A")]);
        assert_eq!(position, Some(0));
        let (moved, position) = reordered_sidebar_pins(&pins, true, None, Some(Path::new("A")), None).unwrap();
        assert_eq!(moved, [PathBuf::from("B"), PathBuf::from("C"), PathBuf::from("A")]);
        assert_eq!(position, Some(2));
    }

    #[test]
    fn stale_positions_and_missing_targets_are_safe() {
        let pins: Vec<_> = ["A", "B"].into_iter().map(PathBuf::from).collect();
        assert_eq!(reordered_sidebar_pins(&pins, true, Some(99), None, Some(Path::new("A"))).unwrap().1, Some(0));
        assert!(reordered_sidebar_pins(&pins, true, None, None, Some(Path::new("gone"))).is_none());
        assert!(reordered_sidebar_pins(&pins, true, None, None, None).is_none());
        assert!(reordered_sidebar_pins(&[], true, None, None, None).is_none());
        assert!(reordered_sidebar_pins(&pins, false, None, None, Some(Path::new("A"))).is_none());
        assert_eq!(reordered_sidebar_pins(&pins, false, None, Some(Path::new("A")), Some(Path::new("B"))).unwrap().0,
            [PathBuf::from("B"), PathBuf::from("A")]);
    }
