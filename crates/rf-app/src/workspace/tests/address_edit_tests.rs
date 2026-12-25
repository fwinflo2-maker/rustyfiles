    use super::address_edit_stale;
    use rf_core::Location;
    use std::path::PathBuf;

    #[test]
    fn address_edit_becomes_stale_after_navigation() {
        let sub = Location::Path(PathBuf::from(r"C:\A\B"));
        let parent = Location::Path(PathBuf::from(r"C:\A"));
        assert!(address_edit_stale(true, Some(&sub), &parent));
        assert!(address_edit_stale(true, Some(&parent), &Location::Home));
    }

    #[test]
    fn address_edit_stays_active_when_location_is_unchanged_or_not_editing() {
        let cur = Location::Path(PathBuf::from(r"C:\A\B"));
        let next = Location::Path(PathBuf::from(r"C:\A"));
        assert!(!address_edit_stale(true, Some(&cur), &cur));
        assert!(!address_edit_stale(false, Some(&cur), &next));
        assert!(!address_edit_stale(true, None, &next));
    }
