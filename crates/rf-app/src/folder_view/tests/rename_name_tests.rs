    use super::{ExtDisplay, row_name, shown_name, shown_new_name};
    use rf_core::{Entry, EntryKind};
    use std::sync::Arc;

    fn file(name: &str) -> Entry {
        Entry::new(name, EntryKind::File, 0, 0, 0, 0)
    }

    fn dir(name: &str) -> Entry {
        Entry::new(name, EntryKind::Dir, 0, 0, 0, 0)
    }

    /// The name a row shows while its rename is under way is what an entry of that name would show: whole, or without its
    /// extension when extensions are hidden (a folder and a name that is all extension keep theirs).
    #[test]
    fn the_new_name_of_a_rename_is_shown_as_an_entry_of_that_name_would_be() {
        let all = ExtDisplay { show: true, hide_shortcuts: false };
        let none = ExtDisplay { show: false, hide_shortcuts: false };
        let no_links = ExtDisplay { show: true, hide_shortcuts: true };

        assert_eq!(shown_new_name("report.pdf", false, all), "report.pdf");
        assert_eq!(shown_new_name("report.pdf", false, none), "report");
        assert_eq!(shown_new_name("archive.tar.gz", false, none), "archive.tar");
        assert_eq!(shown_new_name(".gitignore", false, none), ".gitignore");
        assert_eq!(shown_new_name("folder.v2", true, none), "folder.v2");
        assert_eq!(shown_new_name("noext", false, none), "noext");
        assert_eq!(shown_new_name("ends.", false, none), "ends.");

        assert_eq!(shown_new_name("4-Media.lnk", false, all), "4-Media.lnk");
        assert_eq!(shown_new_name("4-Media.lnk", false, no_links), "4-Media");
        assert_eq!(shown_new_name("Site.URL", false, no_links), "Site");
        assert_eq!(shown_new_name("Tool.appref-ms", false, no_links), "Tool");
        assert_eq!(shown_new_name("My.App.lnk", false, no_links), "My.App");
        assert_eq!(shown_new_name("report.pdf", false, no_links), "report.pdf");
        assert_eq!(shown_new_name("folder.lnk", true, no_links), "folder.lnk");
        assert_eq!(shown_new_name(".lnk", false, no_links), ".lnk");
    }

    #[test]
    fn shortcut_extensions_hide_only_when_opted_in() {
        let all = ExtDisplay { show: true, hide_shortcuts: false };
        let no_links = ExtDisplay { show: true, hide_shortcuts: true };
        let none = ExtDisplay { show: false, hide_shortcuts: true };

        assert_eq!(shown_name(&file("4-Media.lnk"), all), "4-Media.lnk");
        assert_eq!(shown_name(&file("4-Media.lnk"), no_links), "4-Media");
        assert_eq!(shown_name(&file("Site.URL"), no_links), "Site");
        assert_eq!(shown_name(&file("Old.pif"), no_links), "Old");
        assert_eq!(shown_name(&file("Tool.appref-ms"), no_links), "Tool");
        assert_eq!(shown_name(&file("report.pdf"), no_links), "report.pdf");
        assert_eq!(shown_name(&dir("dir.lnk"), no_links), "dir.lnk");
        assert_eq!(shown_name(&file(".lnk"), no_links), ".lnk");
        assert_eq!(shown_name(&file("report.pdf"), none), "report");
        assert_eq!(shown_name(&file("4-Media.lnk"), none), "4-Media");

        let renamed: (Arc<str>, Arc<str>) = ("4-Media.lnk".into(), "5-Media.lnk".into());
        assert_eq!(row_name(&file("4-Media.lnk"), no_links, Some(&renamed)), "5-Media");
    }
