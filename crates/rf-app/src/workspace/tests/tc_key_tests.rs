    use super::{TcKey, tc_key};
    use gpui::{Keystroke, OperatingSystem};

    #[test]
    fn only_the_bare_keys_are_total_commanders() {
        let k = |s: &str| tc_key(&Keystroke::parse_with_os(s, OperatingSystem::Windows).unwrap());
        assert_eq!(k("f5"), Some(TcKey::Copy));
        assert_eq!(k("f6"), Some(TcKey::Move));
        assert_eq!(k("f7"), Some(TcKey::NewFolder));
        // (the places F5 and F6 copy to and from: a phone's folder is one, This PC and Home are not)
        let phone = rf_core::Location::Shell { parsing: r"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\\?\usb#vid_04e8\SID-{10001,,242114080768}".into(), name: String::new() };
        assert!(super::is_device_folder(&phone));
        assert!(!super::is_device_folder(&rf_core::Location::this_pc()));
        assert!(!super::is_device_folder(&rf_core::Location::Home));
        assert_eq!(k("f8"), Some(TcKey::Delete));
        assert_eq!(k("insert"), Some(TcKey::Mark));
        // the chords keep their own bindings: Shift+F5 / Shift+F6 to the other pane, Ctrl+Insert copy, Shift+Insert paste
        assert_eq!(k("shift-f5"), None);
        assert_eq!(k("ctrl-insert"), None);
        assert_eq!(k("shift-insert"), None);
        assert_eq!(k("alt-f7"), None);
        assert_eq!(k("f9"), None);
    }
