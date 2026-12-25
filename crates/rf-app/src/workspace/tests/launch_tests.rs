use super::{SELECT_PREFIX, parse_launch};

#[test]
fn configured_this_pc_is_a_shell_folder_for_a_new_or_background_window() {
    let settings = crate::settings::Settings {
        startup: crate::settings::StartupPref::Pages,
        startup_pages: vec!["shell:MyComputerFolder".into()],
        ..Default::default()
    };
    let expected = rf_core::Location::this_pc();
    assert_eq!(super::parse_location(&settings.startup_pages[0]), Some(expected.clone()));
    assert_eq!(super::untargeted_launch_tab(&settings), expected);
    assert_eq!(parse_launch("shell:MyComputerFolder").0, expected);
}

use rf_core::Location;
use std::path::PathBuf;

#[test]
#[cfg(windows)]
fn selecting_a_drive_names_its_row_even_when_this_pc_opens_home() {
    let msg = format!(r"{SELECT_PREFIX}D:\");
    assert_eq!(parse_launch(&msg), (Location::this_pc(), Some(r"D:\".into())));
    assert!(!super::names_no_folder_for(&msg, true));
    assert_eq!(super::selection_for(std::path::Path::new(r"\\server\share")), None);
    assert_eq!(parse_launch(&format!(r"{SELECT_PREFIX}D:\snips\")), (Location::Path(r"D:\".into()), Some("snips".into())));
}

#[test]
fn select_messages() {
    let (loc, sel) = parse_launch(&format!(r"{SELECT_PREFIX}C:\Klasör\rapor ü.txt"));
    assert_eq!(loc, Location::Path(PathBuf::from(r"C:\Klasör")));
    assert_eq!(sel.as_deref(), Some("rapor ü.txt"));
    assert_eq!(parse_launch(r"C:\Windows"), (Location::Path(PathBuf::from(r"C:\Windows")), None));
    assert_eq!(parse_launch("  "), (Location::Home, None));
    // a phone's folder named by its parsing name (the Status Center's "Open destination"): a shell place, never a disk path
    let phone = r"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\\?\usb#vid_04e8\SID-{10001,,242114080768}";
    assert_eq!(parse_launch(phone).0, Location::Shell { parsing: phone.into(), name: String::new() });
    // typed or pasted into the address box as well (issue 5694); the Control Panel stays no folder of ours
    #[cfg(windows)]
    {
        assert_eq!(super::parse_location(phone), Some(Location::Shell { parsing: phone.into(), name: String::new() }));
        let panel = "::{26EE0668-A00A-44D7-9371-BEB064C98683}";
        assert_eq!(super::parse_location(panel), Some(Location::Path(PathBuf::from(panel))));
    }
    assert_eq!(parse_launch(r"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}").0, Location::this_pc());
}

#[test]
fn empty_launch_restores_session_only_when_no_browser_window_is_open() {
    use super::{WindowStart, launch_window_start};
    let prefs = crate::settings::Settings::default();
    assert_eq!(launch_window_start("", false, Location::Home, &prefs), WindowStart::Default);
    assert_eq!(launch_window_start("  ", false, Location::Home, &prefs), WindowStart::Default);
    assert_eq!(launch_window_start("", true, Location::Home, &prefs), WindowStart::At(Location::Home));
}

#[test]
fn win_e_reopening_from_background_keeps_the_saved_session_and_opens_this_pc() {
    use super::{WIN_E_ARG, WIN_E_PLACE, WindowStart, launch_window_start};
    use crate::settings::{Settings, StartupPref};

    let (_, select) = parse_launch(WIN_E_ARG);
    assert_eq!(select, None);
    let target = Location::from_shell_name(WIN_E_PLACE).unwrap();
    let mut prefs = Settings::default();
    prefs.run_in_background = true;
    prefs.session_tabs.push(r"C:\Saved".into());
    assert_eq!(launch_window_start(WIN_E_ARG, false, target.clone(), &prefs), WindowStart::RestoreAndAdd(target.clone()));
    assert_eq!(launch_window_start(WIN_E_ARG, true, target.clone(), &prefs), WindowStart::At(target.clone()));
    // This PC clicked by its own name (issue 3333): the same place Win+E asks for, so the saved tabs come
    // back with it in front, by the shell name and by the desktop pipe line alike
    assert_eq!(launch_window_start(WIN_E_PLACE, false, target.clone(), &prefs), WindowStart::RestoreAndAdd(target.clone()));
    let pipe = format!("{}::{{20d04fe0-3aea-1069-a2d8-08002b30309d}}", super::SHELL_PREFIX);
    assert_eq!(launch_window_start(&pipe, false, parse_launch(&pipe).0, &prefs), WindowStart::RestoreAndAdd(target.clone()));
    assert_eq!(launch_window_start(WIN_E_PLACE, true, target.clone(), &prefs), WindowStart::At(target.clone()));
    let docs = Location::Path(PathBuf::from(r"C:\Docs"));
    assert_eq!(launch_window_start(r"C:\Docs", false, docs.clone(), &prefs), WindowStart::At(docs));

    prefs.startup = StartupPref::Pages;
    assert_eq!(launch_window_start(WIN_E_ARG, false, target.clone(), &prefs), WindowStart::At(target.clone()));
    prefs.startup = StartupPref::Continue;
    prefs.run_in_background = false;
    assert_eq!(launch_window_start(WIN_E_ARG, false, target.clone(), &prefs), WindowStart::At(target.clone()));
    prefs.run_in_background = true;
    prefs.session_tabs.clear();
    assert_eq!(launch_window_start(WIN_E_ARG, false, target.clone(), &prefs), WindowStart::At(target));
}

#[test]
fn win_e_opens_where_file_explorer_is_set_to_open() {
    use super::{WIN_E_ARG, WIN_E_PLACE, win_e_place, win_e_place_for};

    assert_eq!(Location::from_shell_name(win_e_place_for(Some(2))), Some(Location::Home));
    let this_pc = Location::from_shell_name(WIN_E_PLACE);
    assert_eq!(Location::from_shell_name(win_e_place_for(Some(1))), this_pc);
    assert_eq!(Location::from_shell_name(win_e_place_for(None)), this_pc, "no value: This PC, as before");
    assert_eq!(Location::from_shell_name(win_e_place_for(Some(3))), this_pc, "Downloads and other values are not followed");
    // the launch message and a fresh start read the same setting
    assert_eq!(Some(parse_launch(WIN_E_ARG).0), Location::from_shell_name(win_e_place()));
}

/// Issue 20: a window split in two panes at different folders came back with one pane. The second pane of a tab is kept with its
/// own place and with whether it had the focus, and comes back for the tab it belonged to.
#[test]
fn the_second_pane_of_a_split_tab_comes_back_at_its_own_folder() {
    use super::{panes_to_restore, session_key, session_record};
    use crate::settings::SessionPane;
    let p = |s: &str| Location::Path(PathBuf::from(s));
    let tabs = vec![(p(r"C:\Work"), Some((p(r"D:\Backup"), true))), (p(r"C:\Users"), None), (Location::Home, Some((Location::RecycleBin, false)))];
    let (left, panes) = session_record(&tabs);
    assert_eq!(left, [r"C:\Work", r"C:\Users", ""]);
    assert_eq!(
        panes,
        [SessionPane { tab: 0, location: r"D:\Backup".into(), active: true }, SessionPane { tab: 2, location: "shell:RecycleBinFolder".into(), active: false }]
    );
    assert_eq!(panes_to_restore(&panes, 3), [(0, p(r"D:\Backup"), true), (2, Location::RecycleBin, false)]);
    // fewer tabs came back than the record knows (a tab's folder is gone, the list was edited): no pane for a tab that is not there
    assert_eq!(panes_to_restore(&panes, 2), [(0, p(r"D:\Backup"), true)]);
    // two entries for one tab: the first counts
    let twice = [SessionPane { tab: 1, location: r"C:\a".into(), active: false }, SessionPane { tab: 1, location: r"C:\b".into(), active: true }];
    assert_eq!(panes_to_restore(&twice, 2), [(1, p(r"C:\a"), false)]);
    assert!(panes_to_restore(&[], 4).is_empty(), "a session from before this, or one with no split tab");
    // the record is written again when a pane goes somewhere else or is opened or closed, not when only the focus moves
    let moved = session_record(&[(p(r"C:\Work"), Some((p(r"E:\"), true)))]);
    let focus = session_record(&[(p(r"C:\Work"), Some((p(r"D:\Backup"), false)))]);
    let one = session_record(&[(p(r"C:\Work"), Some((p(r"D:\Backup"), true)))]);
    let closed = session_record(&[(p(r"C:\Work"), None)]);
    assert_ne!(session_key(&one.0, &one.1, &[]), session_key(&moved.0, &moved.1, &[]));
    assert_ne!(session_key(&one.0, &one.1, &[]), session_key(&closed.0, &closed.1, &[]));
    assert_eq!(session_key(&one.0, &one.1, &[]), session_key(&focus.0, &focus.1, &[]));
}

#[test]
fn session_tabs_come_back_as_they_were() {
    let phone = Location::Shell {
        parsing: r"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\\?\usb#vid_04e8&pid_6860#r58n#{6ac27878-a6fa-4155-ba85-f98f491d4f33}".into(),
        name: "Galaxy S24".into(),
    };
    for loc in [Location::Path(PathBuf::from(r"C:\Kullanıcılar\Özer")), Location::RecycleBin, Location::Downloads, Location::Settings, phone] {
        assert_eq!(parse_launch(&super::session_text(&loc)).0, loc);
    }
    // places a session can't keep come back as Home
    assert_eq!(super::session_text(&Location::Tag(3)), "");
}

#[test]
fn a_new_window_at_home_opens_the_folder_chosen_for_new_tabs() {
    use super::{WIN_E_ARG, WIN_E_PLACE, WindowStart, launch_window_start, startup_folder};
    use crate::settings::{NewTabOpens, Settings, StartupPref};

    let dir = std::env::temp_dir().join(format!("rf-startup-folder-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);

    let mut prefs = Settings::default();
    prefs.startup = StartupPref::NewTab;
    prefs.new_tab_opens = NewTabOpens::Folder;
    prefs.new_tab_folder = dir.to_string_lossy().into_owned();
    assert_eq!(startup_folder(&prefs), Some(dir.clone()));
    assert_eq!(super::forwarded_launch(WIN_E_ARG, &prefs), (Location::Path(dir.clone()), None));
    assert_eq!(super::win_e_folder(WIN_E_PLACE, &prefs), None);
    assert_eq!(super::win_e_folder(r"C:\Docs", &prefs), None);

    let home_clsid = "shell:::{f874310e-b6b7-47dc-bc84-b9e6b38f5903}";
    assert_eq!(launch_window_start("", false, Location::Home, &prefs), WindowStart::Default);
    assert_eq!(launch_window_start("", true, Location::Home, &prefs), WindowStart::Default);
    assert_eq!(launch_window_start(home_clsid, false, Location::Home, &prefs), WindowStart::Default);
    assert_eq!(launch_window_start(home_clsid, true, Location::Home, &prefs), WindowStart::Default);

    let this_pc = Location::from_shell_name(WIN_E_PLACE).unwrap();
    assert_eq!(launch_window_start(WIN_E_ARG, false, this_pc.clone(), &prefs), WindowStart::At(this_pc.clone()));
    assert_eq!(launch_window_start(WIN_E_ARG, true, this_pc.clone(), &prefs), WindowStart::At(this_pc.clone()));
    assert_eq!(launch_window_start(WIN_E_PLACE, false, this_pc.clone(), &prefs), WindowStart::At(this_pc.clone()));
    assert_eq!(launch_window_start(WIN_E_PLACE, true, this_pc.clone(), &prefs), WindowStart::At(this_pc));

    let docs = Location::Path(PathBuf::from(r"C:\Docs"));
    assert_eq!(launch_window_start(r"C:\Docs", false, docs.clone(), &prefs), WindowStart::At(docs.clone()));
    assert_eq!(launch_window_start(r"C:\Docs", true, docs.clone(), &prefs), WindowStart::At(docs));

    prefs.new_tab_folder = r"\\nonexistent-server\share".into();
    assert_eq!(startup_folder(&prefs), None);
    assert_eq!(super::win_e_folder(WIN_E_ARG, &prefs), None);

    prefs.new_tab_folder = dir.join("does-not-exist").to_string_lossy().into_owned();
    assert_eq!(startup_folder(&prefs), None);
    assert_eq!(super::win_e_folder(WIN_E_ARG, &prefs), None);

    prefs.new_tab_folder = dir.to_string_lossy().into_owned();
    prefs.startup = StartupPref::Continue;
    assert_eq!(startup_folder(&prefs), None);
    assert_eq!(super::win_e_folder(WIN_E_ARG, &prefs), None);

    // "Open specific pages" with one local folder: Win+E opens it; with two, nothing changes
    prefs.startup = StartupPref::Pages;
    prefs.startup_pages = vec![dir.to_string_lossy().into_owned()];
    assert_eq!(super::forwarded_launch(WIN_E_ARG, &prefs), (Location::Path(dir.clone()), None));
    prefs.startup_pages.push(std::env::temp_dir().to_string_lossy().into_owned());
    assert_eq!(super::win_e_folder(WIN_E_ARG, &prefs), None);
    prefs.startup_pages = vec![r"\\server\share".into()];
    assert_eq!(startup_folder(&prefs), None);

    let _ = std::fs::remove_dir_all(&dir);
}
