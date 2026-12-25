use super::{
    ARCHIVE, AtomicBool, Lock, NOT_INDEXED, Path, READONLY, admin_box, admin_click, attrs_from, breakable, is_pe, is_root, merge_attrs, signable,
    title_bar_content_width, unbreakable, walk,
};

#[test]
fn a_copied_location_keeps_the_text_a_terminal_can_open() {
    // (issue 1879: the row's copy button handed cmd the zero width spaces that let the path wrap)
    let dir = r"C:\Users\Ornek\Music";
    assert!(breakable(dir).contains('\u{200B}'));
    assert_eq!(unbreakable(&breakable(dir)), dir);
    // a row that was never made breakable is copied as it reads, and a name's own zero width space is not mistaken for one
    assert_eq!(unbreakable("3,53 MB (3.699.550 bayt)"), "3,53 MB (3.699.550 bayt)");
    assert_eq!(unbreakable(&breakable("a\u{200B}b.txt")), "a\u{200B}b.txt");
    assert_eq!(unbreakable(r"C:\a\ b"), r"C:\a\ b");
}

#[test]
fn a_shared_file_lets_only_its_compatibility_settings_save() {
    // issue 2073: the shortcut sits on the shared desktop and the Compatibility settings live with this user alone
    assert!(Lock::Shared.allows(true, false));
    assert!(!Lock::Shared.allows(true, true));
    assert!(!Lock::Shared.allows(false, true));
    assert!(!Lock::ReadOnly.allows(true, false));
    assert!(Lock::Open.allows(true, true));
}

#[test]
fn the_admin_box_shows_every_setting_that_starts_a_shortcut_elevated() {
    // issue 3880: the shortcut's own flag and the target program's compatibility setting both start it as administrator
    assert_eq!(admin_box(false, false, false), Some(false));
    assert_eq!(admin_box(true, false, false), Some(true));
    assert_eq!(admin_box(false, true, false), Some(true));
    assert_eq!(admin_box(true, true, false), Some(true));
    assert_eq!(admin_box(false, false, true), None, "only the all-users setting, which RustyFiles reads and does not write");
    assert_eq!(admin_box(false, true, true), Some(true));
    // unticking it clears both places that start the shortcut elevated; ticking it sets the shortcut's own flag only
    assert_eq!(admin_click(true, false), (false, false));
    assert_eq!(admin_click(false, true), (false, false));
    assert_eq!(admin_click(true, true), (false, false));
    assert_eq!(admin_click(false, false), (true, false));
}

#[test]
fn title_bar_content_leaves_room_for_window_controls() {
    use gpui::px;
    assert_eq!(title_bar_content_width(px(500.), px(16.)), px(370.));
    assert_eq!(title_bar_content_width(px(420.), px(16.)), px(290.));
    assert_eq!(title_bar_content_width(px(150.), px(16.)), px(80.));
    assert_eq!(title_bar_content_width(px(500.), px(20.)), px(366.));
}

#[test]
fn attribute_tristates_merge() {
    let mut acc = [None; 7];
    merge_attrs(&mut acc, READONLY | ARCHIVE, true);
    merge_attrs(&mut acc, ARCHIVE | NOT_INDEXED, false);
    // read-only mixed, hidden off, archive on, indexed mixed
    assert_eq!(&acc[..4], &[None, Some(false), Some(true), None]);
    let mut a = attrs_from(acc);
    assert!(!a.changed());
    a.readonly.toggle();
    assert!(a.changed());
    a.commit();
    assert!(!a.changed());
}

#[test]
fn system_attribute_is_independent_and_tracks_mixed_selections() {
    let mut acc = [None; 7];
    merge_attrs(&mut acc, super::SYSTEM, true);
    merge_attrs(&mut acc, super::SYSTEM | super::HIDDEN, false);
    assert_eq!(acc[6], Some(true));
    assert_eq!(acc[1], None);
    let mut a = attrs_from(acc);
    a.system.toggle();
    assert!(a.changed());
    assert!(!a.hidden.changed());
    a.commit();
    assert!(!a.changed());
    merge_attrs(&mut acc, 0, false);
    assert_eq!(acc[6], None);
}

#[test]
fn kinds_of_files() {
    assert!(is_pe(Path::new(r"C:\a\b.EXE")) && is_pe(Path::new("x.dll")) && !is_pe(Path::new("x.txt")));
    assert!(signable(Path::new("kur.msi")) && signable(Path::new("a.ps1")) && !signable(Path::new("a.png")));
    assert!(is_root(Path::new(r"C:\")) && !is_root(Path::new(r"C:\Windows")));
}

#[test]
fn walking_a_tree() {
    let d = std::env::temp_dir().join(format!("rf-props-walk-{}", std::process::id()));
    std::fs::create_dir_all(d.join("a/b")).unwrap();
    std::fs::write(d.join("a/b/x.txt"), b"x").unwrap();
    std::fs::write(d.join("y.txt"), b"y").unwrap();
    let all = walk(&d, &AtomicBool::new(false));
    assert_eq!(all.len(), 5, "{all:?}");
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn the_file_count_is_grouped_as_the_byte_count_is() {
    // issue 5811: a Chinese window said "19.535" files under a size of "21,225,050,675" bytes
    use crate::i18n::{Lang, set};
    let shown = [Lang::from_code("zh-Hans"), Lang::En, Lang::Tr].map(|lang| {
        set(lang);
        (super::group(19_535), crate::preview::size_and_bytes(19_535))
    });
    // (Turkish last: rf-core's words for sizes are one value for all the tests, and they expect Turkish)
    assert_eq!(shown.each_ref().map(|(count, _)| count.as_str()), ["19,535", "19,535", "19.535"]);
    for (count, size) in &shown {
        assert!(size.contains(&format!("({count} ")), "{count} beside {size}");
    }
}
