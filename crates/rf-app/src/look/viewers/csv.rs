//! CSV / TSV as a sheet: the separator is detected (comma, semicolon — what Excel writes on a
//! Turkish system — or tab), quoted fields are parsed, the first row is the header. Drawn by
//! `office_view` as an Excel sheet is: only the rows in view are built, the text can be found,
//! selected and zoomed.

use gpui::*;

use crate::look::viewer::{Prepared, Probe, Viewer};

const EXTENSIONS: &[&str] = &["csv", "tsv", "tab", "psv"];
/// How much of a file is read: what bounds it is memory, not the drawing (only the rows in view are built). A typical file of
/// this size has a few hundred thousand rows; a bigger one shows its start and says so.
pub(crate) const READ_MAX: usize = 16 << 20;

#[derive(Default)]
pub struct CsvViewer {
    /// The file's text, its extension and whether it is only the start of the file, once read.
    text: Option<(SharedString, String, bool)>,
    error: Option<String>,
    /// The view drawing it: the window asks it whether its find box has the keyboard.
    ui: Option<Entity<crate::office_view::OfficeView>>,
}

/// The separator that splits the first lines most consistently.
pub(crate) fn detect(sample: &str) -> char {
    let lines: Vec<&str> = sample.lines().take(20).filter(|l| !l.trim().is_empty()).collect();
    let mut best = (',', 0usize);
    for sep in ['\t', ';', ',', '|'] {
        let counts: Vec<usize> = lines.iter().map(|l| l.matches(sep).count()).collect();
        let first = counts.first().copied().unwrap_or(0);
        // the same count on every line scores; more columns wins ties
        if first > 0 && counts.iter().all(|&c| c == first) && first > best.1 {
            best = (sep, first);
        }
    }
    if best.1 > 0 {
        return best.0;
    }
    // ragged: the most frequent one
    ['\t', ';', ','].into_iter().max_by_key(|s| sample.matches(*s).count()).unwrap_or(',')
}

/// RFC 4180-style parsing: quotes, doubled quotes, separators and line breaks inside quotes. With the rows, how many more there are
/// than `max_rows`, and whether one had more than `max_cols` fields (those are left out).
pub(crate) fn parse(text: &str, sep: char, max_rows: usize, max_cols: usize) -> (Vec<Vec<String>>, usize, bool) {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    let mut extra = 0usize;
    let mut wide = false;
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    field.push('"');
                    chars.next();
                }
                '"' => quoted = false,
                _ => field.push(c),
            }
            continue;
        }
        match c {
            '"' if field.is_empty() => quoted = true,
            // (a field past the last column is not kept: a file of nothing but separators would be millions of them)
            c if c == sep => {
                if row.len() < max_cols {
                    row.push(std::mem::take(&mut field));
                } else {
                    field.clear();
                    wide = true;
                }
            }
            '\r' => {}
            '\n' => {
                if row.len() < max_cols {
                    row.push(std::mem::take(&mut field));
                } else {
                    field.clear();
                    wide = true;
                }
                if rows.len() < max_rows {
                    rows.push(std::mem::take(&mut row));
                } else {
                    row.clear();
                    extra += 1;
                }
            }
            _ => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        if row.len() < max_cols {
            row.push(field);
        } else {
            wide = true;
        }
        if rows.len() < max_rows {
            rows.push(row);
        } else {
            extra += 1;
        }
    }
    (rows, extra, wide)
}

/// The separator of a file with the extension `ext`: a tab for TSV, else the one [`detect`] finds in its first 64 KB.
pub(crate) fn separator(text: &str, ext: &str) -> char {
    if ext.eq_ignore_ascii_case("tsv") || ext.eq_ignore_ascii_case("tab") {
        return '\t';
    }
    // (cut back to a character boundary: a multi-byte letter may straddle it)
    let mut cut = text.len().min(64 << 10);
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    detect(&text[..cut])
}

/// The text of a CSV file, as much of it as [`READ_MAX`], and whether that is only its start (then it ends at its last whole line).
/// UTF-16 with its mark, UTF-8 with or without it, else the system's own code page (what Excel writes when it saves a CSV file).
pub(crate) fn read_text(path: &std::path::Path) -> std::io::Result<(String, bool)> {
    use std::io::Read;
    let mut buf = Vec::new();
    std::fs::File::open(path)?.take(READ_MAX as u64 + 1).read_to_end(&mut buf)?;
    let cut = buf.len() > READ_MAX;
    buf.truncate(READ_MAX);
    let mut text = if let Some(utf16) = buf.strip_prefix(&[0xFF, 0xFE]) {
        let u: Vec<u16> = utf16.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(&u)
    } else {
        rf_win::encoding::decode_text(buf.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&buf))
    };
    if cut {
        text.truncate(text.rfind('\n').map_or(0, |i| i + 1));
    }
    Ok((text, cut))
}


impl Viewer for CsvViewer {
    fn name(&self) -> &'static str {
        "csv"
    }
    fn priority(&self) -> i32 {
        -4
    }
    fn can_handle(&self, f: &Probe) -> bool {
        f.is_file() && EXTENSIONS.contains(&f.ext.as_str())
    }
    fn prepare(&mut self, f: &Probe, _cx: &mut App) -> Prepared {
        match read_text(&f.path) {
            Ok((text, cut)) => self.text = Some((text.into(), f.ext.clone(), cut)),
            Err(e) => self.error = Some(e.to_string()),
        }
        Prepared::new((1000.0, 700.0), super::file_name(&f.path))
    }
    fn render(&mut self, window: &mut Window, cx: &mut App) -> AnyElement {
        let p = crate::theme::Palette::for_window(window);
        let Some((text, ext, cut)) = &self.text else {
            return div().size_full().p_4().text_color(p.danger).child(self.error.clone().unwrap_or_default()).into_any_element();
        };
        // the page of an Excel file, white with the preview's setting (`preview_office_light`)
        let paper = crate::preview::Preview::office_palette(&p, cx).unwrap_or(p);
        let ui = crate::office_view::csv_view_entity("dl-csv", text, ext, *cut, &paper, 14.0, window, cx);
        self.ui = Some(ui.clone());
        div().size_full().flex().flex_col().bg(paper.content_bg).text_color(paper.text).px_6().py_4().child(ui).into_any_element()
    }
    fn has_keys(&self, window: &Window, cx: &App) -> bool {
        self.ui.as_ref().is_some_and(|ui| ui.read(cx).has_keys(window, cx))
    }
    fn cleanup(&mut self) {
        self.text = None;
        self.error = None;
        self.ui = None;
    }
}

#[cfg(test)]
mod tests {
    use super::{detect, parse};

    #[test]
    fn separators_and_quotes() {
        assert_eq!(detect("ad;soyad;yaş\nAli;Veli;3\n"), ';');
        assert_eq!(detect("a,b,c\n1,2,3\n"), ',');
        assert_eq!(detect("a\tb\n1\t2\n"), '\t');
        let (rows, more, _) = parse("ad,not\n\"Yılmaz, Ali\",\"satır\nkırık \"\"tırnak\"\"\"\nx,y\n", ',', 10, 10);
        assert_eq!(more, 0);
        assert_eq!(rows[1], vec!["Yılmaz, Ali".to_string(), "satır\nkırık \"tırnak\"".to_string()]);
        assert_eq!(rows[2], vec!["x".to_string(), "y".to_string()]);
        let (rows, more, _) = parse("1\n2\n3\n4\n", ',', 2, 10);
        assert_eq!((rows.len(), more), (2, 2));
    }

    #[test]
    fn fields_past_the_last_column_are_left_out() {
        let row = |s: &str| s.chars().map(String::from).collect::<Vec<_>>();
        assert_eq!(parse("a,b,c\n1,2,3,4\n5,6\n", ',', 10, 3), (vec![row("abc"), row("123"), row("56")], 0, true));
        assert_eq!(parse("a,b,c\n1,2,3", ',', 10, 3), (vec![row("abc"), row("123")], 0, false));
        assert_eq!(parse("a,b,c,d", ',', 10, 3), (vec![row("abc")], 0, true));
    }

    #[test]
    fn a_tsv_file_is_split_at_tabs_whatever_its_lines_hold() {
        use super::separator;
        assert_eq!(separator("a;b\n1;2\n", "TSV"), '\t');
        assert_eq!(separator("a;b\n1;2\n", "tab"), '\t');
        assert_eq!(separator("a;b\n1;2\n", "csv"), ';');
        assert_eq!(separator("a|b\n1|2\n", "psv"), '|');
        // (a letter of two bytes across the 64 KB the guess reads)
        let text = format!("{}ş,x\n", "a".repeat((64 << 10) - 1));
        assert_eq!(separator(&text, "csv"), ',');
    }
}
