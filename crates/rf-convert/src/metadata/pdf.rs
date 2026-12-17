//! PDF: the document info dictionary (Title, Author, Creator, Producer, dates...) that a trailer points at, and the XMP metadata
//! streams (the catalog's, and those of pages and pictures).
//!
//! Cleaning happens IN PLACE, without moving a byte: an info dictionary becomes `<<>>` and spaces, a metadata stream's data an
//! empty XMP packet and spaces (its filter is blanked too, so the spaces are read as they are). Every object stays where the
//! cross-reference table says it is, so the file needs no rewriting and nothing else in it can break. Every revision's info is
//! cleaned, not only the newest (an incrementally saved PDF keeps the older ones). An info dictionary inside a compressed object
//! stream is blanked in the decompressed data, which is compressed again to exactly its old length (padded with a stored block of
//! spaces after the last object). An encrypted PDF is not cleaned.

use std::collections::HashMap;

use super::{Item, Note, Report, Section, clip, inflate, sensitive_name, xmp};

#[derive(Clone, Debug)]
enum Obj {
    Null,
    Bool(#[allow(dead_code)] bool),
    Int(i64),
    Real(f64),
    Str(Vec<u8>),
    Name(Vec<u8>),
    Arr(#[allow(dead_code)] Vec<Obj>),
    Dict(Dict),
    Ref(u32, #[allow(dead_code)] u16),
}

#[derive(Clone, Debug, Default)]
struct Dict {
    entries: Vec<Entry>,
}

#[derive(Clone, Debug)]
struct Entry {
    key: Vec<u8>,
    val: Obj,
    /// Where the key starts and the value ends (for blanking an entry).
    key_start: usize,
    val_end: usize,
}

impl Dict {
    fn get(&self, k: &[u8]) -> Option<&Obj> {
        self.entries.iter().find(|e| e.key == k).map(|e| &e.val)
    }
    fn name(&self, k: &[u8]) -> Option<&[u8]> {
        match self.get(k)? {
            Obj::Name(n) => Some(n),
            _ => None,
        }
    }
    fn int(&self, k: &[u8]) -> Option<i64> {
        match self.get(k)? {
            Obj::Int(i) => Some(*i),
            _ => None,
        }
    }
    fn reference(&self, k: &[u8]) -> Option<u32> {
        match self.get(k)? {
            Obj::Ref(n, _) => Some(*n),
            _ => None,
        }
    }
}

fn is_ws(b: u8) -> bool {
    matches!(b, 0 | 9 | 10 | 12 | 13 | 32)
}

fn is_delim(b: u8) -> bool {
    matches!(b, b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%')
}

struct Lexer<'a> {
    d: &'a [u8],
    pos: usize,
    depth: usize,
}

impl<'a> Lexer<'a> {
    fn new(d: &'a [u8], pos: usize) -> Self {
        Lexer { d, pos, depth: 0 }
    }

    fn peek(&self) -> Option<u8> {
        self.d.get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        loop {
            while self.peek().is_some_and(is_ws) {
                self.pos += 1;
            }
            if self.peek() == Some(b'%') {
                while self.peek().is_some_and(|b| b != b'\n' && b != b'\r') {
                    self.pos += 1;
                }
            } else {
                break;
            }
        }
    }

    fn keyword(&mut self, kw: &[u8]) -> bool {
        let end = self.pos + kw.len();
        if self.d.get(self.pos..end) == Some(kw) && self.d.get(end).is_none_or(|&b| is_ws(b) || is_delim(b)) {
            self.pos = end;
            true
        } else {
            false
        }
    }

    fn parse(&mut self) -> Option<Obj> {
        self.skip_ws();
        if self.depth > 64 {
            return None;
        }
        let c = self.peek()?;
        match c {
            b'<' if self.d.get(self.pos + 1) == Some(&b'<') => {
                self.depth += 1;
                let d = self.dict();
                self.depth -= 1;
                d.map(Obj::Dict)
            }
            b'<' => self.hex(),
            b'(' => self.literal(),
            b'[' => {
                self.pos += 1;
                self.depth += 1;
                let mut v = Vec::new();
                loop {
                    self.skip_ws();
                    match self.peek()? {
                        b']' => {
                            self.pos += 1;
                            break;
                        }
                        _ => v.push(self.parse()?),
                    }
                    if v.len() > 100_000 {
                        return None;
                    }
                }
                self.depth -= 1;
                Some(Obj::Arr(v))
            }
            b'/' => {
                self.pos += 1;
                let start = self.pos;
                while self.peek().is_some_and(|b| !is_ws(b) && !is_delim(b)) {
                    self.pos += 1;
                }
                Some(Obj::Name(decode_name(&self.d[start..self.pos])))
            }
            b'+' | b'-' | b'.' | b'0'..=b'9' => self.number(),
            b't' if self.keyword(b"true") => Some(Obj::Bool(true)),
            b'f' if self.keyword(b"false") => Some(Obj::Bool(false)),
            b'n' if self.keyword(b"null") => Some(Obj::Null),
            _ => None,
        }
    }

    fn dict(&mut self) -> Option<Dict> {
        self.pos += 2;
        let mut entries = Vec::new();
        loop {
            self.skip_ws();
            if self.d.get(self.pos..self.pos + 2) == Some(b">>") {
                self.pos += 2;
                break;
            }
            let key_start = self.pos;
            let Obj::Name(key) = self.parse()? else { return None };
            let val = self.parse()?;
            entries.push(Entry { key, val, key_start, val_end: self.pos });
            if entries.len() > 10_000 {
                return None;
            }
        }
        Some(Dict { entries })
    }

    fn uint(&mut self) -> Option<u64> {
        let start = self.pos;
        while self.peek().is_some_and(|b| b.is_ascii_digit()) {
            self.pos += 1;
        }
        if self.pos == start || self.pos - start > 18 {
            return None;
        }
        std::str::from_utf8(&self.d[start..self.pos]).ok()?.parse().ok()
    }

    fn number(&mut self) -> Option<Obj> {
        let start = self.pos;
        if matches!(self.peek(), Some(b'+' | b'-')) {
            self.pos += 1;
        }
        while self.peek().is_some_and(|b| b.is_ascii_digit() || b == b'.') {
            self.pos += 1;
        }
        let text = std::str::from_utf8(&self.d[start..self.pos]).ok()?;
        if text.contains('.') {
            return text.parse().ok().map(Obj::Real).or(Some(Obj::Real(0.)));
        }
        let n: i64 = text.parse().ok()?;
        // "12 0 R": a reference
        let save = self.pos;
        if n >= 0 {
            self.skip_ws();
            if let Some(g) = self.uint() {
                self.skip_ws();
                if self.peek() == Some(b'R') && self.d.get(self.pos + 1).is_none_or(|&b| is_ws(b) || is_delim(b)) {
                    self.pos += 1;
                    return Some(Obj::Ref(n as u32, g as u16));
                }
            }
        }
        self.pos = save;
        Some(Obj::Int(n))
    }

    fn hex(&mut self) -> Option<Obj> {
        self.pos += 1;
        let mut digits = Vec::new();
        loop {
            let b = self.peek()?;
            self.pos += 1;
            match b {
                b'>' => break,
                b if b.is_ascii_hexdigit() => digits.push((b as char).to_digit(16)? as u8),
                b if is_ws(b) => {}
                _ => return None,
            }
        }
        if digits.len() % 2 == 1 {
            digits.push(0);
        }
        Some(Obj::Str(digits.chunks(2).map(|c| c[0] << 4 | c[1]).collect()))
    }

    fn literal(&mut self) -> Option<Obj> {
        self.pos += 1;
        let mut out = Vec::new();
        let mut depth = 1;
        loop {
            let b = self.peek()?;
            self.pos += 1;
            match b {
                b'\\' => {
                    let n = self.peek()?;
                    self.pos += 1;
                    match n {
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'0'..=b'7' => {
                            let mut v = (n - b'0') as u32;
                            for _ in 0..2 {
                                match self.peek() {
                                    Some(d @ b'0'..=b'7') => {
                                        v = v * 8 + (d - b'0') as u32;
                                        self.pos += 1;
                                    }
                                    _ => break,
                                }
                            }
                            out.push(v as u8);
                        }
                        b'\r' => {
                            if self.peek() == Some(b'\n') {
                                self.pos += 1;
                            }
                        }
                        b'\n' => {}
                        other => out.push(other),
                    }
                }
                b'(' => {
                    depth += 1;
                    out.push(b);
                }
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                    out.push(b);
                }
                _ => out.push(b),
            }
        }
        Some(Obj::Str(out))
    }
}

fn decode_name(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'#' && raw.get(i + 1..i + 3).is_some_and(|h| h.iter().all(u8::is_ascii_hexdigit)) {
            let h = std::str::from_utf8(&raw[i + 1..i + 3]).ok().and_then(|s| u8::from_str_radix(s, 16).ok()).unwrap_or(b'#');
            out.push(h);
            i += 3;
        } else {
            out.push(raw[i]);
            i += 1;
        }
    }
    out
}

/// One `N G obj ... endobj` found in the file.
struct Indirect {
    num: u32,
    generation: u16,
    /// Where its number starts.
    start: usize,
    val: Obj,
    /// Its value's bytes.
    val_start: usize,
    val_end: usize,
    /// A stream's data.
    stream: Option<(usize, usize)>,
}

impl Indirect {
    fn dict(&self) -> Option<&Dict> {
        match &self.val {
            Obj::Dict(d) => Some(d),
            _ => None,
        }
    }
}

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    let h = hay.get(from..)?;
    if h.len() < needle.len() {
        return None;
    }
    let first = needle[0];
    let mut i = 0;
    while i + needle.len() <= h.len() {
        let p = h[i..].iter().position(|&b| b == first)?;
        i += p;
        if h.get(i..i + needle.len()) == Some(needle) {
            return Some(from + i);
        }
        i += 1;
    }
    None
}

/// The next `N G obj` at or after `from`: (where N starts, N, G, just after "obj").
fn find_obj(d: &[u8], mut from: usize) -> Option<(usize, u32, u16, usize)> {
    loop {
        let i = find(d, b"obj", from)?;
        from = i + 3;
        if d.get(i + 3).is_some_and(|&b| !is_ws(b) && !is_delim(b)) {
            continue;
        }
        // backwards: whitespace, the generation, whitespace, the number
        let mut j = i;
        let ws_end = j;
        while j > 0 && is_ws(d[j - 1]) {
            j -= 1;
        }
        if j == ws_end {
            continue;
        }
        let g_end = j;
        while j > 0 && d[j - 1].is_ascii_digit() {
            j -= 1;
        }
        if j == g_end || g_end - j > 5 {
            continue;
        }
        let generation: u16 = match std::str::from_utf8(&d[j..g_end]).ok().and_then(|s| s.parse().ok()) {
            Some(g) => g,
            None => continue,
        };
        let ws2 = j;
        while j > 0 && is_ws(d[j - 1]) {
            j -= 1;
        }
        if j == ws2 {
            continue;
        }
        let n_end = j;
        while j > 0 && d[j - 1].is_ascii_digit() {
            j -= 1;
        }
        if j == n_end || n_end - j > 10 || (j > 0 && !is_ws(d[j - 1]) && !is_delim(d[j - 1])) {
            continue;
        }
        let Some(num) = std::str::from_utf8(&d[j..n_end]).ok().and_then(|s| s.parse().ok()) else { continue };
        return Some((j, num, generation, i + 3));
    }
}

struct Pdf<'a> {
    d: &'a [u8],
    objs: Vec<Indirect>,
    /// The newest of each object number: index into `objs`.
    by_num: HashMap<u32, usize>,
    /// Classic `trailer` dictionaries and cross-reference streams' dictionaries, in file order.
    trailers: Vec<Dict>,
}

impl<'a> Pdf<'a> {
    fn scan(d: &'a [u8]) -> Pdf<'a> {
        let mut objs = Vec::new();
        let mut trailers = Vec::new();
        let mut p = 0;
        // (the next "trailer" is looked for again only once the walk is past it: a file without one would be searched to its end
        // for every object)
        let mut next_trailer = find(d, b"trailer", 0);
        loop {
            let next_obj = find_obj(d, p);
            if next_trailer.is_some_and(|t| t < p) {
                next_trailer = find(d, b"trailer", p);
            }
            match (next_obj, next_trailer) {
                (None, None) => break,
                (_, Some(t)) if next_obj.is_none_or(|o| t < o.0) => {
                    let mut lx = Lexer::new(d, t + 7);
                    if let Some(Obj::Dict(dict)) = lx.parse() {
                        trailers.push(dict);
                        p = lx.pos;
                    } else {
                        p = t + 7;
                    }
                }
                (Some((start, num, generation, after)), _) => {
                    let mut lx = Lexer::new(d, after);
                    lx.skip_ws();
                    let val_start = lx.pos;
                    let Some(val) = lx.parse() else {
                        p = after;
                        continue;
                    };
                    let val_end = lx.pos;
                    lx.skip_ws();
                    let mut stream = None;
                    p = lx.pos;
                    if d.get(lx.pos..lx.pos + 6) == Some(b"stream") {
                        let mut s = lx.pos + 6;
                        if d.get(s) == Some(&b'\r') {
                            s += 1;
                        }
                        if d.get(s) == Some(&b'\n') {
                            s += 1;
                        }
                        let declared = match &val {
                            Obj::Dict(dict) => dict.int(b"Length").filter(|&l| l >= 0).map(|l| l as usize),
                            _ => None,
                        };
                        // the declared length, when "endstream" follows it; otherwise up to the next "endstream"
                        let fits = |l: usize| {
                            let mut k = s.checked_add(l)?;
                            while d.get(k).is_some_and(|&b| is_ws(b)) {
                                k += 1;
                            }
                            (d.get(k..k + 9) == Some(b"endstream")).then_some(s + l)
                        };
                        let end = declared.and_then(fits).or_else(|| {
                            let e = find(d, b"endstream", s)?;
                            let mut e2 = e;
                            if e2 > s && d[e2 - 1] == b'\n' {
                                e2 -= 1;
                            }
                            if e2 > s && d[e2 - 1] == b'\r' {
                                e2 -= 1;
                            }
                            Some(e2)
                        });
                        if let Some(e) = end {
                            stream = Some((s, e));
                            p = find(d, b"endstream", e).map_or(e, |k| k + 9);
                        }
                    }
                    if let Obj::Dict(dict) = &val {
                        if dict.name(b"Type") == Some(b"XRef") {
                            trailers.push(dict.clone());
                        }
                    }
                    objs.push(Indirect { num, generation, start, val, val_start, val_end, stream });
                }
                _ => break,
            }
        }
        let mut by_num = HashMap::new();
        for (i, o) in objs.iter().enumerate() {
            by_num.insert(o.num, i);
        }
        Pdf { d, objs, by_num, trailers }
    }

    fn get(&self, num: u32) -> Option<&Indirect> {
        self.by_num.get(&num).map(|&i| &self.objs[i])
    }

    fn encrypted(&self) -> bool {
        self.trailers.iter().any(|t| t.get(b"Encrypt").is_some())
    }

    /// Every info dictionary's object number, oldest first (deduplicated, the newest last).
    fn info_refs(&self) -> Vec<u32> {
        let mut out: Vec<u32> = Vec::new();
        for t in &self.trailers {
            if let Some(n) = t.reference(b"Info") {
                out.retain(|&x| x != n);
                out.push(n);
            }
        }
        out
    }

    /// The decoded data of a stream: as it is, or inflated (FlateDecode without a predictor); `None` for other filters.
    fn stream_data(&self, o: &Indirect, max: usize) -> Option<Vec<u8>> {
        let (s, e) = o.stream?;
        let raw = &self.d[s..e];
        let dict = o.dict()?;
        match dict.get(b"Filter") {
            None => Some(raw.to_vec()),
            Some(Obj::Name(n)) if n == b"FlateDecode" && dict.get(b"DecodeParms").is_none() => inflate(raw, max),
            Some(Obj::Arr(a)) if a.len() == 1 && matches!(&a[0], Obj::Name(n) if n == b"FlateDecode") && dict.get(b"DecodeParms").is_none() => inflate(raw, max),
            _ => None,
        }
    }

    /// An object that is inside an object stream: (the object stream, the decoded data, where the object's value starts in it).
    fn in_objstm(&self, num: u32) -> Option<(&Indirect, Vec<u8>, usize)> {
        for o in &self.objs {
            let Some(dict) = o.dict() else { continue };
            if dict.name(b"Type") != Some(b"ObjStm") {
                continue;
            }
            let (Some(n), Some(first)) = (dict.int(b"N"), dict.int(b"First")) else { continue };
            let Some(data) = self.stream_data(o, 64 << 20) else { continue };
            let mut lx = Lexer::new(&data, 0);
            for _ in 0..n.clamp(0, 100_000) {
                lx.skip_ws();
                let (Some(on), Some(off)) = ({ lx.skip_ws(); lx.uint() }, { lx.skip_ws(); lx.uint() }) else { break };
                if on as u32 == num {
                    let at = first as usize + off as usize;
                    return Some((o, data, at));
                }
            }
        }
        None
    }

    /// An info dictionary by its object number, wherever it is.
    fn info_dict(&self, num: u32) -> Option<Dict> {
        if let Some(o) = self.get(num) {
            return o.dict().cloned();
        }
        let (_, data, at) = self.in_objstm(num)?;
        match Lexer::new(&data, at).parse()? {
            Obj::Dict(d) => Some(d),
            _ => None,
        }
    }

    /// A value as text, following one reference.
    fn text_of(&self, v: &Obj) -> Option<String> {
        match v {
            Obj::Str(s) => Some(pdf_text(s)),
            Obj::Name(n) => Some(String::from_utf8_lossy(n).into_owned()),
            Obj::Int(i) => Some(i.to_string()),
            Obj::Real(r) => Some(r.to_string()),
            Obj::Bool(b) => Some(b.to_string()),
            Obj::Ref(n, _) => match &self.get(*n)?.val {
                Obj::Ref(..) => None,
                other => self.text_of(other),
            },
            _ => None,
        }
    }

    /// The XMP metadata streams: the catalog's first, then the others.
    fn metadata_streams(&self) -> Vec<&Indirect> {
        let catalog_meta = self.trailers.iter().rev().find_map(|t| t.reference(b"Root")).and_then(|r| self.get(r)).and_then(|c| c.dict()).and_then(|c| c.reference(b"Metadata"));
        let mut v: Vec<&Indirect> = self
            .by_num
            .values()
            .map(|&i| &self.objs[i])
            .filter(|o| o.stream.is_some() && o.dict().is_some_and(|d| d.name(b"Type") == Some(b"Metadata")))
            .collect();
        v.sort_by_key(|o| (Some(o.num) != catalog_meta, o.start));
        v
    }
}

/// A PDF text string: UTF-16 with its byte-order mark, UTF-8 with its mark, or PDFDocEncoding (read as Latin-1).
fn pdf_text(b: &[u8]) -> String {
    let s = if let Some(rest) = b.strip_prefix(&[0xFE, 0xFF]) {
        String::from_utf16_lossy(&rest.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>())
    } else if let Some(rest) = b.strip_prefix(&[0xFF, 0xFE]) {
        String::from_utf16_lossy(&rest.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>())
    } else if let Some(rest) = b.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        String::from_utf8_lossy(rest).into_owned()
    } else {
        b.iter().map(|&c| c as char).collect()
    };
    s.trim_end_matches('\0').to_string()
}

/// "D:20241205143000+01'00'" as "2024-12-05 14:30:00 +01:00".
fn pdf_date(s: &str) -> String {
    let t = s.strip_prefix("D:").unwrap_or(s);
    let digits: String = t.chars().take_while(char::is_ascii_digit).collect();
    if digits.len() < 4 {
        return s.to_string();
    }
    let part = |a: usize, b: usize| digits.get(a..b).unwrap_or("");
    let mut out = part(0, 4).to_string();
    if !part(4, 6).is_empty() {
        out += &format!("-{}", part(4, 6));
    }
    if !part(6, 8).is_empty() {
        out += &format!("-{}", part(6, 8));
    }
    if !part(8, 10).is_empty() {
        out += &format!(" {}:{}", part(8, 10), if part(10, 12).is_empty() { "00" } else { part(10, 12) });
        if !part(12, 14).is_empty() {
            out += &format!(":{}", part(12, 14));
        }
    }
    let zone = &t[digits.len()..];
    if let Some(sign) = zone.chars().next().filter(|c| matches!(c, '+' | '-')) {
        let z: String = zone[1..].chars().filter(char::is_ascii_digit).collect();
        if z.len() >= 2 {
            out += &format!(" {sign}{}:{}", &z[..2], z.get(2..4).unwrap_or("00"));
        }
    } else if zone.starts_with('Z') {
        out += " UTC";
    }
    out
}

fn info_items(pdf: &Pdf, dict: &Dict) -> Vec<Item> {
    let mut out = Vec::new();
    for e in &dict.entries {
        let key = String::from_utf8_lossy(&e.key).into_owned();
        let Some(v) = pdf.text_of(&e.val) else { continue };
        let v = if matches!(key.as_str(), "CreationDate" | "ModDate") { pdf_date(&v) } else { clip(&v, 500) };
        if v.trim().is_empty() {
            continue;
        }
        // (a PDF's Creator is the program that made the document, not its author)
        let sensitive = sensitive_name(&key) && key != "Creator";
        out.push(Item::new(key, v, sensitive));
    }
    out
}

pub(super) fn report(d: &[u8], report: &mut Report) -> anyhow::Result<()> {
    let pdf = Pdf::scan(d);
    anyhow::ensure!(!pdf.objs.is_empty(), "no PDF objects found");
    if pdf.encrypted() {
        report.notes.push(Note::Encrypted);
        return Ok(());
    }
    let refs = pdf.info_refs();
    if let Some(&newest) = refs.last() {
        if let Some(dict) = pdf.info_dict(newest) {
            report.extend(Section::Document, info_items(&pdf, &dict));
        }
        let older = refs[..refs.len() - 1].iter().filter_map(|&n| pdf.info_dict(n)).any(|d| !info_items(&pdf, &d).is_empty());
        if older {
            report.notes.push(Note::OlderRevisions);
        }
    }
    let mut more = 0;
    for (i, o) in pdf.metadata_streams().into_iter().enumerate() {
        let items = match pdf.stream_data(o, 16 << 20) {
            Some(data) => xmp::items(&data),
            // a filter this reader does not undo: there is a packet, unread
            None => vec![Item::new("XMP", "(compressed)".to_string(), false)],
        };
        if items.is_empty() {
            continue;
        }
        if i == 0 {
            report.extend(Section::Xmp, items);
        } else {
            more += 1;
        }
    }
    if more > 0 {
        report.notes.push(Note::MoreXmp(more));
        // (they are cleaned too: say so as an item, so that a file with only those counts as having something to clean)
        report.push(Section::Xmp, Item::new("XMP", format!("+{more}"), false));
    }
    Ok(())
}

/// Overwrites `out[start..end]` with `fill`, then spaces.
fn blank(out: &mut [u8], start: usize, end: usize, fill: &[u8]) {
    let fill = if fill.len() <= end - start { fill } else { &[] };
    out[start..start + fill.len()].copy_from_slice(fill);
    out[start + fill.len()..end].fill(b' ');
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in data.chunks(5552) {
        for &x in chunk {
            a += x as u32;
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    (b << 16) | a
}

/// `data` compressed (zlib) into exactly `target` bytes: deflated and flushed to a byte boundary, then stored blocks of spaces to
/// fill the rest, which decompress as spaces after the data. `None` when the data does not fit.
fn deflate_exact(data: &[u8], target: usize) -> Option<Vec<u8>> {
    use flate2::{Compress, Compression, FlushCompress};
    let mut c = Compress::new(Compression::best(), true);
    let mut out = Vec::with_capacity(data.len() / 2 + 4096);
    loop {
        let done = c.total_in() as usize;
        c.compress_vec(&data[done..], &mut out, FlushCompress::Sync).ok()?;
        if c.total_in() as usize >= data.len() && out.len() < out.capacity() {
            break;
        }
        out.reserve(out.capacity().max(4096));
    }
    // what is left for stored blocks (5 bytes of header each) and the checksum (4)
    let mut left = target.checked_sub(out.len() + 4)?;
    if left < 5 {
        return None;
    }
    let mut pad = 0usize;
    while left - 5 > 0xFFFF {
        let k = 0xFFFF.min(left - 10);
        out.push(0x00);
        out.extend_from_slice(&(k as u16).to_le_bytes());
        out.extend_from_slice(&(!(k as u16)).to_le_bytes());
        out.extend(std::iter::repeat_n(b' ', k));
        pad += k;
        left -= 5 + k;
    }
    let k = left - 5;
    out.push(0x01);
    out.extend_from_slice(&(k as u16).to_le_bytes());
    out.extend_from_slice(&(!(k as u16)).to_le_bytes());
    out.extend(std::iter::repeat_n(b' ', k));
    pad += k;
    let mut whole = data.to_vec();
    whole.extend(std::iter::repeat_n(b' ', pad));
    out.extend_from_slice(&adler32(&whole).to_be_bytes());
    (out.len() == target).then_some(out)
}

pub(super) fn clean(d: &[u8]) -> anyhow::Result<Vec<u8>> {
    let pdf = Pdf::scan(d);
    anyhow::ensure!(!pdf.objs.is_empty(), "no PDF objects found");
    anyhow::ensure!(!pdf.encrypted(), "encrypted PDF");
    let mut out = d.to_vec();
    // the info dictionaries of every revision
    let mut packed: HashMap<usize, (usize, usize, Vec<u8>)> = HashMap::new();
    for num in pdf.info_refs() {
        if let Some(o) = pdf.get(num) {
            if let Obj::Dict(dict) = &o.val {
                if !dict.entries.is_empty() {
                    blank(&mut out, o.val_start, o.val_end, b"<<>>");
                }
            }
            continue;
        }
        let Some((st, data, at)) = pdf.in_objstm(num) else { continue };
        let (s, e) = st.stream.unwrap_or_default();
        // several info dictionaries in one object stream: blank each in the same decoded data
        let entry = packed.entry(st.start).or_insert((s, e, data));
        let mut lx = Lexer::new(&entry.2, at);
        lx.skip_ws();
        let vs = lx.pos;
        if let Some(Obj::Dict(dict)) = lx.parse() {
            if !dict.entries.is_empty() {
                let ve = lx.pos;
                blank(&mut entry.2, vs, ve, b"<<>>");
            }
        }
    }
    for (_, (s, e, data)) in packed {
        let z = deflate_exact(&data, e - s).ok_or_else(|| anyhow::anyhow!("the PDF's compressed document info cannot be cleaned in place"))?;
        // (checked: it decompresses to the cleaned data, padded with spaces)
        let back = inflate(&z, data.len() + (e - s) + 1024).unwrap_or_default();
        anyhow::ensure!(back.starts_with(&data) && back[data.len()..].iter().all(|&b| b == b' '), "recompressing the PDF's object stream failed");
        out[s..e].copy_from_slice(&z);
    }
    // the XMP streams: their filter blanked, their data an empty packet and spaces
    for o in pdf.metadata_streams() {
        let (Some((s, e)), Some(dict)) = (o.stream, o.dict()) else { continue };
        for entry in &dict.entries {
            if entry.key == b"Filter" || entry.key == b"DecodeParms" {
                blank(&mut out, entry.key_start, entry.val_end, b"");
            }
        }
        blank(&mut out, s, e, xmp::EMPTY_PACKET.as_bytes());
    }
    Ok(out)
}

/// Where each object starts: (number, generation, offset).
fn layout(d: &[u8]) -> Vec<(u32, u16, usize)> {
    Pdf::scan(d).objs.iter().map(|o| (o.num, o.generation, o.start)).collect()
}

/// A cleaned PDF has every object where it was, and its last `startxref` still leads to a cross-reference table or stream.
pub(super) fn verify(original: &[u8], cleaned: &[u8]) -> anyhow::Result<()> {
    anyhow::ensure!(original.len() == cleaned.len(), "the cleaned PDF has another length");
    anyhow::ensure!(layout(original) == layout(cleaned), "objects moved in the cleaned PDF");
    // (only when it did in the original: many PDFs have a startxref a few bytes off, which readers forgive)
    anyhow::ensure!(startxref_ok(cleaned) || !startxref_ok(original), "the cleaned PDF's startxref does not lead to its cross-reference data");
    Ok(())
}

fn startxref_ok(d: &[u8]) -> bool {
    let Some(at) = d.windows(9).rposition(|w| w == b"startxref") else { return false };
    let mut lx = Lexer::new(d, at + 9);
    lx.skip_ws();
    let Some(off) = lx.uint() else { return false };
    let off = off as usize;
    d.get(off..off + 4) == Some(b"xref") || find_obj(d, off).is_some_and(|(s, ..)| s == off)
}
