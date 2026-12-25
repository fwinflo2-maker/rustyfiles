    use super::{remember_named, window_title_for};
    use crate::settings::{NamedSession, SessionPane, SessionTabMark, Settings};

    #[test]
    fn a_session_saved_again_under_its_name_replaces_the_old_one_in_place() {
        let s = |name: &str, tab: &str| NamedSession { name: name.into(), tabs: vec![tab.into()], ..Default::default() };
        let mut list = Vec::new();
        remember_named(&mut list, s("Work", "C:\\A"));
        remember_named(&mut list, s("Photos", "D:\\P"));
        remember_named(&mut list, s("work", "C:\\B"));
        assert_eq!(list.len(), 2);
        assert_eq!((list[0].name.as_str(), list[0].tabs[0].as_str()), ("work", "C:\\B"), "same place, the new tabs");
        assert_eq!(list[1].name, "Photos");
    }

    #[test]
    fn window_title_keeps_custom_tab_name_across_dual_pane_switches() {
        assert_eq!(window_title_for(Some("test1"), "Downloads"), "test1 - rustyfiles");
        assert_eq!(window_title_for(Some("test1"), "Documents"), "test1 - rustyfiles");
        assert_eq!(window_title_for(Some("  test1  "), "Documents"), "test1 - rustyfiles");
        assert_eq!(window_title_for(None, "Downloads"), "Downloads - rustyfiles");
        assert_eq!(window_title_for(Some("   "), "Downloads"), "Downloads - rustyfiles");
    }

    #[test]
    fn named_session_with_dual_pane_and_custom_tab_name_round_trips_through_toml() {
        let session = NamedSession {
            name: "mysession".into(),
            tabs: vec![String::new(), r"C:\Left".into()],
            panes: vec![SessionPane { tab: 1, location: r"D:\Right".into(), active: true }],
            active: 1,
            marks: vec![SessionTabMark { tab: 1, pinned: false, name: "test1".into() }],
        };
        let settings = Settings { saved_sessions: vec![session.clone()], ..Default::default() };
        let text = toml::to_string_pretty(&settings).unwrap();
        let loaded = Settings::parse_lenient_pub(&text).unwrap();
        assert_eq!(loaded.saved_sessions, vec![session]);
    }
