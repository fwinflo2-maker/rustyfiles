use super::can_open_terminal;
use std::path::Path;

#[test]
fn a_terminal_only_where_one_can_start() {
    let root = std::env::temp_dir().join(format!("rf-can-terminal-{}", std::process::id()));
    let named_like_an_archive = root.join("folder.zip");
    std::fs::create_dir_all(&named_like_an_archive).unwrap();
    let archive = root.join("real.zip");
    std::fs::write(&archive, b"PK").unwrap();
    assert!(can_open_terminal(&root));
    assert!(can_open_terminal(&named_like_an_archive));
    assert!(can_open_terminal(Path::new(r"C:\")));
    assert!(can_open_terminal(Path::new(r"\\server\share")));
    assert!(!can_open_terminal(&archive), "an archive's top level");
    assert!(!can_open_terminal(&archive.join("inside")), "a folder inside it");
    assert!(!can_open_terminal(Path::new("ftp://example.com/pub")));
    assert!(!can_open_terminal(Path::new(r"\\server")), "a server's list of shares");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn inalterm_gets_the_folder_theme_and_language() {
    let dir = Path::new(r"C:\Users\x\a folder");
    let args = super::inalterm_args(dir, "ru-RU", crate::settings::ThemePref::Black);
    let want: Vec<std::ffi::OsString> = ["--cwd", r"C:\Users\x\a folder", "--theme", "black", "--lang", "ru-RU"].iter().map(Into::into).collect();
    assert_eq!(args, want, "the folder stays one argument, spaces and all");
}

#[test]
fn only_ctrl_shift_click_opens_the_terminal_as_administrator() {
    use gpui::Modifiers;
    let held = |control, shift, alt| Modifiers { control, shift, alt, ..Default::default() };
    assert_eq!(super::wants_admin_terminal(&held(true, true, false)), !cfg!(target_os = "linux"));
    assert_eq!(super::wants_admin_terminal(&held(true, true, true)), !cfg!(target_os = "linux"));
    assert!(!super::wants_admin_terminal(&held(false, false, false)));
    assert!(!super::wants_admin_terminal(&held(true, false, false)), "Ctrl alone");
    assert!(!super::wants_admin_terminal(&held(false, true, false)), "Shift alone");
    assert!(!super::wants_admin_terminal(&held(false, false, true)));
}
