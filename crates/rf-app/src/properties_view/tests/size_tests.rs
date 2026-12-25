use super::{DEFAULT_SIZE, fit_size};

#[test]
fn a_window_is_found_again_by_its_items_in_any_order_and_letter_case() {
    use super::same_items;
    use std::path::PathBuf;
    let a = same_items(&[PathBuf::from(r"C:\Docs\a.txt"), PathBuf::from(r"C:\Docs\B.txt")]);
    let b = same_items(&[PathBuf::from(r"c:\docs\b.txt"), PathBuf::from(r"C:\Docs\a.txt")]);
    assert_eq!(a, b);
    assert_ne!(a, same_items(&[PathBuf::from(r"C:\Docs\a.txt")]));
    // a folder with and without its closing backslash is one item
    assert_eq!(same_items(&[PathBuf::from(r"C:\Docs\")]), same_items(&[PathBuf::from(r"C:\Docs")]));
}

#[test]
fn the_window_keeps_the_size_it_was_left_at_within_the_display() {
    assert_eq!(fit_size(DEFAULT_SIZE, Some([1920., 1080.])), DEFAULT_SIZE);
    assert_eq!(fit_size([700., 900.], Some([1920., 1080.])), [700., 900.]);
    // a laptop at 150 %: 1366 x 768 physical is about 910 x 512 logical
    assert_eq!(fit_size([500., 680.], Some([910., 512.])), [500., 460.8]);
    // never under the least size
    assert_eq!(fit_size([100., 100.], None), [460., 460.]);
}

#[test]
fn shortcuts_open_on_shortcut_tab_by_default() {
    use super::{Page, default_start_page};
    use std::path::PathBuf;
    assert_eq!(default_start_page(&[PathBuf::from(r"C:\App\a.lnk")], Page::General), Page::Shortcut);
    assert_eq!(default_start_page(&[PathBuf::from(r"C:\App\a.URL")], Page::General), Page::WebShortcut);
    assert_eq!(default_start_page(&[PathBuf::from(r"C:\App\a.txt")], Page::General), Page::General);
    assert_eq!(
        default_start_page(&[PathBuf::from(r"C:\App\a.lnk"), PathBuf::from(r"C:\App\b.lnk")], Page::General),
        Page::General
    );
    assert_eq!(default_start_page(&[PathBuf::from(r"C:\App\a.lnk")], Page::Hashes), Page::Hashes);
}
