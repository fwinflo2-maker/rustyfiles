    use super::{RecentSort, sort_recent};
    use crate::places::Recent;
    use std::path::PathBuf;

    fn r(name: &str, size: Option<u64>) -> Recent {
        Recent { name: name.into(), target: PathBuf::from(name), used_ms: 0, is_dir: size.is_none(), size, created_ms: None }
    }

    #[test]
    fn the_size_orders_put_the_folders_with_the_smallest_files() {
        let mut v = vec![r("big", Some(100)), r("folder", None), r("small", Some(1))];
        sort_recent(&mut v, RecentSort::SizeAsc);
        assert_eq!(v.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["folder", "small", "big"]);
        sort_recent(&mut v, RecentSort::SizeDesc);
        assert_eq!(v.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["big", "small", "folder"]);
    }

    #[test]
    fn the_feeds_own_order_is_left_alone() {
        let mut v = vec![r("b", Some(5)), r("a", Some(1))];
        sort_recent(&mut v, RecentSort::Opened);
        assert_eq!(v.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["b", "a"]);
    }
