    use super::RunningScan;
    use std::path::Path;
    use std::sync::Arc;

    #[test]
    fn concurrent_views_share_a_scan_and_a_later_refresh_starts_another() {
        let root = Path::new("scan-test-a");
        let first = RunningScan::join(root).ok().unwrap();
        let mut other = RunningScan::join(root).err().unwrap();
        let independent = RunningScan::join(Path::new("scan-test-b")).ok().unwrap();
        let result = Arc::new(rf_win::git::GitStatus::default());
        first.finish(Some(result.clone()));
        assert!(Arc::ptr_eq(&other.try_recv().unwrap().unwrap().unwrap(), &result));
        assert!(RunningScan::join(root).is_ok());
        drop(independent);
    }

    #[test]
    fn failed_or_abandoned_scans_release_waiters() {
        let root = Path::new("scan-test-c");
        let first = RunningScan::join(root).ok().unwrap();
        let mut other = RunningScan::join(root).err().unwrap();
        first.finish(None);
        assert!(other.try_recv().unwrap().unwrap().is_none());
        let next = RunningScan::join(root).ok().unwrap();
        let mut last = RunningScan::join(root).err().unwrap();
        drop(next);
        assert!(last.try_recv().is_err());
        assert!(RunningScan::join(root).is_ok());
    }
