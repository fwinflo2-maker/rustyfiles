    use super::size_group;

    /// Issue 1372: Explorer keeps 1 MB, 128 MB and 1 GB exactly in the group below, and has a
    /// "Gigantic (> 4 GB)" group after "Huge"; 16 KB exactly is already "Small" in both.
    #[test]
    fn the_exact_limits_stay_in_the_group_below() {
        const KB: u64 = 1024;
        const MB: u64 = 1024 * KB;
        const GB: u64 = 1024 * MB;
        assert_eq!(size_group(0).0, 1);
        assert_eq!(size_group(16 * KB - 1).0, 2);
        assert_eq!(size_group(16 * KB).0, 3);
        assert_eq!(size_group(MB).0, 3);
        assert_eq!(size_group(MB + 1).0, 4);
        assert_eq!(size_group(128 * MB).0, 4);
        assert_eq!(size_group(128 * MB + 1).0, 5);
        assert_eq!(size_group(GB).0, 5);
        assert_eq!(size_group(GB + 1).0, 6);
        assert_eq!(size_group(4 * GB).0, 6);
        assert_eq!(size_group(4 * GB + 1).0, 7);
    }
