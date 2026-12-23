//! Name matching for the searches: case-folded substrings, `*`/`?` globs and `ext:` words. Plain Rust, so the Linux build
//! uses this very file for its own walk (crates/rf-linux/src/search.rs) and both find the same names.

/// Case-folded for matching, through the shared search folding: dotless ı counts as i, the other
/// Turkish letters as their plain ones ("sarki" finds "Şarkı"), and Arabic vocalization, Tatweel
/// and decomposed names fold the way the folder filter folds them, so a name found there is found
/// here too.
pub(crate) fn fold(s: &str) -> Vec<char> {
    rf_core::entry::fold_search_chars(s)
}

pub(crate) enum Matcher {
    All,
    /// The words of the text (`rf_core::entry::search_words`: a part in double quotes is one word), folded: a name matches when
    /// it holds every one, anywhere and in any order, as Everything does ("squirrel wint" finds "Squirrel - Winter.png"). The
    /// whole text was one substring, its spaces included.
    Words(Vec<Vec<char>>),
    Glob(Vec<char>),
    /// `ext:pdf` words in the text: the extension is one of those, and the name matches what the other words ask.
    Ext(Box<Matcher>, rf_core::namefilter::NameFilter),
}

impl Matcher {
    pub(crate) fn new(pattern: &str) -> Self {
        if rf_core::namefilter::has_ext_word(pattern) {
            let f = rf_core::namefilter::parse(pattern);
            return Matcher::Ext(Box::new(Matcher::new(&f.name)), f);
        }
        let p = fold(pattern.trim());
        if p.is_empty() {
            Matcher::All
        } else if p.iter().any(|&c| c == '*' || c == '?') {
            Matcher::Glob(p)
        } else {
            // (a word that folds to nothing, Arabic marks alone, asks for nothing: `windows(0)` would panic)
            Matcher::Words(rf_core::entry::search_words(pattern).into_iter().map(fold).filter(|w| !w.is_empty()).collect())
        }
    }

    pub(crate) fn is_match(&self, name: &str) -> bool {
        match self {
            Matcher::All => true,
            Matcher::Words(words) => {
                let n = fold(name);
                words.iter().all(|p| n.len() >= p.len() && n.windows(p.len()).any(|w| w == p.as_slice()))
            }
            Matcher::Glob(p) => glob_match(p, &fold(name)),
            Matcher::Ext(m, f) => f.ext_ok(name) && m.is_match(name),
        }
    }
}

/// `*` = any run (including empty), `?` = exactly one char. Iterative with backtracking.
pub(crate) fn glob_match(p: &[char], n: &[char]) -> bool {
    let (mut pi, mut ni) = (0, 0);
    let (mut star, mut mark) = (usize::MAX, 0);
    while ni < n.len() {
        if pi < p.len() && p[pi] == '*' {
            star = pi;
            mark = ni;
            pi += 1;
        } else if pi < p.len() && (p[pi] == '?' || p[pi] == n[ni]) {
            pi += 1;
            ni += 1;
        } else if star != usize::MAX {
            pi = star + 1;
            mark += 1;
            ni = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}
