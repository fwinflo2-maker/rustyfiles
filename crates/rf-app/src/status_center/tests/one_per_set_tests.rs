/// A selection with every part of a split archive in it is one archive to extract, not one per part.
#[test]
fn the_parts_of_one_split_set_are_extracted_once() {
    use std::path::{Path, PathBuf};
    let p = |s: &str| PathBuf::from(s);
    // the set a path belongs to, as `rf_archive::volume_set` answers from the disk
    let set_of = |path: &Path| -> Vec<PathBuf> {
        let name = path.to_string_lossy().to_lowercase();
        if name.contains("film.part") {
            vec![p(r"C:\d\Film.part1.rar"), p(r"C:\d\Film.part2.rar"), p(r"C:\d\Film.part3.rar")]
        } else if name.contains("backup.7z.") {
            vec![p(r"C:\d\backup.7z.001"), p(r"C:\d\backup.7z.002")]
        } else {
            vec![path.to_path_buf()]
        }
    };
    let picked = vec![p(r"C:\d\Film.part2.rar"), p(r"C:\d\Film.part1.rar"), p(r"C:\d\other.zip"), p(r"C:\d\film.PART3.rar"), p(r"C:\d\backup.7z.002"), p(r"C:\d\other.zip")];
    let got = super::one_per_set(picked, &set_of);
    assert_eq!(got, vec![p(r"C:\d\Film.part1.rar"), p(r"C:\d\other.zip"), p(r"C:\d\backup.7z.001")]);
    // archives that are no parts of a set are all kept, in their order
    assert_eq!(super::one_per_set(vec![p("b.zip"), p("a.zip")], &set_of), vec![p("b.zip"), p("a.zip")]);
}
