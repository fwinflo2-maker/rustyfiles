use super::pin_kind;
use std::path::PathBuf;

/// Issue 1325: a shortcut on the desktop to a folder could not be pinned to the sidebar (the row was only there for folders). A
/// single `.lnk` gets the row too; its folder is read when it is pressed (off the UI thread).
#[test]
fn a_folder_or_a_single_shortcut_can_be_pinned() {
    let p = |s: &str| vec![PathBuf::from(s)];
    assert_eq!(pin_kind(&p(r"C:\Users\me\Music"), true), Some(false));
    assert_eq!(pin_kind(&p(r"C:\Users\me\Desktop\Projects.lnk"), false), Some(true));
    assert_eq!(pin_kind(&p(r"C:\Users\me\Desktop\Projects.LNK"), false), Some(true));
    assert_eq!(pin_kind(&p(r"C:\Users\me\Desktop\notes.txt"), false), None);
    assert_eq!(pin_kind(&[PathBuf::from("a.lnk"), PathBuf::from("b.lnk")], false), None);
}
