#[test]
fn inalterm_gets_a_row_of_its_own_only_when_it_is_not_the_terminal() {
    // (when it is the terminal chosen, the terminal row already is inalterm's: a second one doubled it, the user 2026-12-23)
    assert!(super::inalterm_row_wanted(true, false));
    assert!(!super::inalterm_row_wanted(true, true));
    assert!(!super::inalterm_row_wanted(false, false));
}

#[test]
fn several_items_at_a_root_get_a_real_archive_name() {
    // issue 5380: the root has no folder name, so the stem must not be the root itself
    let items = [std::path::PathBuf::from("/1"), std::path::PathBuf::from("/2.txt")];
    let (dir, stem) = super::archive_stem(&items).unwrap();
    assert_eq!(dir, std::path::PathBuf::from("/"));
    assert!(!stem.is_empty() && !stem.contains(['\\', '/', ':']), "{stem}");
    let items = [std::path::PathBuf::from("/x/1"), std::path::PathBuf::from("/x/2.txt")];
    assert_eq!(super::archive_stem(&items).unwrap().1, "x");
}

use super::group_keys;
use crate::folder_view::GroupBy;

/// Issue 1084: shell items without a file-system path leave out Tag and Folder grouping unless already active.
#[test]
fn group_menu_hides_path_only_keys_without_paths() {
    let shell = group_keys(GroupBy::None, false);
    assert!(shell.contains(&GroupBy::Modified));
    assert!(shell.contains(&GroupBy::Created));
    assert!(!shell.contains(&GroupBy::Tag));
    assert!(!shell.contains(&GroupBy::Folder));

    let local = group_keys(GroupBy::None, true);
    assert!(local.contains(&GroupBy::Tag));
    assert!(local.contains(&GroupBy::Folder));

    // an active grouping stays visible so its check mark shows and the user can switch off it
    assert!(group_keys(GroupBy::Tag, false).contains(&GroupBy::Tag));
    assert!(!group_keys(GroupBy::Tag, false).contains(&GroupBy::Folder));
    assert!(group_keys(GroupBy::Folder, false).contains(&GroupBy::Folder));
}
