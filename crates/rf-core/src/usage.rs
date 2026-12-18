//! The usage widget's data: how much of a Claude or Codex plan's limits is used, read from files on this PC only, and the widget's own
//! settings as they travel to the process that draws it.
//!
//! TWO LIMITS. Both services have a short limit (a rolling window of some hours: five today) and a weekly one. Neither has a limit by
//! the calendar day, so the short one is shown under its real length ("5h") instead of being called daily.
//!
//! WHERE THE NUMBERS COME FROM. No request is made, and no sign-in file or token is read.
//! - Codex writes the limits each answer came with into its session files (`~/.codex/sessions/<year>/<month>/<day>/rollout-*.jsonl`,
//!   the `token_count` events). The newest of them is read, from the end of the file.
//! - Claude Code gives them to its status line command (documented: `rate_limits.five_hour`, `rate_limits.seven_day`). With
//!   `rustyfiles --claude-usage` as that command they are kept in a small file of ours.
//! So the numbers are as fresh as the last answer either program got on this PC.
//!
//! Everything but [`Reader`] is pure and tested.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One limit: how much of it is used, and when it starts again.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Window {
    /// Percent, 0 to 100.
    pub used: f32,
    /// Unix seconds.
    pub resets_at: i64,
    /// The window's length.
    pub minutes: u32,
}

impl Window {
    /// What is used at `now`: nothing once the window has started again, whatever the last answer said.
    pub fn used_at(&self, now: i64) -> f32 {
        if now >= self.resets_at { 0.0 } else { self.used.clamp(0.0, 100.0) }
    }

    /// "5h", "7d".
    pub fn label(&self) -> String {
        if self.minutes >= DAY { format!("{}d", (self.minutes + DAY / 2) / DAY) } else { format!("{}h", (self.minutes + 30) / 60) }
    }
}

const DAY: u32 = 24 * 60;

/// The two limits of one service; `None` while nothing is known about one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Limits {
    pub short: Option<Window>,
    pub weekly: Option<Window>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Usage {
    pub claude: Limits,
    pub codex: Limits,
}

// ---------------------------------------------------------------- the widget's settings

/// Whose limits the widget shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    #[default]
    Both,
    Claude,
    Codex,
}

impl Source {
    pub fn claude(self) -> bool {
        self != Source::Codex
    }
    pub fn codex(self) -> bool {
        self != Source::Claude
    }
}

/// Which of the two limits it shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Which {
    #[default]
    Both,
    Short,
    Weekly,
}

/// How a limit is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Style {
    /// A ring whose line gets thin where the limit is used up, with the percentage in the middle.
    #[default]
    RingPercent,
    Ring,
    BarPercent,
    Bar,
    Percent,
}

/// What is behind it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Background {
    /// A see-through colour. The default: it needs no graphics device, which [`Background::Glass`] does.
    #[default]
    Tint,
    /// HyperGlass, as behind the Dock.
    Glass,
    Solid,
    None,
}

/// Everything the process that draws the widget is told, as one line of JSON on its input.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Params {
    pub source: Source,
    pub which: Which,
    pub style: Style,
    /// Shows what is used; otherwise what is left.
    pub show_used: bool,
    pub background: Background,
    /// 0xRRGGBB; `None`: the theme's.
    pub background_color: Option<u32>,
    /// 0xRRGGBB; `None`: Windows' accent.
    pub accent: Option<u32>,
    /// Percent.
    pub size: u8,
    /// HyperGlass' frost, tint, refraction and saturation.
    pub look: [u8; 4],
}

impl Default for Params {
    fn default() -> Self {
        Params {
            source: Source::default(),
            which: Which::default(),
            style: Style::default(),
            show_used: false,
            background: Background::default(),
            background_color: None,
            accent: None,
            size: 100,
            look: [52, 50, 67, 62],
        }
    }
}

impl Params {
    pub fn line(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    pub fn parse(line: &str) -> Option<Params> {
        serde_json::from_str(line.trim()).ok()
    }
}

// ---------------------------------------------------------------- Claude Code

/// The limits in what Claude Code gives its status line command. `None` when it has none (before the session's first answer, or
/// without a subscription).
pub fn claude_limits(json: &str) -> Option<Limits> {
    let v: Value = serde_json::from_str(json).ok()?;
    let limits = v.get("rate_limits")?;
    let window = |name: &str, minutes: u32| {
        let w = limits.get(name)?;
        Some(Window { used: w.get("used_percentage")?.as_f64()? as f32, resets_at: w.get("resets_at")?.as_i64()?, minutes })
    };
    let l = Limits { short: window("five_hour", 5 * 60), weekly: window("seven_day", 7 * DAY) };
    (l != Limits::default()).then_some(l)
}

/// What is kept after a status line call brought `new`. Several sessions call it, and an idle one repeats the numbers of its own last
/// answer: within one window usage only grows, so the larger number is the newer one.
pub fn merge(old: Limits, new: Limits, now: i64) -> Limits {
    let one = |old: Option<Window>, new: Option<Window>| match (old, new) {
        (Some(o), Some(n)) if n.resets_at <= now && o.resets_at > now => Some(o),
        (Some(o), Some(n)) if (o.resets_at - n.resets_at).abs() <= SAME_WINDOW => Some(if o.used > n.used { o } else { n }),
        (o, n) => n.or(o),
    };
    Limits { short: one(old.short, new.short), weekly: one(old.weekly, new.weekly) }
}

/// Two reset times this close (seconds) are the same window's.
const SAME_WINDOW: i64 = 120;

/// The status line Claude Code shows for it: "5h 23% · 7d 41%".
pub fn status_text(l: &Limits, now: i64) -> String {
    [l.short, l.weekly].iter().flatten().map(|w| format!("{} {}%", w.label(), w.used_at(now).round() as u32)).collect::<Vec<_>>().join(" · ")
}

/// Takes one status line call: keeps its limits in `file` and answers with the line to print.
pub fn take_status(file: &Path, json: &str, now: i64) -> String {
    let old = read_limits(file).unwrap_or_default();
    let kept = claude_limits(json).map_or(old, |new| merge(old, new, now));
    if kept != old
        && let Ok(text) = serde_json::to_string(&kept)
    {
        // (Claude Code ends a call that a newer one overtakes: written beside and renamed, the file is never half of itself)
        let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, file)).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }
    status_text(&kept, now)
}

fn read_limits(file: &Path) -> Option<Limits> {
    serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()
}

// ---------------------------------------------------------------- Codex

/// The last limits in the end of a Codex session file, with the time they were written (ISO 8601 in UTC, so the texts compare as the
/// times do). The first line may be cut: it does not parse and is passed over.
pub fn codex_limits(tail: &str) -> Option<(String, Limits)> {
    tail.lines().rev().filter(|l| l.contains("\"rate_limits\"")).find_map(|line| {
        let v: Value = serde_json::from_str(line).ok()?;
        let payload = v.get("payload")?;
        if payload.get("type")?.as_str()? != "token_count" {
            return None;
        }
        let limits = payload.get("rate_limits")?;
        // (a model with a limit of its own reports that one under another id)
        if limits.get("limit_id").and_then(Value::as_str).is_some_and(|id| id != "codex") {
            return None;
        }
        let mut out = Limits::default();
        // sorted by their length, not by their names: a plan may have only a weekly one, and then that is the "primary"
        for name in ["primary", "secondary"] {
            let Some(w) = limits.get(name).and_then(codex_window) else { continue };
            if w.minutes > DAY { out.weekly = Some(w) } else { out.short = Some(w) }
        }
        (out != Limits::default()).then(|| (v.get("timestamp").and_then(Value::as_str).unwrap_or_default().to_string(), out))
    })
}

fn codex_window(w: &Value) -> Option<Window> {
    Some(Window { used: w.get("used_percent")?.as_f64()? as f32, resets_at: w.get("resets_at")?.as_i64()?, minutes: w.get("window_minutes")?.as_u64()? as u32 })
}

/// How many day folders and how many of their newest files are looked at: several sessions may be open, and one that was resumed goes on
/// in the file of the day it was started.
const DAYS: usize = 7;
const FILES: usize = 4;
/// How much of a file's end is read.
const TAIL: u64 = 128 * 1024;

type Stamp = (PathBuf, SystemTime, u64);

fn folders_newest_first(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()).collect();
    v.sort_unstable_by(|a, b| b.cmp(a));
    v
}

fn newest_sessions(root: &Path) -> Vec<Stamp> {
    let days = folders_newest_first(root).into_iter().flat_map(|y| folders_newest_first(&y)).flat_map(|m| folders_newest_first(&m)).take(DAYS);
    let mut files: Vec<Stamp> = days
        .flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten())
        .filter(|e| e.path().extension().is_some_and(|x| x == "jsonl"))
        // (asked of the file itself: the folder's own entry keeps the old size and time of a file that is still open)
        .filter_map(|e| std::fs::metadata(e.path()).ok().and_then(|m| Some((e.path(), m.modified().ok()?, m.len()))))
        .collect();
    files.sort_unstable_by(|a, b| b.1.cmp(&a.1));
    files.truncate(FILES);
    files
}

fn tail_of(path: &Path, len: u64) -> std::io::Result<String> {
    let mut f = std::fs::File::open(path)?;
    f.seek(SeekFrom::Start(len.saturating_sub(TAIL)))?;
    let mut bytes = Vec::with_capacity(len.min(TAIL) as usize);
    f.take(TAIL).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Reads both services' limits, a file again only after it changed. It keeps no text: only the numbers and the files' dates.
pub struct Reader {
    codex_sessions: PathBuf,
    claude_file: PathBuf,
    seen: Vec<Stamp>,
    usage: Usage,
}

impl Reader {
    pub fn new(codex_sessions: PathBuf, claude_file: PathBuf) -> Reader {
        Reader { codex_sessions, claude_file, seen: Vec::new(), usage: Usage::default() }
    }

    pub fn read(&mut self, source: Source) -> Usage {
        if source.claude() {
            // (a few dozen bytes: not worth a date)
            self.usage.claude = read_limits(&self.claude_file).unwrap_or_default();
        }
        if source.codex() {
            let now = newest_sessions(&self.codex_sessions);
            if now != self.seen {
                let newest = now.iter().filter_map(|(p, _, len)| codex_limits(&tail_of(p, *len).ok()?)).max_by(|a, b| a.0.cmp(&b.0));
                if let Some((_, l)) = newest {
                    self.usage.codex = l;
                }
                self.seen = now;
            }
        }
        self.usage
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(used: f32, resets_at: i64, minutes: u32) -> Window {
        Window { used, resets_at, minutes }
    }

    #[test]
    fn a_window_that_started_again_is_unused_and_is_named_by_its_length() {
        assert_eq!(w(40.0, 100, 300).used_at(99), 40.0);
        assert_eq!(w(40.0, 100, 300).used_at(100), 0.0);
        assert_eq!(w(140.0, 100, 300).used_at(0), 100.0);
        assert_eq!(w(0.0, 0, 300).label(), "5h");
        assert_eq!(w(0.0, 0, 10080).label(), "7d");
        assert_eq!(w(0.0, 0, 1440).label(), "1d");
    }

    #[test]
    fn claude_limits_come_from_the_status_line_input_and_either_may_be_missing() {
        let both = r#"{"model":{"id":"x"},"rate_limits":{"five_hour":{"used_percentage":23.5,"resets_at":1738425600},"seven_day":{"used_percentage":41,"resets_at":1738857600}}}"#;
        assert_eq!(claude_limits(both), Some(Limits { short: Some(w(23.5, 1738425600, 300)), weekly: Some(w(41.0, 1738857600, 10080)) }));
        let one = r#"{"rate_limits":{"seven_day":{"used_percentage":41,"resets_at":5}}}"#;
        assert_eq!(claude_limits(one), Some(Limits { short: None, weekly: Some(w(41.0, 5, 10080)) }));
        assert_eq!(claude_limits(r#"{"model":{}}"#), None);
        assert_eq!(claude_limits("not json"), None);
    }

    #[test]
    fn an_idle_session_does_not_bring_old_numbers_back() {
        let short = |used, at| Limits { short: Some(w(used, at, 300)), weekly: None };
        assert_eq!(merge(short(40.0, 1000), short(30.0, 1001), 500), short(40.0, 1000), "the same window: usage only grows");
        assert_eq!(merge(short(40.0, 1000), short(45.0, 1000), 500), short(45.0, 1000));
        assert_eq!(merge(short(90.0, 1000), short(2.0, 19000), 1500), short(2.0, 19000), "a new window");
        assert_eq!(merge(short(2.0, 19000), short(90.0, 1000), 1500), short(2.0, 19000), "a session left open since the last window");
        assert_eq!(merge(short(40.0, 1000), Limits::default(), 500), short(40.0, 1000));
    }

    const CODEX: &str = r#"{"timestamp":"2026-12-18T22:58:01.455Z","type":"event_msg","payload":{"type":"token_count","rate_limits":{"limit_id":"codex","primary":{"used_percent":37.0,"window_minutes":300,"resets_at":100},"secondary":{"used_percent":21.0,"window_minutes":10080,"resets_at":200}}}}"#;

    #[test]
    fn codex_limits_are_the_last_ones_in_the_file() {
        let want = Limits { short: Some(w(37.0, 100, 300)), weekly: Some(w(21.0, 200, 10080)) };
        let older = CODEX.replace("37.0", "12.0");
        let talk = r#"{"type":"response_item","payload":{"type":"message","text":"what is \"rate_limits\"?"}}"#;
        let other = CODEX.replace(r#""limit_id":"codex""#, r#""limit_id":"codex_other""#).replace("37.0", "99.0");
        let none = r#"{"type":"event_msg","payload":{"type":"token_count","rate_limits":null}}"#;
        // a cut first line, and after the numbers: a message that names them, another model's, an answer without any
        let text = format!("8,\"rate_limits\":{{}}}}\n{older}\n{CODEX}\n{talk}\n{other}\n{none}\n");
        assert_eq!(codex_limits(&text), Some(("2026-12-18T22:58:01.455Z".to_string(), want)));
        assert_eq!(codex_limits(""), None);
    }

    #[test]
    fn a_plan_with_only_a_weekly_limit_shows_it_as_weekly() {
        let only = r#"{"payload":{"type":"token_count","rate_limits":{"primary":{"used_percent":5,"window_minutes":10080,"resets_at":9},"secondary":null}}}"#;
        assert_eq!(codex_limits(only).unwrap().1, Limits { short: None, weekly: Some(w(5.0, 9, 10080)) });
    }

    #[test]
    fn the_reader_takes_the_latest_answer_of_the_open_sessions_and_the_kept_status() {
        let root = std::env::temp_dir().join(format!("rf-usage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (d1, d2) = (root.join("sessions/2026/12/17"), root.join("sessions/2026/12/18"));
        std::fs::create_dir_all(&d1).unwrap();
        std::fs::create_dir_all(&d2).unwrap();
        // the resumed session of the day before has the later answer
        std::fs::write(d1.join("rollout-a.jsonl"), CODEX.replace("22:58", "23:30").replace("37.0", "50.0")).unwrap();
        std::fs::write(d2.join("rollout-b.jsonl"), CODEX).unwrap();
        let claude = root.join("claude-usage.json");
        let status = r#"{"rate_limits":{"five_hour":{"used_percentage":23.4,"resets_at":1000},"seven_day":{"used_percentage":41,"resets_at":2000}}}"#;
        assert_eq!(take_status(&claude, status, 500), "5h 23% · 7d 41%");
        assert_eq!(take_status(&claude, "{}", 1500), "5h 0% · 7d 41%", "a call without limits keeps the last ones");

        let mut r = Reader::new(root.join("sessions"), claude);
        let u = r.read(Source::Both);
        assert_eq!(u.codex.short.unwrap().used, 50.0);
        assert_eq!(u.claude.weekly.unwrap().used, 41.0);
        let mut only = Reader::new(root.join("sessions"), root.join("missing.json"));
        assert_eq!(only.read(Source::Claude), Usage::default(), "Codex is not read when it is not shown");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_settings_line_survives_the_pipe() {
        let p = Params { source: Source::Codex, style: Style::Bar, background: Background::Glass, accent: Some(0xF7630C), size: 150, ..Params::default() };
        assert!(!p.line().contains('\n'));
        assert_eq!(Params::parse(&p.line()), Some(p));
        assert_eq!(Params::parse("{}"), Some(Params::default()));
        assert_eq!(Params::parse("nonsense"), None);
    }
}
