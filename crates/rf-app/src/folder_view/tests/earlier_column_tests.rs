use super::is_earlier_column;
use std::path::Path;

/// Issue 3573: only a column before the list's own has columns after it to keep open.
#[test]
fn a_column_before_the_lists_own_is_an_earlier_one() {
    let current = Some(Path::new("/a/b/c"));
    assert!(is_earlier_column(current, Path::new("/a/b")) && is_earlier_column(current, Path::new("/")));
    assert!(!is_earlier_column(current, Path::new("/a/b/c")), "the list's own");
    assert!(!is_earlier_column(current, Path::new("/a/b/c/d")), "the selected folder's, after it");
    assert!(!is_earlier_column(current, Path::new("/a/bb")) && !is_earlier_column(None, Path::new("/a")));
}
