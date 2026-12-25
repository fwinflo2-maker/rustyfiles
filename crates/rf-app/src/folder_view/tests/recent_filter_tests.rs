    use super::{RecentSize, RecentWhen};

    #[test]
    fn the_created_filter_keeps_the_window_and_unknown_stamps() {
        let now = 1_000_000_000_000;
        assert!(RecentWhen::Any.keeps(Some(0), now));
        assert!(RecentWhen::Day.keeps(None, now), "no stamp: kept");
        assert!(RecentWhen::Day.keeps(Some(now - 3_600_000), now));
        assert!(!RecentWhen::Day.keeps(Some(now - 25 * 3_600_000), now));
        assert!(RecentWhen::Week.keeps(Some(now - 6 * 86_400_000), now));
        assert!(!RecentWhen::Week.keeps(Some(now - 8 * 86_400_000), now));
        assert!(RecentWhen::Month.keeps(Some(now - 29 * 86_400_000), now));
        assert!(!RecentWhen::Month.keeps(Some(now - 31 * 86_400_000), now));
    }

    #[test]
    fn the_size_filter_buckets_files_and_keeps_folders_and_unknown_sizes() {
        let mb = RecentSize::MB;
        assert!(RecentSize::Any.keeps(Some(10), false));
        assert!(RecentSize::Small.keeps(Some(mb - 1), false));
        assert!(!RecentSize::Small.keeps(Some(mb), false));
        assert!(RecentSize::Medium.keeps(Some(mb), false));
        assert!(RecentSize::Medium.keeps(Some(10 * mb), false));
        assert!(!RecentSize::Medium.keeps(Some(101 * mb), false));
        assert!(RecentSize::Large.keeps(Some(101 * mb), false));
        assert!(RecentSize::Small.keeps(Some(10 * mb), true), "a folder has no size to judge");
        assert!(RecentSize::Small.keeps(None, false), "unknown: kept");
    }
