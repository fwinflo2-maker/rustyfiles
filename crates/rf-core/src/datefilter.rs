//! `date:today` in a search text: when a file was last changed (issue 5286, as Explorer's search has it).
//!
//! `date:today`, `date:yesterday`, `date:thisweek`, `date:lastweek` (`this week` too), the same with month and year, a day
//! (`date:2026-12-20`, `date:20.12.2026`), a month or a year (`date:2026-12`, `date:2026`), a range (`date:2026-12-01..2026-12-20`,
//! either end may be left out) and `date:>2026-12-01`, `>=`, `<`, `<=`. The words beside it are the name part as before
//! (`rapor ext:pdf date:lastmonth`); two date words must both hold. The Turkish words work as well (`tarih:bugün`).
//!
//! The filter of the open folder and the search of the subfolders on the disk both read a text through this, so the two agree.

use std::sync::atomic::{AtomicU8, Ordering};

use chrono::{Datelike as _, Days, Local, Months, NaiveDate, TimeZone as _};

/// The keyword in the languages whose Explorer we know it from (folded). `modified` and `datemodified` are Explorer's own as well.
const KEYS: [&str; 9] = ["date", "modified", "datemodified", "tarih", "datum", "fecha", "data", "дата", "تاريخ"];

/// The week's first day (0 Monday … 6 Sunday), as the user set it in the system. The app tells it at the start.
static FIRST_DAY: AtomicU8 = AtomicU8::new(0);

pub fn set_first_day_of_week(day: u8) {
    FIRST_DAY.store(day.min(6), Ordering::Relaxed);
}

/// When a file must have been changed: from `from` on, before `to` (ms since 1970, as `Entry::modified_ms`); `None` is no limit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DateRange {
    pub from: Option<i64>,
    pub to: Option<i64>,
}

impl DateRange {
    /// Was a file changed at `modified_ms` in the range? One whose date is not known (0) never is.
    pub fn holds(&self, modified_ms: i64) -> bool {
        modified_ms != 0 && self.from.is_none_or(|f| modified_ms >= f) && self.to.is_none_or(|t| modified_ms < t)
    }
}

/// `text` without its date words, and the range they ask for; `None` when it has none (a date still being typed is a name, as
/// `ext:` is).
pub fn take(text: &str) -> Option<(String, DateRange)> {
    // (the cheap question first: this is asked for every text of a filter)
    if !text.contains(':') {
        return None;
    }
    let (rest, days) = take_days(text, Local::now().date_naive(), FIRST_DAY.load(Ordering::Relaxed))?;
    Some((rest, DateRange { from: days.0.and_then(midnight), to: days.1.and_then(midnight) }))
}

/// The first day in a range and the first one after it.
type Span = (Option<NaiveDate>, Option<NaiveDate>);

fn take_days(text: &str, today: NaiveDate, first_day: u8) -> Option<(String, Span)> {
    let mut rest: Vec<&str> = Vec::new();
    let mut found: Option<Span> = None;
    let mut words = text.split_whitespace().peekable();
    while let Some(word) = words.next() {
        let value = word.split_once(':').filter(|(key, _)| KEYS.contains(&crate::entry::fold_case(key).as_str())).map(|(_, v)| v.trim_start_matches('='));
        let Some(value) = value else {
            rest.push(word);
            continue;
        };
        // ("date:last week", as Explorer writes it: the period is the next word)
        let two = words.peek().and_then(|next| span(&format!("{value}{next}"), today, first_day).filter(|_| ["this", "last", "bu", "geçen", "gecen"].contains(&crate::entry::fold_case(value).as_str())));
        let Some(s) = two.or_else(|| span(value, today, first_day)) else {
            rest.push(word);
            continue;
        };
        if two.is_some() {
            words.next();
        }
        let (from, to) = found.unwrap_or_default();
        // (`None` is smaller than any day: right for the start of a range, not for its end)
        found = Some((from.max(s.0), match (to, s.1) { (Some(a), Some(b)) => Some(a.min(b)), (a, b) => a.or(b) }));
    }
    found.map(|s| (rest.join(" "), s))
}

/// What the value of a date word means; `None` for one that is no date.
fn span(value: &str, today: NaiveDate, first_day: u8) -> Option<Span> {
    let one = |v: &str| period(v, today, first_day);
    if let Some((a, b)) = value.split_once("..") {
        let from = if a.is_empty() { None } else { Some(one(a)?.0) };
        let to = if b.is_empty() { None } else { Some(one(b)?.1) };
        return (from.is_some() || to.is_some()).then_some((from, to));
    }
    if let Some(v) = value.strip_prefix(">=") {
        return Some((Some(one(v)?.0), None));
    }
    if let Some(v) = value.strip_prefix("<=") {
        return Some((None, Some(one(v)?.1)));
    }
    if let Some(v) = value.strip_prefix('>') {
        return Some((Some(one(v)?.1), None));
    }
    if let Some(v) = value.strip_prefix('<') {
        return Some((None, Some(one(v)?.0)));
    }
    one(value).map(|(a, b)| (Some(a), Some(b)))
}

/// A named period, a day, a month or a year: its first day and the first one after it.
fn period(value: &str, today: NaiveDate, first_day: u8) -> Option<(NaiveDate, NaiveDate)> {
    if value.starts_with(|c: char| c.is_ascii_digit()) {
        return written(value);
    }
    let day = |d: NaiveDate| Some((d, d.checked_add_days(Days::new(1))?));
    let week = |d: NaiveDate| {
        let into = (d.weekday().num_days_from_monday() + 7 - u32::from(first_day)) % 7;
        let start = d.checked_sub_days(Days::new(u64::from(into)))?;
        Some((start, start.checked_add_days(Days::new(7))?))
    };
    let word: String = crate::entry::fold_case(value).chars().filter(|c| !matches!(c, '-' | '_')).collect();
    match word.as_str() {
        "today" | "bugün" | "bugun" => day(today),
        "yesterday" | "dün" | "dun" => day(today.pred_opt()?),
        "thisweek" | "buhafta" => week(today),
        "lastweek" | "geçenhafta" | "gecenhafta" => week(today.checked_sub_days(Days::new(7))?),
        "thismonth" | "buay" => month(today.year(), today.month()),
        "lastmonth" | "geçenay" | "gecenay" => {
            let d = today.with_day(1)?.checked_sub_months(Months::new(1))?;
            month(d.year(), d.month())
        }
        // (`fold_case` makes ı an i)
        "thisyear" | "buyil" => year(today.year()),
        "lastyear" | "geçenyil" | "gecenyil" => year(today.year() - 1),
        _ => None,
    }
}

fn month(y: i32, m: u32) -> Option<(NaiveDate, NaiveDate)> {
    let start = NaiveDate::from_ymd_opt(y, m, 1)?;
    Some((start, start.checked_add_months(Months::new(1))?))
}

fn year(y: i32) -> Option<(NaiveDate, NaiveDate)> {
    Some((NaiveDate::from_ymd_opt(y, 1, 1)?, NaiveDate::from_ymd_opt(y + 1, 1, 1)?))
}

/// `2026`, `2026-12`, `2026-12-20` (also with dots or slashes) and `20.12.2026`. Not `12/20/2026`: whether that is a month or a day
/// first depends on the reader.
fn written(value: &str) -> Option<(NaiveDate, NaiveDate)> {
    let parts: Vec<&str> = value.split(['-', '.', '/']).collect();
    let n = |i: usize| parts[i].parse::<u32>().ok();
    let year_first = parts[0].len() == 4;
    match parts.len() {
        1 if year_first => year(n(0)? as i32),
        2 if year_first => month(n(0)? as i32, n(1)?),
        3 => {
            let d = if year_first {
                NaiveDate::from_ymd_opt(n(0)? as i32, n(1)?, n(2)?)?
            } else if parts[2].len() == 4 && value.contains('.') {
                NaiveDate::from_ymd_opt(n(2)? as i32, n(1)?, n(0)?)?
            } else {
                return None;
            };
            Some((d, d.succ_opt()?))
        }
        _ => None,
    }
}

/// The day's first moment here. (Where the clocks go forward at midnight there is no 00:00: the day begins at 01:00.)
fn midnight(d: NaiveDate) -> Option<i64> {
    (0..=2).find_map(|h| Local.from_local_datetime(&d.and_hms_opt(h, 0, 0)?).earliest()).map(|t| t.timestamp_millis())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> Option<NaiveDate> {
        NaiveDate::from_ymd_opt(y, m, day)
    }

    /// Thursday, 24 December 2026.
    fn days(text: &str) -> Option<(String, Span)> {
        take_days(text, d(2026, 12, 24).unwrap(), 0)
    }

    fn only(text: &str) -> Span {
        let (rest, s) = days(text).unwrap_or_else(|| panic!("{text} is a date"));
        assert_eq!(rest, "", "{text}");
        s
    }

    #[test]
    fn the_named_periods() {
        assert_eq!(only("date:today"), (d(2026, 12, 24), d(2026, 12, 25)));
        assert_eq!(only("date:yesterday"), (d(2026, 12, 23), d(2026, 12, 24)));
        assert_eq!(only("date:thisweek"), (d(2026, 12, 21), d(2026, 12, 28)));
        assert_eq!(only("date:lastweek"), (d(2026, 12, 14), d(2026, 12, 21)));
        assert_eq!(only("date:thismonth"), (d(2026, 12, 1), d(2027, 1, 1)));
        assert_eq!(only("date:lastmonth"), (d(2026, 11, 1), d(2026, 12, 1)));
        assert_eq!(only("date:thisyear"), (d(2026, 1, 1), d(2027, 1, 1)));
        assert_eq!(only("date:lastyear"), (d(2025, 1, 1), d(2026, 1, 1)));
        // as Explorer writes them, and in Turkish
        assert_eq!(only("DateModified:=last week"), only("date:lastweek"));
        assert_eq!(only("date:This-Month"), only("date:thismonth"));
        assert_eq!(only("tarih:bugün"), only("date:today"));
        assert_eq!(only("Tarih:geçen yıl"), only("date:lastyear"));
        // the month before January, and from the 31st
        assert_eq!(take_days("date:lastmonth", d(2026, 1, 31).unwrap(), 0).unwrap().1, (d(2025, 12, 1), d(2026, 1, 1)));
    }

    #[test]
    fn a_week_begins_on_the_users_first_day() {
        let sunday = d(2026, 12, 27).unwrap();
        assert_eq!(take_days("date:thisweek", sunday, 0).unwrap().1.0, d(2026, 12, 21), "Monday first");
        assert_eq!(take_days("date:thisweek", sunday, 6).unwrap().1.0, d(2026, 12, 27), "Sunday first");
        assert_eq!(take_days("date:thisweek", sunday, 5).unwrap().1.0, d(2026, 12, 26), "Saturday first");
    }

    #[test]
    fn written_dates_and_ranges() {
        assert_eq!(only("date:2026-12-20"), (d(2026, 12, 20), d(2026, 12, 21)));
        assert_eq!(only("date:20.12.2026"), only("date:2026-12-20"));
        assert_eq!(only("date:2026-12"), (d(2026, 12, 1), d(2027, 1, 1)));
        assert_eq!(only("date:2025"), (d(2025, 1, 1), d(2026, 1, 1)));
        assert_eq!(only("date:2026-12-01..2026-12-20"), (d(2026, 12, 1), d(2026, 12, 21)), "the last day counts");
        assert_eq!(only("date:2026-12-01.."), (d(2026, 12, 1), None));
        assert_eq!(only("date:..lastmonth"), (None, d(2026, 12, 1)));
        assert_eq!(only("date:>2026-12-01"), (d(2026, 12, 2), None));
        assert_eq!(only("date:>=2026-12-01"), (d(2026, 12, 1), None));
        assert_eq!(only("date:<2026"), (None, d(2026, 1, 1)));
        assert_eq!(only("date:<=2026"), (None, d(2027, 1, 1)));
        // two words: both hold
        assert_eq!(only("date:>=2026-12-01 date:<2026-12-10"), (d(2026, 12, 1), d(2026, 12, 10)));
        assert_eq!(only("date:<2026-12-10 date:thisyear"), (d(2026, 1, 1), d(2026, 12, 10)));
    }

    #[test]
    fn the_other_words_stay() {
        assert_eq!(days("rapor date:today ext:pdf").unwrap().0, "rapor ext:pdf");
        assert_eq!(days("date:today week").unwrap().0, "week");
        // no date, or one still being typed: words of the name
        for text in ["", "rapor", "date", "date:", "date:tod", "date:2026-13", "date:2026-02-30", "date:12/20/2026", "date:..", "update:today", "ext:pdf", "date:last", "date:20"] {
            assert_eq!(days(text), None, "{text}");
        }
    }

    #[test]
    fn a_range_is_from_midnight_to_midnight() {
        let (_, r) = take("date:2026-12-20").unwrap();
        let at = |day, h, m, s| Local.with_ymd_and_hms(2026, 12, day, h, m, s).earliest().unwrap().timestamp_millis();
        assert!(r.holds(at(20, 0, 0, 0)) && r.holds(at(20, 23, 59, 59)));
        assert!(!r.holds(at(19, 23, 59, 59)) && !r.holds(at(21, 0, 0, 0)));
        assert!(!take("date:<2026").unwrap().1.holds(0), "a file whose date is not known is in no range");
        assert!(take("rapor").is_none());
    }
}
