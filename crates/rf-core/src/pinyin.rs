//! Chinese names found by the first letters of their pinyin (issue 3691): `pg` finds 苹果, `xm` finds 厦门 and 廈門.
//!
//! WHY A TABLE OF INITIALS AND NOT OF WHOLE READINGS. The issue asks for the initials, as Chinese programs let people type them. One
//! character of the name is then always one letter of the text, so a name is compared in place, letter by letter, with nothing
//! spelled out first. A character read more than one way (重: chóng, zhòng) is found by each of its letters: which one a name
//! means takes a dictionary of words, and a filter that shows one name too many is better than one that hides the right one.
//!
//! The table is `data/pinyin_initials.txt`, written from Unicode's Unihan database by `scripts/pinyin_initials.py`.

use std::cell::RefCell;
use std::sync::LazyLock;

use crate::entry::fold_case_into;

const DATA: &str = include_str!("../data/pinyin_initials.txt");

/// The characters the table covers: the common Han characters (U+4E00 to U+9FFF) and, before them, the zero of dates (二〇二六).
const FIRST: char = '〇';
const LAST: char = '\u{9FFF}';

/// For each character from [`FIRST`], a bit per letter its readings begin with (bit 0: a). Read the first time a name is looked at
/// with the switch on: whoever leaves it off pays nothing.
static INITIALS: LazyLock<Vec<u32>> = LazyLock::new(|| {
    let mut table = vec![0; LAST as usize - FIRST as usize + 1];
    for line in DATA.lines().filter(|l| !l.starts_with('#')) {
        let Some((letter, chars)) = line.split_once(' ') else { continue };
        for c in chars.chars() {
            table[c as usize - FIRST as usize] |= letter_bit(letter.chars().next().unwrap_or_default());
        }
    }
    table
});

/// The bit of a lowercase letter, 0 for anything else.
fn letter_bit(c: char) -> u32 {
    if c.is_ascii_lowercase() { 1 << (c as u32 - 'a' as u32) } else { 0 }
}

/// Does a reading of the character `c` begin with `letter`?
fn begins_with(c: char, letter: char) -> bool {
    (FIRST..=LAST).contains(&c) && INITIALS[c as usize - FIRST as usize] & letter_bit(letter) != 0
}

/// Is `folded_needle` (see `entry::fold_case`) in `name` when a Chinese character may also be typed as the first letter of its
/// pinyin? Everything else stands for itself, so `2026bg` finds "2026报告" and `苹g` finds "苹果". For a name that does not contain
/// the text as it is: a name without Chinese characters is never found here.
pub fn contains_initials(name: &str, folded_needle: &str) -> bool {
    if name.is_ascii() || !folded_needle.contains(|c: char| c.is_ascii_lowercase()) {
        return false;
    }
    // (one buffer per thread, as in `entry::contains_folded`: this runs for every name of the folder at every key)
    thread_local! {
        static NAME: RefCell<String> = const { RefCell::new(String::new()) };
    }
    NAME.with(|buf| {
        let mut buf = buf.borrow_mut();
        fold_case_into(name, &mut buf);
        buf.contains(|c| (FIRST..=LAST).contains(&c))
            && buf.char_indices().any(|(at, _)| {
                let mut chars = buf[at..].chars();
                folded_needle.chars().all(|n| chars.next().is_some_and(|c| c == n || begins_with(c, n)))
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_found_by_its_initials_anywhere_in_it() {
        assert!(contains_initials("苹果.txt", "p"));
        assert!(contains_initials("苹果.txt", "pg"));
        assert!(contains_initials("红苹果", "pg"), "not only at the start, as the filter always looked");
        assert!(!contains_initials("苹果.txt", "gp"), "the letters keep their order");
        assert!(!contains_initials("苹的果", "pg"), "and stand beside each other");
        assert!(!contains_initials("苹果", "pgs"), "a text longer than the name");
    }

    #[test]
    fn letters_digits_and_characters_typed_as_they_are_mix_with_initials() {
        assert!(contains_initials("2026报告Final.docx", "2026bgfinal.d"));
        assert!(contains_initials("苹果", "苹g"));
        assert!(contains_initials("二〇二六年", "elel"));
    }

    #[test]
    fn a_character_read_more_than_one_way_is_found_by_each() {
        for (name, typed) in [("重庆", "cq"), ("重要", "zy"), ("银行", "yh"), ("行李", "xl"), ("长城", "cc"), ("校长", "xz"), ("音乐", "yy"), ("快乐", "kl")] {
            assert!(contains_initials(name, typed), "{typed} finds {name}");
        }
    }

    #[test]
    fn traditional_characters_are_found_as_the_simplified_ones() {
        for (name, typed) in [("廈門", "xm"), ("厦门", "xm"), ("報告", "bg"), ("會計", "kj"), ("瀋陽", "sy")] {
            assert!(contains_initials(name, typed), "{typed} finds {name}");
        }
    }

    #[test]
    fn other_scripts_are_left_to_the_plain_filter() {
        assert!(!contains_initials("photos", "p"));
        assert!(!contains_initials("Şarkı", "s"));
        assert!(!contains_initials("りんご", "r"));
        assert!(!contains_initials("사과", "s"));
        assert!(!contains_initials("苹果", "苹"), "no letter typed: the plain filter's work");
        assert!(!contains_initials("苹果", ""));
    }

    /// The table is whole: every line is a letter with characters of the range, none twice, and pinyin has no i, u or v to begin with.
    #[test]
    fn the_table_covers_the_common_characters() {
        let mut letters = String::new();
        for line in DATA.lines().filter(|l| !l.starts_with('#')) {
            let (letter, chars) = line.split_once(' ').unwrap();
            letters.push_str(letter);
            let mut seen = std::collections::HashSet::new();
            assert!(chars.chars().all(|c| (FIRST..=LAST).contains(&c) && seen.insert(c)), "line {letter}");
        }
        assert_eq!(letters, "abcdefghjklmnopqrstwxyz");
        assert!(INITIALS.iter().filter(|&&bits| bits != 0).count() > 20_000);
    }

    /// Issue 3691 in a folder of 100,000 Chinese names: `cargo test -p rf-core --release pinyin -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measurement"]
    fn how_long_a_large_folder_takes() {
        let names: Vec<String> = (0..100_000).map(|i| format!("项目重要会议记录与音乐报告{i}.docx")).collect();
        let t = std::time::Instant::now();
        let first = contains_initials(&names[0], "a");
        let loaded = t.elapsed();
        let t = std::time::Instant::now();
        let found = names.iter().filter(|n| contains_initials(n, "zzz")).count();
        println!("table and first name {loaded:?} ({first}), 100,000 names {:?} ({found} found)", t.elapsed());
    }
}
