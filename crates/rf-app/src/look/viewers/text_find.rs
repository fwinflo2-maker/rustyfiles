//! What the text viewer's find box and its indent guides work out from the lines. Nothing here draws.

use std::borrow::Cow;
use std::ops::Range;

use rf_core::textload::TextFile;

/// More matches than this are not marked: the count says so with a "+".
pub const MAX_HITS: usize = 100_000;

/// A match, as a byte range of the line as it is drawn (tabs opened to four spaces).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub line: usize,
    pub range: Range<usize>,
}

/// What [`search`] found in one piece of the file.
#[derive(Debug, Default)]
pub struct Found {
    pub hits: Vec<Hit>,
    /// The line the next piece starts at; the line it was asked for when no further line is indexed yet.
    pub next: usize,
    /// A line was longer than is drawn: the rest of it was not searched, as a match there could not be shown.
    pub partial: bool,
}

/// The first `max` bytes of a line, or one less where that is inside a letter; and whether that left anything out.
pub fn cut(line: &str, max: usize) -> (&str, bool) {
    (&line[..line.floor_char_boundary(max)], line.len() > max)
}

/// Looks for `needle` in the lines from `from` on, a few MB of them at a time. Reads the file: not on the interface thread.
pub fn search(file: &TextFile, from: usize, needle: &str, max_line: usize) -> Found {
    let mut found = Found::default();
    found.next = file.read_lines(from, |i, line| {
        let (line, long) = cut(line, max_line);
        found.partial |= long;
        let drawn = if line.contains('\t') { Cow::Owned(line.replace('\t', "    ")) } else { Cow::Borrowed(line) };
        found.hits.extend(crate::office_view::find(&drawn, needle).into_iter().map(|range| Hit { line: i, range }));
        found.hits.len() < MAX_HITS
    });
    found
}

/// The matches of line `line` among `hits` (in the order of the file), as indices.
pub fn on_line(hits: &[Hit], line: usize) -> Range<usize> {
    let start = hits.partition_point(|h| h.line < line);
    start..start + hits[start..].partition_point(|h| h.line == line)
}

/// How far a line is indented, a tab as four spaces; None when it is blank.
pub fn indent(line: &str) -> Option<usize> {
    let rest = line.trim_start_matches([' ', '\t']);
    (!rest.trim().is_empty()).then(|| line[..line.len() - rest.len()].chars().map(|c| if c == '\t' { 4 } else { 1 }).sum())
}

/// The spaces of one level of indenting in this text: the step in by which its lines go most often, four when it has none.
pub fn indent_unit<'a>(lines: impl Iterator<Item = &'a str>) -> usize {
    let mut steps = [0usize; 9];
    let mut last = 0;
    for now in lines.filter_map(indent) {
        // (a step of one is a comment's " * ")
        if now > last && (2..=8).contains(&(now - last)) {
            steps[now - last] += 1;
        }
        last = now;
    }
    // (on a tie the smaller step, which the larger is made of)
    (2..=8).rev().max_by_key(|&s| steps[s]).filter(|&s| steps[s] > 0).unwrap_or(4)
}

/// How far in the guides of line `i` go. A blank line has those that the lines around it share, so that they run on through it.
pub fn guide_indent(i: usize, line: impl Fn(usize) -> Option<String>) -> usize {
    /// How many blank lines in a row are looked past.
    const FAR: usize = 50;
    if let Some(own) = line(i).as_deref().and_then(indent) {
        return own;
    }
    let near = |lines: &mut dyn Iterator<Item = usize>| lines.map_while(&line).find_map(|l| indent(&l)).unwrap_or(0);
    near(&mut (i.saturating_sub(FAR)..i).rev()).min(near(&mut (i + 1..=i + FAR)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, text: &str) -> (std::path::PathBuf, TextFile) {
        let path = std::env::temp_dir().join(format!("rf-textfind-{name}-{}.txt", std::process::id()));
        std::fs::write(&path, text).unwrap();
        let f = TextFile::open(&path).unwrap();
        f.index_all();
        (path, f)
    }

    #[test]
    fn matches_are_found_whatever_their_case_and_where_they_are_drawn() {
        let (path, f) = file("case", "let Total = 1;\n\ttotal += TOTAL;\nnone\n");
        let found = search(&f, 0, "total", 1000);
        let at: Vec<_> = found.hits.iter().map(|h| (h.line, h.range.clone())).collect();
        // (the tab is drawn as four spaces)
        assert_eq!(at, [(0, 4..9), (1, 4..9), (1, 13..18)]);
        assert_eq!((found.next, found.partial), (3, false));
        assert_eq!((on_line(&found.hits, 0), on_line(&found.hits, 1), on_line(&found.hits, 2)), (0..1, 1..3, 3..3));
        assert_eq!(search(&f, 3, "total", 1000).next, 3, "nothing after the last line");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_line_longer_than_is_drawn_says_that_its_rest_was_not_searched() {
        let (path, f) = file("long", "abc é needle\n");
        // (byte 5 is inside the é)
        let found = search(&f, 0, "needle", 5);
        assert!(found.partial && found.hits.is_empty());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn the_step_of_the_indenting_is_the_one_used_most() {
        let unit = |t: &str| indent_unit(t.lines());
        assert_eq!(unit("a\n  b\n    c\n  d\n    e\n"), 2);
        assert_eq!(unit("a\n    b\n        c\n"), 4);
        assert_eq!(unit("a {\n\tb\n}\nc {\n\td\n"), 4);
        assert_eq!(unit("/*\n * a\n * b\n */\nx\n   y\n"), 3);
        assert_eq!(unit("a\nb\n"), 4);
    }

    #[test]
    fn guides_run_on_through_a_blank_line() {
        let lines = ["fn a() {", "    b;", "", "    c;", "}", "", "        d"];
        let at = |i| guide_indent(i, |k| lines.get(k).map(|l| l.to_string()));
        assert_eq!([at(0), at(1), at(2), at(3), at(4), at(5), at(6)], [0, 4, 4, 4, 0, 0, 8]);
    }
}
