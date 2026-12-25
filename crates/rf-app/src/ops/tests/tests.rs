use std::path::PathBuf;

#[test]
fn the_programs_holding_a_file_are_one_row_each() {
    let l = |pid: u32, name: &str| rf_win::lockers::Locker { pid, name: name.into() };
    let rows = super::holder_rows(&[l(1, "Brave Browser"), l(2, "Brave Browser"), l(3, "Word"), l(4, "Brave Browser"), l(5, "")]);
    assert_eq!(rows.len(), 3, "Brave once, Word once, the unnamed one once");
    assert_eq!(rows[0].0, "Brave Browser");
    assert!(rows[0].1.contains('3'), "the count of its processes: {:?}", rows[0].1);
    assert_eq!(rows[1], ("Word".to_string(), "PID 3".to_string()));
    assert_eq!(rows[2], ("PID 5".to_string(), "PID 5".to_string()));
}

/// Discussion 3029: a held file is shown relative to the folder being deleted, with its own name when several items are acted
/// on at once, and a file outside them is shown by its name.
#[test]
fn a_held_file_is_shown_relative_to_the_folder() {
    let root = PathBuf::from(r"C:\Users\Public\Demo\Project");
    let targets = vec![root.clone()];
    assert_eq!(super::blocking_display_path(&targets, &root.join("logs").join("latest.log")), r"logs\latest.log");
    assert_eq!(super::blocking_display_path(&targets, &root.join("docs").join("notes.docx")), r"docs\notes.docx");
    let other = PathBuf::from(r"C:\Users\Public\Demo\Other");
    let both = vec![root.clone(), other.clone()];
    assert_eq!(super::blocking_display_path(&both, &root.join("logs").join("latest.log")), r"Project\logs\latest.log");
    assert_eq!(super::blocking_display_path(&both, &other.join("a.txt")), r"Other\a.txt");
    assert_eq!(super::blocking_display_path(&targets, &PathBuf::from(r"C:\Elsewhere\free.txt")), "free.txt");
    let single = vec![root.join("logs").join("latest.log")];
    assert_eq!(super::blocking_display_path(&single, &single[0]), "latest.log");
}

/// Discussion 3029: the folder dialog lists each held file with the programs Windows named for that file, keeps folder-only
/// programs as program rows, and says when the item could not be identified or the scan was partial.
#[test]
fn the_in_use_dialog_lists_each_file_with_its_program() {
    use rf_win::lockers::{HeldFile, Holdings, Locker};
    let root = PathBuf::from(r"C:\Users\Public\Demo\Project");
    let l = |pid, name: &str| Locker { pid, name: name.into() };
    let holdings = Holdings {
        files: vec![
            HeldFile { path: root.join("logs").join("latest.log"), lockers: vec![l(14280, "java.exe"), l(14281, "java.exe")] },
            HeldFile { path: root.join("docs").join("notes.docx"), lockers: vec![l(8932, "Microsoft Word")] },
        ],
        folder_lockers: vec![l(77, "explorer.exe")],
        partial: true,
    };
    let rich = super::in_use_rich(std::slice::from_ref(&root), &holdings);
    let (heading, rows) = rich.list.expect("a list");
    assert_eq!(heading.as_ref(), crate::t!("Kullanımdaki dosyalar ve programlar"));
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].1.as_ref(), r"logs\latest.log");
    assert_eq!(rows[0].2.as_ref(), "java.exe (PID 14280), java.exe (PID 14281)");
    assert_eq!(rows[1].1.as_ref(), r"docs\notes.docx");
    assert_eq!(rows[1].2.as_ref(), "Microsoft Word (PID 8932)");
    assert_eq!(rows[2].1.as_ref(), "explorer.exe");
    assert_eq!(rows[2].2.as_ref(), "PID 77");
    let msg = super::in_use_message("It can't be deleted.", &holdings, false);
    assert!(msg.starts_with("It can't be deleted."));
    assert!(msg.contains(crate::t!("Windows bazı programlar için yalnızca klasörü bildiriyor; bu programların hangi dosyayı açtığı belirlenemedi.")), "{msg}");
    assert!(msg.contains(crate::t!("Klasör taraması sınırlıydı; sonuçlar eksik olabilir.")), "{msg}");
}

/// Discussion 3029: when Windows only names programs for the folder, the old program rows stay and the message says the exact
/// item could not be identified; a single file keeps the old program rows without folder wording.
#[test]
fn a_folder_level_holder_keeps_the_program_rows_and_says_the_item_is_unknown() {
    use rf_win::lockers::{HeldFile, Holdings, Locker};
    let root = PathBuf::from(r"C:\Users\Public\Demo\Project");
    let holdings = Holdings { files: Vec::new(), folder_lockers: vec![Locker { pid: 12, name: "powershell.exe".into() }], partial: false };
    let rich = super::in_use_rich(std::slice::from_ref(&root), &holdings);
    let (heading, rows) = rich.list.expect("a list");
    assert_eq!(heading.as_ref(), crate::t!("Kullanan programlar"));
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].1.as_ref(), "powershell.exe");
    assert_eq!(rows[0].2.as_ref(), "PID 12");
    let msg = super::in_use_message("It can't be deleted.", &holdings, false);
    assert!(msg.contains(crate::t!("Windows yalnızca klasörün kullanımda olduğunu bildiriyor; tam olarak hangi öğenin engellediği belirlenemedi.")), "{msg}");
    // an empty partial scan still tells the user the list may be incomplete
    let partial = Holdings { partial: true, ..Holdings::default() };
    let msg = super::in_use_message("It can't be deleted.", &partial, false);
    assert!(msg.contains(crate::t!("Klasör taraması sınırlıydı; sonuçlar eksik olabilir.")), "{msg}");
    assert!(msg.contains(crate::t!("Onu kullanan programı ya da pencereyi kapatıp yeniden deneyin.")), "{msg}");
    // a single file is the item itself: old program rows, no folder-level wording
    let file = root.join("logs").join("latest.log");
    let one = Holdings { files: vec![HeldFile { path: file.clone(), lockers: vec![Locker { pid: 12, name: "notepad.exe".into() }] }], ..Holdings::default() };
    let rich = super::in_use_rich(std::slice::from_ref(&file), &one);
    let (heading, rows) = rich.list.expect("a list");
    assert_eq!(heading.as_ref(), crate::t!("Kullanan programlar"));
    assert_eq!(rows[0].1.as_ref(), "notepad.exe");
    let msg = super::in_use_message("It can't be renamed.", &one, true);
    assert_eq!(msg, "It can't be renamed.");
}

// not `super::*`: gpui's `test` macro would shadow the built-in one
use super::{Flattened, fileops, flatten, pasted_stem, reflatten, unflatten};

#[test]
fn copied_names_keep_selection_order_and_omit_the_parent_paths() {
    let items = [("a/研究計畫 v2.pdf".into(), false), ("b/notes.tar.gz".into(), false), ("c/notes.tar.gz".into(), false)];
    assert_eq!(super::clipboard_names(&items, false), "研究計畫 v2.pdf\r\nnotes.tar.gz\r\nnotes.tar.gz");
    assert_eq!(super::clipboard_names(&items, true), "研究計畫 v2\r\nnotes.tar\r\nnotes.tar");
}

#[test]
fn only_file_extensions_are_removed_inside_an_archive() {
    let items = [("a.zip/v1.2/".into(), true), ("a.zip/v1.2/.env".into(), false), ("a.zip/v1.2/README".into(), false), ("a.zip/v1.2/a.txt".into(), false)];
    assert_eq!(super::clipboard_names(&items, true), "v1.2\r\n.env\r\nREADME\r\na");
}

#[test]
fn a_drive_or_share_has_a_name_without_a_trailing_separator() {
    let items = [(r"C:\".into(), true), (r"\\server\photos.2026\".into(), true), (r"\\?\D:\".into(), true)];
    assert_eq!(super::clipboard_names(&items, true), "C:\r\nphotos.2026\r\nD:");
}

/// Issue 151: a pasted file is named after the moment it was pasted, and a second one in the same second gets " (2)".
#[test]
fn a_pasted_file_is_named_by_the_time_and_a_clash_gets_a_number() {
    let at = chrono::NaiveDate::from_ymd_opt(2026, 12, 8).unwrap().and_hms_opt(14, 30, 5).unwrap();
    let stem = pasted_stem("Pasted image", at);
    assert_eq!(stem, "Pasted image 2026-12-08 143005");
    let dir = std::env::temp_dir().join(format!("rf_pasted_name_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let first = fileops::unique_name(&dir, &stem, ".png");
    assert_eq!(first.file_name().unwrap().to_string_lossy(), "Pasted image 2026-12-08 143005.png");
    std::fs::write(&first, b"x").unwrap();
    let second = fileops::unique_name(&dir, &stem, ".png");
    assert_eq!(second.file_name().unwrap().to_string_lossy(), "Pasted image 2026-12-08 143005 (2).png");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Issue 2795: the format Settings names decides the bytes of a pasted picture; PNG as before, JPG and WebP by their
/// well-known signatures.
#[test]
fn pasted_picture_is_encoded_in_the_format_settings_names() {
    let img = image::RgbaImage::from_pixel(4, 4, image::Rgba([10, 20, 30, 255]));
    let png = super::encode_pasted_image(&img, crate::settings::PasteImageFormat::Png).unwrap();
    assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
    let jpg = super::encode_pasted_image(&img, crate::settings::PasteImageFormat::Jpeg).unwrap();
    assert_eq!(&jpg[..2], &[0xFF, 0xD8]);
    let webp = super::encode_pasted_image(&img, crate::settings::PasteImageFormat::Webp).unwrap();
    assert_eq!(&webp[..4], b"RIFF");
    assert_eq!(&webp[8..12], b"WEBP");
}

/// Issue 862: the keys whose cursor says "link" make shortcuts; Ctrl alone still copies and Shift alone moves.
#[test]
fn alt_or_ctrl_shift_at_the_drop_makes_shortcuts_when_the_source_allows_links() {
    // Linux provides the Windows API through a local module (#5071).
    #[cfg(target_os = "linux")]
    use crate::gpui_platform_windows;
    use gpui_platform_windows::dnd_hint::{COPY, LINK, MOVE};
    let all = COPY | MOVE | LINK;
    assert!(super::drop_makes_links(false, false, true, all), "Alt");
    assert!(super::drop_makes_links(true, true, false, all), "Ctrl+Shift");
    assert!(!super::drop_makes_links(true, false, false, all), "Ctrl: a copy");
    assert!(!super::drop_makes_links(false, true, false, all), "Shift: a move");
    assert!(!super::drop_makes_links(false, false, false, all));
    assert!(!super::drop_makes_links(false, false, true, COPY), "a copy-only source (an archive) is copied");
}
use super::{
    MENU_7Z, MENU_BULK_RENAME, MENU_CLEAR_TAGS, MENU_COPY_NAME, MENU_COPY_PATH, MENU_COPY_STEM, MENU_EXTRACT_HERE, MENU_EXTRACT_PICK, MENU_EXTRACT_SMART, MENU_EXTRACT_TO,
    MENU_NEW_FOLDER, MENU_NEW_TAB, MENU_NEW_TEXT, MENU_OPEN_LOCATION, MENU_OTHER_COPY, MENU_OTHER_MOVE, MENU_OTHER_OPEN, MENU_PASTE,
    MENU_PIN, MENU_REFRESH, MENU_SHELF, MENU_TAGS, MENU_TERMINAL, MENU_TERMINAL_ADMIN, MENU_ZIP, classic_extra_shown, classic_outcome_opens_rename,
};
use crate::settings::MenuPrefs;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

const ITEMS: [u32; 20] = [
    MENU_OPEN_LOCATION,
    MENU_NEW_TAB,
    MENU_PIN,
    MENU_TERMINAL,
    MENU_TERMINAL_ADMIN,
    MENU_COPY_PATH,
    MENU_COPY_NAME,
    MENU_COPY_STEM,
    MENU_BULK_RENAME,
    MENU_EXTRACT_HERE,
    MENU_EXTRACT_SMART,
    MENU_EXTRACT_TO,
    MENU_EXTRACT_PICK,
    MENU_ZIP,
    MENU_7Z,
    MENU_TAGS,
    MENU_SHELF,
    MENU_OTHER_OPEN,
    MENU_OTHER_COPY,
    MENU_OTHER_MOVE,
];
const BACKGROUND: [u32; 8] = [MENU_REFRESH, MENU_NEW_FOLDER, MENU_NEW_TEXT, MENU_PASTE, MENU_TERMINAL, MENU_TERMINAL_ADMIN, MENU_COPY_PATH, MENU_COPY_NAME];

fn shown(ids: &[u32], background: bool, mp: &MenuPrefs) -> Vec<u32> {
    ids.iter().copied().filter(|&id| classic_extra_shown(id, background, mp)).collect()
}

fn all_off() -> MenuPrefs {
    MenuPrefs {
        open_in_new_tab: false,
        open_in_new_window: false,
        copy_path: false,
        create_shortcut: false,
        pin: false,
        compress: false,
        tags: false,
        select: false,
        shelf: false,
        terminal: false,
        ..MenuPrefs::default()
    }
}

/// Issue 620: with "Always the classic Windows menu" on, the rows switched off in Settings › Context menu were still added.
#[test]
fn classic_menu_follows_menu_prefs() {
    let on = MenuPrefs::default();
    assert_eq!(shown(&ITEMS, false, &on), ITEMS.to_vec());
    assert_eq!(shown(&BACKGROUND, true, &on), BACKGROUND.to_vec());

    // everything off: only the rows that have no switch of their own stay (as in our right-click menu)
    let off = all_off();
    assert_eq!(shown(&ITEMS, false, &off), vec![MENU_OPEN_LOCATION, MENU_BULK_RENAME, MENU_OTHER_OPEN, MENU_OTHER_COPY, MENU_OTHER_MOVE]);
    // the background's copy-path row has no switch in our menu either; its terminal rows go with the terminal switch (issue 2335)
    let without_terminal: Vec<u32> = BACKGROUND.iter().copied().filter(|&id| id != MENU_TERMINAL && id != MENU_TERMINAL_ADMIN).collect();
    assert_eq!(shown(&BACKGROUND, true, &off), without_terminal);

    // one switch at a time takes away its own rows only
    let one = |f: fn(&mut MenuPrefs)| {
        let mut mp = MenuPrefs::default();
        f(&mut mp);
        ITEMS.iter().copied().filter(|&id| !classic_extra_shown(id, false, &mp)).collect::<Vec<_>>()
    };
    assert_eq!(one(|m| m.open_in_new_tab = false), vec![MENU_NEW_TAB]);
    assert_eq!(one(|m| m.pin = false), vec![MENU_PIN]);
    assert_eq!(one(|m| m.terminal = false), vec![MENU_TERMINAL, MENU_TERMINAL_ADMIN]);
    assert_eq!(one(|m| m.copy_path = false), vec![MENU_COPY_PATH, MENU_COPY_NAME, MENU_COPY_STEM]);
    // Copy name has a switch of its own too, on the empty space as well (issue 5203)
    assert_eq!(one(|m| m.copy_name = false), vec![MENU_COPY_NAME, MENU_COPY_STEM]);
    assert!(!classic_extra_shown(MENU_COPY_NAME, true, &MenuPrefs { copy_name: false, ..MenuPrefs::default() }));
    assert_eq!(
        one(|m| m.compress = false),
        vec![MENU_EXTRACT_HERE, MENU_EXTRACT_SMART, MENU_EXTRACT_TO, MENU_EXTRACT_PICK, MENU_ZIP, MENU_7Z]
    );
    assert_eq!(one(|m| m.tags = false), vec![MENU_TAGS]);
    assert_eq!(one(|m| m.shelf = false), vec![MENU_SHELF]);
    // the background's Refresh row (issue 3696) goes with our menu's Refresh switch
    assert!(classic_extra_shown(MENU_REFRESH, true, &on));
    assert!(!classic_extra_shown(MENU_REFRESH, true, &MenuPrefs { refresh: false, ..MenuPrefs::default() }));
    // "Remove all tags" (issue 4904) follows the Tags switch just like Tag…
    assert!(classic_extra_shown(MENU_CLEAR_TAGS, false, &on));
    assert!(!classic_extra_shown(MENU_CLEAR_TAGS, false, &MenuPrefs { tags: false, ..MenuPrefs::default() }));
    // switches the classic menu has no row for change nothing
    assert!(one(|m| m.open_in_new_window = false).is_empty());
    assert!(one(|m| m.create_shortcut = false).is_empty());
    assert!(one(|m| m.select = false).is_empty());
}

/// A new folder or text file from the classic menu ends in a rename box just as Rename does, so the window is brought
/// back to the front for it too; the other rows open no box.
#[test]
fn classic_new_item_outcomes_open_a_rename_box() {
    use rf_win::ctxmenu::MenuOutcome;
    assert!(classic_outcome_opens_rename(&MenuOutcome::Rename));
    assert!(classic_outcome_opens_rename(&MenuOutcome::Custom(MENU_NEW_FOLDER)));
    assert!(classic_outcome_opens_rename(&MenuOutcome::NewFolder));
    assert!(classic_outcome_opens_rename(&MenuOutcome::Custom(MENU_NEW_TEXT)));
    assert!(classic_outcome_opens_rename(&MenuOutcome::NewFile(std::path::PathBuf::from(r"C:\a\New Text Document.txt"))));
    assert!(!classic_outcome_opens_rename(&MenuOutcome::Custom(MENU_PASTE)));
    assert!(!classic_outcome_opens_rename(&MenuOutcome::Custom(MENU_TERMINAL)));
    assert!(!classic_outcome_opens_rename(&MenuOutcome::Dismissed));
    assert!(!classic_outcome_opens_rename(&MenuOutcome::Invoked("open".into())));
}

fn tree(root: &std::path::Path) {
    std::fs::create_dir_all(root.join("Gün1/derin")).unwrap();
    std::fs::create_dir_all(root.join("Gün2")).unwrap();
    std::fs::create_dir_all(root.join("bos")).unwrap();
    std::fs::write(root.join("kok.txt"), b"kok").unwrap();
    std::fs::write(root.join("Gün1/a.mp4"), b"a1").unwrap();
    std::fs::write(root.join("Gün1/derin/a.mp4"), b"a2").unwrap();
    std::fs::write(root.join("Gün2/b.mp4"), b"b").unwrap();
}

fn listing(root: &std::path::Path) -> Vec<(String, Option<Vec<u8>>)> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let rel = e.path().strip_prefix(root).unwrap().to_string_lossy().into_owned();
            if e.path().is_dir() {
                stack.push(e.path());
                out.push((rel, None));
            } else {
                out.push((rel, Some(std::fs::read(e.path()).unwrap())));
            }
        }
    }
    out.sort();
    out
}

#[test]
fn flatten_undo_redo() {
    let root = std::env::temp_dir().join(format!("rf-flatten-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    tree(&root);
    let before = listing(&root);
    let t = fileops::Tracker::new(Box::new(|_, _, _| {}), Arc::new(AtomicBool::new(false)));

    let mut rec = Flattened::default();
    assert!(flatten(&root, &t, &mut rec).unwrap());
    let flat = listing(&root);
    // same-named files don't overwrite each other; every folder is gone
    assert_eq!(flat.iter().filter(|(_, c)| c.is_none()).count(), 0, "{flat:?}");
    assert_eq!(flat.len(), 4, "{flat:?}");
    assert!(root.join("a (2).mp4").exists());
    assert_eq!(rec.moves.len(), 3);
    assert_eq!(rec.removed.len(), 4); // Gün1, Gün1/derin, Gün2, bos

    assert!(unflatten(&rec).unwrap());
    assert_eq!(listing(&root), before); // folders (also the empty one) and files back

    assert!(reflatten(&rec).unwrap());
    assert_eq!(listing(&root), flat);

    // a file deleted after flattening: the rest still goes back, the miss is reported
    std::fs::remove_file(root.join("b.mp4")).unwrap();
    assert!(unflatten(&rec).is_err());
    assert!(root.join("Gün1/derin/a.mp4").exists() && root.join("Gün1/a.mp4").exists());
    let _ = std::fs::remove_dir_all(&root);
}
