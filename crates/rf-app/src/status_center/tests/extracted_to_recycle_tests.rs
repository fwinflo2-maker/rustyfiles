use super::extracted_to_recycle;
use std::path::PathBuf;

/// Issues 3055 and 3496: the whole set goes, and nothing goes that was not fully extracted or would be deleted for good.
#[test]
fn an_extracted_archive_is_recycled_whole_or_not_at_all() {
    let dir = std::env::temp_dir().join(format!("rf-extracted-to-recycle-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = |n: &str| {
        let p = dir.join(n);
        std::fs::write(&p, b"x").unwrap();
        p
    };
    let zip = file("a.zip");
    let parts = vec![file("film.part1.rar"), file("film.part2.rar"), file("film.part3.rar")];
    file("film.nfo");
    let bin = |_: &[PathBuf]| false;
    assert_eq!(extracted_to_recycle(&zip, false, &bin), vec![zip.clone()]);
    assert_eq!(extracted_to_recycle(&parts[0], false, &bin), parts);
    assert!(extracted_to_recycle(&zip, true, &bin).is_empty(), "something in it was left out");
    // (one part the bin does not take keeps the others too)
    assert!(extracted_to_recycle(&parts[0], false, &|p: &[PathBuf]| p.contains(&parts[2])).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
