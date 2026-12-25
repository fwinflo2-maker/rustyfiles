use super::{MOVE_TO_MAX, move_targets};
use std::path::PathBuf;

#[test]
fn folders_in_name_order_without_the_selected_ones() {
    let shown = ["photos 10", "Archive", "photos 2", "Work", "beta"];
    let selected = [PathBuf::from(r"C:\x\work"), PathBuf::from(r"C:\x\notes.txt")];
    // "work" is selected (in other letter case: Windows' names ignore it), and numbers sort by their value
    assert_eq!(move_targets(shown.into_iter(), &selected), ["Archive", "beta", "photos 2", "photos 10"]);
}

#[test]
fn no_folders_no_rows() {
    assert!(move_targets(std::iter::empty(), &[PathBuf::from(r"C:\x\a.txt")]).is_empty());
}

#[test]
fn a_huge_folder_lists_its_first_folders_by_name() {
    let names: Vec<String> = (0..MOVE_TO_MAX + 50).rev().map(|i| format!("dir {i}")).collect();
    let got = move_targets(names.iter().map(String::as_str), &[]);
    assert_eq!(got.len(), MOVE_TO_MAX);
    assert_eq!(got.first().map(String::as_str), Some("dir 0"));
    assert_eq!(got.last(), Some(&format!("dir {}", MOVE_TO_MAX - 1)));
}
