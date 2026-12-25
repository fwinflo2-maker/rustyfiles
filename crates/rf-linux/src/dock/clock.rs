//! The right island's clock on Linux: the two lines (time above, date below) from the local time and the user's locale.
//!
//! The pattern filler is the same Windows pattern syntax the dock uses on Windows (`HH:mm`, `h:mm tt`, `dd.MM.yyyy`); the
//! Linux clock gives sensible defaults when the locale does not name a pattern.

use chrono::Local;

/// A moment of local time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockTime {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub millisecond: u16,
}

/// The two lines under each other in the island (time above, date below), right aligned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClockLines {
    pub time: String,
    pub date: String,
}

/// A locale's formats: Windows patterns plus the words for before and after noon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClockFormats {
    pub time: String,
    pub date: String,
    pub am: String,
    pub pm: String,
}

impl Default for ClockFormats {
    /// What a machine without readable locale data shows: 24 hour time and a day-first date.
    fn default() -> Self {
        ClockFormats { time: "HH:mm".into(), date: "dd.MM.yyyy".into(), am: "AM".into(), pm: "PM".into() }
    }
}

/// Locale day-of-week and month names (`0 = Monday .. 6 = Sunday`, `0 = January .. 11 = December`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocaleNames {
    pub days_full: [String; 7],
    pub days_short: [String; 7],
    pub months_full: [String; 12],
    pub months_short: [String; 12],
}

impl Default for LocaleNames {
    fn default() -> Self {
        Self {
            days_full: ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"].map(String::from),
            days_short: ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"].map(String::from),
            months_full: ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"].map(String::from),
            months_short: ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"].map(String::from),
        }
    }
}

/// Day of week for a Gregorian calendar date, `0 = Monday .. 6 = Sunday` (Sakamoto's algorithm).
pub fn weekday_mon0(year: u16, month: u8, day: u8) -> usize {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let m = (month as usize).clamp(1, 12);
    let d = i32::from(day.clamp(1, 31));
    let mut y = i32::from(year);
    if m < 3 {
        y -= 1;
    }
    let sun0 = (y + y / 4 - y / 100 + y / 400 + T[m - 1] + d).rem_euclid(7) as usize;
    (sun0 + 6) % 7
}

/// Fills a Windows time or date pattern. Understood: `d dd` (day), `M MM` (month number), `y yy yyyy` (year), `h hh` (12 hour
/// clock), `H HH` (24 hour clock), `m mm`, `s ss`, `t tt` (first letter of, or the whole AM / PM word) and `'quoted text'`.
pub fn format_pattern(pattern: &str, t: &ClockTime, am: &str, pm: &str) -> String {
    format_pattern_named(pattern, t, am, pm, None)
}

/// Like [`format_pattern`], resolving `ddd`/`dddd` (short/full weekday) and `MMM`/`MMMM` (short/full month) when `names` is given.
pub fn format_pattern_named(pattern: &str, t: &ClockTime, am: &str, pm: &str, names: Option<&LocaleNames>) -> String {
    let chars: Vec<char> = pattern.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\'' {
            i += 1;
            while i < chars.len() {
                if chars[i] == '\'' {
                    if chars.get(i + 1) == Some(&'\'') {
                        out.push('\'');
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                out.push(chars[i]);
                i += 1;
            }
            continue;
        }
        if !matches!(c, 'd' | 'M' | 'y' | 'h' | 'H' | 'm' | 's' | 't') {
            out.push(c);
            i += 1;
            continue;
        }
        let mut n = 1;
        while chars.get(i + n) == Some(&c) {
            n += 1;
        }
        let hour12 = if t.hour.is_multiple_of(12) { 12 } else { t.hour % 12 };
        let two = |v: u32| format!("{v:02}");
        match c {
            'd' => match (n, names) {
                (1, _) => out.push_str(&t.day.to_string()),
                (3, Some(ln)) => out.push_str(&ln.days_short[weekday_mon0(t.year, t.month, t.day)]),
                (4.., Some(ln)) => out.push_str(&ln.days_full[weekday_mon0(t.year, t.month, t.day)]),
                _ => out.push_str(&two(t.day as u32)),
            },
            'M' => match (n, names) {
                (1, _) => out.push_str(&t.month.to_string()),
                (3, Some(ln)) => out.push_str(&ln.months_short[(t.month as usize).clamp(1, 12) - 1]),
                (4.., Some(ln)) => out.push_str(&ln.months_full[(t.month as usize).clamp(1, 12) - 1]),
                _ => out.push_str(&two(t.month as u32)),
            },
            'y' => match n {
                1 => out.push_str(&(t.year % 100).to_string()),
                2 => out.push_str(&two((t.year % 100) as u32)),
                _ => out.push_str(&format!("{:04}", t.year)),
            },
            'h' => out.push_str(&if n == 1 { hour12.to_string() } else { two(hour12 as u32) }),
            'H' => out.push_str(&if n == 1 { t.hour.to_string() } else { two(t.hour as u32) }),
            'm' => out.push_str(&if n == 1 { t.minute.to_string() } else { two(t.minute as u32) }),
            's' => out.push_str(&if n == 1 { t.second.to_string() } else { two(t.second as u32) }),
            't' => {
                let word = if t.hour < 12 { am } else { pm };
                if n == 1 {
                    out.extend(word.chars().next());
                } else {
                    out.push_str(word);
                }
            }
            _ => {}
        }
        i += n;
    }
    out
}

/// The two lines for a moment and a locale's formats.
pub fn lines(t: &ClockTime, f: &ClockFormats) -> ClockLines {
    ClockLines { time: format_pattern(&f.time, t, &f.am, &f.pm), date: format_pattern(&f.date, t, &f.am, &f.pm) }
}

/// How long until the minute changes (at least 1 ms, so a timer set from it never fires early and shows the old minute).
pub fn ms_until_next_minute(t: &ClockTime) -> u32 {
    let into = t.second as u32 * 1000 + t.millisecond as u32;
    (60_000 - into.min(59_999)).max(1)
}

/// One of the additional clocks the user configured. Linux has no Windows additional clocks yet.
#[derive(Clone)]
pub struct OtherClock {
    pub name: String,
}

impl OtherClock {
    /// The time on this clock now.
    pub fn now(&self) -> Option<ClockTime> {
        None
    }
}

/// The additional clocks switched on; none on Linux for now.
pub fn other_clocks() -> Vec<OtherClock> {
    Vec::new()
}

fn from_local(dt: chrono::DateTime<Local>) -> ClockTime {
    use chrono::{Datelike, Timelike};
    ClockTime {
        year: dt.year().clamp(0, u16::MAX as i32) as u16,
        month: dt.month() as u8,
        day: dt.day() as u8,
        hour: dt.hour() as u8,
        minute: dt.minute() as u8,
        second: dt.second() as u8,
        millisecond: (dt.nanosecond() / 1_000_000) as u16,
    }
}

/// The user's local time now.
pub fn local_time() -> ClockTime {
    from_local(Local::now())
}

/// The locale's time and date patterns; the dock's defaults when the locale gives nothing usable.
pub fn system_formats() -> ClockFormats {
    ClockFormats::default()
}

/// The full date line for a tooltip.
pub fn long_date() -> Option<String> {
    Some(crate::datefmt::short_date(&Local::now()).unwrap_or_else(|| Local::now().format("%d.%m.%Y").to_string()))
}

/// The user's locale weekday and month names; English defaults for now.
pub fn locale_names() -> LocaleNames {
    LocaleNames::default()
}

fn with_seconds(pattern: &str) -> String {
    if pattern.contains("ss") {
        return pattern.to_string();
    }
    if let Some(pos) = pattern.find("mm") {
        let end = pos + 2;
        return format!("{}:ss{}", &pattern[..end], &pattern[end..]);
    }
    format!("{pattern} ss")
}

/// The two lines of the clock now, with seconds when asked.
pub fn system_lines(seconds: bool) -> ClockLines {
    let mut f = system_formats();
    if seconds {
        f.time = with_seconds(&f.time);
    }
    lines(&local_time(), &f)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(hour: u8, minute: u8) -> ClockTime {
        ClockTime { year: 2026, month: 12, day: 25, hour, minute, second: 0, millisecond: 0 }
    }

    #[test]
    fn patterns_fill_the_time_and_day_of_week() {
        assert_eq!(format_pattern("HH:mm", &t(14, 5), "AM", "PM"), "14:05");
        assert_eq!(format_pattern("h:mm tt", &t(14, 5), "AM", "PM"), "2:05 PM");
        assert_eq!(weekday_mon0(2026, 12, 25), 4);
    }

    #[test]
    fn the_system_clock_writes_a_usable_time_and_date() {
        let lines = system_lines(false);
        assert!(!lines.time.is_empty() && !lines.date.is_empty());
        assert!(!lines.time.contains('%') && !lines.date.contains('%'));
    }

    #[test]
    fn next_change_is_at_the_next_minute() {
        let end = ClockTime { second: 59, millisecond: 999, ..t(1, 1) };
        assert_eq!(ms_until_next_minute(&end), 1);
        let start = ClockTime { second: 0, millisecond: 0, ..t(1, 1) };
        assert_eq!(ms_until_next_minute(&start), 60_000);
    }
}
