use super::hidden_ext_for;
use crate::folder_view::ExtDisplay;
use rf_core::{Entry, EntryKind};

fn file(name: &str) -> Entry {
    Entry::new(name, EntryKind::File, 0, 0, 0, 0)
}

fn dir(name: &str) -> Entry {
    Entry::new(name, EntryKind::Dir, 0, 0, 0, 0)
}

#[test]
fn shortcut_extension_is_preserved_for_rename_when_hidden() {
    let all = ExtDisplay { show: true, hide_shortcuts: false };
    let no_links = ExtDisplay { show: true, hide_shortcuts: true };
    let none = ExtDisplay { show: false, hide_shortcuts: false };

    assert_eq!(hidden_ext_for(&file("4-Media.lnk"), all), None);
    assert_eq!(hidden_ext_for(&file("4-Media.lnk"), no_links).as_deref(), Some(".lnk"));
    assert_eq!(hidden_ext_for(&file("Site.URL"), no_links).as_deref(), Some(".URL"));
    assert_eq!(hidden_ext_for(&file("Tool.AppRef-MS"), no_links).as_deref(), Some(".AppRef-MS"));
    assert_eq!(hidden_ext_for(&file("report.pdf"), no_links), None);
    assert_eq!(hidden_ext_for(&dir("dir.lnk"), no_links), None);
    assert_eq!(hidden_ext_for(&file(".lnk"), no_links), None);
    assert_eq!(hidden_ext_for(&file("report.pdf"), none).as_deref(), Some(".pdf"));
}
