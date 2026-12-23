use std::ops::Range;
use std::sync::Arc;

/// Windows file attribute bits we care about (same values as FILE_ATTRIBUTE_*).
pub mod attrs {
    pub const READONLY: u32 = 0x1;
    pub const HIDDEN: u32 = 0x2;
    pub const SYSTEM: u32 = 0x4;
    pub const DIRECTORY: u32 = 0x10;
    pub const ARCHIVE: u32 = 0x20;
    pub const REPARSE_POINT: u32 = 0x400;
    pub const COMPRESSED: u32 = 0x800;
    pub const OFFLINE: u32 = 0x1000;
    pub const ENCRYPTED: u32 = 0x4000;
    pub const RECALL_ON_OPEN: u32 = 0x40000;
    pub const RECALL_ON_DATA_ACCESS: u32 = 0x400000;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EntryKind {
    Dir,
    File,
}

/// One item inside a directory listing. The parent path is stored once on the listing,
/// so an entry only carries its own name (keeps 100k-item folders compact).
#[derive(Debug, Clone)]
pub struct Entry {
    pub name: Arc<str>,
    /// Lower-case extension without the dot ("" for none / directories).
    pub ext: Arc<str>,
    pub kind: EntryKind,
    pub size: u64,
    /// Unix time in milliseconds (0 = unknown).
    pub modified_ms: i64,
    pub created_ms: i64,
    pub attrs: u32,
    /// The name Explorer shows for a folder with a localized name (desktop.ini
    /// `LocalizedResourceName`: Downloads → "İndirilenler"). The real name stays in `name`.
    pub label: Option<Arc<str>>,
    /// A symbolic link or a junction: the item stands for another place (issue 50: "it does not highlight them like regular Windows
    /// File Explorer, this misleads the user into thinking the folders/files are not in place"). The list marks it with Explorer's
    /// arrow. Other reparse points (cloud placeholders, deduplicated files) are not links. Set by the folder listing.
    pub link: bool,
    /// An item of a cloud sync folder, whether or not it is on this device: it carries a Cloud Files placeholder tag (some providers
    /// mark their folders only with the tag, without the "online only" attributes, issue 1719: Huawei Family Storage) or it stands
    /// inside a registered sync root (a folder on this device has no tag left, issue 4222). Set by the folder listing.
    pub cloud: bool,
}

impl Entry {
    pub fn new(name: &str, kind: EntryKind, size: u64, modified_ms: i64, created_ms: i64, attrs: u32) -> Self {
        let ext = match name.rfind('.') {
            Some(i) if kind == EntryKind::File && i > 0 && i + 1 < name.len() => shared_ext(&name[i + 1..]),
            _ => shared_ext(""),
        };
        Self { name: name.into(), ext, kind, size, modified_ms, created_ms, attrs, label: None, link: false, cloud: false }
    }

    /// The name to show (and sort and type-select by): the localized one when there is one.
    pub fn shown(&self) -> &str {
        self.label.as_deref().unwrap_or(&self.name)
    }

    pub fn is_dir(&self) -> bool {
        self.kind == EntryKind::Dir
    }
    pub fn is_hidden(&self) -> bool {
        self.attrs & attrs::HIDDEN != 0
    }
    pub fn is_system(&self) -> bool {
        self.attrs & attrs::SYSTEM != 0
    }
    pub fn is_symlink(&self) -> bool {
        self.attrs & attrs::REPARSE_POINT != 0
    }
    /// Cloud placeholder not present locally (OneDrive "online-only").
    pub fn is_cloud_placeholder(&self) -> bool {
        self.attrs & (attrs::OFFLINE | attrs::RECALL_ON_OPEN | attrs::RECALL_ON_DATA_ACCESS) != 0
    }
    /// Name without the extension (for rename selection).
    pub fn stem_len(&self) -> usize {
        // From the original name: `ext` is lower-cased and may differ in byte length
        // (e.g. "İ" → "i̇"), so never derive offsets from it.
        if self.ext.is_empty() {
            return self.name.len();
        }
        match self.name.rfind('.') {
            Some(i) if i > 0 => i,
            _ => self.name.len(),
        }
    }
}

/// Visibility filter applied on top of a listing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filter {
    pub show_hidden: bool,
    pub show_system: bool,
    /// Names starting with "." count as hidden (Settings: "show dot files" off).
    pub dot_hidden: bool,
    /// Case-insensitive substring on the name; empty = no filter.
    pub query: String,
    /// Open/Save dialog: files are shown only when they match these patterns ("*.txt;*.md");
    /// empty = all. Folders always show.
    pub patterns: String,
    /// Open/Save dialog picking a folder: files are hidden.
    pub folders_only: bool,
    /// The words of `query` also find a name that has them only roughly (see [`close_letters`]): the filter strip's button, off
    /// until it is pressed.
    pub close: bool,
}

impl Filter {
    pub fn accepts(&self, e: &Entry) -> bool {
        if !self.show_hidden && (e.is_hidden() || (self.dot_hidden && e.name.starts_with('.'))) {
            return false;
        }
        if !self.show_system && e.is_system() && e.is_hidden() {
            return false;
        }
        // (a shortcut is kept whatever the type filter: it may lead to a folder, and Windows' own dialog shows it; issue 1298)
        let shortcut = &*e.ext == "lnk";
        if !e.is_dir() && (self.folders_only || (!self.patterns.is_empty() && !shortcut && !matches_patterns(&self.patterns, &e.name))) {
            return false;
        }
        // the shown (localized) name or the real one: "İndir" and "Down" both find Downloads
        // (a query with * or ? is a pattern, as it is once Enter sends it to the subfolder search: "*.pdf" typed in the search box
        // emptied the list until Enter)
        // ("ext:pdf" words ask for the extension, the words beside them for the name: see `namefilter`)
        if !self.query.is_empty() {
            let kept = with_query(&self.query, |q| {
                let found = |name: &str| q.finds(name) || (self.close && q.finds_close(name));
                !(q.by_ext.as_ref().is_some_and(|f| !f.ext_ok(&e.name)) || (!found(&e.name) && !e.label.as_deref().is_some_and(found)))
            });
            if !kept {
                return false;
            }
        }
        true
    }

    /// How an entry the filter [`accepts`](Self::accepts) matches a query of plain words, for the folder list's groups while the
    /// filter is on: every word as typed ([`MatchLevel::Full`]), only some ([`MatchLevel::Partial`]), or none as typed but one at
    /// least roughly ([`MatchLevel::Close`], with [`close`](Self::close) on). `None` where there are no such levels: one word with
    /// `close` off (every name kept has it), a pattern, a regex.
    pub fn match_level(&self, e: &Entry) -> Option<MatchLevel> {
        self.match_level_in(e, None)
    }

    /// [`match_level`](Self::match_level) for an entry listed with the folder it is in (`place`, as the list shows it: the filter's
    /// subfolders listing gives it below the filtered folder): a word found there counts as found, so "projet;rapport" fully finds
    /// "projet\rapport.pdf". The name still has to have one word for the entry to be kept at all ([`accepts`](Self::accepts)).
    pub fn match_level_in(&self, e: &Entry, place: Option<&str>) -> Option<MatchLevel> {
        if self.query.is_empty() {
            return None;
        }
        with_query(&self.query, |q| {
            if !q.words || (q.conds.len() < 2 && !self.close) {
                return None;
            }
            let found = |name: &str, t: &str| contains_folded(name, t);
            let exact = q
                .conds
                .iter()
                .filter(|c| matches!(c, Cond::Text(t) if found(&e.name, t) || e.label.as_deref().is_some_and(|l| found(l, t)) || place.is_some_and(|p| found(p, t))))
                .count();
            Some(if exact == q.conds.len() {
                MatchLevel::Full
            } else if exact > 0 {
                MatchLevel::Partial
            } else {
                MatchLevel::Close
            })
        })
    }

    /// Where `text` (a name as shown) has the query's words, as byte ranges of `text`, in order and merged where they touch: a word
    /// where it is found as typed and, with [`close`](Self::close) on, the letters that find it roughly when it is nowhere as
    /// typed. Matched as the filter does (without case, see [`fold_case`]), one letter at a time, so a range never splits a
    /// letter. Empty for a query of no words (a pattern, a regex alone).
    pub fn marks(&self, text: &str) -> Vec<Range<usize>> {
        if self.query.is_empty() {
            return Vec::new();
        }
        with_query(&self.query, |q| {
            // what a `re:` expression finds, as it finds it in the name (already bytes of `text`; an empty match marks nothing)
            let mut bytes: Vec<Range<usize>> = q
                .conds
                .iter()
                .filter_map(|c| if let Cond::Regex(re) = c { Some(re) } else { None })
                .flat_map(|re| re.find_iter(text).map(|m| m.range()))
                .filter(|r| !r.is_empty())
                .collect();
            if q.letters.is_empty() && bytes.is_empty() {
                return Vec::new();
            }
            let name = Letters::of(text);
            let mut found: Vec<Range<usize>> = Vec::new();
            for w in &q.letters {
                let before = found.len();
                found.extend(name.chars.windows(w.len()).enumerate().filter(|(_, x)| *x == &w[..]).map(|(i, _)| i..i + w.len()));
                if found.len() == before && self.close && q.words {
                    found.extend(close_letters(w, &name.chars).unwrap_or_default());
                }
            }
            bytes.extend(found.into_iter().map(|r| name.from[r.start].start..name.from[r.end - 1].end));
            bytes.sort_by_key(|r| r.start);
            let mut merged: Vec<Range<usize>> = Vec::with_capacity(bytes.len());
            for r in bytes {
                match merged.last_mut() {
                    Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
                    _ => merged.push(r),
                }
            }
            merged
        })
    }
}

/// How a name the filter keeps has the words typed (see [`Filter::match_level`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchLevel {
    Full,
    Partial,
    Close,
}

/// A text folded letter by letter (see [`fold_case`]), each folded letter with the bytes of the text's letter it came from.
struct Letters {
    chars: Vec<char>,
    from: Vec<Range<usize>>,
}

impl Letters {
    fn of(text: &str) -> Self {
        let (mut chars, mut from) = (Vec::with_capacity(text.len()), Vec::with_capacity(text.len()));
        let (mut one, mut buf) = (String::new(), [0u8; 4]);
        for (i, c) in text.char_indices() {
            fold_case_into(c.encode_utf8(&mut buf), &mut one);
            for f in one.chars() {
                chars.push(f);
                from.push(i..i + c.len_utf8());
            }
        }
        Letters { chars, from }
    }
}

/// Where `name` has `word` roughly, as ranges of `name`'s letters (both folded), or `None`. Roughly is, from the first that finds
/// it: one letter wrong, missing, added, or two side by side swapped ("rapprot", "raport" find "rapport"; from 4 letters, as a
/// shorter word would find nearly every name); a piece of the word of at least 3 letters and two thirds of it ("rapportage"
/// finds "rapport"); its letters in their order with others between ("rpt" finds "RaPporT"). Words under 3 letters are only
/// found as typed.
fn close_letters(word: &[char], name: &[char]) -> Option<Vec<Range<usize>>> {
    let k = word.len();
    if k < 3 {
        return None;
    }
    if k >= 4 {
        for i in 0..name.len() {
            for len in [k, k - 1, k + 1] {
                if i + len <= name.len() && one_edit_apart(word, &name[i..i + len]) {
                    return Some(vec![i..i + len]);
                }
            }
        }
    }
    let need = 3.max((2 * k).div_ceil(3));
    for len in (need..k).rev() {
        for piece in word.windows(len) {
            if let Some(i) = name.windows(len).position(|x| x == piece) {
                return Some(vec![i..i + len]);
            }
        }
    }
    let mut at = 0;
    let mut out: Vec<Range<usize>> = Vec::new();
    for &c in word {
        let i = at + name[at..].iter().position(|&n| n == c)?;
        match out.last_mut() {
            Some(last) if last.end == i => last.end = i + 1,
            _ => out.push(i..i + 1),
        }
        at = i + 1;
    }
    Some(out)
}

/// Whether `a` and `b` differ by at most one letter wrong, missing or added, or by two letters side by side swapped.
fn one_edit_apart(a: &[char], b: &[char]) -> bool {
    match a.len() as isize - b.len() as isize {
        0 => {
            let diff: Vec<usize> = (0..a.len()).filter(|&i| a[i] != b[i]).collect();
            match diff[..] {
                [] | [_] => true,
                [i, j] => j == i + 1 && a[i] == b[j] && a[j] == b[i],
                _ => false,
            }
        }
        1 | -1 => {
            let (long, short) = if a.len() > b.len() { (a, b) } else { (b, a) };
            let i = (0..short.len()).find(|&i| short[i] != long[i]).unwrap_or(short.len());
            short[i..] == long[i + 1..]
        }
        _ => false,
    }
}

/// A filter text taken apart once for all the names of a folder, not once per name.
struct Query {
    query: String,
    by_ext: Option<crate::namefilter::NameFilter>,
    /// Any of them finds a name; none finds every name.
    conds: Vec<Cond>,
    /// `conds` are the words of a plain text (no regex, no `*` / `?`): a name has all of them or only some ([`Filter::match_level`]).
    words: bool,
    /// The letters of each `Cond::Text`, for marking them in a name and finding them roughly.
    letters: Vec<Vec<char>>,
}

enum Cond {
    Regex(regex::Regex),
    /// `*` / `?` patterns, folded.
    Patterns(Vec<String>),
    /// Folded: see [`contains_folded`].
    Text(String),
}

impl Query {
    /// `;` separates conditions, a name being kept when it meets any of them: plain words, `*` / `?` patterns, a regular
    /// expression after `re:` (issue 1788), in any mix. A space is part of a word ("rapport final" finds that text).
    fn new(query: &str) -> Self {
        let by_ext = crate::namefilter::has_ext_word(query).then(|| crate::namefilter::parse(query));
        let text = by_ext.as_ref().map_or(query, |f| f.name.as_str());
        let cond = |p: &str| match regex_query(p) {
            Some(re) => Cond::Regex(re),
            // (one pattern: `p` is already one condition, and a `;` left in it was typed as `\;`)
            None if p.contains(['*', '?']) => Cond::Patterns(vec![fold_case(p)]),
            // (folded once here, not once per name)
            None => Cond::Text(fold_case(p)),
        };
        // Plain words alone are a set of words: a name with any of them is kept ("rapport;2024" finds "rapport.pdf" and "2024.xlsx"
        // too); the list then shows those with every word first (see `match_level`). The `;` was already the separator of
        // patterns ("*.txt;*.md") and of conditions beside a regex; words separated by spaces read differently from them.
        let mut conds: Vec<Cond> = Vec::new();
        let mut seen: Vec<String> = Vec::new();
        for p in split_conditions(text) {
            let p = p.trim();
            if p.is_empty() {
                continue;
            }
            match cond(p) {
                Cond::Text(t) if t.is_empty() || seen.contains(&t) => {}
                Cond::Text(t) => {
                    seen.push(t.clone());
                    conds.push(Cond::Text(t));
                }
                c => conds.push(c),
            }
        }
        let words = !conds.is_empty() && conds.iter().all(|c| matches!(c, Cond::Text(_)));
        let letters = conds.iter().filter_map(|c| if let Cond::Text(t) = c { Some(t.chars().collect::<Vec<_>>()) } else { None }).filter(|l| !l.is_empty()).collect();
        Query { query: query.to_string(), by_ext, conds, words, letters }
    }

    fn finds(&self, name: &str) -> bool {
        self.conds.is_empty()
            || self.conds.iter().any(|c| match c {
                Cond::Regex(re) => re.is_match(name),
                Cond::Patterns(p) => matches_folded(p, name),
                Cond::Text(t) => contains_folded(name, t),
            })
    }

    /// Whether `name` has one of the words roughly (see [`close_letters`]); only for a plain text of words.
    fn finds_close(&self, name: &str) -> bool {
        if !self.words {
            return false;
        }
        let name: Vec<char> = fold_case(name).chars().collect();
        self.letters.iter().any(|w| close_letters(w, &name).is_some())
    }
}

/// The conditions of a filter text, cut at each `;`. `\;` is a `;` of the condition itself ("a\;b" finds "a;b.txt", and a regex
/// can hold one); any other `\` stays as typed, so a regex keeps its own escapes ("re:\.txt$").
fn split_conditions(text: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&';') => out.last_mut().unwrap().push(chars.next().unwrap()),
            ';' => out.push(String::new()),
            c => out.last_mut().unwrap().push(c),
        }
    }
    out
}

/// Runs `f` with the [`Query`] of `query`, kept per thread until the text changes.
fn with_query<R>(query: &str, f: impl FnOnce(&Query) -> R) -> R {
    thread_local! {
        static LAST: std::cell::RefCell<Option<Query>> = const { std::cell::RefCell::new(None) };
    }
    LAST.with(|last| {
        let mut last = last.borrow_mut();
        if last.as_ref().is_none_or(|q| q.query != query) {
            *last = Some(Query::new(query));
        }
        f(last.as_ref().unwrap())
    })
}

/// [`matches_patterns`] with the patterns folded beforehand.
fn matches_folded(patterns: &[String], name: &str) -> bool {
    if patterns.iter().any(|p| p == "*" || p == "*.*") {
        return true;
    }
    if name.is_ascii() && patterns.iter().all(|p| p.is_ascii()) {
        return patterns.iter().any(|p| glob_ascii(p.as_bytes(), name.as_bytes()));
    }
    let name: Vec<char> = fold_case(name).chars().collect();
    patterns.iter().any(|p| glob(&p.chars().collect::<Vec<_>>(), &name))
}

/// [`glob`] on an ASCII name against a lowercase ASCII pattern, without case.
fn glob_ascii(p: &[u8], s: &[u8]) -> bool {
    let (mut pi, mut si, mut star, mut mark) = (0, 0, None, 0);
    while si < s.len() {
        if pi < p.len() && (p[pi] == b'?' || p[pi] == s[si].to_ascii_lowercase()) {
            pi += 1;
            si += 1;
        } else if pi < p.len() && p[pi] == b'*' {
            star = Some(pi);
            mark = si;
            pi += 1;
        } else if let Some(st) = star {
            pi = st + 1;
            mark += 1;
            si = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == b'*' {
        pi += 1;
    }
    pi == p.len()
}

/// Does `name` match one of the patterns of `spec` ("*.txt;*.md", "*.*", "rapor-??.pdf")?
/// Case-insensitive, like Windows.
pub fn matches_patterns(spec: &str, name: &str) -> bool {
    let name: Vec<char> = fold_case(name).chars().collect();
    spec.split(';').map(|p| fold_case(p.trim())).filter(|p| !p.is_empty()).any(|p| p == "*" || p == "*.*" || glob(&p.chars().collect::<Vec<_>>(), &name))
}

/// '*' any run, '?' one character.
fn glob(p: &[char], s: &[char]) -> bool {
    let (mut pi, mut si, mut star, mut mark) = (0, 0, None, 0);
    while si < s.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == s[si]) {
            pi += 1;
            si += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = si;
            pi += 1;
        } else if let Some(st) = star {
            pi = st + 1;
            mark += 1;
            si = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

pub fn contains_ignore_case(haystack: &str, needle: &str) -> bool {
    if needle.is_ascii() && haystack.is_ascii() {
        let n = needle.as_bytes();
        haystack.as_bytes().windows(n.len()).any(|w| w.eq_ignore_ascii_case(n))
    } else {
        fold_case(haystack).contains(&fold_case(needle))
    }
}

/// [`contains_ignore_case`] for a needle that is folded already (`fold_case`), which a filter does once for all the names of a
/// folder. A name that is not plain ASCII is folded in a buffer kept per thread: typing in the filter box of a 100,000-file folder
/// with a Turkish letter in the text or in the names no longer allocates two strings per name per keystroke.
pub fn contains_folded(haystack: &str, folded_needle: &str) -> bool {
    if folded_needle.is_empty() {
        return true;
    }
    if folded_needle.is_ascii() && haystack.is_ascii() {
        let n = folded_needle.as_bytes();
        return haystack.as_bytes().windows(n.len()).any(|w| w.eq_ignore_ascii_case(n));
    }
    thread_local! {
        static NAME: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
    }
    NAME.with(|buf| {
        let mut buf = buf.borrow_mut();
        fold_case_into(haystack, &mut buf);
        buf.contains(folded_needle)
    })
}

/// Lenient case and normalization folding for matching typed text against names: compose NFD to
/// NFC (macOS APFS/Finder hands out NFD for accented Latin and Arabic Hamza forms while keyboards
/// send NFC), lowercase, drop the combining dot `"İ".to_lowercase()` produces (so "işlem" finds
/// "İşlem"), strip Arabic Tashkeel/Tatweel (`\u{0640}`, `\u{064B}..=\u{065F}`, `\u{0670}`), map
/// Alef Wasla (`ٱ`) to bare Alef (`ا`), and treat dotless `ı` as `i`.
pub fn fold_case(s: &str) -> String {
    let mut out = String::new();
    fold_case_into(s, &mut out);
    out
}

/// [`fold_case`] into `out` (its old text goes), for a caller that folds many names with one buffer.
pub fn fold_case_into(s: &str, out: &mut String) {
    use unicode_normalization::{IsNormalized, UnicodeNormalization as _, is_nfc_quick};
    out.clear();
    // (plain ASCII, and a name already composed, which nearly every name made on Windows is, skip the composing: this runs for
    // every name a filter or a pattern looks at)
    if s.is_ascii() {
        out.push_str(s);
        out.make_ascii_lowercase();
        return;
    }
    let composed: std::borrow::Cow<str> = if is_nfc_quick(s.chars()) == IsNormalized::Yes { s.into() } else { s.nfc().collect::<String>().into() };
    out.extend(
        composed
            .chars()
            .flat_map(char::to_lowercase)
            .filter(|&c| {
                c != '\u{307}'
                    && c != '\u{0640}'
                    && !('\u{064B}'..='\u{065F}').contains(&c)
                    && c != '\u{0670}'
            })
            .map(|c| match c {
                'ı' => 'i',
                '\u{0671}' => 'ا',
                _ => c,
            }),
    );
}

/// [`fold_case`] plus the plain-letter spellings a search box accepts: the Turkish letters count
/// as their plain ones too (ş = s, ğ = g, ü = u, ö = o, ç = c, and the circumflexed â î û), as do
/// the accented a/e forms, so "sarki" finds "Şarkı" and "cafe" finds "café" as people type on a
/// keyboard without them, and the Arabic letters and digits people type for one another ("احمد"
/// finds "أحمد"). The folder filter keeps the stricter [`fold_case`] ("sek" does not find
/// "Şeker" there); every search surface folds through here so a name found in one search is found
/// in the others, Arabic vocalization and NFD names included.
pub fn fold_search(s: &str) -> String {
    // (plain ASCII, which most names are, has no letter to spell plainly: its folded case is all there is)
    if s.is_ascii() {
        return s.to_ascii_lowercase();
    }
    fold_case(s).chars().map(plain_letter).collect()
}

/// [`fold_search`] as the characters a matcher compares, with no text made in between: this runs for every name a search
/// walks past (measured on 200,000 names, plain ASCII: 205 ns a name before the searches shared one folding, 255 ns through a
/// text first, 28 ns this way; names with Turkish letters: 335, 590 and 470 ns).
pub fn fold_search_chars(s: &str) -> Vec<char> {
    if s.is_ascii() {
        return s.bytes().map(|b| b.to_ascii_lowercase() as char).collect();
    }
    fold_case(s).chars().map(plain_letter).collect()
}

/// A folded letter as the plain one a search accepts for it.
fn plain_letter(c: char) -> char {
    match c {
        'ş' => 's',
        'ğ' => 'g',
        'ü' | 'û' => 'u',
        'ö' => 'o',
        'ç' => 'c',
        'î' => 'i',
        'â' | 'á' | 'à' | 'ä' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        // Arabic as people type it: the hamza or madda on a letter is mostly left out, and a final ة / ى is written ه / ي
        'أ' | 'إ' | 'آ' => 'ا',
        'ؤ' => 'و',
        'ة' => 'ه',
        // (U+06CC and U+06A9: the Persian keyboard's yeh and kaf, which look the same)
        'ى' | 'ئ' | '\u{06CC}' => 'ي',
        '\u{06A9}' => 'ك',
        // Arabic and Persian digits: "2026" finds "٢٠٢٦"
        '\u{0660}'..='\u{0669}' => char::from(b'0' + (c as u32 - 0x0660) as u8),
        '\u{06F0}'..='\u{06F9}' => char::from(b'0' + (c as u32 - 0x06F0) as u8),
        c => c,
    }
}

/// The row type-ahead ("find as you type") lands on: the next name, from `from`, whose folded
/// form starts with the folded `typed` text, wrapping at the end — the Windows list's rule
/// (`folder_view.rs` `on_typeahead`, issue 2347). `from` is where the search starts (the row
/// after the cursor for a fresh text, the cursor itself while one is being extended); the caller
/// knows its own buffer and decides. A name's leading dot is part of the name, on both sides,
/// so "o" finds `OrbStack` and ".o" finds `.orbstack`. `None` for an empty text or no match.
pub fn typeahead_row(names: &[impl AsRef<str>], typed: &str, from: usize) -> Option<usize> {
    let needle = fold_case(typed);
    let n = names.len();
    if needle.is_empty() || n == 0 {
        return None;
    }
    let start = from % n;
    (0..n).map(|k| (start + k) % n).find(|&i| fold_case(names[i].as_ref()).starts_with(&needle))
}

/// The regular expression of a filter text written as `re:<pattern>` (the prefix in any case),
/// for the filter of an open folder (issue 1788: it knew only a substring and the `*` / `?`
/// patterns). `None` for any other text, for an empty pattern and for one that does not compile:
/// the text is then read as it always was, so a half-typed expression still filters something
/// instead of hiding every name.
///
/// The expression is matched against the shown name without case, like the rest of the filter
/// (and Windows' own search box).
fn regex_query(text: &str) -> Option<regex::Regex> {
    let pattern = text.get(..3).filter(|p| p.eq_ignore_ascii_case("re:")).map(|_| text[3..].trim_start())?;
    if pattern.is_empty() {
        return None;
    }
    regex::RegexBuilder::new(pattern).case_insensitive(true).build().ok()
}

#[cfg(test)]
mod fold_tests {
    use super::*;

    #[test]
    fn turkish_matching() {
        assert!(contains_ignore_case("İşlem raporu.txt", "işlem"));
        assert!(contains_ignore_case("ılık.txt", "ilik"));
        assert!(contains_ignore_case("IMG_001.jpg", "ımg"));
        assert!(contains_ignore_case("Şeker.txt", "şek"));
        assert!(!contains_ignore_case("Şeker.txt", "sek"));
    }

    #[test]
    fn nfd_and_arabic_tashkeel_matching() {
        // NFD names from macOS Finder/Safari matched against NFC keyboard input
        assert!(contains_ignore_case("cafe\u{0301}.pdf", "café"));
        assert!(contains_ignore_case("go\u{0308}ru\u{0308}ntu\u{0308}.jpg", "görüntü"));
        assert!(contains_ignore_case("ت\u{0627}\u{0654}مين_المشروع.pdf", "تأمين"));
        // Vocalized (Tashkeel) and Kashida (Tatweel) Arabic filenames matched by plain query
        assert!(contains_ignore_case("بِسْمِ_اللَّهِ.pdf", "بسم الله".split_whitespace().next().unwrap()));
        assert!(contains_ignore_case("مُشْرُوعـنا.docx", "مشروعنا"));
        assert!(contains_ignore_case("ٱلْكِتَاب.pdf", "الكتاب"));
    }

    #[test]
    fn search_folding_matches_the_filter_and_plain_spellings() {
        // the Arabic name the folder filter finds by its plain spelling is found by search too
        assert!(fold_search("ٱلْكِتَاب.pdf").contains(&fold_search("الكتاب")));
        assert!(fold_search("مُشْرُوعـنا.docx").contains(&fold_search("مشروعنا")));
        // a decomposed name and a plain-spelling query meet in the middle
        assert!(fold_search("cafe\u{0301}.pdf").contains(&fold_search("cafe")));
        // the plain Turkish spellings search has always accepted stay accepted
        assert!(fold_search("Şarkı.mp3").contains(&fold_search("sarki")));
        assert!(fold_search("IŞIK.txt").contains(&fold_search("isik")));
        // while the folder filter itself stays strict
        assert!(!contains_ignore_case("Şeker.txt", "sek"));
        // the matcher's form is the same folding, letter for letter
        for name in ["Report (copy).DOCX", "Şarkı.mp3", "IŞIK.txt", "ٱلْكِتَاب.pdf", "cafe\u{0301}.pdf", ""] {
            assert_eq!(fold_search_chars(name).into_iter().collect::<String>(), fold_search(name), "{name:?}");
        }
    }

    #[test]
    fn search_finds_arabic_names_as_people_type_them() {
        for (typed, name) in [
            ("احمد", "أحمد.pdf"),
            ("أحمد", "احمد.pdf"),
            ("ايصال الايجار", "إيصال الإيجار.pdf"),
            ("اخر", "آخر تقرير.docx"),
            ("مومن", "مؤمن.pdf"),
            ("سوال", "سؤال.docx"),
            ("رييس", "رئيس القسم.pdf"),
            // (the hamza as a mark of its own, as macOS stores it)
            ("مومن", "مو\u{0654}من.pdf"),
            ("فاتوره", "فاتورة.pdf"),
            ("مستشفي", "مستشفى.pdf"),
            // Arabic and Persian digits, typed either way
            ("2026", "تقرير ٢٠٢٦.pdf"),
            ("٢٠٢٦", "report 2026.pdf"),
            ("1405", "گزارش ۱۴۰۵.pdf"),
            // the Persian keyboard's kaf and yeh
            ("كتابي", "\u{06A9}تاب\u{06CC}.pdf"),
        ] {
            assert!(fold_search(name).contains(&fold_search(typed)), "{typed} -> {name}");
        }
        assert!(!fold_search("سعد.txt").contains(&fold_search("سعيد")));
        // the folder filter and the organizing rules, which move files, keep these letters apart
        assert!(!contains_ignore_case("أحمد.pdf", "احمد"));
        assert!(!contains_ignore_case("مؤمن.pdf", "مومن"));
        assert!(!matches_patterns("فاتوره*", "فاتورة.pdf"));
    }

    #[test]
    fn typeahead_finds_the_next_match() {
        // the reporter's folder (issue 2347): "o" from the top lands on OrbStack, not on the
        // lowercase dotfolder, whose leading dot is part of its name
        let names = [".orbstack", "OrbStack", "ote.txt", "Pictures"];
        assert_eq!(typeahead_row(&names, "o", 0), Some(1));
        assert_eq!(typeahead_row(&names, "O", 0), Some(1));
        // a fresh text starts after the cursor; an extending one at the cursor (the caller picks)
        assert_eq!(typeahead_row(&names, "o", 2), Some(2));
        assert_eq!(typeahead_row(&names, "o", 3), Some(1)); // wraps
        assert_eq!(typeahead_row(&names, "orb", 1), Some(1)); // stays on the match being extended
        assert_eq!(typeahead_row(&names, "orbsta", 1), Some(1)); // still a prefix of OrbStack
        assert_eq!(typeahead_row(&names, "orbsz", 1), None); // no name starts with this
        assert_eq!(typeahead_row(&names, ".o", 0), Some(0));
        assert_eq!(typeahead_row(&names, "z", 0), None);
        assert_eq!(typeahead_row(&names, "", 0), None);
        assert_eq!(typeahead_row(&[] as &[&str], "o", 0), None);
    }

    #[test]
    fn typeahead_folds_case_and_script() {
        let names = ["İşlem.txt", "ilik.txt", "cafe\u{0301}.pdf"];
        assert_eq!(typeahead_row(&names, "iş", 0), Some(0)); // Turkish dotted capital
        assert_eq!(typeahead_row(&names, "ıl", 0), Some(1)); // dotless ı matches the i of ilik
        assert_eq!(typeahead_row(&names, "café", 0), Some(2)); // composed needle, decomposed name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ext_parsing() {
        assert_eq!(&*Entry::new("a.TXT", EntryKind::File, 0, 0, 0, 0).ext, "txt");
        assert_eq!(&*Entry::new(".gitignore", EntryKind::File, 0, 0, 0, 0).ext, "");
        assert_eq!(&*Entry::new("noext", EntryKind::File, 0, 0, 0, 0).ext, "");
        assert_eq!(&*Entry::new("trailing.", EntryKind::File, 0, 0, 0, 0).ext, "");
        assert_eq!(&*Entry::new("dir.d", EntryKind::Dir, 0, 0, 0, 0).ext, "");
        assert_eq!(Entry::new("photo.jpeg", EntryKind::File, 0, 0, 0, 0).stem_len(), 5);
        // lower-casing changes byte length: must not underflow or split a char
        let e = Entry::new("x.İİİ", EntryKind::File, 0, 0, 0, 0);
        assert_eq!(&e.name[..e.stem_len()], "x");
        let k = Entry::new("a.\u{212A}", EntryKind::File, 0, 0, 0, 0);
        assert_eq!(&k.name[..k.stem_len()], "a");
    }

    /// Issue 1298: an Open/Save dialog's type filter keeps shortcuts, which may lead to a folder (Windows' own dialog shows them);
    /// a folder picker still lists folders only.
    #[test]
    fn a_dialog_type_filter_keeps_shortcuts() {
        let link = Entry::new("Projeler.lnk", EntryKind::File, 0, 0, 0, 0);
        let other = Entry::new("a.rs", EntryKind::File, 0, 0, 0, 0);
        let f = Filter { patterns: "*.txt".into(), ..Default::default() };
        assert!(f.accepts(&link));
        assert!(!f.accepts(&other));
        let folders = Filter { folders_only: true, ..Default::default() };
        assert!(!folders.accepts(&link));
    }

    #[test]
    fn filter_hidden_and_query() {
        let hidden = Entry::new("h", EntryKind::File, 0, 0, 0, attrs::HIDDEN);
        let normal = Entry::new("Rapor.pdf", EntryKind::File, 0, 0, 0, 0);
        let f = Filter::default();
        assert!(!f.accepts(&hidden));
        assert!(f.accepts(&normal));
        assert!(matches_patterns("*.txt;*.MD", "Notlar.md") && !matches_patterns("*.txt", "a.rs") && matches_patterns("*.*", "README"));
        assert!(matches_patterns("rapor-??.pdf", "RAPOR-01.pdf") && !matches_patterns("rapor-??.pdf", "rapor-1.pdf"));
        let f = Filter { query: "rap".into(), show_hidden: true, ..Default::default() };
        assert!(f.accepts(&normal));
        assert!(!f.accepts(&hidden));
        assert!(contains_ignore_case("Çalışma", "çalış"));
        // the folded needle finds what contains_ignore_case finds, for every mix of ASCII and other letters
        for (h, n) in [
            ("İşlem raporu.txt", "işlem"), ("ılık.txt", "ilik"), ("IMG_001.jpg", "ımg"), ("Şeker.txt", "şek"), ("Şeker.txt", "sek"),
            ("cafe\u{0301}.pdf", "café"), ("مُشْرُوعـنا.docx", "مشروعنا"), ("Report.PDF", "port"), ("Report.PDF", "PORT"), ("Çalışma", "A"),
            ("ılık", "I"), ("abc", "\u{307}"), ("abc", "x"), ("", "a"), ("Rapor Şubat.PDF", "ş"), ("Rapor Şubat.PDF", "S"),
        ] {
            assert_eq!(contains_folded(h, &fold_case(n)), contains_ignore_case(h, n), "{h:?} / {n:?}");
        }
        assert!(contains_folded("abc", ""), "an empty needle finds everything");
        let mut buf = String::from("old");
        fold_case_into("ÇALIŞ", &mut buf);
        assert_eq!(buf, fold_case("ÇALIŞ"));
    }

    #[test]
    fn the_words_of_a_query_each_find_names_and_all_of_them_is_a_full_match() {
        let both = Entry::new("Rapport 2024.pdf", EntryKind::File, 0, 0, 0, 0);
        let one = Entry::new("rapport.docx", EntryKind::File, 0, 0, 0, 0);
        let other = Entry::new("2024 budget.xlsx", EntryKind::File, 0, 0, 0, 0);
        let none = Entry::new("notes.txt", EntryKind::File, 0, 0, 0, 0);
        let f = Filter { query: "rapport;; 2024 ;RAPPORT".into(), ..Default::default() };
        assert!(f.accepts(&both) && f.accepts(&one) && f.accepts(&other) && !f.accepts(&none));
        assert_eq!(f.match_level(&both), Some(MatchLevel::Full));
        assert_eq!(f.match_level(&one), Some(MatchLevel::Partial));
        assert_eq!(f.match_level(&other), Some(MatchLevel::Partial));
        // one word, a pattern: no levels
        assert_eq!(Filter { query: "rapport;".into(), ..Default::default() }.match_level(&both), None);
        assert_eq!(Filter { query: "rap*;2024".into(), ..Default::default() }.match_level(&both), None);
        // a space is part of a word: one text, found as it is
        let phrase = Filter { query: "rapport 2024".into(), ..Default::default() };
        assert!(phrase.accepts(&both) && !phrase.accepts(&one) && !phrase.accepts(&other));
        // a pattern and a word side by side, without a regex
        let mix = Filter { query: "*.xlsx;rapport".into(), ..Default::default() };
        assert!(mix.accepts(&other) && mix.accepts(&one) && !mix.accepts(&none));
    }

    /// The filter's subfolders listing: a word in the folder the item is in (below the filtered one) counts for a full match.
    #[test]
    fn a_word_in_the_place_counts_for_a_full_match() {
        let e = Entry::new("rapport.pdf", EntryKind::File, 0, 0, 0, 0);
        let f = Filter { query: "projet;rapport".into(), ..Default::default() };
        assert_eq!(f.match_level(&e), Some(MatchLevel::Partial));
        assert_eq!(f.match_level_in(&e, Some(r"clients\Projet A")), Some(MatchLevel::Full));
        assert_eq!(f.match_level_in(&e, Some(r"clients\autre")), Some(MatchLevel::Partial));
    }

    #[test]
    fn the_found_words_are_marked_on_whole_letters() {
        let marks = |q: &str, name: &str| Filter { query: q.into(), ..Default::default() }.marks(name);
        assert_eq!(marks("RAP;2024", "Rapport 2024.pdf"), vec![0..3, 8..12]);
        // overlapping and touching words make one range
        assert_eq!(marks("abc;bcd;def", "abcdef"), vec![0..6]);
        // a letter that folds to another length: the range is on the name's own letters
        let name = "İşlem raporu.txt";
        let r = marks("işlem;rapor", name);
        assert_eq!(r.iter().map(|r| &name[r.clone()]).collect::<Vec<_>>(), vec!["İşlem", "rapor"]);
        assert!(marks("x", "notes").is_empty());
        assert!(marks("*.txt", "notes.txt").is_empty(), "a pattern marks nothing");
    }

    #[test]
    fn close_words_find_names_only_when_asked_for() {
        let e = |n: &str| Entry::new(n, EntryKind::File, 0, 0, 0, 0);
        let close = |q: &str| Filter { query: q.into(), close: true, ..Default::default() };
        let exact = |q: &str| Filter { query: q.into(), ..Default::default() };
        let rapport = e("Rapport final.pdf");
        // two letters swapped, one missing, one added, one wrong; a piece of the word; its letters in order
        for q in ["rapprot", "raport", "rapporrt", "rapqort", "rapportage", "rpt"] {
            assert!(!exact(q).accepts(&rapport), "{q}");
            assert!(close(q).accepts(&rapport), "{q}");
            assert_eq!(close(q).match_level(&rapport), Some(MatchLevel::Close), "{q}");
        }
        // found as typed is still a full match; a short word is only found as typed
        assert_eq!(close("rapport").match_level(&rapport), Some(MatchLevel::Full));
        assert!(!close("zq").accepts(&rapport));
        assert!(!close("xyz").accepts(&rapport));
        // one word as typed and one roughly: a partial match
        assert_eq!(close("final;rapprot").match_level(&rapport), Some(MatchLevel::Partial));
        // the letters that find a word roughly are marked
        let name = "Rapport final.pdf";
        let shown = |q: &str| close(q).marks(name).into_iter().map(|r| &name[r]).collect::<Vec<_>>();
        assert_eq!(shown("rapprot"), vec!["Rapport"]);
        assert_eq!(shown("rpt"), vec!["R", "p", "t"]);
        assert_eq!(shown("rapportage"), vec!["Rapport"]);
        assert!(exact("rapprot").marks(name).is_empty(), "off: nothing found, nothing marked");
    }

    #[test]
    fn a_query_with_a_star_is_a_pattern() {
        let pdf = Entry::new("Rapor.PDF", EntryKind::File, 0, 0, 0, 0);
        let txt = Entry::new("pdf notes.txt", EntryKind::File, 0, 0, 0, 0);
        let f = Filter { query: "*.pdf".into(), ..Default::default() };
        assert!(f.accepts(&pdf) && !f.accepts(&txt));
        let f = Filter { query: "rap?r*".into(), ..Default::default() };
        assert!(f.accepts(&pdf) && !f.accepts(&txt));
        // without one it stays "contains"
        let f = Filter { query: "pdf".into(), ..Default::default() };
        assert!(f.accepts(&pdf) && f.accepts(&txt));
        // an extension asked for, alone and beside a part of the name
        let f = Filter { query: "ext:pdf".into(), ..Default::default() };
        assert!(f.accepts(&pdf) && !f.accepts(&txt));
        let f = Filter { query: "notes ext:txt,md".into(), ..Default::default() };
        assert!(f.accepts(&txt) && !f.accepts(&pdf));
        let f = Filter { query: "rapor ext:txt".into(), ..Default::default() };
        assert!(!f.accepts(&txt) && !f.accepts(&pdf));
    }
}

#[cfg(test)]
mod regex_filter_tests {
    use super::*;

    fn file(name: &str) -> Entry {
        Entry::new(name, EntryKind::File, 0, 0, 0, 0)
    }

    /// Issue 1788: `re:` in the filter is a regular expression, not text to find in the name.
    #[test]
    fn a_regex_after_re_is_matched_as_one() {
        let f = Filter { query: r"re:^rapor-\d+\.pdf$".into(), ..Default::default() };
        assert!(f.accepts(&file("rapor-12.pdf")));
        assert!(!f.accepts(&file("xrapor-12.pdf")), "the ^ is an anchor, not a character to find");
        assert!(!f.accepts(&file("rapor-x.pdf")));
        // the prefix is read in any case, and the expression ignores case like the rest of the filter
        assert!(Filter { query: "RE:^readme".into(), ..Default::default() }.accepts(&file("README.md")));
        // the words beside it still work: an extension asked for, with a regex for the name
        let g = Filter { query: "re:^a ext:pdf".into(), ..Default::default() };
        assert!(g.accepts(&file("a.pdf")) && !g.accepts(&file("a.txt")) && !g.accepts(&file("b.pdf")));
    }

    /// What the expression finds in a name is marked, as the words of a plain filter are.
    #[test]
    fn what_a_regex_finds_is_marked() {
        let marks = |q: &str, name: &str| Filter { query: q.into(), ..Default::default() }.marks(name);
        assert_eq!(marks(r"re:\d+", "rapor-12 v3.pdf"), vec![6..8, 10..11]);
        assert_eq!(marks("re:^RAP", "rapor.pdf"), vec![0..3], "without case, as it matches");
        // a regex beside plain text (`;` sets them apart): both marked
        assert_eq!(marks(r"re:\d+;pdf", "rapor-12.pdf"), vec![6..8, 9..12]);
        assert!(marks("re:x*", "rapor.pdf").is_empty(), "an empty match marks nothing");
    }

    #[test]
    fn a_regex_and_a_pattern_can_be_asked_for_together() {
        let f = Filter { query: r"re:^rapor-\d+\.pdf$;*.md".into(), ..Default::default() };
        assert!(f.accepts(&file("rapor-12.pdf")), "the regex condition");
        assert!(f.accepts(&file("notes.md")), "the pattern beside it");
        assert!(!f.accepts(&file("notes.txt")));
    }

    /// `\;` is a `;` of the name, not a separator: in a word, a pattern and a regex alike.
    #[test]
    fn an_escaped_semicolon_is_part_of_the_condition() {
        let f = |q: &str| Filter { query: q.into(), ..Default::default() };
        assert!(f(r"lib\;core").accepts(&file("lib;core.txt")));
        assert!(!f(r"lib\;core").accepts(&file("librf_core.d")), "one word, not lib or core");
        assert_eq!(f(r"lib\;core;zz").match_level(&file("lib;core.txt")), Some(MatchLevel::Partial), "the unescaped ; still separates");
        assert!(f(r"a\;*.txt").accepts(&file("a;b.txt")) && !f(r"a\;*.txt").accepts(&file("a.txt")), "one pattern");
        assert!(f(r"re:^a\;\d").accepts(&file("a;1.txt")) && !f(r"re:^a\;\d").accepts(&file("a1.txt")), "a regex keeps its own escapes");
        assert_eq!(f(r"lib\;core").marks("lib;core.txt"), vec![0..8]);
    }

    #[test]
    fn an_empty_or_broken_expression_stays_plain_text() {
        // it does not compile: the text is looked for as it is, so what was typed is still seen
        assert!(Filter { query: "re:[".into(), ..Default::default() }.accepts(&file("re:[ notes.txt")));
        // an empty pattern is no regex either: "re:" is text like any other
        assert!(Filter { query: "re:".into(), ..Default::default() }.accepts(&file("re: notes.txt")));
        // a query without the prefix is filtered as it always was
        assert!(Filter { query: "notes".into(), ..Default::default() }.accepts(&file("my notes.txt")));
    }

    #[test]
    fn each_new_filter_text_is_matched_as_itself() {
        // a session types many expressions: every key of one makes a new one
        for i in 0..100 {
            let f = Filter { query: format!("re:^n{i}$"), ..Default::default() };
            assert!(f.accepts(&file(&format!("N{i}"))) && !f.accepts(&file(&format!("n{i}x"))), "{i}");
        }
        let names = ["Rapor-12.PDF", "notes.md", "işlem.txt", "a;b.txt"];
        let kept = |q: &str| names.iter().map(|n| Filter { query: q.into(), ..Default::default() }.accepts(&file(n))).collect::<Vec<_>>();
        assert_eq!(kept("*.pdf"), [true, false, false, false]);
        assert_eq!(kept("r?por*"), [true, false, false, false]);
        assert_eq!(kept("İŞ*.TXT"), [false, false, true, false]);
        assert_eq!(kept("*.md;*.txt"), [false, true, true, true]);
        // (`;` separates words too: "a" or "b", as it separates patterns; a `;` in a name is found with `re:\x3B`)
        assert_eq!(kept("a;b"), [true, false, false, true]);
        assert_eq!(kept(r"re:\x3B"), [false, false, false, true]);
        assert_eq!(kept("re:^n;*.pdf"), [true, true, false, false]);
        assert_eq!(kept("*.pdf"), [true, false, false, false]);
        assert_eq!(kept("ext:txt"), [false, false, true, true]);
        assert_eq!(kept("*"), [true, true, true, true]);
    }
}

/// One `Arc` per extension and listing thread instead of one per entry: a folder of 100,000
/// photos holds a handful of different extensions, each then counted, not copied.
fn shared_ext(raw: &str) -> Arc<str> {
    use std::cell::RefCell;
    use std::collections::HashMap;
    thread_local! {
        static EXTS: RefCell<HashMap<Box<str>, Arc<str>>> = RefCell::new(HashMap::new());
    }
    // most extensions are lower-case already: no allocation to look them up
    let lower;
    let key: &str = if raw.bytes().any(|b| b.is_ascii_uppercase()) || !raw.is_ascii() {
        lower = raw.to_lowercase();
        &lower
    } else {
        raw
    };
    EXTS.with(|m| {
        let mut m = m.borrow_mut();
        if let Some(a) = m.get(key) {
            return a.clone();
        }
        let a: Arc<str> = key.into();
        // long-tail extensions (hashes, numbered parts) must not grow it without bound
        if m.len() < 4096 {
            m.insert(key.into(), a.clone());
        }
        a
    })
}
