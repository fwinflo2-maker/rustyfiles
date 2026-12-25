use std::collections::HashMap;
use std::path::PathBuf;

use super::{BEST_MIN, Item, MAX_PICK_QUERIES, MAX_PICKS_PER_QUERY, Pick, Picks, Section, Target, best_key, merge_with, note_pick, parse_picks, pick_points, pick_query, pick_weights, score_with};

const DAY: u64 = 86_400;
const NOW: u64 = 1_800_000_000;

fn app(name: &str, score: i32) -> Item {
    Item { target: Target::App { id: format!("id-{name}"), name: name.into() }, title: name.into(), detail: String::new(), section: Section::Apps, score }
}
fn file(path: &str, score: i32) -> Item {
    Item { target: Target::Path { path: PathBuf::from(path), dir: false }, title: path.into(), detail: String::new(), section: Section::Files, score }
}
fn web(q: &str) -> Item {
    Item { target: Target::Web { query: q.into() }, title: q.into(), detail: String::new(), section: Section::Web, score: 0 }
}

#[test]
fn a_choice_is_kept_under_the_letters_it_was_made_with_folded_like_the_matching() {
    let mut p = Picks::new();
    assert!(note_pick(&mut p, "  PH ", "app:photoshop", NOW));
    assert!(note_pick(&mut p, "ph", "app:photoshop", NOW + 5));
    assert!(note_pick(&mut p, "Şarkı", "path:c:\\sarki.mp3", NOW));
    assert!(!note_pick(&mut p, "   ", "app:x", NOW), "nothing typed: nothing to learn");
    assert_eq!(p.len(), 2);
    assert_eq!(p["ph"]["app:photoshop"], Pick { count: 2, last: NOW + 5 });
    assert!(p.contains_key("sarki"));
    assert_eq!(pick_query(&"x".repeat(200)).chars().count(), 48, "a sentence is not a habit");
}

#[test]
fn one_choice_puts_the_chosen_app_above_a_better_match_by_name() {
    // "ph": Phone Link begins with it, Photoshop only has a word that does
    let (phone, shop) = (score_with("Phone Link", "ph", true).unwrap(), score_with("Adobe Photoshop 2026", "ph", true).unwrap());
    assert!(phone > shop);
    let mut p = Picks::new();
    note_pick(&mut p, "ph", "app:shop", NOW);
    let w = pick_weights(&p, "ph", NOW);
    assert!(shop + pick_points(w["app:shop"]) > phone, "one choice is enough");
    assert_eq!(pick_points(0.0), 0);
    assert!(pick_points(1.0) >= 270);
    assert_eq!(pick_points(1_000.0), 800, "never more than a whole step of the matching and a half");
}

#[test]
fn a_choice_counts_in_full_for_its_own_letters_less_for_shorter_or_longer_ones_and_not_for_others() {
    let mut p = Picks::new();
    note_pick(&mut p, "pho", "app:shop", NOW);
    let at = |q: &str| pick_weights(&p, q, NOW).get("app:shop").copied().unwrap_or(0.0);
    assert!((at("pho") - 1.0).abs() < 1e-9);
    assert!((at("ph") - 0.6).abs() < 1e-9, "typed more then, less now");
    assert!((at("p") - 0.6).abs() < 1e-9);
    assert!((at("photo") - 0.4).abs() < 1e-9, "typed less then, more now");
    assert_eq!(at("x"), 0.0);
    assert_eq!(at("hop"), 0.0, "not the same beginning");
    assert!(pick_weights(&p, "", NOW).is_empty(), "no query: nothing");
}

#[test]
fn choices_add_up_and_fade_without_use() {
    let mut p = Picks::new();
    for i in 0..3 {
        note_pick(&mut p, "ra", "path:c:\\rapor.xlsx", NOW + i);
    }
    let w = |now: u64| pick_weights(&p, "ra", now)["path:c:\\rapor.xlsx"];
    assert!((w(NOW + 2) - 3.0).abs() < 1e-3);
    assert!((w(NOW + 60 * DAY) - 1.5).abs() < 0.01, "half after two months");
    assert!(w(NOW + 120 * DAY) >= BEST_MIN, "three choices are remembered for a season");
    assert!(w(NOW + 365 * DAY) < BEST_MIN, "and not for ever");
}

#[test]
fn the_item_the_picks_speak_for_most_becomes_the_first_row_whatever_its_kind() {
    let local = vec![app("Rapor Aracı", 840), app("Radyo", 830), web("ra")];
    let files = vec![file("C:\\rapor.xlsx", 700), file("C:\\raf.txt", 650)];
    // nothing learned: the sections in their order, as before
    let plain = merge_with(&HashMap::new(), local.clone(), files.clone());
    assert_eq!(plain.iter().map(|i| i.section).collect::<Vec<_>>(), [Section::Apps, Section::Apps, Section::Files, Section::Files, Section::Web]);
    // the file was opened for these letters: it is the first row, under a heading of its own, and the rest keeps its order
    let mut p = Picks::new();
    note_pick(&mut p, "ra", "path:c:\\rapor.xlsx", NOW);
    let got = merge_with(&pick_weights(&p, "ra", NOW), local.clone(), files.clone());
    assert_eq!((got[0].title.as_str(), got[0].section), ("C:\\rapor.xlsx", Section::Best));
    assert_eq!(got.iter().skip(1).map(|i| i.title.as_str()).collect::<Vec<_>>(), ["Rapor Aracı", "Radyo", "C:\\raf.txt", "ra"]);
    // an app chosen more often for the same letters is the best match instead; there is only ever one
    note_pick(&mut p, "ra", "app:id-Radyo", NOW);
    note_pick(&mut p, "ra", "app:id-Radyo", NOW);
    let got = merge_with(&pick_weights(&p, "ra", NOW), local.clone(), files.clone());
    assert_eq!((got[0].title.as_str(), got[0].section), ("Radyo", Section::Best));
    assert_eq!(got.iter().filter(|i| i.section == Section::Best).count(), 1);
    assert_eq!(got.len(), 5, "nothing is lost and nothing shown twice");
    // a weak hint is not a best match (one choice for a single letter, long ago), and what is not among the rows cannot be one
    let mut weak = Picks::new();
    note_pick(&mut weak, "r", "app:id-Radyo", NOW - 200 * DAY);
    assert!(merge_with(&pick_weights(&weak, "ra", NOW), local.clone(), files.clone()).iter().all(|i| i.section != Section::Best));
    let mut gone = Picks::new();
    note_pick(&mut gone, "ra", "app:id-Silinmiş", NOW);
    assert!(merge_with(&pick_weights(&gone, "ra", NOW), local, files).iter().all(|i| i.section != Section::Best));
}

#[test]
fn the_web_search_is_never_the_best_match() {
    let mut w = HashMap::new();
    w.insert("web:ra".to_string(), 9.0);
    let got = merge_with(&w, vec![app("Radyo", 830), web("ra")], Vec::new());
    assert!(got.iter().all(|i| i.section != Section::Best));
}

#[test]
fn the_best_key_is_the_heaviest_from_the_threshold_on() {
    let mut w = HashMap::new();
    assert_eq!(best_key(&w), None);
    w.insert("app:a".to_string(), BEST_MIN - 0.01);
    assert_eq!(best_key(&w), None);
    w.insert("path:c:\\x".to_string(), 2.0);
    w.insert("app:b".to_string(), 1.0);
    assert_eq!(best_key(&w).map(String::as_str), Some("path:c:\\x"));
}

#[test]
fn the_list_of_choices_stays_small() {
    let mut p = Picks::new();
    for i in 0..20u64 {
        note_pick(&mut p, "a", &format!("app:{i}"), NOW + i);
    }
    assert_eq!(p["a"].len(), MAX_PICKS_PER_QUERY);
    assert!(p["a"].contains_key("app:19"), "the newest choice stays");
    for i in 0..(MAX_PICK_QUERIES as u64 + 50) {
        note_pick(&mut p, &format!("q{i}"), "app:x", NOW + 100 + i);
    }
    assert!(p.len() <= MAX_PICK_QUERIES);
    assert!(p.contains_key(&format!("q{}", MAX_PICK_QUERIES + 49)), "the newest query stays");
    assert!(!p.contains_key("a"), "the oldest went");
}

#[test]
fn a_picks_file_is_read_entry_by_entry_and_comes_back_as_it_was_written() {
    let mut p = Picks::new();
    note_pick(&mut p, "ph", "app:shop", NOW);
    assert_eq!(parse_picks(&serde_json::to_vec(&p).unwrap()), p);
    // an entry of another shape does not cost the others; rubbish is an empty list
    let mixed = br#"{"ph":{"app:shop":{"count":2,"last":5}},"x":"not a map","y":{"k":{"count":"many"}}}"#;
    let got = parse_picks(mixed);
    assert_eq!(got.len(), 1);
    assert_eq!(got["ph"]["app:shop"], Pick { count: 2, last: 5 });
    assert!(parse_picks(b"not json").is_empty());
}

#[cfg(target_os = "linux")]
#[test]
fn linux_result_drag_preserves_paths_and_folder_flags() {
    use super::{FileDragPaths, Target, result_drag_files};
    use std::path::PathBuf;
    for (name, dir) in [("/tmp/звіт 1.txt", false), ("/tmp/photos", true)] {
        let path = PathBuf::from(name);
        let target = Target::Path { path: path.clone(), dir };
        assert_eq!(result_drag_files(&target), Some(FileDragPaths::new([(path, dir)])));
    }
    for name in ["/", "relative.txt"] {
        assert_eq!(result_drag_files(&Target::Path { path: name.into(), dir: false }), None);
    }
    assert_eq!(result_drag_files(&Target::RecycleBin), None);
}

#[test]
fn only_file_and_folder_targets_can_be_dragged_out() {
    use super::{Target, drag_path};
    use std::path::PathBuf;
    let file = PathBuf::from(r"C:\docs\report.pdf");
    let dir = PathBuf::from(r"C:\docs");
    assert_eq!(drag_path(&Target::Path { path: file.clone(), dir: false }), Some(file));
    assert_eq!(drag_path(&Target::Path { path: dir.clone(), dir: true }), Some(dir));
    assert_eq!(drag_path(&Target::Path { path: PathBuf::from(r"C:\"), dir: true }), None);
    assert_eq!(drag_path(&Target::App { id: "app".into(), name: "App".into() }), None);
    assert_eq!(drag_path(&Target::Url { url: "https://example.com".into() }), None);
    assert_eq!(drag_path(&Target::Web { query: "rust".into() }), None);
    assert_eq!(drag_path(&Target::Setting { launch: "ms-settings:display".into(), name: "Display".into() }), None);
    assert_eq!(drag_path(&Target::Calc { result: "42".into() }), None);
}

#[test]
fn drag_starts_only_past_the_threshold() {
    use super::moved_past_drag_threshold;
    use gpui::{point, px};
    let origin = point(px(100.), px(200.));
    assert!(!moved_past_drag_threshold(origin, origin));
    assert!(!moved_past_drag_threshold(origin, point(px(108.), px(200.))));
    assert!(!moved_past_drag_threshold(origin, point(px(104.), px(204.))));
    assert!(moved_past_drag_threshold(origin, point(px(109.), px(200.))));
    assert!(moved_past_drag_threshold(origin, point(px(105.), px(204.))));
}

#[test]
fn drag_completion_closes_on_drop_or_lost_focus() {
    use super::should_close_after_drag;
    assert!(should_close_after_drag(1, 42, 42), "dropped onto a target");
    assert!(!should_close_after_drag(0, 42, 42), "cancelled while quick search still has focus");
    assert!(should_close_after_drag(0, 42, 7), "cancelled after another window took focus");
    assert!(should_close_after_drag(0, 0, 0));
}
