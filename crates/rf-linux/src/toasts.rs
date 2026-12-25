//! Notifications on Linux: the pure list model (grouping, order, ages, differences) is shared with the Windows module, while the
//! notification list itself is not read in stage 1 (no desktop notification service binding yet).

use std::fmt;
use std::time::{Duration, Instant};

pub const POLL_EVERY: Duration = Duration::from_secs(2);
pub const PRIVACY_PAGE: &str = "ms-settings:privacy-notifications";
pub const MAX_TITLE: usize = 160;
pub const MAX_BODY: usize = 600;

/// One notification as the panel draws it.
#[derive(Clone, PartialEq, Eq)]
pub struct Toast {
    pub id: u32,
    pub app_id: String,
    pub app: String,
    pub title: String,
    pub body: String,
    pub created: i64,
}

impl fmt::Debug for Toast {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Toast #{} (title {} chars, body {} chars)", self.id, self.title.chars().count(), self.body.chars().count())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RawAccess {
    Allowed,
    Denied,
    Unspecified,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Granted,
    Denied,
    NotAsked,
    Unavailable,
}

pub fn access_of(raw: RawAccess) -> Access {
    match raw {
        RawAccess::Allowed => Access::Granted,
        RawAccess::Denied => Access::Denied,
        RawAccess::Unspecified => Access::NotAsked,
        RawAccess::Failed => Access::Unavailable,
    }
}

impl Access {
    pub fn may_read(self) -> bool {
        self == Access::Granted
    }
}

/// Whether the bell wears its dot: access is there and the list is not empty.
pub fn dot_visible(access: Access, count: usize) -> bool {
    access.may_read() && count > 0
}

/// How many of the listed notifications the panel can show.
pub fn readable_count(ids: impl Iterator<Item = Option<u32>>) -> usize {
    ids.filter(|id| id.is_some()).count()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fake {
    Many,
    Arriving,
    Empty,
    Denied,
    NotAsked,
}

pub fn parse_fake(_v: &str) -> Option<Fake> {
    None
}

pub fn fake_from_env() -> Option<Fake> {
    None
}

pub const REMOVE_ENV: &str = "RUSTYFILES_TOASTS_REMOVE";

pub fn removal_enabled(_fake: Option<Fake>, _env: Option<&str>) -> bool {
    false
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub access: Access,
    pub toasts: Vec<Toast>,
    pub remove_refused: bool,
}

impl Snapshot {
    pub fn empty(access: Access) -> Snapshot {
        Snapshot { access, toasts: Vec::new(), remove_refused: false }
    }

    pub fn removal_offered(&self) -> bool {
        !self.remove_refused && !self.toasts.is_empty()
    }
}

/// The notifications of one program, newest first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub app_id: String,
    pub app: String,
    /// Indices into the list that was grouped.
    pub items: Vec<usize>,
}

pub fn group_key(t: &Toast) -> String {
    if t.app_id.trim().is_empty() { t.app.trim().to_lowercase() } else { t.app_id.trim().to_lowercase() }
}

fn newest_first(a: &Toast, b: &Toast) -> std::cmp::Ordering {
    b.created.cmp(&a.created).then(b.id.cmp(&a.id))
}

/// Groups by program: inside a group the newest first, and the group of the newest notification first.
pub fn group(toasts: &[Toast]) -> Vec<Group> {
    let mut order: Vec<usize> = (0..toasts.len()).collect();
    order.sort_by(|&a, &b| newest_first(&toasts[a], &toasts[b]));
    let mut groups: Vec<(String, Group)> = Vec::new();
    for i in order {
        let key = group_key(&toasts[i]);
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, g)) => g.items.push(i),
            None => groups.push((key, Group { app_id: toasts[i].app_id.clone(), app: toasts[i].app.clone(), items: vec![i] })),
        }
    }
    groups.into_iter().map(|(_, g)| g).collect()
}

/// The ids in the order they are drawn (group after group).
pub fn draw_order(toasts: &[Toast], groups: &[Group]) -> Vec<u32> {
    groups.iter().flat_map(|g| g.items.iter().map(|&i| toasts[i].id)).collect()
}

/// A text cut to what the panel shows: at most `max_lines` non-empty lines and `max_chars` characters in all.
pub fn clamp_text(text: &str, max_lines: usize, max_chars: usize) -> String {
    let mut out = String::new();
    let mut cut = false;
    for (lines, line) in text.split(['\n', '\r']).map(str::trim).filter(|l| !l.is_empty()).enumerate() {
        if lines == max_lines {
            cut = true;
            break;
        }
        if lines > 0 {
            out.push('\n');
        }
        let room = max_chars.saturating_sub(out.chars().count());
        let n = line.chars().count();
        if n > room {
            out.extend(line.chars().take(room.saturating_sub(1)));
            cut = true;
            break;
        }
        out.push_str(line);
    }
    if cut {
        let trimmed = out.trim_end().trim_end_matches('…').len();
        out.truncate(trimmed);
        if !out.is_empty() {
            out.push('…');
        }
    }
    out
}

/// The body as the panel shows it: three lines.
pub fn body_lines(body: &str) -> String {
    clamp_text(body, 3, 240)
}

/// How long ago, as the panel says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ago {
    Now,
    Minutes(u32),
    Hours(u32),
    Yesterday,
    Date,
}

pub fn ago(age_secs: i64, today: i64, then: i64) -> Ago {
    if age_secs < 60 {
        Ago::Now
    } else if age_secs < 3_600 {
        Ago::Minutes((age_secs / 60) as u32)
    } else if age_secs < 86_400 {
        Ago::Hours((age_secs / 3_600) as u32)
    } else if today - then == 1 {
        Ago::Yesterday
    } else {
        Ago::Date
    }
}

pub fn age_of(created: i64, now: i64, today: i64, then: impl FnOnce() -> i64) -> Option<Ago> {
    (created > 0).then(|| ago(now - created, today, then()))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diff {
    pub added: Vec<u32>,
    pub removed: Vec<u32>,
    pub changed: Vec<u32>,
}

impl Diff {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty() && self.changed.is_empty()
    }
}

pub fn diff(old: &[Toast], new: &[Toast]) -> Diff {
    let mut out = Diff::default();
    for n in new {
        match old.iter().find(|o| o.id == n.id) {
            None => out.added.push(n.id),
            Some(o) if o != n => out.changed.push(n.id),
            _ => {}
        }
    }
    for o in old {
        if !new.iter().any(|n| n.id == o.id) {
            out.removed.push(o.id);
        }
    }
    out
}

pub fn keep_cursor(old_order: &[u32], cursor: Option<u32>, new_order: &[u32]) -> Option<u32> {
    let c = cursor?;
    if new_order.contains(&c) {
        return Some(c);
    }
    let at = old_order.iter().position(|&i| i == c)?;
    old_order[at + 1..].iter().chain(old_order[..at].iter().rev()).copied().find(|i| new_order.contains(i)).or_else(|| new_order.first().copied())
}

pub fn unix_from_ticks(ticks: i64) -> i64 {
    ticks.div_euclid(10_000_000) - 11_644_473_600
}

pub fn now_unix() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// The local date and time of a moment, as the clock draws it.
pub fn local_clock(unix: i64) -> Option<crate::dock::clock::ClockTime> {
    use chrono::{Datelike, Timelike};
    let dt = chrono::DateTime::from_timestamp(unix, 0)?.with_timezone(&chrono::Local);
    Some(crate::dock::clock::ClockTime {
        year: u16::try_from(dt.year()).ok()?,
        month: dt.month() as u8,
        day: dt.day() as u8,
        hour: dt.hour() as u8,
        minute: dt.minute() as u8,
        second: dt.second() as u8,
        millisecond: 0,
    })
}

/// The local calendar day of a moment, as a day count.
pub fn local_day(unix: i64) -> i64 {
    local_clock(unix).map_or(0, |t| crate::dock::calendar::days_from_civil(i32::from(t.year), t.month, t.day))
}

/// A removal watch kept for API parity; nothing is removed without a notification service.
pub struct RemoveWatch {
    pending: std::collections::HashSet<u32>,
}

impl Default for RemoveWatch {
    fn default() -> Self {
        RemoveWatch { pending: Default::default() }
    }
}

impl RemoveWatch {
    pub const LOOKS: u8 = 2;

    pub fn asked(&mut self, ids: impl IntoIterator<Item = u32>) {
        self.pending.extend(ids);
    }
    pub fn polled(&mut self, _listed: &[u32]) {}
    pub fn offer(&self) -> bool {
        !self.pending.is_empty()
    }
    pub fn pending(&self) -> bool {
        !self.pending.is_empty()
    }
}

pub mod hint {
    use super::Access;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct DotCount {
        pub access: Access,
        pub count: usize,
    }

    /// The notification count watcher. Never reads anything on Linux in stage 1.
    pub struct Dot {
        _private: (),
    }

    impl Dot {
        pub fn hinted(&self) -> bool {
            false
        }
        pub fn pause(&self, _paused: bool) {}
        pub fn set(&self, _c: DotCount) {}
    }

    pub fn notifications_dir() -> Option<std::path::PathBuf> {
        None
    }

    /// Starts the watcher: no callback runs on Linux in stage 1.
    pub fn start(_callback: impl Fn(DotCount) + Send + 'static) -> Dot {
        Dot { _private: () }
    }
}

pub mod listener {
    use super::Snapshot;
    use std::time::Duration;

    /// The open panel's reader. Dropping it ends the reader on Windows; here it holds nothing.
    pub struct Watch {
        _private: (),
    }

    impl Watch {
        pub fn remove(&self, _id: u32) {}
        pub fn remove_many(&self, _ids: Vec<u32>) {}
        pub fn clear(&self) {}
        pub fn refresh(&self) {}
    }

    /// Starts reading: nothing is read on Linux in stage 1, so the callback never runs.
    pub fn watch(_poll: Duration, _callback: impl Fn(&Snapshot) + Send + 'static) -> Watch {
        Watch { _private: () }
    }

    pub fn count_now() -> Option<(super::Access, usize)> {
        None
    }
}

pub mod mute {
    /// Whether notification banners are enabled. Off on Linux in stage 1 (no notification settings integration).
    pub fn banners_enabled() -> bool {
        false
    }

    /// Switches notification banners. Not supported on Linux yet.
    pub fn set_banners_enabled(_on: bool) -> bool {
        false
    }
}
