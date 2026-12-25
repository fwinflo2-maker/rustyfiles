#[cfg(windows)]
#[test]
fn ctrl_shift_enter_runs_only_programs_as_administrator() {
    use super::{How, Target};
    assert!(How::from_keys(true, true) == How::Admin && How::from_keys(true, false) == How::ShowInFolder);
    assert!(How::from_keys(false, true) == How::Preview && How::from_keys(false, false) == How::Open);
    let path = |p: &str, dir| Target::Path { path: p.into(), dir };
    let app = Target::App { id: "id".into(), name: "Notepad".into() };
    assert!([app, path(r"C:\t\tool.EXE", false), path(r"C:\t\run.cmd", false)].iter().all(|t| How::Admin.for_target(t) == How::Admin));
    // a document, a folder and a page do what Ctrl+Enter does
    let others = [path(r"C:\t\a.exe.pdf", false), path(r"C:\t\folder.exe", true), Target::Url { url: "https://example.com".into() }];
    assert!(others.iter().all(|t| How::Admin.for_target(t) == How::ShowInFolder));
    assert!(How::Preview.for_target(&others[0]) == How::Preview, "the other keys are not touched");
}

#[test]
fn the_section_titles_do_not_take_result_rows_away() {
    use super::{LIST_ROWS, ROW_H, TITLE_H, list_height};
    // a full list: best match, apps, settings, files, bookmarks, web
    let titles = 6;
    let entries = |h: f32| ((h - TITLE_H * titles as f32) / ROW_H).floor();
    assert_eq!(entries(list_height(1600., 0., titles)), LIST_ROWS, "a raised entry count shows every visible row");
    // a short screen still sets the height, and two rows stay
    assert!(list_height(400., 0., titles) <= 400. - 61. - 31.);
    assert_eq!(list_height(150., 26., titles), ROW_H * 2.);
}

#[test]
fn an_empty_list_takes_no_room_under_the_search_box() {
    use super::list_has_foot;
    for bar in [false, true] {
        assert!(!list_has_foot(bar, 0, false), "nothing under the box: the field stands in the middle of the window, bar {bar}");
        assert!(list_has_foot(bar, 1, false), "room under the last result, bar {bar}");
    }
    assert!(list_has_foot(false, 0, true), "the note that the index is being built does not touch the window's edge");
}

#[test]
fn the_search_uses_the_file_managers_backdrop() {
    use super::{BackdropPref, search_background};
    use super::WindowBackgroundAppearance::*;

    assert!(matches!(search_background(BackdropPref::Mica, false, false), MicaBackdrop));
    assert!(matches!(search_background(BackdropPref::MicaAlt, false, false), MicaAltBackdrop));
    assert!(matches!(search_background(BackdropPref::Acrylic, false, false), Blurred));
    assert!(matches!(search_background(BackdropPref::Solid, false, false), MicaBackdrop));
    assert!(matches!(search_background(BackdropPref::Solid, false, true), Opaque));
    assert!(matches!(search_background(BackdropPref::Glass, true, false), Transparent));
    assert!(matches!(search_background(BackdropPref::Glass, false, false), MicaBackdrop));
}

// (not `super::*`: gpui's own `test` attribute would come with it)
use super::{Bookmark, Section, Target, WebSearch, app_score, direct_web_url, drag_path, fold, parse_bookmarks, recycle_bin_item, score, score_with, search, web_url};

#[test]
fn the_saved_list_of_apps_comes_back_as_it_was_and_a_broken_or_empty_one_is_no_list() {
    use super::{apps_from_json, apps_to_json};
    use rf_win::apps::App;
    let list = vec![
        App { name: "Hesap Makinesi".into(), id: "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App".into() },
        App { name: "Say \"hi\"".into(), id: r"C:\ProgramData\Start Menu\Programs\hi.lnk".into() },
    ];
    assert_eq!(apps_from_json(&apps_to_json(&list)), Some(list));
    for broken in ["", "[]", "{}", r#"[["Paint","#] {
        assert_eq!(apps_from_json(broken.as_bytes()), None, "{broken}");
    }
}

#[test]
fn punctuation_in_a_web_query_does_not_bring_back_unrelated_files() {
    use super::{Use, matching_history};
    let target = Target::Path { path: "Report7.PDF".into(), dir: false };
    let used = [(target.key(), Use { count: 50, last: 1, title: String::new(), detail: String::new(), target })].into();
    for query in ["what is rust?", "why * here", "*.txt", "report??.pdf", "report* ext:txt"] {
        assert_eq!(matching_history(&used, query).count(), 0, "{query}");
    }
    for query in ["report", "*.pdf", "REPORT?.pdf", "report* ext:pdf", "*"] {
        assert_eq!(matching_history(&used, query).count(), 1, "{query}");
    }
    assert_eq!(web_url(WebSearch::Google, "why? *"), "https://www.google.com/search?q=why%3F+%2A");
}

#[test]
fn forgetting_one_item_takes_its_use_and_its_choices_and_nothing_else() {
    use super::{Pick, Picks, Target, Use, forget_in};
    use std::collections::HashMap;
    let used = |id: &str| Use { count: 3, last: 1, title: id.into(), detail: String::new(), target: Target::App { id: id.into(), name: id.into() } };
    let mut map: HashMap<String, Use> = [("app:a".to_string(), used("a")), ("app:b".to_string(), used("b"))].into_iter().collect();
    let pick = Pick { count: 1, last: 1 };
    let mut picks: Picks = HashMap::new();
    picks.entry("ph".into()).or_default().insert("app:a".into(), pick);
    picks.entry("ph".into()).or_default().insert("app:b".into(), pick);
    picks.entry("x".into()).or_default().insert("app:a".into(), pick);
    forget_in(&mut map, &mut picks, Some("app:a"));
    assert!(!map.contains_key("app:a") && map.contains_key("app:b"));
    assert!(!picks.contains_key("x"), "a query left with no choice goes");
    assert_eq!(picks["ph"].keys().collect::<Vec<_>>(), ["app:b"]);
    forget_in(&mut map, &mut picks, None);
    assert!(map.is_empty() && picks.is_empty());
}

#[test]
fn folding_and_scores() {
    assert_eq!(fold("Şarkılar İçin"), "sarkilar icin");
    // whole > start > word start > anywhere > initials
    let whole = score("Chrome", "chrome").unwrap();
    let start = score("Chrome Remote Desktop", "chrome").unwrap();
    let word = score("Google Chrome", "chrome").unwrap();
    let inside = score("Mychromeapp", "chrome").unwrap();
    let initials = score_with("Visual Studio Code", "vsc", true).unwrap();
    assert_eq!(score("Visual Studio Code", "vsc"), None);
    assert!(whole > start && start > word && word > inside && inside > initials, "{whole} {start} {word} {inside} {initials}");
    assert_eq!(score("Notepad", "xyz"), None);
    assert!(score("Şarkı listesi", "sarki").is_some());
    assert!(score("أحمد", &fold("احمد")).is_some());
    // spaces in the query still find a name written as one word
    let spaced = score_with("OneNote", "one note", true).unwrap();
    assert!(spaced < initials);
    assert!(score("OneNote", "one note").is_some());
    assert!(score_with("Windows PowerShell", "power shell", true).is_some());
    assert!(score("Notepad", "note pad").is_some());
    // the match must start at a word of the name
    assert_eq!(score("PhoneNotes", "one note"), None);
}

#[test]
fn remote_desktop_is_found_by_its_short_names_in_any_language() {
    let id = "Microsoft.Windows.RemoteDesktop";
    for name in ["Remote Desktop Connection", "Uzak Masaüstü Bağlantısı"] {
        for q in ["rdp", "mstsc", "mst"] {
            assert!(app_score(id, name, q).is_some(), "{name}: {q}");
        }
    }
    assert_eq!(app_score("Microsoft.Windows.Explorer", "File Explorer", "rdp"), None);
    // the display name still ranks above the program's name
    assert!(app_score(r"{GUID}\cmd.exe", "cmd", "cmd") > app_score(r"{GUID}\cmd.exe", "Command Prompt", "cmd"));
}

#[test]
fn bookmarks_from_browser_json() {
    let json = br#"{"checksum":"x","roots":{"bookmark_bar":{"type":"folder","name":"Bar","children":[
        {"type":"url","name":"GitHub","url":"https://github.com/"},
        {"type":"folder","name":"Dev","children":[{"type":"url","name":"","url":"https://docs.rs/"}]},
        {"type":"url","name":"Bookmarklet","url":"javascript:alert(1)"}]},
        "other":{"type":"folder","children":[]},"synced":{"type":"folder","children":[]}},"version":1}"#;
    let b = parse_bookmarks(json);
    assert_eq!(b, vec![Bookmark { name: "GitHub".into(), url: "https://github.com/".into() }, Bookmark { name: "https://docs.rs/".into(), url: "https://docs.rs/".into() }]);
}

#[test]
fn pasted_file_and_folder_paths_find_the_exact_target_without_an_index() {
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let folder = std::env::temp_dir().join(format!("rustyfiles path test {} {stamp}", std::process::id()));
    let file = folder.join("sample image.png");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(&file, []).unwrap();

    let look_up = |path: &std::path::Path, dir| {
        let path_text = path.display();
        [path_text.to_string(), format!("  \"{path_text}\"  "), format!("'{path_text}'")]
            .map(|query| (search(&query, WebSearch::Google, false, false, false), path.to_path_buf(), dir))
    };
    let results = look_up(&file, false).into_iter().chain(look_up(&folder, true));
    let missing = super::direct_file_path(&folder.join("missing.png").display().to_string());

    std::fs::remove_file(&file).unwrap();
    std::fs::remove_dir(&folder).unwrap();

    for (found, path, dir) in results {
        assert_eq!(found.items.len(), 1);
        assert_eq!(found.items[0].section, Section::Files);
        assert_eq!(found.items[0].target, Target::Path { path, dir });
        assert!(!found.index_building && !found.index_off);
    }
    assert!(missing.is_none());
    assert!(super::direct_file_path(r"sample image.png").is_none());
    assert!(super::direct_file_path(r"C:sample image.png").is_none());
}

#[test]
fn a_path_written_with_an_environment_variable_is_found() {
    let root = std::env::var("SystemRoot").unwrap();
    let found = super::direct_file_path("%systemroot%").unwrap();
    assert_eq!(found.target, Target::Path { path: std::path::PathBuf::from(&root), dir: true });
    let inside = super::direct_file_path(r" %SystemRoot%\System32 ").unwrap();
    assert_eq!(inside.target, Target::Path { path: std::path::Path::new(&root).join("System32"), dir: true });
    // a name that is not set, a lone sign and a percent in a plain search stay as they were typed
    assert_eq!(super::expand_percent_vars(r"%no such name here%\a"), r"%no such name here%\a");
    assert_eq!(super::expand_percent_vars("100% done"), "100% done");
    assert_eq!(super::expand_percent_vars("%%"), "%%");
    assert!(super::direct_file_path(r"%no such name here%\a").is_none());
    assert!(super::direct_file_path("50% off").is_none());
}

#[test]
fn a_pasted_web_address_is_the_direct_result() {
    for (query, url) in [
        (" https://example.com/path?q=a%20b&key=2#part \r\n", "https://example.com/path?q=a%20b&key=2#part"),
        ("HTTP://localhost:8080", "HTTP://localhost:8080"),
        ("http://[::1]:8080/test", "http://[::1]:8080/test"),
        ("www.example.com/path", "https://www.example.com/path"),
    ] {
        let found = search(query, WebSearch::Google, false, false, false);
        assert_eq!(found.items.len(), 1);
        let item = &found.items[0];
        assert_eq!(item.section, Section::Web);
        assert!(matches!(&item.target, Target::Url { url: actual } if actual == url));
        assert!(!found.index_building && !found.index_off);
    }
}

#[test]
fn only_whole_http_and_https_addresses_open_directly() {
    for query in [
        "release.notes", "search https://example.com", "https://example.com another word",
        "https://example.com\nhttps://example.org", "file:///C:/notes.txt", "javascript:alert(1)",
        "ms-settings://display", "https://", "https:///path", "https://:443",
        "https://example.com:notaport", "https://name@example.com", r"https://example.com\path", "www.",
    ] {
        assert_eq!(direct_web_url(query), None, "{query}");
    }
}

#[test]
fn the_recycle_bin_is_found_by_its_name_in_any_language() {
    // issue 3208: Start search offered no Recycle Bin, because no source stands for it
    for q in ["recycle", "recycle bin", "geri", "geri donusum"] {
        let item = recycle_bin_item(&fold(q), &|_| 0).unwrap_or_else(|| panic!("{q} finds the Recycle Bin"));
        assert_eq!(item.target, Target::RecycleBin);
        assert_eq!(item.target.key(), "recycle-bin");
    }
    assert!(recycle_bin_item(&fold("notepad"), &|_| 0).is_none());
    assert_eq!(drag_path(&Target::RecycleBin), None);
}

#[test]
fn web_search_urls() {
    assert_eq!(web_url(WebSearch::Google, "rust gpui"), "https://www.google.com/search?q=rust+gpui");
    assert_eq!(web_url(WebSearch::DuckDuckGo, "ç&="), "https://duckduckgo.com/?q=%C3%A7%26%3D");
    assert_eq!(web_url(WebSearch::Brave, "rust gpui ç"), "https://search.brave.com/search?q=rust+gpui+%C3%A7");
}

#[test]
fn start_menu_program_dirs_include_user_and_system_programs() {
    let dirs = super::start_menu_program_dirs();
    assert!(!dirs.is_empty());
    assert!(dirs.iter().all(|d| d.ends_with(r"Microsoft\Windows\Start Menu\Programs")));
}

#[test]
fn brave_is_kept_in_the_settings_file_by_its_name() {
    #[derive(serde::Serialize, serde::Deserialize)]
    struct File {
        web_search: WebSearch,
    }
    assert_eq!(toml::to_string(&File { web_search: WebSearch::Brave }).unwrap().trim(), "web_search = \"brave\"");
    assert_eq!(toml::from_str::<File>("web_search = \"brave\"").unwrap().web_search, WebSearch::Brave);
}
