    use super::new_tab_start;
    use rf_core::Location;
    use std::path::PathBuf;

    #[test]
    fn a_new_tab_starts_at_home_or_where_the_front_tab_is() {
        let folder = Location::Path(PathBuf::from(r"C:\Work"));
        assert_eq!(new_tab_start(false, Some(folder.clone())), Location::Home);
        assert_eq!(new_tab_start(true, Some(folder.clone())), folder);
        assert_eq!(new_tab_start(true, None), Location::Home);
    }

    #[test]
    fn a_new_tab_from_a_search_opens_the_folder_it_started_from() {
        // (issue 2942: copying the search place ran the same search again in the new tab)
        let search = Location::Search { root: PathBuf::from(r"C:\Work"), query: "report".into() };
        assert_eq!(new_tab_start(true, Some(search)), Location::Path(PathBuf::from(r"C:\Work")));
    }

    #[test]
    fn a_new_tab_from_settings_or_the_recycle_bin_starts_at_home() {
        // (issue 358: these are one tab per window, so asking for the same place again opened nothing)
        assert_eq!(new_tab_start(true, Some(Location::Settings)), Location::Home);
        assert_eq!(new_tab_start(true, Some(Location::RecycleBin)), Location::Home);
        assert_eq!(new_tab_start(true, Some(Location::Downloads)), Location::Home);
    }
