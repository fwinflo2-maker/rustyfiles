use super::{breadcrumbs, format_selection_status, look_pair, parse_location, tab_hints, tab_path_shown, vertical_tabs_width, VTAB_COLLAPSED_W, VTAB_MAX_W, VTAB_MIN_W};
use crate::folder_view::SelectionDuration;
use crate::t;
use crate::workspace::tab_terminal_dir;
use rf_core::Location;
use std::path::{Path, PathBuf};

#[test]
fn the_sidebar_may_be_dragged_wider_than_420_px_while_the_list_keeps_its_room() {
    assert_eq!(super::sidebar_drag_max(1600.), 1600. - rf_core::previewpane::LIST_MIN_W);
    assert!(super::sidebar_drag_max(1600.) > 420.);
    // a narrow window never pushes the limit under the sidebar's own minimum
    assert_eq!(super::sidebar_drag_max(300.), super::SIDEBAR_MIN);
    assert_eq!(super::sidebar_drag_max(9000.), super::SIDEBAR_MAX);
}

#[test]
fn space_compares_two_selected_files_only() {
    let (a, b, c) = (PathBuf::from(r"C:\x\a.txt"), PathBuf::from(r"C:\x\b.txt"), PathBuf::from(r"C:\x\c"));
    let none = |_: &Path| false;
    assert_eq!(look_pair(&[(a.clone(), false), (b.clone(), false)], none), Some((a.clone(), b.clone())));
    // one file, three, or a folder among them: Space previews as before
    assert_eq!(look_pair(&[(a.clone(), false)], none), None);
    assert_eq!(look_pair(&[(a.clone(), false), (b.clone(), false), (c.clone(), false)], none), None);
    assert_eq!(look_pair(&[(a.clone(), false), (c.clone(), true)], none), None);
    // an item inside an archive has no path to open
    assert_eq!(look_pair(&[(a.clone(), false), (b.clone(), false)], |p: &Path| p == b.as_path()), None);
}

#[test]
fn the_picture_steps_the_list_that_shows_it_not_the_newest_one() {
    let (a, b) = (PathBuf::from(r"C:\x\a.png"), PathBuf::from(r"C:\x\b.png"));
    // the newest list shows another file: the owner is the later one, so the step goes there
    let targets = vec![Some(b.clone()), None, Some(a.clone())];
    assert_eq!(super::look_owner_index(Some(a.as_path()), &targets), Some(2));
    assert_eq!(super::look_owner_index(Some(b.as_path()), &targets), Some(0));
    // no list holds the picture (opened from Explorer, or its list was closed): no owner
    assert_eq!(super::look_owner_index(Some(Path::new(r"C:\x\gone.png")), &targets), None);
    assert_eq!(super::look_owner_index(None, &targets), None);
    assert_eq!(super::look_owner_index(Some(a.as_path()), &[]), None);
}

#[test]
fn the_tabs_column_keeps_the_width_it_was_dragged_to_within_its_limits() {
    assert_eq!(vertical_tabs_width(200.0, false), 200.0);
    assert_eq!(vertical_tabs_width(20.0, false), VTAB_MIN_W);
    assert_eq!(vertical_tabs_width(9999.0, false), VTAB_MAX_W);
    // a collapsed column is the narrow strip whatever width it had
    assert_eq!(vertical_tabs_width(200.0, true), VTAB_COLLAPSED_W);
}

/// Issue 4420: the icon and the name in the middle of the tab, without costing a long name any room.
#[test]
fn a_tab_s_icon_and_name_stand_in_its_middle_where_there_is_room() {
    use super::tab_center_pad;
    // no button at the end: as much room at the left (12 + 47) as at the right (180 - 59 - 60 = 61, 2 of them kept free)
    assert_eq!(tab_center_pad(180., 12., 60., 12.), 47.);
    // the close button does not push a short name off the middle
    assert_eq!(tab_center_pad(180., 12., 60., 34.), 47.);
    // a longer one goes as far to the middle as the button lets it, and one that fills the tab does not move
    assert_eq!(tab_center_pad(180., 12., 122., 34.), 10.);
    assert_eq!(tab_center_pad(180., 12., 134., 34.), 0.);
    assert_eq!(tab_center_pad(72., 12., 400., 34.), 0.);
}

#[test]
fn tab_hints_keep_the_whole_path_and_name_a_pinned_tab() {
    let shown = "Home".into();
    let path = Some(Path::new(r"C:\work\files"));
    let tip = |dir, pinned, name| super::tab_tip(dir, pinned, name, &shown);
    assert_eq!(tip(path, false, Some("Docs")), r"C:\work\files");
    assert_eq!(tip(path, true, None), r"C:\work\files");
    assert_eq!(tip(path, true, Some("Docs")), r"Docs - C:\work\files");
    assert_eq!(tip(None, true, None), "Home");
}

#[test]
fn a_path_on_a_tab_keeps_its_end() {
    // ten pixels a character, so the room can be read off the strings
    let measure = |s: &str| s.chars().count() as f32 * 10.;
    let path = r"C:\Program Files\Caesium Image Compressor\networkinformation";
    // whole while it fits
    assert_eq!(tab_path_shown(path, 10_000., &measure), path);
    // the issue's two tabs now read differently: the end of the path is what shows (issue 3323)
    assert_eq!(tab_path_shown(path, 300., &measure), r"C:\…\networkinformation");
    assert_eq!(tab_path_shown(r"C:\Program Files\Caesium Image Compressor", 300., &measure), r"C:\…\Caesium Image Compressor");
    // more room keeps more whole folders
    assert_eq!(tab_path_shown(path, 500., &measure), r"C:\…\Caesium Image Compressor\networkinformation");
    // a last folder wider than the tab is cut from its front and its end still shows
    assert_eq!(tab_path_shown(r"C:\a\abcdefghijklmnopqrstuvwxyz", 150., &measure), r"C:\…pqrstuvwxyz");
    // a share keeps its server and share names
    assert_eq!(tab_path_shown(r"\\synology\series\a very long folder name\episode", 300., &measure), r"\\synology\series\…\episode");
}

#[cfg(windows)]
#[test]
fn cloud_crumbs_and_restored_tabs_keep_the_account() {
    let loc = parse_location(r"RCLONE:Work@home:\Photos\İzmir").unwrap();
    assert_eq!(super::session_place(&super::session_text(&loc)), loc);
    assert!(super::tab_terminal_dir(&loc).is_none());
    assert!(parse_location("rclone:C:Windows").is_none());
    assert!(parse_location("rclone:work:../other").is_none());
    let crumbs = breadcrumbs(loc.cloud_address().unwrap(), false);
    assert_eq!(crumbs, vec![
        ("Work@home".into(), Location::Path("rclone:Work@home:".into())),
        ("Photos".into(), Location::Path("rclone:Work@home:Photos".into())),
        ("İzmir".into(), loc),
    ]);
}

#[test]
fn crumbs() {
    // the names are read on a worker in the app (FolderView::warm_labels); here the same call, first
    rf_win::localized::warm(crate::nav_touch::label_paths(Path::new(r"C:\Users\demo")));
    let c = breadcrumbs(Path::new(r"C:\Users\demo"), false);
    let labels: Vec<_> = c.iter().map(|(l, _)| l.as_str()).collect();
    // C:\Users shows Explorer's localized name ("Kullanıcılar" on Turkish Windows)
    let users = rf_win::localized::label_if_known(Path::new(r"C:\Users")).map_or("Users".to_string(), |l| l.to_string());
    assert_eq!(labels, vec!["C:", users.as_str(), "demo"]);
    // with the disk's names (issue 442)
    let real: Vec<String> = breadcrumbs(Path::new(r"C:\Users\demo"), true).into_iter().map(|(l, _)| l).collect();
    assert_eq!(real, vec!["C:", "Users", "demo"]);
    assert_ne!(users, "");
    assert_eq!(c[0].1, Location::Path(PathBuf::from(r"C:\")));
    assert_eq!(parse_location("d:"), Some(Location::Path(PathBuf::from(r"d:\"))));
    // a server's own crumb leads to the server, not to `\server` (discussion 737)
    let s = breadcrumbs(Path::new(r"\\synology"), false);
    assert_eq!(s, vec![("synology".to_string(), Location::Path(PathBuf::from(r"\\synology")))]);
    let share = breadcrumbs(Path::new(r"\\synology\series\a"), false);
    assert_eq!(share.last().map(|c| &c.1), Some(&Location::Path(PathBuf::from(r"\\synology\series\a"))));
}

/// Issue 1800: an FTP folder's crumbs keep its address. Built from the path's parts, `ftp://u:pw@host/enpub` came out as
/// `ftp:\u:pw@host\enpub`, which a pin made from the crumb's menu then kept and could not open after a restart.
#[test]
fn an_ftp_folders_crumbs_keep_its_address() {
    let c = breadcrumbs(Path::new("ftp://u:pw@host:2121/enpub/sub"), false);
    let locs: Vec<_> = c.iter().map(|(_, l)| l.clone()).collect();
    assert_eq!(
        locs,
        vec![
            Location::Path(PathBuf::from("ftp://u:pw@host:2121")),
            Location::Path(PathBuf::from("ftp://u:pw@host:2121/enpub")),
            Location::Path(PathBuf::from("ftp://u:pw@host:2121/enpub/sub")),
        ]
    );
    let labels: Vec<_> = c.iter().map(|(l, _)| l.as_str()).collect();
    // (the password is never shown in a crumb)
    assert_eq!(labels, vec!["u@host:2121", "enpub", "sub"]);
    // the server alone, and a path that came back with backslashes
    assert_eq!(breadcrumbs(Path::new("ftp://host"), false), vec![("host".to_string(), Location::Path(PathBuf::from("ftp://host")))]);
    assert_eq!(breadcrumbs(Path::new(r"ftp://host\a"), false).last().map(|c| &c.1), Some(&Location::Path(PathBuf::from("ftp://host/a"))));
    // the same address keeping for sftp (issue 1800)
    let s = breadcrumbs(Path::new("sftp://u@host:2222/home/sub"), false);
    let slocs: Vec<_> = s.iter().map(|(_, l)| l.clone()).collect();
    assert_eq!(
        slocs,
        vec![
            Location::Path(PathBuf::from("sftp://u@host:2222")),
            Location::Path(PathBuf::from("sftp://u@host:2222/home")),
            Location::Path(PathBuf::from("sftp://u@host:2222/home/sub")),
        ]
    );
    assert_eq!(breadcrumbs(Path::new(r"sftp://host\a"), false).last().map(|c| &c.1), Some(&Location::Path(PathBuf::from("sftp://host/a"))));
}

#[test]
fn the_terminal_button_is_only_for_real_folders() {
    assert!(tab_terminal_dir(&Location::Home).is_none());
    assert!(tab_terminal_dir(&Location::Settings).is_none());
    let p = |s: &str| Some(PathBuf::from(s));
    let hints = tab_hints(&[
        p(r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs"),
        p(r"C:\Users\u\AppData\Roaming\Microsoft\Windows\Start Menu\Programs"),
        p(r"C:\Users\u\Music"),
        None,
        p(r"D:\a\x\Data"),
        p(r"E:\b\x\Data"),
    ]);
    // the nearest level that differs: "Start Menu", "Windows", "Microsoft" are the same in both; then ProgramData / Roaming
    assert_eq!(hints[0].as_deref(), Some("ProgramData"));
    assert_eq!(hints[1].as_deref(), Some("Roaming"));
    assert_eq!(hints[2], None, "a name no other tab has");
    assert_eq!(hints[3], None);
    assert_eq!((hints[4].as_deref(), hints[5].as_deref()), (Some("a"), Some("b")));
    let dir = std::env::temp_dir();
    assert_eq!(tab_terminal_dir(&Location::Path(dir.clone())), Some(dir));
    assert!(tab_terminal_dir(&Location::Path(PathBuf::from(r"C:\Downloads\photos.zip\2024"))).is_none());
    assert!(tab_terminal_dir(&Location::Path(PathBuf::from("ftp://example.com/pub"))).is_none());
}

#[test]
fn selection_status_formats_size_and_media_duration() {
    // Single clip: "<item> · <size> · <Duration> 3:25"
    let single_3m25s = (3 * 60 + 25) * 10_000_000u64;
    let (single, single_dur) = format_selection_status(
        1,
        44_354_764,
        false,
        Some(SelectionDuration { total_100ns: single_3m25s, counted: 1, total_media: 1, loading: false }),
    );
    assert!(single_dur);
    let single_parts: Vec<&str> = single.split(" · ").collect();
    assert_eq!(single_parts.len(), 3, "expected count, size, and single duration: {single}");
    assert!(single_parts[0].contains('1'), "expected item count in {single}");
    assert!(!single_parts[1].is_empty(), "expected non-empty size in {single}");
    assert_eq!(single_parts[2], format!("{} 3:25", t!("Süre")));

    // 50 clips with size + total duration: "<items> · <size> · <Total duration> 1:24:15"
    let total_1h24m15s = (3600 + 24 * 60 + 15) * 10_000_000u64;
    let (text, has_dur) = format_selection_status(
        50,
        4_509_715_660,
        false,
        Some(SelectionDuration { total_100ns: total_1h24m15s, counted: 50, total_media: 50, loading: false }),
    );
    assert!(has_dur);
    let parts: Vec<&str> = text.split(" · ").collect();
    assert_eq!(parts.len(), 3, "expected count, size, and duration: {text}");
    assert!(parts[0].contains("50"), "expected item count in {text}");
    assert!(!parts[1].is_empty(), "expected non-empty size in {text}");
    assert_eq!(parts[2], format!("{} 1:24:15", t!("Toplam süre")));

    // Partial count (unreadable/missing durations once finished): appends "(48/50)"
    let (partial, partial_dur) = format_selection_status(
        50,
        4_509_715_660,
        false,
        Some(SelectionDuration { total_100ns: total_1h24m15s, counted: 48, total_media: 50, loading: false }),
    );
    assert!(partial_dur);
    let partial_parts: Vec<&str> = partial.split(" · ").collect();
    assert_eq!(partial_parts.len(), 3, "expected count, size, and partial duration: {partial}");
    assert_eq!(partial_parts[2], format!("{} 1:24:15 (48/50)", t!("Toplam süre")));

    // Mixed selection with folder: size omitted, total duration still shown
    let (mixed, mixed_dur) = format_selection_status(
        50,
        4_509_715_660,
        true,
        Some(SelectionDuration { total_100ns: total_1h24m15s, counted: 49, total_media: 49, loading: false }),
    );
    assert!(mixed_dur);
    let mixed_parts: Vec<&str> = mixed.split(" · ").collect();
    assert_eq!(mixed_parts.len(), 2, "expected size omitted when has_dir is true: {mixed}");
    assert!(mixed_parts[0].contains("50"), "expected item count in {mixed}");
    assert_eq!(mixed_parts[1], format!("{} 1:24:15", t!("Toplam süre")));

    // Loading state appends "…" plus live "(counted/total)" progress for multi-clip selections
    let (loading_text, loading_dur) = format_selection_status(
        3,
        10 * 1024 * 1024,
        false,
        Some(SelectionDuration { total_100ns: 45 * 10_000_000, counted: 1, total_media: 3, loading: true }),
    );
    assert!(loading_dur);
    let loading_parts: Vec<&str> = loading_text.split(" · ").collect();
    assert_eq!(loading_parts.len(), 3, "expected count, size, and loading duration: {loading_text}");
    assert_eq!(loading_parts[2], format!("{} 0:45… (1/3)", t!("Toplam süre")));

    // Single-clip loading state appends "…" without redundant "(1/1)"
    let (single_loading, single_loading_dur) = format_selection_status(
        1,
        10 * 1024 * 1024,
        false,
        Some(SelectionDuration { total_100ns: 45 * 10_000_000, counted: 1, total_media: 1, loading: true }),
    );
    assert!(single_loading_dur);
    let single_loading_parts: Vec<&str> = single_loading.split(" · ").collect();
    assert_eq!(single_loading_parts[2], format!("{} 0:45…", t!("Süre")));

    // Non-media / disabled (`None`): no duration shown
    let (plain, plain_dur) = format_selection_status(4, 2048, false, None);
    assert!(!plain_dur);
    let plain_parts: Vec<&str> = plain.split(" · ").collect();
    assert_eq!(plain_parts.len(), 2, "expected count and size only: {plain}");
    assert!(plain_parts[0].contains('4'), "expected item count in {plain}");

    // Zero duration (`total_100ns == 0`): duration omitted even if loading
    let (zero, zero_dur) = format_selection_status(
        2,
        0,
        true,
        Some(SelectionDuration { total_100ns: 0, counted: 0, total_media: 1, loading: true }),
    );
    assert!(!zero_dur);
    assert!(!zero.contains(" · "), "expected count only when no size and zero duration: {zero}");
}
