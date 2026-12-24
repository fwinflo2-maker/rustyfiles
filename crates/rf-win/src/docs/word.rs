//! Word files (docx) as Markdown: headings, lists, tables, and the text of text boxes. How a paragraph reads is partly in the
//! document's styles (`styles.xml`) and its list definitions (`numbering.xml`), so those are read too. A picture is told by
//! the file it is in (`part` reads it).

use std::collections::{HashMap, HashSet};
use std::path::Path;

use anyhow::{Context, Result, bail};
use roxmltree::Node;

use super::{Para, attr, child, end, on, open_zip, push_block, table, zip_text};

/// How far a style is followed to the ones it is based on (a file can name them in a circle).
pub(super) const STYLE_DEPTH: usize = 12;
/// Word's list levels.
const LEVELS: usize = 9;

/// The heading level of a style by its id, for a file without its styles: Word's English and Turkish ids.
fn heading_level(style: &str) -> Option<usize> {
    let s = style.to_ascii_lowercase();
    if s == "title" || s == "konubal" {
        return Some(1);
    }
    if s == "subtitle" || s == "altyaz" {
        return Some(2);
    }
    let digits = s.strip_prefix("heading").or_else(|| s.strip_prefix("balk"))?;
    digits.parse::<usize>().ok().filter(|n| (1..=6).contains(n))
}

/// A child's `w:val`.
pub(super) fn val<'a>(n: Node<'a, '_>, name: &str) -> Option<&'a str> {
    child(n, name).and_then(|c| attr(c, "val"))
}

pub(super) fn is(n: Node, name: &str) -> bool {
    n.tag_name().name() == name
}

/// What a paragraph style says that matters here.
struct Style {
    based_on: Option<String>,
    heading: Option<usize>,
    /// The list it belongs to.
    num: Option<String>,
}

/// One level of a list.
struct Level {
    start: usize,
    fmt: String,
    /// `%1.%2`: the numbers of the levels in their place.
    text: String,
    /// The paragraph style that stands on this level (numbered headings).
    style: Option<String>,
}

#[derive(Default)]
pub(super) struct Word {
    styles: HashMap<String, Style>,
    /// The levels of each list definition.
    lists: HashMap<String, Vec<Level>>,
    /// A list of the document: its definition, and the levels it starts anew with the number they start at.
    nums: HashMap<String, (String, Vec<(usize, usize)>)>,
    /// The last number given at each level of a definition: two lists of one definition count on.
    counts: HashMap<String, [Option<usize>; LEVELS]>,
    /// The lists that already have an item.
    begun: HashSet<String>,
    /// The files in the document its pictures are in, by the name the text calls them.
    rels: HashMap<String, String>,
    /// The pictures in the cells of the table being read, which have no place in it: they come after it.
    loose: Vec<String>,
}

/// What stands before a list item.
pub(super) struct Item {
    /// The definition of its list (`abstractNumId`); empty when the file has none.
    pub(super) list: String,
    pub(super) level: usize,
    /// Its number as Word shows it (`1.`, `a)`, `2.3`); empty for a bullet.
    pub(super) label: String,
}

impl Word {
    pub(super) fn new(styles: Option<&str>, numbering: Option<&str>, rels: Option<&str>) -> Self {
        let mut w = Word::default();
        // (either can be missing or damaged: the text is still worth showing)
        if let Some(doc) = styles.and_then(|x| roxmltree::Document::parse(x).ok()) {
            for s in doc.root_element().children().filter(|n| is(*n, "style")) {
                let Some(id) = attr(s, "styleId") else { continue };
                let props = child(s, "pPr");
                // a style's id is in the language of the Word that made the file (`Kop1`, `Titre1`), its name is English in all
                let name = val(s, "name").unwrap_or("").to_ascii_lowercase();
                let heading = match name.as_str() {
                    "title" => Some(1),
                    "subtitle" => Some(2),
                    n => n.strip_prefix("heading ").and_then(|d| d.parse().ok()),
                };
                // (a style of one's own can say it is a heading by its level in the outline; 9 is body text)
                let outline = || props.and_then(|p| val(p, "outlineLvl")).and_then(|v| v.parse::<usize>().ok()).filter(|l| *l < 9).map(|l| l + 1);
                let num = props.and_then(|p| child(p, "numPr")).and_then(|n| val(n, "numId")).map(str::to_string);
                let heading = heading.or_else(outline).map(|l| l.clamp(1, 6));
                w.styles.insert(id.to_string(), Style { based_on: val(s, "basedOn").map(str::to_string), heading, num });
            }
        }
        if let Some(doc) = rels.and_then(|x| roxmltree::Document::parse(x).ok()) {
            // (a picture that is only linked to is not asked for: a preview must not go to the internet for a file)
            for r in doc.root_element().children().filter(|r| attr(*r, "TargetMode") != Some("External")) {
                if let (Some(id), Some(to)) = (attr(r, "Id"), attr(r, "Target")) {
                    let to = to.strip_prefix('/').map_or_else(|| format!("word/{to}"), str::to_string);
                    w.rels.insert(id.to_string(), to);
                }
            }
        }
        if let Some(doc) = numbering.and_then(|x| roxmltree::Document::parse(x).ok()) {
            for n in doc.root_element().children() {
                if is(n, "abstractNum")
                    && let Some(id) = attr(n, "abstractNumId")
                {
                    let levels = n.children().filter(|l| is(*l, "lvl")).take(LEVELS).map(|l| Level {
                        start: val(l, "start").and_then(|v| v.parse().ok()).unwrap_or(0),
                        fmt: val(l, "numFmt").unwrap_or("decimal").to_string(),
                        text: val(l, "lvlText").unwrap_or("").to_string(),
                        style: val(l, "pStyle").map(str::to_string),
                    });
                    w.lists.insert(id.to_string(), levels.collect());
                } else if is(n, "num")
                    && let (Some(id), Some(list)) = (attr(n, "numId"), val(n, "abstractNumId"))
                {
                    let over = n.children().filter(|o| is(*o, "lvlOverride")).filter_map(|o| Some((attr(o, "ilvl")?.parse().ok()?, val(o, "startOverride")?.parse().ok()?)));
                    w.nums.insert(id.to_string(), (list.to_string(), over.collect()));
                }
            }
        }
        w
    }

    /// The first answer of a style and those it is based on.
    fn of_style<T>(&self, id: &str, f: impl Fn(&Style) -> Option<T>) -> Option<T> {
        let mut at = Some(id);
        for _ in 0..STYLE_DEPTH {
            let style = self.styles.get(at?)?;
            if let Some(found) = f(style) {
                return Some(found);
            }
            at = style.based_on.as_deref();
        }
        None
    }

    fn heading(&self, style: &str) -> Option<usize> {
        self.of_style(style, |s| s.heading).or_else(|| heading_level(style))
    }

    /// What stands before this paragraph, when it is in a list; it is counted.
    pub(super) fn item(&mut self, props: Option<Node>, style: Option<&str>) -> Option<Item> {
        let own = props.and_then(|p| child(p, "numPr"));
        let level = own.and_then(|n| val(n, "ilvl")).and_then(|v| v.parse::<usize>().ok());
        let num = own.and_then(|n| val(n, "numId")).map(str::to_string).or_else(|| self.of_style(style?, |s| s.num.clone()));
        // (0 takes a paragraph out of its style's list)
        if num.as_deref() == Some("0") || (num.is_none() && own.is_none()) {
            return None;
        }
        let bullet = Item { list: String::new(), level: level.unwrap_or(0).min(LEVELS - 1), label: String::new() };
        let Some((num, (list, over))) = num.and_then(|n| self.nums.get_key_value(&n)) else { return Some(bullet) };
        let Some(levels) = self.lists.get(list) else { return Some(bullet) };
        let level = level.or_else(|| levels.iter().position(|l| l.style.is_some() && l.style.as_deref() == style)).unwrap_or(0);
        let Some(def) = levels.get(level) else { return Some(bullet) };
        let counts = self.counts.entry(list.clone()).or_default();
        if self.begun.insert(num.clone()) {
            for &(l, start) in over.iter().filter(|(l, _)| *l < LEVELS) {
                counts[l] = Some(start.saturating_sub(1));
                counts[l + 1..].fill(None);
            }
        }
        counts[level] = Some(counts[level].map_or(def.start, |n| n.saturating_add(1)));
        counts[level + 1..].fill(None);
        if def.fmt == "bullet" || def.fmt == "none" {
            return Some(Item { list: list.clone(), level, label: String::new() });
        }
        let mut label = String::new();
        let mut chars = def.text.chars().peekable();
        while let Some(c) = chars.next() {
            let at = (c == '%').then(|| chars.peek().and_then(|d| d.to_digit(10))).flatten().filter(|d| *d >= 1).map(|d| d as usize - 1);
            match at.and_then(|l| Some((l, levels.get(l)?))) {
                Some((l, of)) => {
                    chars.next();
                    label.push_str(&number(counts[l].unwrap_or(of.start), &of.fmt));
                }
                None => label.push(c),
            }
        }
        // (it goes into a comment of the Markdown, which it must not end)
        Some(Item { list: list.clone(), level, label: label.replace(['<', '>', '\n'], "").trim().to_string() })
    }

    /// The rows of a table: a cell that covers several columns leaves the others empty, so what comes after stays in its column.
    fn rows(&mut self, tbl: Node) -> Vec<Vec<String>> {
        let mut rows = Vec::new();
        for tr in inside(tbl, "tr") {
            let props = child(tr, "trPr");
            // (a row deleted while changes are tracked)
            if props.is_some_and(|p| child(p, "del").is_some()) {
                continue;
            }
            let span = |n: Option<Node>, name: &str| n.and_then(|p| val(p, name)).and_then(|v| v.parse::<usize>().ok()).unwrap_or(0).min(64);
            let mut row = vec![String::new(); span(props, "gridBefore")];
            for tc in inside(tr, "tc") {
                let props = child(tc, "tcPr");
                // (the lower part of a cell merged downwards is a cell of its own in the file)
                let lower = props.and_then(|p| child(p, "vMerge")).is_some_and(|m| attr(m, "val") != Some("restart"));
                let mut words = Vec::new();
                if !lower {
                    self.cell(tc, &mut words);
                }
                row.push(words.join(" "));
                row.resize(row.len() + span(props, "gridSpan").saturating_sub(1), String::new());
            }
            rows.push(row);
        }
        rows
    }

    /// The paragraphs of a cell, those of a table in it too, as plain text.
    fn cell(&mut self, tc: Node, out: &mut Vec<String>) {
        for n in tc.children() {
            match n.tag_name().name() {
                "p" => {
                    let props = child(n, "pPr");
                    let label = self.item(props, props.and_then(|p| val(p, "pStyle"))).map(|i| i.label).unwrap_or_default();
                    let mut text = Text::default();
                    runs(n, &mut text);
                    out.extend([label, text.plain.trim().to_string()].into_iter().filter(|t| !t.is_empty()));
                    let pictures: Vec<_> = text.pictures.iter().filter_map(|(_, p)| self.picture(p)).collect();
                    self.loose.extend(pictures);
                    for b in text.boxes {
                        self.cell(b, out);
                    }
                }
                "tbl" => out.extend(self.rows(n).into_iter().flatten().filter(|t| !t.is_empty())),
                "sdt" | "sdtContent" | "customXml" | "smartTag" => self.cell(n, out),
                _ => {}
            }
        }
    }

    /// The file in the document that its text calls `rel`.
    pub(super) fn file(&self, rel: &str) -> Option<&str> {
        self.rels.get(rel).map(String::as_str)
    }

    /// A picture as a line of the text: its width and height in pixels, what is cropped off its left, top, right and bottom (in
    /// 1/100000 of it), and the file in the document. In a comment, which no text of a document can be.
    fn picture(&self, p: &Picture) -> Option<String> {
        let file = self.file(p.rel).filter(|f| !f.contains("--") && !f.contains('\n'))?;
        let [l, t, r, b] = p.crop;
        Some(format!("<!-- picture {} {} {l} {t} {r} {b} {file} -->", p.size.0, p.size.1))
    }

    fn blocks(&mut self, parent: Node, out: &mut String) -> bool {
        for n in parent.children() {
            let ok = match n.tag_name().name() {
                "p" => self.paragraph(n, out),
                "tbl" => {
                    let rows = self.rows(n);
                    let loose = std::mem::take(&mut self.loose);
                    push_block(out, &table(&rows)) && loose.iter().all(|p| push_block(out, p))
                }
                // content controls and the like wrap ordinary blocks
                "sdt" | "sdtContent" | "customXml" | "smartTag" => self.blocks(n, out),
                _ => true,
            };
            if !ok {
                return false;
            }
        }
        true
    }

    fn paragraph(&mut self, p: Node, out: &mut String) -> bool {
        let props = child(p, "pPr");
        let style = props.and_then(|pp| val(pp, "pStyle"));
        let mut text = Text::default();
        runs(p, &mut text);
        // (an empty paragraph is not counted by Word when it is in no list, and shows its number when it is; here it is left out)
        let item = self.item(props, style);
        let (before, after): (Vec<_>, Vec<_>) = text.pictures.iter().partition(|(at, _)| text.plain[..*at].trim().is_empty());
        let show = |out: &mut String, pics: Vec<&(usize, Picture)>| pics.iter().filter_map(|(_, p)| self.picture(p)).all(|p| push_block(out, &p));
        let ok = show(out, before);
        let ok = ok && match (style.and_then(|s| self.heading(s)), item) {
            _ if text.plain.trim().is_empty() => true,
            // (a heading carries no marks of its own, and is one line)
            (Some(l), item) => {
                let label = item.map(|i| i.label).unwrap_or_default();
                push_block(out, &format!("{} {}", "#".repeat(l), super::cell(&format!("{label} {}", text.plain))))
            }
            (None, Some(item)) => {
                let label = if item.label.is_empty() { String::new() } else { format!("<!-- {} --> ", item.label) };
                push_block(out, &format!("{}- {label}{}", "   ".repeat(item.level), text.para.finish().trim()))
            }
            (None, None) => push_block(out, &text.para.finish()),
        };
        let ok = ok && show(out, after);
        ok && text.boxes.into_iter().all(|b| self.blocks(b, out))
    }
}

/// A number as a list shows it.
pub(super) fn number(n: usize, fmt: &str) -> String {
    let letters = |a: u8| {
        // (after z come aa, bb, cc)
        let c = (a + ((n.max(1) - 1) % 26) as u8) as char;
        String::from(c).repeat(((n.max(1) - 1) / 26 + 1).min(8))
    };
    let roman = || {
        const ROMAN: [(usize, &str); 13] = [(1000, "M"), (900, "CM"), (500, "D"), (400, "CD"), (100, "C"), (90, "XC"), (50, "L"), (40, "XL"), (10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")];
        let (mut left, mut out) = (n.min(9999), String::new());
        for (v, s) in ROMAN {
            while left >= v {
                out.push_str(s);
                left -= v;
            }
        }
        out
    };
    match fmt {
        "lowerLetter" => letters(b'a'),
        "upperLetter" => letters(b'A'),
        "lowerRoman" => roman().to_lowercase(),
        "upperRoman" => roman(),
        "decimalZero" => format!("{n:02}"),
        _ => n.to_string(),
    }
}

/// The children of this name, those inside a content control too.
pub(super) fn inside<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Vec<Node<'a, 'i>> {
    let mut out = Vec::new();
    for c in n.children() {
        if is(c, name) {
            out.push(c);
        } else if matches!(c.tag_name().name(), "sdt" | "sdtContent" | "customXml") {
            out.extend(inside(c, name));
        }
    }
    out
}

/// A picture in a paragraph.
pub(super) struct Picture<'a> {
    /// What the text calls its file (see `Word::rels`).
    pub(super) rel: &'a str,
    /// Its size on the page, in pixels of 1/96 inch.
    pub(super) size: (u32, u32),
    pub(super) crop: [u32; 4],
}

/// The text of a paragraph, with and without its marks, and the text boxes and pictures that hang on it.
#[derive(Default)]
struct Text<'a, 'i> {
    para: Para,
    plain: String,
    boxes: Vec<Node<'a, 'i>>,
    /// With how much of `plain` stands before it.
    pictures: Vec<(usize, Picture<'a>)>,
}

/// The runs of a paragraph, whatever wraps them (links, fields, tracked changes).
fn runs<'a, 'i>(n: Node<'a, 'i>, out: &mut Text<'a, 'i>) {
    for c in n.children() {
        match c.tag_name().name() {
            "r" => run(c, out),
            // (tracked changes: what was deleted, and what was moved away and stands at its new place too)
            "pPr" | "del" | "moveFrom" => {}
            _ => runs(c, out),
        }
    }
}

fn run<'a, 'i>(r: Node<'a, 'i>, out: &mut Text<'a, 'i>) {
    let rp = child(r, "rPr");
    if on(rp, "vanish") {
        return;
    }
    for c in r.children() {
        let t = match c.tag_name().name() {
            "t" => c.text().unwrap_or(""),
            "tab" | "ptab" => "\t",
            "br" | "cr" => "\n",
            "noBreakHyphen" => "\u{2011}",
            "drawing" | "pict" | "object" | "AlternateContent" => {
                boxes(c, out);
                continue;
            }
            _ => continue,
        };
        out.plain.push_str(t);
        out.para.styled(t, on(rp, "b"), on(rp, "i"), on(rp, "strike") || on(rp, "dstrike"));
    }
}

/// A `pic` of a drawing.
pub(super) fn picture<'a>(pic: Node<'a, '_>) -> Option<Picture<'a>> {
    let rel = pic.descendants().find(|n| is(*n, "blip")).and_then(|b| attr(b, "embed"))?;
    // (its own size; in a group that is in the group's measure, which is mostly the page's)
    let ext = pic.descendants().find(|n| is(*n, "ext") && attr(*n, "cx").is_some())?;
    // (914400 of its units are an inch)
    let px = |name: &str| attr(ext, name).and_then(|v| v.parse::<u64>().ok()).map_or(0, |v| (v / 9525).min(4000) as u32);
    let size = (px("cx"), px("cy"));
    let cropped = pic.descendants().find(|n| is(*n, "srcRect"));
    // (less than nothing is room around the picture)
    let crop = ["l", "t", "r", "b"].map(|side| cropped.and_then(|c| attr(c, side)).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0).clamp(0, 100_000) as u32);
    (size.0 > 1 && size.1 > 1 && crop[0] + crop[2] < 100_000 && crop[1] + crop[3] < 100_000).then_some(Picture { rel, size, crop })
}

/// The text boxes and pictures in a drawing. Word writes a box twice, as a drawing and for older versions: only the first is read.
fn boxes<'a, 'i>(n: Node<'a, 'i>, out: &mut Text<'a, 'i>) {
    if is(n, "AlternateContent") {
        if let Some(c) = child(n, "Choice").or_else(|| child(n, "Fallback")) {
            boxes(c, out);
        }
    } else if is(n, "txbxContent") {
        out.boxes.push(n);
    } else if is(n, "pic") {
        out.pictures.extend(picture(n).map(|p| (out.plain.len(), p)));
    } else {
        n.children().for_each(|c| boxes(c, out));
    }
}

pub(super) fn docx(path: &Path) -> Result<String> {
    let mut zip = open_zip(path)?;
    let xml = zip_text(&mut zip, "word/document.xml").context(crate::tr::tr("Belgede metin bulunamadı"))?;
    let doc = roxmltree::Document::parse(&xml).context(crate::tr::tr("Belge okunamadı"))?;
    let Some(body) = doc.descendants().find(|n| is(*n, "body")) else { bail!(crate::tr::tr("Belgede metin bulunamadı")) };
    let (styles, numbering) = (zip_text(&mut zip, "word/styles.xml"), zip_text(&mut zip, "word/numbering.xml"));
    let rels = zip_text(&mut zip, "word/_rels/document.xml.rels");
    let mut out = String::new();
    Word::new(styles.as_deref(), numbering.as_deref(), rels.as_deref()).blocks(body, &mut out);
    Ok(end(out))
}

#[cfg(test)]
mod tests {
    use super::super::tests::{tmp, zip_of};
    use super::super::{Doc, Kind, read};

    /// The Markdown of a document with this body, and with these styles and list definitions when they are not empty.
    fn md(name: &str, body: &str, styles: &str, numbering: &str) -> String {
        let p = tmp(name);
        let doc = format!(r#"<w:document xmlns:w="w" xmlns:mc="mc" xmlns:wps="wps" xmlns:v="v"><w:body>{body}</w:body></w:document>"#);
        let styles = format!(r#"<w:styles xmlns:w="w">{styles}</w:styles>"#);
        let numbering = format!(r#"<w:numbering xmlns:w="w">{numbering}</w:numbering>"#);
        zip_of(&p, &[("word/document.xml", &doc), ("word/styles.xml", &styles), ("word/numbering.xml", &numbering)]);
        let Doc::Markdown(md) = read(&p, Kind::Docx, &|s| s.to_string()).unwrap() else { panic!() };
        md
    }

    fn para(props: &str, text: &str) -> String {
        format!(r#"<w:p><w:pPr>{props}</w:pPr><w:r><w:t xml:space="preserve">{text}</w:t></w:r></w:p>"#)
    }

    /// Word writes a style's id in its own language (a Dutch one `Kop1`), its name always in English.
    #[test]
    fn headings_are_known_in_words_own_language() {
        let styles = r#"<w:style w:type="paragraph" w:styleId="Kop1"><w:name w:val="heading 1"/></w:style>
<w:style w:type="paragraph" w:styleId="Kop8"><w:name w:val="heading 8"/></w:style>
<w:style w:type="paragraph" w:styleId="Titel"><w:name w:val="Title"/></w:style>
<w:style w:type="paragraph" w:styleId="Own"><w:name w:val="Own heading"/><w:basedOn w:val="Kop1"/></w:style>
<w:style w:type="paragraph" w:styleId="Part"><w:name w:val="Part"/><w:pPr><w:outlineLvl w:val="2"/></w:pPr></w:style>
<w:style w:type="paragraph" w:styleId="Loop"><w:name w:val="Loop"/><w:basedOn w:val="Loop"/></w:style>"#;
        let style = |id: &str| para(&format!(r#"<w:pStyle w:val="{id}"/>"#), id);
        let body: String = ["Titel", "Kop1", "Kop8", "Own", "Part", "Loop"].iter().map(|s| style(s)).collect();
        assert_eq!(md("headings.docx", &body, styles, ""), "# Titel\n\n# Kop1\n\n###### Kop8\n\n# Own\n\n### Part\n\nLoop\n\n");
    }

    const LISTS: &str = r#"<w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/></w:lvl>
<w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="lowerLetter"/><w:lvlText w:val="%2)"/></w:lvl>
<w:lvl w:ilvl="2"><w:start w:val="4"/><w:numFmt w:val="upperRoman"/><w:lvlText w:val="%1.%3"/></w:lvl></w:abstractNum>
<w:abstractNum w:abstractNumId="1"><w:lvl w:ilvl="0"><w:numFmt w:val="bullet"/><w:lvlText w:val="x"/></w:lvl><w:lvl w:ilvl="1"><w:numFmt w:val="bullet"/><w:lvlText w:val="o"/></w:lvl></w:abstractNum>
<w:abstractNum w:abstractNumId="2"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:pStyle w:val="Kop1"/><w:lvlText w:val="%1"/></w:lvl>
<w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:pStyle w:val="Kop2"/><w:lvlText w:val="%1.%2"/></w:lvl></w:abstractNum>
<w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num><w:num w:numId="2"><w:abstractNumId w:val="1"/></w:num><w:num w:numId="3"><w:abstractNumId w:val="2"/></w:num>
<w:num w:numId="4"><w:abstractNumId w:val="0"/><w:lvlOverride w:ilvl="0"><w:startOverride w:val="1"/></w:lvlOverride></w:num>"#;

    fn item(num: usize, level: usize, text: &str) -> String {
        para(&format!(r#"<w:numPr><w:ilvl w:val="{level}"/><w:numId w:val="{num}"/></w:numPr>"#), text)
    }

    #[test]
    fn a_lists_items_have_their_numbers_and_levels() {
        let body = [item(1, 0, "one"), item(1, 1, "a"), item(1, 1, "b"), item(1, 2, "deep"), para("", "between"), item(1, 0, "two"), item(1, 1, "a again"), item(4, 0, "anew"), item(4, 0, "next"), item(2, 0, "point"), item(2, 1, "deeper"), item(0, 0, "no list")].concat();
        assert_eq!(
            md("lists.docx", &body, "", LISTS),
            "- <!-- 1. --> one\n\n   - <!-- a) --> a\n\n   - <!-- b) --> b\n\n      - <!-- 1.IV --> deep\n\nbetween\n\n- <!-- 2. --> two\n\n   - <!-- a) --> a again\n\n- <!-- 1. --> anew\n\n- <!-- 2. --> next\n\n- point\n\n   - deeper\n\nno list\n\n"
        );
    }

    #[test]
    fn numbered_headings_keep_their_numbers() {
        let styles = r#"<w:style w:styleId="Kop1"><w:name w:val="heading 1"/><w:pPr><w:numPr><w:numId w:val="3"/></w:numPr></w:pPr></w:style>
<w:style w:styleId="Kop2"><w:name w:val="heading 2"/><w:basedOn w:val="Kop1"/><w:pPr><w:numPr><w:ilvl w:val="1"/><w:numId w:val="3"/></w:numPr></w:pPr></w:style>"#;
        let body = [para(r#"<w:pStyle w:val="Kop1"/>"#, "Aim"), para(r#"<w:pStyle w:val="Kop2"/>"#, "Why"), para(r#"<w:pStyle w:val="Kop2"/>"#, "How"), para(r#"<w:pStyle w:val="Kop1"/>"#, "Plan")].concat();
        assert_eq!(md("numbered.docx", &body, styles, LISTS), "# 1 Aim\n\n## 1.1 Why\n\n## 1.2 How\n\n# 2 Plan\n\n");
    }

    /// Word cuts a word into runs where its formatting or its spelling was touched; a merged cell counts for the columns it covers.
    #[test]
    fn a_tables_words_stay_whole_and_its_columns_in_place() {
        let cell = |props: &str, inner: &str| format!("<w:tc><w:tcPr>{props}</w:tcPr>{inner}</w:tc>");
        let split = r#"<w:p><w:r><w:rPr><w:b/></w:rPr><w:t>Bicy</w:t></w:r><w:r><w:t>cles</w:t></w:r></w:p>"#;
        let p = |t: &str| para("", t);
        let body = format!(
            "<w:tbl><w:tr>{}{}{}</w:tr><w:sdt><w:sdtContent><w:tr>{}{}</w:tr></w:sdtContent></w:sdt><w:tr>{}{}{}</w:tr><w:tr><w:trPr><w:del/></w:trPr>{}</w:tr></w:tbl>",
            cell("", split), cell("", &p("B")), cell("", &(p("C") + &p("D"))),
            cell(r#"<w:gridSpan w:val="2"/>"#, &p("Total")), cell(r#"<w:vMerge w:val="restart"/>"#, &p("350")),
            cell("", &item(1, 0, "x")), cell("", &p("y")), cell("<w:vMerge/>", &p("gone")),
            cell("", &p("deleted row")),
        );
        assert_eq!(md("table.docx", &body, "", LISTS), "| Bicycles | B | C D |\n| --- | --- | --- |\n| Total |  | 350 |\n| 1. x | y |  |\n\n");
    }

    /// A text box is in the file twice (for a new and for an old Word), moved text at its old and its new place.
    #[test]
    fn text_is_read_once_and_hidden_text_not_at_all() {
        let bx = r#"<w:txbxContent><w:p><w:r><w:t>in the box</w:t></w:r></w:p></w:txbxContent>"#;
        let body = format!(
            r#"<w:p><w:r><mc:AlternateContent><mc:Choice><w:drawing><wps:txbx>{bx}</wps:txbx></w:drawing></mc:Choice><mc:Fallback><w:pict><v:textbox>{bx}</v:textbox></w:pict></mc:Fallback></mc:AlternateContent></w:r><w:r><w:t>beside</w:t></w:r></w:p>
<w:p><w:moveFrom><w:r><w:t>old</w:t></w:r></w:moveFrom><w:ins><w:r><w:t>new</w:t></w:r></w:ins><w:r><w:rPr><w:vanish/></w:rPr><w:t>hidden</w:t></w:r><w:r><w:noBreakHyphen/></w:r><w:r><w:rPr><w:strike/></w:rPr><w:t>gone</w:t></w:r></w:p>
<w:p><w:r><w:rPr><w:b/></w:rPr><w:t>Street 1</w:t><w:br/><w:t>Town</w:t></w:r></w:p>"#
        );
        assert_eq!(md("box.docx", &body, "", ""), "beside\n\nin the box\n\nnew\u{2011}~~gone~~\n\n**Street 1**  \n**Town**\n\n");
    }

    /// A picture is told by where it is in the file, as large as it stands on the page and with what is cropped off it; it is read
    /// from there. One that is only linked to is not asked for: a preview must not go to the internet for a file.
    #[test]
    fn pictures_are_told_in_their_place() {
        let pic = |id: &str, w: u32, crop: &str| {
            format!(
                r#"<w:drawing><wp:inline><wp:extent cx="{0}" cy="952500"/><a:graphic><pic:pic><pic:blipFill><a:blip r:embed="{id}"/>{crop}</pic:blipFill><pic:spPr><a:xfrm><a:ext cx="{0}" cy="952500"/></a:xfrm></pic:spPr></pic:pic></a:graphic></wp:inline></w:drawing>"#,
                w * 9525
            )
        };
        let linked = r#"<w:drawing><wp:inline><wp:extent cx="952500" cy="952500"/><pic:pic><a:blip r:link="r3"/></pic:pic><pic:pic><a:blip r:embed="r3"/></pic:pic></wp:inline></w:drawing>"#;
        let doc = format!(
            r#"<w:document xmlns:w="w" xmlns:a="a" xmlns:pic="p" xmlns:r="r" xmlns:wp="wp"><w:body>
<w:p><w:r>{}</w:r><w:r><w:t>caption</w:t></w:r><w:r>{}</w:r></w:p>
<w:tbl><w:tr><w:tc><w:p><w:r>{}</w:r><w:r><w:t>cell</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p><w:r>{linked}</w:r></w:p></w:body></w:document>"#,
            pic("r1", 200, ""),
            pic("r2", 50, r#"<a:srcRect l="25000" b="-5000" r="37800"/>"#),
            pic("r1", 20, ""),
        );
        let rels = r#"<Relationships xmlns="x"><Relationship Id="r1" Target="media/image1.png"/><Relationship Id="r2" Target="/word/media/a photo.jpg"/><Relationship Id="r3" Target="http://example.com/x.png" TargetMode="External"/></Relationships>"#;
        let p = tmp("pictures.docx");
        zip_of(&p, &[("word/document.xml", &doc), ("word/_rels/document.xml.rels", rels), ("word/media/image1.png", "PNG!")]);
        let Doc::Markdown(md) = read(&p, Kind::Docx, &|s| s.to_string()).unwrap() else { panic!() };
        assert_eq!(
            md,
            "<!-- picture 200 100 0 0 0 0 word/media/image1.png -->\n\ncaption\n\n<!-- picture 50 100 25000 0 37800 0 word/media/a photo.jpg -->\n\n| cell |\n| --- |\n\n<!-- picture 20 100 0 0 0 0 word/media/image1.png -->\n\n"
        );
        assert_eq!(super::super::part(&p, "word/media/image1.png").as_deref(), Some(&b"PNG!"[..]));
        assert_eq!(super::super::part(&p, "word/media/gone.png"), None);
    }
}
