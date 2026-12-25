//! Inspect only the private DOCX. Edit byte ranges in the main XML so
//! revisions, field codes, custom namespaces and every other part survive.
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;

use anyhow::{Context, Result, ensure};
use roxmltree::{Document, Node, ParsingOptions};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

const MAIN: &str = "word/document.xml";
const WORD: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const STRICT: &str = "http://purl.oclc.org/ooxml/wordprocessingml/main";

fn xml(part: &str) -> Option<Document<'_>> {
    Document::parse_with_options(part, ParsingOptions { nodes_limit: 500_000, ..Default::default() }).ok()
}

fn part(zip: &mut ZipArchive<File>, name: &str, limit: u64) -> Option<String> {
    let file = zip.by_name(name).ok()?;
    if file.size() > limit {
        return None;
    }
    let mut text = String::new();
    file.take(limit + 1).read_to_string(&mut text).ok()?;
    (text.len() as u64 <= limit).then_some(text)
}

// Only repair equal-width columns whose gaps alone consume the entire text
// width. Leave custom widths, valid wide gaps and unknown units to Word.
fn impossible_gap(cols: Node<'_, '_>, ns: &str) -> Option<std::ops::Range<usize>> {
    let section = cols.parent_element().filter(|s| s.has_tag_name((ns, "sectPr")))?;
    if cols.children().any(|n| n.has_tag_name((ns, "col")))
        || !matches!(cols.attribute((ns, "equalWidth")), None | Some("1" | "true" | "on")) {
        return None;
    }
    let child = |tag: &str| section.children().find(|n| n.has_tag_name((ns, tag)));
    let number = |n: Node<'_, '_>, key: &str| n.attribute((ns, key))?.parse::<u32>().ok();
    let page = number(child("pgSz")?, "w")?;
    let margin = child("pgMar")?;
    let width = page.checked_sub(number(margin, "left")?)?.checked_sub(number(margin, "right")?)?;
    let count = number(cols, "num")?;
    if !(2..=45).contains(&count) || width <= 360 * (count - 1) {
        return None;
    }
    let gap = number(cols, "space")?;
    (u64::from(gap) * u64::from(count - 1) >= u64::from(width))
        .then(|| cols.attribute_node((ns, "space")).unwrap().range_value())
}

fn fixed(text: &str, doc: &Document<'_>, ns: &str, no_comments: bool, notes: &mut Vec<String>) -> Option<String> {
    let mut edits = Vec::new();
    let (mut comments, mut columns) = (false, false);
    for n in doc.descendants().filter(|n| n.is_element() && n.tag_name().namespace() == Some(ns)) {
        match n.tag_name().name() {
            "commentRangeStart" | "commentRangeEnd" | "commentReference"
                if no_comments && !n.has_children() && n.attribute((ns, "id")).is_some() => {
                edits.push((n.range(), ""));
                comments = true;
            }
            "cols" => {
                if let Some(range) = impossible_gap(n, ns) {
                    edits.push((range, "360"));
                    columns = true;
                }
            }
            _ => {}
        }
    }
    if edits.is_empty() {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    let mut pos = 0;
    for (range, replacement) in edits {
        out.push_str(&text[pos..range.start]);
        out.push_str(replacement);
        pos = range.end;
    }
    out.push_str(&text[pos..]);
    if comments {
        notes.push("Ignored orphaned comment markers in the PDF copy. Comment text was absent from the source.".into());
    }
    if columns {
        notes.push("Repaired impossible column spacing in the PDF copy using a 0.25 inch gap.".into());
    }
    Some(out)
}

fn no_comment_data(zip: &mut ZipArchive<File>) -> bool {
    if zip.file_names().flatten().any(|name| name.to_ascii_lowercase().contains("comment")) {
        return false;
    }
    let rels = "word/_rels/document.xml.rels";
    if zip.index_for_name(rels).is_none() {
        return true;
    }
    part(zip, rels, 1024 * 1024).is_some_and(|s| xml(&s).is_some_and(|d| {
        !d.descendants().any(|n| n.attribute("Type").is_some_and(|kind| kind.ends_with("/comments")))
    }))
}

pub(super) fn prepare(input: &Path, notes: &mut Vec<String>) -> Result<Vec<String>> {
    let mut package = ZipArchive::new(File::open(input)?).context("Word needs a valid DOCX without a password")?;
    ensure!(package.index_for_name(MAIN).is_some(), "not a Word document");
    // Skip optional inspection of very large or non-UTF8 parts. Word still
    // handles those normally. Do not repackage a signed document.
    let Some(text) = part(&mut package, MAIN, 16 * 1024 * 1024) else { return Ok(Vec::new()) };
    let Some(doc) = xml(&text) else { return Ok(Vec::new()) };
    let Some(ns @ (WORD | STRICT)) = doc.root_element().tag_name().namespace() else { return Ok(Vec::new()) };
    let fonts = part(&mut package, "word/fontTable.xml", 1024 * 1024)
        .and_then(|table| xml(&table).map(|t| super::fonts::requested(&doc, &t, ns))).unwrap_or_default();
    if package.file_names().flatten().any(|name| name.starts_with("_xmlsignatures/")) {
        return Ok(fonts);
    }
    let no_comments = text.contains("comment") && no_comment_data(&mut package);
    if let Some(repaired) = fixed(&text, &doc, ns, no_comments, notes) {
        let stage = input.with_file_name("parts.tmp");
        let mut writer = ZipWriter::new(File::create_new(&stage)?);
        for i in 0..package.len() {
            let file = package.by_index_raw(i)?;
            if file.name_raw() == MAIN.as_bytes() {
                writer.start_file(MAIN, SimpleFileOptions::default())?;
                writer.write_all(repaired.as_bytes())?;
            } else {
                writer.raw_copy_file(file)?;
            }
        }
        drop(writer.finish()?);
        drop(package);
        // Only replace the unnamed data stream of the private copy. This
        // retains Windows' download-zone marking on the file Word opens.
        let mut new = File::open(stage)?;
        let mut copy = File::options().write(true).open(input)?;
        copy.set_len(0)?;
        std::io::copy(&mut new, &mut copy)?;
    }
    Ok(fonts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(body: &str, absent: bool) -> Option<String> {
        let text = format!(r#"<w:document xmlns:w="{WORD}">{body}</w:document>"#);
        fixed(&text, &xml(&text).unwrap(), WORD, absent, &mut Vec::new())
    }

    #[test]
    fn valid_comments_and_tracked_edits_survive() {
        let body = r#"<w:commentRangeStart w:id="1"/><w:ins><w:t>سلام</w:t></w:ins><w:del/><w:commentRangeEnd w:id="1"/><w:commentReference w:id="1"/>"#;
        assert!(check(body, false).is_none());
        let repaired = check(body, true).unwrap();
        assert!(repaired.contains("<w:ins><w:t>سلام</w:t></w:ins><w:del/>"));
        assert!(!repaired.contains("comment"));
    }

    #[test]
    fn valid_and_custom_columns_stay_untouched() {
        let section = r#"<w:sectPr><w:pgSz w:w="12240"/><w:pgMar w:left="1800" w:right="1800"/><w:cols w:num="2" w:space="360000"/></w:sectPr>"#;
        let repaired = check(section, false).unwrap();
        assert!(repaired.contains(r#"w:space="360""#));
        assert!(check(&section.replace("360000", "720"), false).is_none());
        assert!(check(&section.replace("w:cols ", "w:cols w:equalWidth='0' "), false).is_none());
        assert!(check(&section.replace("w:num=\"2\"", "w:num=\"1\""), false).is_none());
        assert!(check(&section.replace("360000", "4294967296"), false).is_none());
    }
}
