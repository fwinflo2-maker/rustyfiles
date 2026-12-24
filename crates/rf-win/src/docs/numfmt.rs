//! Excel's number formats: a cell of a workbook holds only a number, and its format says how it reads (46378 is 22 December 2026,
//! 0.25 is 25%). The separators and the names of months and days are the user's, as in Excel.

/// The user's way of writing numbers and dates.
pub(crate) struct Locale {
    pub decimal: String,
    pub group: String,
    pub date_sep: String,
    pub months: Vec<String>,
    pub months_short: Vec<String>,
    /// Monday first.
    pub days: Vec<String>,
    pub days_short: Vec<String>,
    /// The regional formats as Excel codes (see [`excel_pattern`]).
    pub short_date: String,
    pub long_date: String,
    pub long_time: String,
}

impl Locale {
    /// English: the Linux build reads documents with this file too, and has no regional format to ask.
    #[cfg(not(windows))]
    pub fn user() -> Locale {
        let names = |english: &[&str], short: bool| (0..english.len()).map(|i| english_name(english, i, short)).collect();
        Locale {
            decimal: ".".into(),
            group: ",".into(),
            date_sep: "/".into(),
            months: names(&MONTHS, false),
            months_short: names(&MONTHS, true),
            days: names(&DAYS, false),
            days_short: names(&DAYS, true),
            short_date: excel_pattern("yyyy-MM-dd"),
            long_date: excel_pattern("d MMMM yyyy"),
            long_time: excel_pattern("HH:mm:ss"),
        }
    }

    /// From Windows' regional format; English where it cannot be read.
    #[cfg(windows)]
    pub fn user() -> Locale {
        use windows::Win32::Globalization::{
            GetLocaleInfoEx, LOCALE_SABBREVDAYNAME1, LOCALE_SABBREVMONTHNAME1, LOCALE_SDATE, LOCALE_SDAYNAME1, LOCALE_SDECIMAL, LOCALE_SLONGDATE, LOCALE_SMONTHNAME1,
            LOCALE_SSHORTDATE, LOCALE_STHOUSAND, LOCALE_STIMEFORMAT,
        };
        let read = |what: u32| -> Option<String> {
            let mut buf = [0u16; 80];
            // (a null locale name is the user's default locale, with what the user changed in it)
            let n = unsafe { GetLocaleInfoEx(windows::core::PCWSTR::null(), what, Some(&mut buf)) };
            (n > 1).then(|| String::from_utf16_lossy(&buf[..n as usize - 1]))
        };
        let names = |first: u32, english: &[&str], short: bool| -> Vec<String> {
            // (the names follow each other; day 1 is Monday)
            (0..english.len()).map(|i| read(first + i as u32).unwrap_or_else(|| english_name(english, i, short))).collect()
        };
        Locale {
            decimal: read(LOCALE_SDECIMAL).unwrap_or_else(|| ".".into()),
            group: read(LOCALE_STHOUSAND).unwrap_or_default(),
            date_sep: read(LOCALE_SDATE).unwrap_or_else(|| "/".into()),
            months: names(LOCALE_SMONTHNAME1, &MONTHS, false),
            months_short: names(LOCALE_SABBREVMONTHNAME1, &MONTHS, true),
            days: names(LOCALE_SDAYNAME1, &DAYS, false),
            days_short: names(LOCALE_SABBREVDAYNAME1, &DAYS, true),
            short_date: excel_pattern(&read(LOCALE_SSHORTDATE).unwrap_or_else(|| "yyyy-MM-dd".into())),
            long_date: excel_pattern(&read(LOCALE_SLONGDATE).unwrap_or_else(|| "d MMMM yyyy".into())),
            long_time: excel_pattern(&read(LOCALE_STIMEFORMAT).unwrap_or_else(|| "HH:mm:ss".into())),
        }
    }
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

fn english_name(names: &[&str], i: usize, short: bool) -> String {
    if short { names[i][..3].to_string() } else { names[i].to_string() }
}

/// A date or time pattern of Windows (`d MMMM 'de' yyyy`, `h:mm:ss tt`) as an Excel code. Its separators are its own, so they are
/// quoted: a bare `/` in a code stands for the user's date separator.
fn excel_pattern(windows: &str) -> String {
    let mut out = String::new();
    let mut chars = windows.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                out.push('"');
                out.extend(chars.by_ref().take_while(|c| *c != '\''));
                out.push('"');
            }
            't' => {
                let long = chars.next_if_eq(&'t').is_some();
                out.push_str(if long { "AM/PM" } else { "A/P" });
            }
            'd' | 'M' | 'y' | 'h' | 'H' | 'm' | 's' => out.push(c.to_ascii_lowercase()),
            c => {
                out.push('\\');
                out.push(c);
            }
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Lit(String),
    /// A digit's place: `0` (always written), `#` (when there is one) or `?` (room for one).
    Digit(char),
    Point,
    Comma,
    Percent,
    /// `E+` (true) or `E-`
    Exp(bool),
    /// `/`: a fraction's, or a date's separator
    Slash,
    /// `*x`: x up to the width of the cell. One space here.
    Fill,
    General,
    /// `y`, `m` (a month), `n` (minutes), `d`, `h` or `s`, and how many of them
    Date(char, usize),
    /// `[h]`, `[m]`, `[s]`: the whole time in that unit
    Elapsed(char, usize),
    /// `.000` after the seconds
    SubSec(usize),
    AmPm(bool),
}

#[derive(Default)]
struct Section {
    /// `[>=100]`: the operator and the number
    cond: Option<(String, f64)>,
    toks: Vec<Tok>,
    /// Its names of months and days are English whatever the user's language (`[$-409]`)
    english: bool,
    /// The section is for texts (`@`)
    text: bool,
}

impl Section {
    fn date(&self) -> bool {
        self.toks.iter().any(|t| matches!(t, Tok::Date(..) | Tok::Elapsed(..) | Tok::AmPm(_)))
    }
    fn lit(&mut self, c: char) {
        match self.toks.last_mut() {
            Some(Tok::Lit(s)) => s.push(c),
            _ => self.toks.push(Tok::Lit(c.to_string())),
        }
    }
}

/// Excel takes no format of more letters. A longer one is not used: its zeros would be a width of as many.
const CODE_MAX: usize = 255;

pub(crate) struct Format {
    sections: Vec<Section>,
}

impl Format {
    pub fn new(code: &str, l: &Locale) -> Format {
        let mut sections = parse(if code.chars().nth(CODE_MAX).is_some() { "General" } else { code });
        for s in &mut sections {
            // the user's own long date or time, whatever the rest of the code says
            let own = match s.toks.iter().find_map(|t| if let Tok::Lit(x) = t { x.strip_prefix('\u{0}') } else { None }) {
                Some("date") => &l.long_date,
                Some("time") => &l.long_time,
                _ => continue,
            };
            s.toks = parse(own).into_iter().next().unwrap_or_default().toks;
        }
        // a section for texts is not a number's
        if sections.len() > 1 {
            sections.retain(|s| !s.text);
        }
        sections.truncate(3);
        Format { sections }
    }

    /// The formats a workbook names by number only (ECMA-376, 18.8.30). The dates among them are the user's own.
    pub fn builtin(id: u32, l: &Locale) -> Format {
        let code = match id {
            1 => "0",
            2 => "0.00",
            3 => "#,##0",
            4 => "#,##0.00",
            5 | 6 | 37 | 38 | 41 | 42 => "#,##0;-#,##0",
            7 | 8 | 39 | 40 | 43 | 44 => "#,##0.00;-#,##0.00",
            9 => "0%",
            10 => "0.00%",
            11 => "0.00E+00",
            12 => "# ?/?",
            13 => "# ??/??",
            // (27 to 36 and 50 to 58 are East Asian ones, which differ by language: a date or a time)
            14 | 27..=31 | 36 | 50..=54 | 57 | 58 => &l.short_date,
            15 => "d/mmm/yy",
            16 => "d/mmm",
            17 => "mmm/yy",
            18 => "h:mm AM/PM",
            19 => "h:mm:ss AM/PM",
            20 | 32 | 33 | 34 | 35 | 55 | 56 => "h:mm",
            21 => "h:mm:ss",
            22 => return Format::new(&format!("{} h:mm", l.short_date), l),
            45 => "mm:ss",
            46 => "[h]:mm:ss",
            47 => "mm:ss.0",
            48 => "##0.0E+0",
            _ => "General",
        };
        Format::new(code, l)
    }

    /// The number as Excel shows it. `d1904`: the workbook counts its days from 1904.
    pub fn show(&self, v: f64, d1904: bool, l: &Locale) -> String {
        let plain = || format!("{}{}", if v < 0.0 { "-" } else { "" }, general(v.abs(), l));
        // Which section is the number's: by the conditions, else positive; negative; zero.
        let many = self.sections.len() > 2;
        let pick = self.sections.iter().enumerate().find(|(i, s)| match &s.cond {
            Some((op, n)) => match op.as_str() {
                "<" => v < *n,
                "<=" => v <= *n,
                ">" => v > *n,
                ">=" => v >= *n,
                "=" => v == *n,
                "<>" => v != *n,
                _ => false,
            },
            None => match (i, self.sections.len()) {
                (_, 1) => true,
                (0, _) => if many { v > 0.0 } else { v >= 0.0 },
                (1, 2) => true,
                (1, _) => v < 0.0,
                _ => true,
            },
        });
        let Some((i, s)) = pick else { return plain() };
        if s.date() {
            return date(s, v, d1904, l).unwrap_or_else(plain);
        }
        let (text, zero) = number(s, v.abs(), l);
        // a section for negative numbers says itself how they look
        let own = match &s.cond {
            Some((op, n)) => op.starts_with('<') && op != "<>" && *n <= 0.0,
            None => i == 1 && self.sections[0].cond.is_none(),
        };
        if v < 0.0 && !zero && !own { format!("-{text}") } else { text }
    }
}

fn parse(code: &str) -> Vec<Section> {
    let mut sections = vec![Section::default()];
    let c: Vec<char> = code.chars().collect();
    let run = |i: usize| c[i..].iter().take_while(|x| x.eq_ignore_ascii_case(&c[i])).count();
    let has = |i: usize, word: &str| word.chars().enumerate().all(|(k, w)| c.get(i + k).is_some_and(|x| x.eq_ignore_ascii_case(&w)));
    let mut i = 0;
    while i < c.len() {
        let s = sections.last_mut().expect("never empty");
        let mut step = 1;
        match c[i] {
            ';' => sections.push(Section::default()),
            '"' => {
                let end = c[i + 1..].iter().position(|x| *x == '"').map_or(c.len(), |p| i + 1 + p);
                c[i + 1..end].iter().for_each(|x| s.lit(*x));
                step = end + 1 - i;
            }
            '\\' => {
                if let Some(x) = c.get(i + 1) {
                    s.lit(*x);
                }
                step = 2;
            }
            // (`_x`: room as wide as x)
            '_' => {
                s.lit(' ');
                step = 2;
            }
            '*' => {
                s.toks.push(Tok::Fill);
                step = 2;
            }
            '[' => {
                let end = c[i..].iter().position(|x| *x == ']').map_or(c.len(), |p| i + p);
                bracket(&c[i + 1..end].iter().collect::<String>(), s);
                step = end + 1 - i;
            }
            '0' | '#' | '?' => s.toks.push(Tok::Digit(c[i])),
            '.' => {
                let zeros = c[i + 1..].iter().take_while(|x| **x == '0').count();
                let seconds = matches!(s.toks.last(), Some(Tok::Date('s', _) | Tok::Elapsed('s', _)));
                if seconds && zeros > 0 {
                    s.toks.push(Tok::SubSec(zeros.min(3)));
                    step = 1 + zeros;
                } else {
                    s.toks.push(Tok::Point);
                }
            }
            ',' => s.toks.push(Tok::Comma),
            '%' => s.toks.push(Tok::Percent),
            '/' => s.toks.push(Tok::Slash),
            '@' => {
                s.text = true;
                s.toks.push(Tok::General);
            }
            _ if has(i, "general") => {
                s.toks.push(Tok::General);
                step = 7;
            }
            _ if has(i, "am/pm") => {
                s.toks.push(Tok::AmPm(true));
                step = 5;
            }
            _ if has(i, "a/p") => {
                s.toks.push(Tok::AmPm(false));
                step = 3;
            }
            'E' | 'e' if matches!(c.get(i + 1), Some('+' | '-')) => {
                s.toks.push(Tok::Exp(c[i + 1] == '+'));
                step = 2;
            }
            'e' | 'E' => {
                step = run(i);
                s.toks.push(Tok::Date('y', 4));
            }
            'y' | 'Y' | 'm' | 'M' | 'd' | 'D' | 'h' | 'H' | 's' | 'S' => {
                step = run(i);
                s.toks.push(Tok::Date(c[i].to_ascii_lowercase(), step));
            }
            x => s.lit(x),
        }
        i += step;
    }
    // `m` after an hour or before the seconds is minutes
    for s in &mut sections {
        let parts: Vec<(usize, char, usize)> =
            s.toks.iter().enumerate().filter_map(|(i, t)| if let Tok::Date(c, n) | Tok::Elapsed(c, n) = t { Some((i, *c, *n)) } else { None }).collect();
        for (k, (i, c, n)) in parts.iter().enumerate() {
            let after_hour = k > 0 && parts[k - 1].1 == 'h';
            let before_seconds = parts.get(k + 1).is_some_and(|p| p.1 == 's');
            if *c == 'm' && *n <= 2 && matches!(s.toks[*i], Tok::Date(..)) && (after_hour || before_seconds) {
                s.toks[*i] = Tok::Date('n', *n);
            }
        }
    }
    sections
}

/// What stands between `[` and `]`: a currency and language, a condition, a whole time, or a colour (not shown).
fn bracket(inner: &str, s: &mut Section) {
    if let Some(money) = inner.strip_prefix('$') {
        let (sign, lang) = money.rsplit_once('-').unwrap_or((money, ""));
        sign.chars().for_each(|c| s.lit(c));
        let lang = lang.to_ascii_lowercase();
        let id = u32::from_str_radix(&lang, 16).ok();
        // (marked for `Format::new`, which has the user's own patterns)
        if id == Some(0xF800) || money.eq_ignore_ascii_case("-x-sysdate") {
            s.toks.push(Tok::Lit("\u{0}date".into()));
        } else if id == Some(0xF400) || money.eq_ignore_ascii_case("-x-systime") {
            s.toks.push(Tok::Lit("\u{0}time".into()));
        }
        // (the low ten bits are the language, 9 is English)
        s.english = id.is_some_and(|id| id & 0x3FF == 9) || money.to_ascii_lowercase().starts_with("-en");
    } else if inner.starts_with(['<', '>', '=']) {
        let n = inner.trim_start_matches(['<', '>', '=']);
        if let Ok(v) = n.trim().parse() {
            s.cond = Some((inner[..inner.len() - n.len()].to_string(), v));
        }
    } else if let Some(c) = inner.chars().next().map(|c| c.to_ascii_lowercase()).filter(|c| matches!(c, 'h' | 'm' | 's')) {
        if inner.chars().all(|x| x.eq_ignore_ascii_case(&c)) {
            s.toks.push(Tok::Elapsed(c, inner.len()));
        }
    }
}

/// The digits before and after the point, `v` rounded to `decimals`. Rounded as Excel does it, from the 15 digits it keeps of a
/// number: 1.005 is 1.01 in two decimals, where the binary number just under it would give 1.00.
fn fixed(v: f64, decimals: usize) -> (String, String) {
    let e = format!("{v:.14e}");
    let (digits, exp) = e.split_once('e').unwrap_or((&e, "0"));
    let mut ds: Vec<u8> = digits.bytes().filter(u8::is_ascii_digit).map(|b| b - b'0').collect();
    let keep = exp.parse::<i64>().unwrap_or(0) + 1 + decimals as i64;
    if keep < 0 {
        ds.clear();
    } else if (keep as usize) < ds.len() {
        let up = ds[keep as usize] >= 5;
        ds.truncate(keep as usize);
        if up {
            match ds.iter().rposition(|d| *d != 9) {
                Some(i) => {
                    ds[i] += 1;
                    ds[i + 1..].fill(0);
                }
                None => {
                    ds.fill(0);
                    ds.insert(0, 1);
                }
            }
        }
    } else {
        ds.resize(keep as usize, 0);
    }
    let mut text: String = ds.iter().map(|d| (d + b'0') as char).collect();
    if text.len() < decimals {
        text.insert_str(0, &"0".repeat(decimals - text.len()));
    }
    let frac = text.split_off(text.len() - decimals);
    (text.trim_start_matches('0').to_string(), frac)
}

/// How a number without a format reads: at most eleven characters of it, as in Excel, but every digit of a whole number up to
/// Excel's fifteen.
fn general(v: f64, l: &Locale) -> String {
    let whole = if v < 1.0 { 1 } else { v.log10() as usize + 1 };
    let (int, frac) = fixed(v, 10usize.saturating_sub(whole));
    let frac = frac.trim_end_matches('0');
    // (a small number that the decimals would cut off)
    let lost = v < 1e-4 && v > 0.0 && (format!("0.{frac}").parse::<f64>().unwrap_or(0.0) - v).abs() > v * 1e-9;
    if v >= 1e15 || lost {
        let e = format!("{v:.5e}");
        let (m, x) = e.split_once('e').unwrap_or((&e, "0"));
        let m = m.trim_end_matches('0').trim_end_matches('.').replace('.', &l.decimal);
        let x: i32 = x.parse().unwrap_or(0);
        return format!("{m}E{}{:02}", if x < 0 { '-' } else { '+' }, x.abs());
    }
    let int = if int.is_empty() { "0" } else { &int };
    if frac.is_empty() { int.to_string() } else { format!("{int}{}{frac}", l.decimal) }
}

/// A number (not negative) in its section, and whether nothing but zeros is left of it.
fn number(s: &Section, v: f64, l: &Locale) -> (String, bool) {
    let toks = &s.toks;
    let is_digit = |t: &Tok| matches!(t, Tok::Digit(_));
    if let Some(slash) = toks.iter().position(|t| *t == Tok::Slash).filter(|i| toks[..*i].iter().any(is_digit)) {
        return fraction(toks, slash, v, l);
    }
    let exp_at = toks.iter().position(|t| matches!(t, Tok::Exp(_))).unwrap_or(toks.len());
    let point = toks[..exp_at].iter().position(|t| *t == Tok::Point).unwrap_or(exp_at);
    let places = toks[..point].iter().filter(|t| is_digit(t)).count();
    let decimals = toks[point..exp_at].iter().filter(|t| is_digit(t)).count();
    let mut v = v;
    let (mut group, mut thousands) = (false, 0);
    for (i, t) in toks[..exp_at].iter().enumerate() {
        match t {
            Tok::Percent => v *= 100.0,
            // a comma between two digits groups them; one after the last divides by a thousand
            Tok::Comma if i < point && toks[i..point].iter().any(is_digit) => group |= toks[..i].iter().any(is_digit),
            Tok::Comma if toks[..i].iter().any(is_digit) && !toks[i..exp_at].iter().any(is_digit) => thousands += 1,
            _ => {}
        }
    }
    v /= 1000f64.powi(thousands);
    let mut exp = 0i32;
    if exp_at < toks.len() && v > 0.0 {
        // the exponent goes up in steps of as many as there are places before the point
        let step = places.max(1) as i32;
        let scale = |v: f64, exp: i32| if exp.abs() > 300 { v / 10f64.powi(exp / 2) / 10f64.powi(exp - exp / 2) } else { v / 10f64.powi(exp) };
        let ten = format!("{v:.14e}").split_once('e').and_then(|(_, x)| x.parse::<i32>().ok()).unwrap_or(0);
        exp = ten.div_euclid(step) * step;
        if fixed(scale(v, exp), decimals).0.len() > step as usize {
            exp += step;
        }
        v = scale(v, exp);
    }
    let (int, frac) = fixed(v, decimals);
    let zero = !int.bytes().chain(frac.bytes()).any(|b| b != b'0') && !toks.contains(&Tok::General);
    let exp_digits = {
        let n = toks[exp_at..].iter().filter(|t| is_digit(t)).count();
        format!("{:0n$}", exp.abs())
    };

    let mut out = String::new();
    let digit = |out: &mut String, c: char, place: usize| {
        out.push(c);
        if group && place > 0 && place % 3 == 0 {
            out.push_str(&l.group);
        }
    };
    let (mut before, mut after) = (0, 0);
    // the digits in front of the first place, which the number has more of than the format
    let rest = |out: &mut String| {
        for (k, c) in int.chars().take(int.len().saturating_sub(places)).enumerate() {
            digit(out, c, int.len() - 1 - k);
        }
    };
    for (i, t) in toks.iter().enumerate() {
        match t {
            Tok::Digit(kind) if i < point => {
                if before == 0 {
                    rest(&mut out);
                }
                let place = places - 1 - before;
                before += 1;
                if place < int.len() {
                    digit(&mut out, int.as_bytes()[int.len() - 1 - place] as char, place);
                } else if *kind == '0' {
                    digit(&mut out, '0', place);
                }
            }
            Tok::Digit(kind) if i < exp_at => {
                if *kind == '0' || frac.as_bytes()[after..].iter().any(|b| *b != b'0') {
                    out.push(frac.as_bytes()[after] as char);
                }
                after += 1;
            }
            Tok::Point if i == point => {
                if places == 0 {
                    rest(&mut out);
                }
                out.push_str(&l.decimal);
            }
            Tok::Point => out.push('.'),
            Tok::Percent => out.push('%'),
            Tok::Exp(plus) if i == exp_at => {
                out.push('E');
                if exp < 0 {
                    out.push('-');
                } else if *plus {
                    out.push('+');
                }
                out.push_str(&exp_digits);
            }
            Tok::General => out.push_str(&general(v, l)),
            Tok::Slash => out.push('/'),
            Tok::Lit(x) => out.push_str(x),
            Tok::Fill if !out.ends_with(' ') => out.push(' '),
            _ => {}
        }
    }
    (out, zero)
}

/// `# ?/?`: the whole part and a fraction with a denominator of as many digits, or with the one the format names.
fn fraction(toks: &[Tok], slash: usize, v: f64, l: &Locale) -> (String, bool) {
    // the denominator: places, or a number written out (whose zeros read as places)
    let (mut named, mut size, mut end) = (String::new(), 0u32, slash + 1);
    while let Some(t) = toks.get(end) {
        match t {
            Tok::Digit('0') if !named.is_empty() => named.push('0'),
            Tok::Digit(_) => size += 1,
            Tok::Lit(x) if size == 0 && named.is_empty() && x.bytes().all(|b| b.is_ascii_digit()) => named.push_str(x),
            _ => break,
        }
        end += 1;
    }
    // the places of the numerator, those next to the slash; any others are the whole part's
    let top = toks[..slash].iter().rposition(|t| !matches!(t, Tok::Digit(_))).map_or(0, |i| i + 1);
    let first = toks.iter().position(|t| matches!(t, Tok::Digit(_))).unwrap_or(slash);
    let whole_part = first < top;
    let (mut whole, part) = if whole_part { (v.trunc(), v.fract()) } else { (0.0, v) };
    let nearest = |d: u32| ((part * d as f64).round(), d);
    let (mut n, d) = match named.parse::<u32>().ok().filter(|d| *d > 0) {
        Some(d) => nearest(d),
        None => {
            // Excel takes the last convergent of the continued fraction that fits, not the nearest fraction of all: 0.14159 in two
            // digits is 1/7, where 14/99 is nearer
            let most = 10f64.powi(size.clamp(1, 3) as i32);
            let ((mut n0, mut d0), (mut n1, mut d1)) = ((1.0, 0.0), (part.trunc(), 1.0));
            let mut left = part.fract();
            while left > 1e-9 {
                let x = 1.0 / left;
                let (n2, d2) = (x.trunc() * n1 + n0, x.trunc() * d1 + d0);
                if d2 >= most {
                    break;
                }
                ((n0, d0), (n1, d1)) = ((n1, d1), (n2, d2));
                left = x.fract();
            }
            (n1, d1 as u32)
        }
    };
    if whole_part && n == d as f64 {
        whole += 1.0;
        n = 0.0;
    }
    let mut out = String::new();
    let lits = |out: &mut String, toks: &[Tok]| toks.iter().for_each(|t| if let Tok::Lit(x) = t { out.push_str(x) });
    lits(&mut out, &toks[..first]);
    if whole > 0.0 || (whole_part && n == 0.0) {
        out.push_str(&general(whole, l));
    }
    if n > 0.0 || !whole_part {
        if whole > 0.0 {
            out.push(' ');
        }
        out.push_str(&format!("{}/{d}", general(n, l)));
    }
    lits(&mut out, &toks[end.min(toks.len())..]);
    (out, whole == 0.0 && n == 0.0)
}

/// A day and time in its section; `None` for one Excel has no date for.
fn date(s: &Section, v: f64, d1904: bool, l: &Locale) -> Option<String> {
    use chrono::Datelike;
    if !(0.0..2_958_466.0).contains(&v) {
        return None;
    }
    let decimals = s.toks.iter().find_map(|t| if let Tok::SubSec(n) = t { Some(*n) } else { None }).unwrap_or(0) as u32;
    let second = 10i64.pow(decimals);
    // (rounded to what is shown of the seconds: a time is a fraction of a day, 12:30 a little less than it)
    let total = (v * 86_400.0 * second as f64).round() as i64;
    let secs = total / second;
    let serial = secs / 86_400 + if d1904 { 1462 } else { 0 };
    // Excel's 1900 has a 29 February, which that year did not have, and a day 0
    let (y, m, d) = match serial {
        0 => (1900, 1, 0),
        60 => (1900, 2, 29),
        n => {
            let start = chrono::NaiveDate::from_ymd_opt(1899, 12, if n < 60 { 31 } else { 30 })?;
            let day = start.checked_add_days(chrono::Days::new(n as u64))?;
            (day.year(), day.month(), day.day())
        }
    };
    let (h, min, sec) = (secs / 3600 % 24, secs / 60 % 60, secs % 60);
    let twelve = s.toks.iter().any(|t| matches!(t, Tok::AmPm(_)));
    let name = |own: &[String], english: &[&str], i: usize, short: bool| {
        if s.english { english_name(english, i, short) } else { own.get(i).cloned().unwrap_or_else(|| english_name(english, i, short)) }
    };
    let two = |n: i64, count: usize| if count > 1 { format!("{n:02}") } else { n.to_string() };
    let weekday = ((serial + 5) % 7) as usize;
    let mut out = String::new();
    for t in &s.toks {
        match t {
            Tok::Date('y', n) => out.push_str(&if *n <= 2 { format!("{:02}", y % 100) } else { y.to_string() }),
            Tok::Date('m', n) => out.push_str(&match n {
                1 | 2 => two(m as i64, *n),
                3 => name(&l.months_short, &MONTHS, m as usize - 1, true),
                5 => name(&l.months, &MONTHS, m as usize - 1, false).chars().take(1).collect(),
                _ => name(&l.months, &MONTHS, m as usize - 1, false),
            }),
            Tok::Date('d', n) => out.push_str(&match n {
                1 | 2 => two(d as i64, *n),
                3 => name(&l.days_short, &DAYS, weekday, true),
                _ => name(&l.days, &DAYS, weekday, false),
            }),
            Tok::Date('h', n) => out.push_str(&two(if twelve { (h + 11) % 12 + 1 } else { h }, *n)),
            Tok::Date('n', n) => out.push_str(&two(min, *n)),
            Tok::Date(_, n) => out.push_str(&two(sec, *n)),
            Tok::Elapsed(unit, n) => {
                let whole = match unit {
                    'h' => secs / 3600,
                    'm' => secs / 60,
                    _ => secs,
                };
                out.push_str(&format!("{whole:0n$}"));
            }
            Tok::SubSec(n) => out.push_str(&format!("{}{:0n$}", l.decimal, total % second)),
            Tok::AmPm(long) => out.push_str(match (h < 12, long) {
                (true, true) => "AM",
                (false, true) => "PM",
                (true, false) => "A",
                (false, false) => "P",
            }),
            Tok::Slash => out.push_str(&l.date_sep),
            Tok::Lit(x) => out.push_str(x),
            Tok::Point => out.push('.'),
            Tok::Comma => out.push(','),
            Tok::Digit(c) => out.push(*c),
            Tok::Fill if !out.ends_with(' ') => out.push(' '),
            _ => {}
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Belgian Dutch, with the separators the Excel had that the table below comes from.
    pub(crate) fn dutch() -> Locale {
        let list = |s: &str| s.split(' ').map(str::to_string).collect::<Vec<_>>();
        Locale {
            decimal: ".".into(),
            group: " ".into(),
            date_sep: "/".into(),
            months: list("januari februari maart april mei juni juli augustus september oktober november december"),
            months_short: list("jan feb mrt apr mei jun jul aug sep okt nov dec"),
            days: list("maandag dinsdag woensdag donderdag vrijdag zaterdag zondag"),
            days_short: list("ma di wo do vr za zo"),
            short_date: excel_pattern("d/MM/yyyy"),
            long_date: excel_pattern("dddd d MMMM yyyy"),
            long_time: excel_pattern("HH:mm:ss"),
        }
    }

    /// What Excel itself showed for a workbook with these formats and values: `code|value|<text>`, a built-in format as `#id`, and
    /// `~` for the room that lines a value up in its column.
    const EXCEL: &str = r###"General|0.30000000000000004|<0.3>
General|1234567.891|<1234567.891>
General|123456789.123456|<123456789.1>
General|0.333333333333333|<0.333333333>
General|12345678901|<12345678901>
General|0.00001234|<0.00001234>
General|-12.5|<-12.5>
General|1E+20|<1E+20>
General|1234567890.55|<1234567891>
General|0|<0>
0|12.5|<13>
0|-0.4|<0>
0.00|1.005|<1.01>
0.00|-0.001|<0.00>
#,##0|1234567.8|<1 234 568>
#,##0|12|<12>
#,##0.00|1234.5|<1 234.50>
#,##0.00|-1234.5|<-1 234.50>
#,###|0|<>
0%|0.25|<25%>
0.0%|0.145|<14.5%>
0.00%|1.23456|<123.46%>
0.00E+00|12345.678|<1.23E+04>
0.00E+00|0.00012|<1.20E-04>
0.00E+00|0|<0.00E+00>
##0.0E+0|12345.678|<12.3E+3>
0E-0|1200|<1E3>
# ?/?|2.75|<2 3/4>
# ?/?|3|<3~>
# ?/?|0.5|< 1/2>
# ??/??|3.14159|<3  1/7 >
# ?/8|1.5|<1 4/8>
# ?/?|-2.5|<-2 1/2>
#,##0 ;(#,##0)|-1234|<(1 234)>
#,##0.00_);[Red](#,##0.00)|-1234.5|<(1 234.50)>
"€" #,##0.00|1234.5|<€ 1 234.50>
[$€-413] #,##0.00|1234.5|<€ 1 234.50>
[$€-413] #,##0.00;[$€-413] -#,##0.00|-1234.5|<€ -1 234.50>
_ [$€-813] * #,##0.00_ ;_ [$€-813] * -#,##0.00_ ;_ [$€-813] * "-"??_ ;_ @_ |1234.5|< €~1 234.50 >
_ [$€-813] * #,##0.00_ ;_ [$€-813] * -#,##0.00_ ;_ [$€-813] * "-"??_ ;_ @_ |-1234.5|< €~-1 234.50 >
_ [$€-813] * #,##0.00_ ;_ [$€-813] * -#,##0.00_ ;_ [$€-813] * "-"??_ ;_ @_ |0|< €~-~>
#,##0.00\ "€"|1234.5|<1 234.50 €>
[$USD] 0.00|3|<USD 3.00>
0" km"|12.4|<12 km>
#,##0,|1234567|<1 235>
0.0,,"M"|1234567|<1.2M>
000-00-0000|123456789|<123-45-6789>
00000|42|<00042>
0;-0;;@|0|<>
[<100]0.0;[>=100]0|12.34|<12.3>
[<100]0.0;[>=100]0|123.4|<123>
[<100]0.0;0|-5.25|<-5.3>
[>=1000]0.0,"k";0|1500|<1.5k>
[Red][<0]0;0|-3|<3>
#.##|0.5|<.5>
#.##|12|<12.>
0.0##|1.5|<1.5>
0.???|1.5|<1.5  >
General" st"|3.5|<3.5 st>
@|3.5|<3.5>
0;0|-7|<7>
"abc"|5|<abc>
+0;-0;0|7|<+7>
m/d/yyyy|46378|<12/22/2026>
dd/mm/yyyy|46378|<22/12/2026>
yyyy-mm-dd|46378|<2026-12-22>
d mmmm yyyy|46378|<22 december 2026>
[$-409]d mmmm yyyy|46378|<22 December 2026>
[$-413]d mmmm yyyy;@|46378|<22 december 2026>
ddd d mmm yy|46378|<di 22 dec 26>
dddd|46378|<dinsdag>
mmmmm|46378|<d>
yyyy-mm-dd|59|<1900-02-28>
yyyy-mm-dd|60|<1900-02-29>
yyyy-mm-dd|61|<1900-03-01>
yyyy-mm-dd|0|<1900-01-00>
yyyy-mm-dd|1|<1900-01-01>
m/d|46378|<12/22>
d.m.yyyy|46378|<22.12.2026>
YYYY-MM-DD|46378|<2026-12-22>
d-mmm-yy|46378|<22-dec-26>
mmm-yy|46378|<dec-26>
h:mm|0.5625|<13:30>
h:mm|0.52345|<12:33>
h:mm|0.999999|<0:00>
h:mm AM/PM|0.5625|<1:30 PM>
h:mm AM/PM|0.01|<12:14 AM>
h A/P|0.75|<6 P>
hh:mm:ss|0.999999|<00:00:00>
h:mm:ss|0.52345|<12:33:46>
mm:ss.0|0.0123456|<17:46.7>
[h]:mm|1.75|<42:00>
[h]:mm:ss|2.5|<60:00:00>
[mm]:ss|0.0625|<90:00>
[s]|0.01|<864>
yyyy-mm-dd hh:mm|46378.75|<2026-12-22 18:00>
d/m/yy h:mm|46378.75|<22/12/26 18:00>
[$-F800]dddd\,\ mmmm\ dd\,\ yyyy|46378|<dinsdag 22 december 2026>
[$-F400]h:mm:ss\ AM/PM|0.5625|<13:30:00>
#1|-1234.567|<-1235>
#2|-1234.567|<-1234.57>
#3|-1234.567|<-1 235>
#4|-1234.567|<-1 234.57>
#9|-1234.567|<-123457%>
#10|-1234.567|<-123456.70%>
#11|-1234.567|<-1.23E+03>
#12|-1234.567|<-1234 4/7>
#13|-1234.567|<-1234 55/97>
#14|46378.5234|<22/12/2026>
#15|46378.5234|<22/dec/26>
#16|46378.5234|<22/dec>
#17|46378.5234|<dec/26>
#18|46378.5234|<12:33 PM>
#19|46378.5234|<12:33:42 PM>
#20|46378.5234|<12:33>
#21|46378.5234|<12:33:42>
#22|46378.5234|<22/12/2026 12:33>
#37|-1234.567|<-1 235>
#38|-1234.567|<-1 235>
#39|-1234.567|<-1 234.57>
#40|-1234.567|<-1 234.57>
#45|46378.5234|<33:42>
#46|46378.5234|<1113084:33:42>
#47|46378.5234|<33:41.8>
#48|-1234.567|<-1.2E+3>
#49|-1234.567|<-1234.567>"###;

    #[test]
    fn numbers_and_dates_are_written_as_excel_writes_them() {
        let l = dutch();
        let squeeze = |s: &str| s.replace('~', " ").split_whitespace().collect::<Vec<_>>().join(" ");
        let mut wrong = Vec::new();
        for line in EXCEL.lines() {
            let (rest, want) = line.rsplit_once('|').unwrap();
            let (code, value) = rest.rsplit_once('|').unwrap();
            let f = match code.strip_prefix('#').and_then(|id| id.parse().ok()) {
                Some(id) => Format::builtin(id, &l),
                None => Format::new(code, &l),
            };
            let got = f.show(value.parse().unwrap(), false, &l);
            if squeeze(&got) != squeeze(want.trim_start_matches('<').trim_end_matches('>')) {
                wrong.push(format!("{line} got <{got}>"));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// Excel fills a cell with `####` for a date before 1900 or after 9999, and shortens a long number (an article number, say) to
    /// 1.23457E+11. The preview shows the number.
    #[test]
    fn what_excel_cannot_show_is_the_number_itself() {
        let l = dutch();
        assert_eq!(Format::new("yyyy", &l).show(-5.0, false, &l), "-5");
        assert_eq!(Format::new("yyyy-mm-dd", &l).show(3_000_000.0, false, &l), "3000000");
        assert_eq!(Format::new("General", &l).show(123_456_789_012.0, false, &l), "123456789012");
    }

    #[test]
    fn a_workbook_that_counts_its_days_from_1904() {
        let l = dutch();
        assert_eq!(Format::new("yyyy-mm-dd", &l).show(0.0, true, &l), "1904-01-01");
        assert_eq!(Format::new("[h]:mm", &l).show(1.5, true, &l), "36:00");
    }

    #[test]
    fn a_broken_format_does_not_panic() {
        let l = dutch();
        for code in ["", ";", ";;;;;", "[", "[$", "\"abc", "\\", "_", "*", "0.0.0", "E+", "/", "?/", "/?", "# ?/0", "[<x]0", "[h", ".", ",", "%%%", "0E+", "AM/P", "é", "[$€"] {
            for v in [0.0, -1.5, 1e300, 1e-300, 46378.5] {
                Format::new(code, &l).show(v, false, &l);
            }
        }
    }

    /// A width from the file went into `format!`, which panics above 65,535 (and a panic ends the program).
    #[test]
    fn a_format_longer_than_excel_takes_is_not_used() {
        let l = dutch();
        let long = 70_000;
        for code in [format!("0E+{}", "0".repeat(long)), format!("[{}]", "h".repeat(long)), format!("0.{}", "0".repeat(long)), "0".repeat(long)] {
            assert_eq!(Format::new(&code, &l).show(1.5, false, &l), "1.5");
        }
        assert_eq!(Format::new(&"0".repeat(255), &l).show(7.0, false, &l).len(), 255);
    }

    #[test]
    fn the_users_own_formats_can_be_read() {
        let l = Locale::user();
        assert!(!l.decimal.is_empty() && l.months.len() == 12 && l.days.len() == 7);
        let d = Format::builtin(14, &l).show(46378.0, false, &l);
        assert!(d.contains("22") && d.contains("26"), "{d}");
    }
}
