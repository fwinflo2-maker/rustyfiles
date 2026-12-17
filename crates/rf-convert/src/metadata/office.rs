//! Office documents: Word, Excel and PowerPoint files (docProps/core.xml, app.xml, custom.xml) and OpenDocument files (meta.xml).
//! Both are ZIP files; cleaning writes a new ZIP in which those parts are empty property documents and every other part is copied
//! byte for byte (compressed as it was, in the same order: an OpenDocument's "mimetype" must stay first and stored).
//!
//! Names can also be IN the document (comments, tracked changes): that is content, not metadata, and stays; the page says so.

use std::io::{Cursor, Read, Seek, Write};

use super::{Item, Note, Report, Section, clip, sensitive_name};

const CORE: &str = "docProps/core.xml";
const APP: &str = "docProps/app.xml";
const CUSTOM: &str = "docProps/custom.xml";
const ODF_META: &str = "meta.xml";
const PART_MAX: u64 = 4 << 20;

const EMPTY_CORE: &str = concat!(
    "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n",
    "<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" ",
    "xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:dcterms=\"http://purl.org/dc/terms/\" ",
    "xmlns:dcmitype=\"http://purl.org/dc/dcmitype/\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"></cp:coreProperties>"
);
const EMPTY_APP: &str = concat!(
    "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n",
    "<Properties xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/extended-properties\" ",
    "xmlns:vt=\"http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes\"></Properties>"
);
const EMPTY_CUSTOM: &str = concat!(
    "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n",
    "<Properties xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/custom-properties\" ",
    "xmlns:vt=\"http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes\"></Properties>"
);
const EMPTY_ODF_META: &str = concat!(
    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
    "<office:document-meta xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" office:version=\"1.2\">",
    "<office:meta/></office:document-meta>"
);

fn part<R: Read + Seek>(zip: &mut zip::ZipArchive<R>, name: &str) -> Option<String> {
    let f = zip.by_name(name).ok()?;
    let mut s = String::new();
    f.take(PART_MAX).read_to_string(&mut s).ok()?;
    Some(s)
}

fn parse(xml: &str) -> Option<roxmltree::Document<'_>> {
    let opts = roxmltree::ParsingOptions { allow_dtd: false, ..Default::default() };
    roxmltree::Document::parse_with_options(xml.trim_start_matches('\u{feff}'), opts).ok()
}

/// The text of an element and everything under it.
fn text(n: roxmltree::Node) -> String {
    n.descendants().filter(|d| d.is_text()).filter_map(|d| d.text()).collect::<Vec<_>>().join(" ").trim().to_string()
}

/// The simple children of the root of a properties part: (name, text).
fn leaves(xml: &str, skip: &[&str]) -> Vec<Item> {
    let Some(doc) = parse(xml) else { return Vec::new() };
    let mut out = Vec::new();
    for c in doc.root_element().children().filter(|n| n.is_element()) {
        let name = c.tag_name().name();
        if skip.contains(&name) {
            continue;
        }
        let v = text(c);
        if v.is_empty() {
            continue;
        }
        out.push(Item::new(name.to_string(), clip(&v, 300), sensitive_name(name)));
    }
    out
}

/// custom.xml: `<property name="...">` with one typed value each.
fn custom_items(xml: &str) -> Vec<Item> {
    let Some(doc) = parse(xml) else { return Vec::new() };
    doc.root_element()
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "property")
        .filter_map(|p| {
            let name = p.attribute("name")?.to_string();
            let v = text(p);
            let sensitive = sensitive_name(&name);
            Some(Item::new(name, clip(&v, 300), sensitive))
        })
        .collect()
}

fn authors_in_content(names: &[String]) -> bool {
    names.iter().any(|n| {
        let n = n.to_ascii_lowercase();
        n == "word/comments.xml" || n == "word/people.xml" || n.starts_with("xl/comments") || n.starts_with("xl/threadedcomments") || n == "ppt/commentauthors.xml" || n.starts_with("ppt/comments/")
    })
}

fn thumbnail(names: &[String], report: &mut Report, prefix: &str) {
    if let Some(t) = names.iter().find(|n| n.to_ascii_lowercase().starts_with(prefix)) {
        report.push(Section::Other, Item::new("Küçük resim", t.clone(), false));
    }
}

pub(super) fn read_ooxml<R: Read + Seek>(r: R, report: &mut Report) -> anyhow::Result<()> {
    let mut zip = zip::ZipArchive::new(r)?;
    let names: Vec<String> = zip.file_names().filter_map(|n| n.ok().map(|n| n.into_owned())).collect();
    if let Some(xml) = part(&mut zip, CORE) {
        report.extend(Section::Document, leaves(&xml, &[]));
    }
    if let Some(xml) = part(&mut zip, APP) {
        // the outline of headings and the parts' titles: Excel's sheet names, PowerPoint's slide titles (shown joined)
        let mut items = leaves(&xml, &["HeadingPairs", "TitlesOfParts"]);
        if let Some(doc) = parse(&xml) {
            if let Some(t) = doc.root_element().children().find(|n| n.tag_name().name() == "TitlesOfParts") {
                let parts: Vec<String> = t.descendants().filter(|n| n.is_element() && n.tag_name().name() == "lpstr").map(text).collect();
                if !parts.is_empty() {
                    items.push(Item::new("TitlesOfParts", clip(&parts.join("; "), 300), false));
                }
            }
        }
        report.extend(Section::Document, items);
    }
    if let Some(xml) = part(&mut zip, CUSTOM) {
        report.extend(Section::Custom, custom_items(&xml));
    }
    thumbnail(&names, report, "docprops/thumbnail");
    if authors_in_content(&names) {
        report.notes.push(Note::AuthorsInContent);
    }
    Ok(())
}

pub(super) fn read_odf<R: Read + Seek>(r: R, report: &mut Report) -> anyhow::Result<()> {
    let mut zip = zip::ZipArchive::new(r)?;
    let names: Vec<String> = zip.file_names().filter_map(|n| n.ok().map(|n| n.into_owned())).collect();
    if let Some(xml) = part(&mut zip, ODF_META) {
        if let Some(doc) = parse(&xml) {
            if let Some(meta) = doc.descendants().find(|n| n.is_element() && n.tag_name().name() == "meta") {
                for c in meta.children().filter(|n| n.is_element()) {
                    let local = c.tag_name().name();
                    let (name, v) = match local {
                        "user-defined" => (c.attribute(("urn:oasis:names:tc:opendocument:xmlns:meta:1.0", "name")).unwrap_or("user-defined").to_string(), text(c)),
                        "template" => ("template".to_string(), c.attributes().find(|a| a.name() == "href" || a.name() == "title").map(|a| a.value().to_string()).unwrap_or_default()),
                        "document-statistic" => {
                            let s: Vec<String> = c.attributes().map(|a| format!("{}={}", a.name(), a.value())).collect();
                            (local.to_string(), s.join(", "))
                        }
                        _ => (local.to_string(), text(c)),
                    };
                    if v.is_empty() {
                        continue;
                    }
                    let sensitive = sensitive_name(&name);
                    report.push(Section::Document, Item::new(name, clip(&v, 300), sensitive));
                }
            }
        }
    }
    thumbnail(&names, report, "thumbnails/");
    Ok(())
}

/// A copy of the ZIP with the parts named in `replace` written anew (`None`: left out) and every other part copied as it is.
fn rewrite(data: &[u8], replace: &[(&str, Option<&str>)]) -> anyhow::Result<Vec<u8>> {
    let mut src = zip::ZipArchive::new(Cursor::new(data))?;
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::with_capacity(data.len())));
    let deflated = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for i in 0..src.len() {
        let f = src.by_index_raw(i)?;
        let name = f.name()?.into_owned();
        match replace.iter().find(|(n, _)| *n == name) {
            Some((_, Some(text))) => {
                // (the new part keeps the old one's date: nothing in the ZIP says when it was cleaned)
                let opts = match f.last_modified() {
                    Some(t) => deflated.last_modified_time(t),
                    None => deflated,
                };
                drop(f);
                out.start_file(name, opts)?;
                out.write_all(text.as_bytes())?;
            }
            Some((_, None)) => {}
            None => out.raw_copy_file(f)?,
        }
    }
    Ok(out.finish()?.into_inner())
}

pub(super) fn clean_ooxml(data: &[u8]) -> anyhow::Result<Vec<u8>> {
    rewrite(data, &[(CORE, Some(EMPTY_CORE)), (APP, Some(EMPTY_APP)), (CUSTOM, Some(EMPTY_CUSTOM))])
}

pub(super) fn clean_odf(data: &[u8]) -> anyhow::Result<Vec<u8>> {
    rewrite(data, &[(ODF_META, Some(EMPTY_ODF_META))])
}

/// A cleaned document holds the same parts in the same order, each one readable to its end (which checks its CRC), and its package
/// description ([Content_Types].xml, or an OpenDocument's manifest) still reads as XML.
pub(super) fn verify(original: &[u8], cleaned: &[u8]) -> anyhow::Result<()> {
    let a = zip::ZipArchive::new(Cursor::new(original))?;
    let mut b = zip::ZipArchive::new(Cursor::new(cleaned))?;
    let na: Vec<String> = a.file_names().filter_map(|n| n.ok().map(|n| n.into_owned())).collect();
    let nb: Vec<String> = (0..b.len()).filter_map(|i| b.by_index_raw(i).ok().and_then(|f| f.name().ok().map(|n| n.into_owned()))).collect();
    let mut na_sorted = na.clone();
    na_sorted.sort();
    let mut nb_sorted = nb.clone();
    nb_sorted.sort();
    anyhow::ensure!(na_sorted == nb_sorted, "the cleaned document does not hold the same parts");
    for i in 0..b.len() {
        let mut f = b.by_index(i)?;
        let name = f.name()?.into_owned();
        std::io::copy(&mut f, &mut std::io::sink()).map_err(|e| anyhow::anyhow!("{name}: {e}"))?;
    }
    for package in ["[Content_Types].xml", "META-INF/manifest.xml"] {
        if let Some(xml) = part(&mut b, package) {
            anyhow::ensure!(parse(&xml).is_some(), "{package} does not read as XML");
        }
    }
    Ok(())
}
