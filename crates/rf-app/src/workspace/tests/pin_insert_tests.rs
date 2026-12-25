// (not `use super::*`: that brings gpui's `test` attribute into scope and #[test] expands into itself)
use super::{DragDirCache, DragDirQuery, filter_local_dirs, has_local_dir, pin_insert_zone, pins_with_inserted};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

#[test]
fn the_quarters_of_a_row_pin_before_and_after_it() {
    assert_eq!(pin_insert_zone(100., 132., 100.), Some(false));
    assert_eq!(pin_insert_zone(100., 132., 107.9), Some(false));
    assert_eq!(pin_insert_zone(100., 132., 108.), None);
    assert_eq!(pin_insert_zone(100., 132., 123.9), None);
    assert_eq!(pin_insert_zone(100., 132., 124.), Some(true));
    assert_eq!(pin_insert_zone(100., 132., 131.9), Some(true));
}

#[test]
fn folders_are_pinned_where_they_are_dropped() {
    let pins = [p(r"C:\a"), p(r"C:\b"), p(r"C:\c")];
    assert_eq!(pins_with_inserted(&pins, &[p(r"D:\x")], &p(r"C:\b"), false), Some(vec![p(r"C:\a"), p(r"D:\x"), p(r"C:\b"), p(r"C:\c")]));
    assert_eq!(pins_with_inserted(&pins, &[p(r"D:\x")], &p(r"C:\b"), true), Some(vec![p(r"C:\a"), p(r"C:\b"), p(r"D:\x"), p(r"C:\c")]));
    assert_eq!(pins_with_inserted(&pins, &[p(r"D:\x")], &p(r"C:\a"), false), Some(vec![p(r"D:\x"), p(r"C:\a"), p(r"C:\b"), p(r"C:\c")]));
    assert_eq!(pins_with_inserted(&pins, &[p(r"D:\x")], &p(r"C:\c"), true), Some(vec![p(r"C:\a"), p(r"C:\b"), p(r"C:\c"), p(r"D:\x")]));
    // two at once keep their order
    assert_eq!(
        pins_with_inserted(&pins, &[p(r"D:\x"), p(r"D:\y")], &p(r"C:\a"), true),
        Some(vec![p(r"C:\a"), p(r"D:\x"), p(r"D:\y"), p(r"C:\b"), p(r"C:\c")])
    );
}

#[test]
fn a_pinned_folder_moves_and_nothing_else_changes() {
    let pins = [p(r"C:\a"), p(r"C:\b"), p(r"C:\c")];
    assert_eq!(pins_with_inserted(&pins, &[p(r"C:\c")], &p(r"C:\a"), false), Some(vec![p(r"C:\c"), p(r"C:\a"), p(r"C:\b")]));
    assert_eq!(pins_with_inserted(&pins, &[p(r"C:\b")], &p(r"C:\a"), true), None, "already there");
    assert_eq!(pins_with_inserted(&pins, &[p(r"C:\b")], &p(r"C:\b"), true), None, "onto itself");
    assert_eq!(pins_with_inserted(&pins, &[], &p(r"C:\a"), true), None, "no folders");
    assert_eq!(pins_with_inserted(&pins, &[p(r"D:\x")], &p(r"D:\gone"), true), None, "not pinned");
}

#[test]
fn drag_dir_cache_deduplicates_probes_and_rejects_stale_results() {
    let mut cache = DragDirCache::default();
    assert!(matches!(cache.query(&[]), DragDirQuery::Known(false)));

    let drag_a = [p("a.txt"), p("dir")];
    let (s1, c1) = match cache.query(&drag_a) {
        DragDirQuery::Start { serial, cancel } => (serial, cancel),
        other => panic!("expected Start, got {other:?}"),
    };
    assert!(!c1.load(Ordering::Relaxed));
    // Repeated drag-move events for the same payload stay Pending without spawning another probe.
    assert!(matches!(cache.query(&drag_a), DragDirQuery::Pending));
    assert!(cache.finish(s1, true));
    assert!(matches!(cache.query(&drag_a), DragDirQuery::Known(true)));

    // Starting a different drag cancels any earlier pending probe and ignores stale completions.
    let drag_b = [p("b.txt")];
    let (s2, c2) = match cache.query(&drag_b) {
        DragDirQuery::Start { serial, cancel } => (serial, cancel),
        other => panic!("expected Start, got {other:?}"),
    };
    assert!(!cache.finish(s1, false), "stale serial must be ignored");
    cache.reset();
    assert!(c2.load(Ordering::Relaxed), "reset must cancel in-flight probe");
    assert!(!cache.finish(s2, true), "completion after reset must be ignored");
}

#[test]
fn has_local_dir_and_filter_local_dirs_respect_cancel_and_remote_paths() {
    let dir = std::env::temp_dir().join(format!("rf-drag-dir-test-{}", std::process::id()));
    let file = dir.join("sample.txt");
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(&file, b"x");

    let cancel = AtomicBool::new(false);
    assert!(has_local_dir(&[file.clone(), dir.clone()], &cancel));
    assert!(!has_local_dir(&[file.clone(), p("ftp://host/dir")], &cancel));

    let cancelled = AtomicBool::new(true);
    assert!(!has_local_dir(&[dir.clone()], &cancelled));

    assert_eq!(filter_local_dirs(vec![file.clone(), dir.clone(), p("ftp://host/dir")]), vec![dir.clone()]);

    let _ = std::fs::remove_dir_all(&dir);
}
