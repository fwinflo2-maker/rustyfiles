    /// A description is shown as written: a path's backslashes, a list-like start and an asterisk are not read as Markdown.
    #[test]
    fn a_description_stays_as_written() {
        let source = "C:\\Users\\x\n1. a *b*";
        let (shown, at) = super::disclosure(source, 0, true, "Less");
        assert_eq!(&shown[..at], format!("{source} "));
        assert_eq!(&shown[at..], "Less");
        let (shown, at) = super::disclosure("Üç satır", "Üç".len(), false, "Devamı");
        assert_eq!(&shown[..at], "Üç… ");
        assert_eq!(&shown[at..], "Devamı");
    }

    /// The Dock's "Dock settings" opened DirectLook's page while rustyfiles ran: the page's name has to reach the running copy.
    #[test]
    fn a_settings_page_is_known_by_its_argument() {
        assert_eq!(super::page_from_arg("dock"), super::Page::Dock);
        assert_eq!(super::page_from_arg("addons"), super::Page::Addons);
        assert_eq!(super::page_from_arg(""), super::Page::Look);
    }

    #[test]
    fn extension_lists_are_normalized() {
        assert_eq!(super::normalize_exts("iso, .PSD ;; insv *.Mkv .iso"), ".iso;.psd;.insv;.mkv");
        assert_eq!(super::normalize_exts("  "), "");
    }
