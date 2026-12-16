//! A sequence is a display grouping. Every path still refers to a real file.
use std::{collections::{HashMap, HashSet}, path::{Path, PathBuf}, sync::Arc};
use rf_core::Entry;

type Key<'a> = (&'a str, usize, &'a str);

fn split(name: &str) -> Option<(Key<'_>, u64)> {
    let (stem, ext) = name.rsplit_once('.')?;
    if !["png", "exr", "jpg", "jpeg", "tif", "tiff", "tga", "hdr", "bmp", "webp"]
        .iter().any(|x| ext.eq_ignore_ascii_case(x)) { return None; }
    let prefix = stem.trim_end_matches(|c: char| c.is_ascii_digit());
    let digits = &stem[prefix.len()..];
    if digits.len() < 2 || digits.len() > 12 { return None; }
    Some(((prefix, digits.len(), ext), digits.parse().ok()?))
}

fn ranges(numbers: impl Iterator<Item = u64>, width: usize) -> (String, String) {
    let range = |a, b| if a == b { format!("{a:0width$}") } else { format!("{a:0width$}-{b:0width$}") };
    let mut present = Vec::new();
    let mut gaps = Vec::new();
    let mut run = None;
    for n in numbers {
        if let Some((start, end)) = run {
            if n == end + 1 {
                run = Some((start, n));
                continue;
            }
            present.push(range(start, end));
            gaps.push(range(end + 1, n - 1));
        }
        run = Some((n, n));
    }
    if let Some((a, b)) = run { present.push(range(a, b)); }
    (present.join(", "), gaps.join(", "))
}

pub fn collapse(entries: &[Entry], visible: &mut Vec<u32>) -> HashMap<Arc<str>, String> {
    let mut groups = HashMap::<Key, Vec<(u64, u32)>>::new();
    for &i in visible.iter() {
        let e = &entries[i as usize];
        if !e.is_dir() && let Some((key, n)) = split(&e.name) {
            groups.entry(key).or_default().push((n, i));
        }
    }
    let mut labels = HashMap::new();
    let mut hidden = HashSet::new();
    for ((prefix, width, ext), mut frames) in groups {
        if frames.len() < 2 { continue; }
        frames.sort_unstable();
        let name = entries[frames[0].1 as usize].name.clone();
        let (runs, gaps) = ranges(frames.iter().map(|f| f.0), width);
        let mark = if gaps.is_empty() { "" } else { "⚠ " };
        labels.insert(name, format!("{mark}{prefix}[{runs}].{ext}"));
        hidden.extend(frames[1..].iter().map(|f| f.1));
    }
    visible.retain(|i| !hidden.contains(i));
    labels
}

pub struct Sequence {
    pub frames: Vec<(u64, PathBuf)>,
    pub index: usize,
    pub gaps: String,
    pub runs: String,
}

pub fn candidate(path: &Path) -> bool {
    path.file_name().and_then(|n| n.to_str()).and_then(split).is_some()
}

pub fn scan(path: &Path) -> Option<Sequence> {
    let (key, number) = split(path.file_name()?.to_str()?)?;
    let mut frames = Vec::new();
    for item in std::fs::read_dir(path.parent()?).ok()?.flatten() {
        if let Some((other, n)) = item.file_name().to_str().and_then(split)
            && key == other && item.file_type().is_ok_and(|ty| ty.is_file()) {
            frames.push((n, item.path()));
        }
    }
    if frames.len() < 2 { return None; }
    frames.sort_unstable_by_key(|f| f.0);
    let index = frames.binary_search_by_key(&number, |f| f.0).ok()?;
    let (runs, gaps) = ranges(frames.iter().map(|f| f.0), key.1);
    Some(Sequence { frames, index, gaps, runs })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sequence_holes_are_not_expanded() {
        assert_eq!(ranges((1001..=1030).chain(1035..=1090), 4), ("1001-1030, 1035-1090".into(), "1031-1034".into()));
        assert_eq!(ranges([1,3,4,999999999999].into_iter(), 4).1, "0002, 0005-999999999998");
    }

    #[test]
    fn sequence_keeps_real_first_frame_and_separates_padding() {
        let entries: Vec<_> = ["雪.0003.exr","雪.0001.exr","雪.01.exr","雪.0001.jpg","雪.0002.txt"]
            .map(|n| Entry::new(n, rf_core::entry::EntryKind::File, 0, 0, 0, 0)).into();
        let mut visible = vec![0,1,2,3,4];
        let labels = collapse(&entries, &mut visible);
        assert_eq!(visible, [1,2,3,4]);
        assert_eq!(labels["雪.0001.exr"], "⚠ 雪.[0001, 0003].exr");
    }

    #[test]
    fn sequence_label_ends_at_the_extension() {
        let entries: Vec<_> = (1001..=1351).map(|n| {
            Entry::new(&format!("shot.{n}.exr"), rf_core::entry::EntryKind::File, 0, 0, 0, 0)
        }).collect();
        let mut visible = (0..351).collect();
        let labels = collapse(&entries, &mut visible);
        assert_eq!(visible, [0]);
        assert_eq!(labels["shot.1001.exr"], "shot.[1001-1351].exr");
    }
}
