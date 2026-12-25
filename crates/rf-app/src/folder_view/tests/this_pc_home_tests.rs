    use super::this_pc_to_home;
    use rf_core::Location;

    #[test]
    fn only_this_pc_itself_goes_home_and_only_when_asked() {
        assert!(this_pc_to_home(true, &Location::this_pc()));
        assert!(!this_pc_to_home(false, &Location::this_pc()), "off by default");
        let phone = Location::Shell { parsing: r"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\\?\usb#phone".into(), name: "Phone".into() };
        assert!(!this_pc_to_home(true, &phone), "a phone under This PC stays");
        assert!(!this_pc_to_home(true, &Location::Home), "Home is not redirected: no loop");
        assert!(!this_pc_to_home(true, &Location::Path(r"C:\".into())));
    }

    #[test]
    fn up_from_a_drive_root_is_a_redirect_to_home_that_ends_there() {
        let up = Location::Path(r"C:\".into()).parent().unwrap();
        assert!(this_pc_to_home(true, &up));
        assert_eq!(Location::Home.parent(), None, "Up on Home goes nowhere");
    }
