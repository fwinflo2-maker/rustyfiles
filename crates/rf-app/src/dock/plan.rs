//! The dock's arithmetic and decisions that need neither a window nor the system: how wide the side islands are, where the items of
//! the middle island lie and what its window shows while the icons are magnified, which weather picture a code gets, how soon the
//! weather is asked again. (The three rectangles and their windows, the magnification, the pointer region, the click decision and the
//! full-screen decision are in `rf_win::dock`.)

use std::time::Duration;

use rf_win::dock::clock::ClockLines;
use rf_win::dock::hover::Slot;
use rf_win::dock::DockItem;
use rf_win::dock::layout::{DOCK_PADDING, ICON_REST, MIDDLE_HEIGHT, Rect, SEPARATOR_WIDTH};
use rf_win::dock::magnify::{self, Frame};
use rf_win::weather::Condition;

// ---- the left island: [Windows logo] [search field] [weather]

/// Space between the island's edge and its first / last item.
pub const SIDE_PAD: f32 = 8.0;
/// The Windows logo button (a square).
pub const LOGO: f32 = 32.0;
/// Gap between the logo and the search field.
pub const LOGO_GAP: f32 = 8.0;
/// The search field.
pub const SEARCH_W: f32 = 220.0;
pub const SEARCH_H: f32 = 32.0;
/// Inside the field's pill: the padding at each side, the search picture and the gap after it (left.rs draws the island's own field
/// from these, and the Start panel's field in the grown glass's row from the same, so that the two are one look).
pub const FIELD_PAD_X: f32 = 12.0;
pub const FIELD_ICON: f32 = 14.0;
pub const FIELD_GAP: f32 = 8.0;
/// What is left of the pill for its text (a test measures the placeholders against it).
#[cfg(test)]
pub const SEARCH_TEXT_ROOM: f32 = SEARCH_W - 2.0 * FIELD_PAD_X - FIELD_ICON - FIELD_GAP;
/// Where the search field's left edge is, from the island's left edge: the padding, the logo and the gap.
pub const SEARCH_LEFT: f32 = SIDE_PAD + LOGO + LOGO_GAP;
/// Gap between the search field and the weather.
pub const WEATHER_GAP: f32 = 12.0;
/// The weather picture and the gap before the temperature.
pub const WEATHER_ICON: f32 = 18.0;
pub const WEATHER_TEXT_GAP: f32 = 6.0;
/// What one character of the temperature takes (14 px text, tabular enough for "12°" and "-3°").
const WEATHER_CHAR: f32 = 8.5;
/// What one character of the condition line under the temperature takes (11 px text). Words are wider than digits, and this is an
/// estimate that errs on the wide side: the text is drawn on one line and cut with an ellipsis rather than ever run into the field.
const WEATHER_SUB_CHAR: f32 = 6.4;
/// The least room the middle island is given (dock units) before the condition line may take any of the display, however few icons it
/// holds at rest: below it the line goes first. With more icons the middle island's own width counts instead.
pub const MIN_MIDDLE_ROOM: f32 = 320.0;
/// How long the last good reading is still shown when the weather from the PC's position cannot be refreshed (two hours: four of the
/// normal 30 minute refreshes). After that the stale number would mislead, and nothing is shown.
pub const STALE_AFTER: Duration = Duration::from_secs(2 * 60 * 60);

/// The weather block's width (the picture, a gap and the text) for the temperature ("12°") and, under it, the condition in words: the picture, a gap and the LONGER of the two
/// lines. Dock units, like every length here: the host multiplies them by the monitor's scale and the dock's size, so the block is the
/// right width at every size.
pub fn weather_width_lines(temp: &str, condition: Option<&str>) -> f32 {
    WEATHER_ICON + WEATHER_TEXT_GAP + weather_text_width(temp, condition)
}

/// The width of the text column of the weather block (the longer of the two lines). The block gives the column exactly this width, so
/// a condition line wider than the estimate is cut with an ellipsis inside it and never pushes into the search field.
pub fn weather_text_width(temp: &str, condition: Option<&str>) -> f32 {
    let top = temp.chars().count() as f32 * WEATHER_CHAR;
    let sub = condition.map_or(0.0, |c| c.chars().count() as f32 * WEATHER_SUB_CHAR);
    top.max(sub)
}

/// The left island's width (logical px): the logo, the search field and, when there is weather, a gap and the weather.
pub fn left_width(weather_text: Option<&str>) -> f32 {
    left_width_lines(weather_text, None)
}

/// [`left_width`] with the condition line under the temperature.
pub fn left_width_lines(temp: Option<&str>, condition: Option<&str>) -> f32 {
    left_width_with(shown_search(rf_win::dock::monitors::Search::Field), temp, condition)
}

/// The left island's width for a search shown as `search` (none: hidden): the padding, the logo, the search with its gap, the
/// weather with its gap, the padding.
pub fn left_width_with(search: Option<rf_win::dock::monitors::Search>, temp: Option<&str>, condition: Option<&str>) -> f32 {
    use rf_win::dock::monitors::Search;
    let search_part = match search {
        Some(Search::Field) => LOGO_GAP + SEARCH_W,
        Some(Search::Button) => LOGO_GAP + SEARCH_BUTTON,
        None => 0.0,
    };
    SIDE_PAD + LOGO + search_part + temp.map_or(0.0, |t| WEATHER_GAP + weather_width_lines(t, condition)) + SIDE_PAD
}

/// The search setting as the dock process runs it (0 field, 1 icon, 2 hidden; set from the settings by the host).
static SEARCH_MODE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn set_search_mode(mode: crate::settings::DockSearch) {
    use crate::settings::DockSearch;
    SEARCH_MODE.store(match mode { DockSearch::Field => 0, DockSearch::Icon => 1, DockSearch::Hidden => 2 }, std::sync::atomic::Ordering::Relaxed);
}

/// How the search shows on a monitor whose room allows `room` (a field, or a button on a narrow secondary monitor), with the setting.
pub fn shown_search(room: rf_win::dock::monitors::Search) -> Option<rf_win::dock::monitors::Search> {
    search_for(
        match SEARCH_MODE.load(std::sync::atomic::Ordering::Relaxed) {
            1 => crate::settings::DockSearch::Icon,
            2 => crate::settings::DockSearch::Hidden,
            _ => crate::settings::DockSearch::Field,
        },
        room,
    )
}

/// [`shown_search`] as a rule: the setting can only make the search smaller than the monitor's room allows.
pub fn search_for(mode: crate::settings::DockSearch, room: rf_win::dock::monitors::Search) -> Option<rf_win::dock::monitors::Search> {
    use crate::settings::DockSearch;
    use rf_win::dock::monitors::Search;
    match mode {
        DockSearch::Field => Some(room),
        DockSearch::Icon => Some(Search::Button),
        DockSearch::Hidden => None,
    }
}

/// The search shrunk to a button on a narrow secondary monitor: as big as the logo, with the search picture in it.
pub const SEARCH_BUTTON: f32 = LOGO;

/// A secondary monitor's left island: the logo and the search (a field, or a button on a narrow monitor), no weather (the weather is
/// the primary monitor's). Dock units.
pub fn left_width_secondary(search: rf_win::dock::monitors::Search) -> f32 {
    let shown = shown_search(search);
    match shown {
        Some(s) if !secondary_logo(shown) => width_without_logo(s),
        _ => left_width_with(shown, None, None),
    }
}

/// The width an island remembers as its last reported one after asking the host for `wanted`: the new one only when the host took
/// it. An island is made before the host holds its dock (`make_islands` runs before `cx.set_global`), so that first width is dropped;
/// remembering it anyway left the dock at the width guessed before the island existed, and the island never asked again because the
/// two agreed (issue 2192: the Start island on the right edge stayed 276 units long instead of 88).
pub fn remembered_width(reported: f32, wanted: f32, taken: bool) -> f32 {
    if taken { wanted } else { reported }
}

/// "Start only on the main screen" (`Settings::dock_start_main_only`, issue 907), as the dock process runs it (set from the settings
/// by the host, like the search's mode).
static START_MAIN_ONLY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_start_main_only(on: bool) {
    START_MAIN_ONLY.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn start_main_only() -> bool {
    START_MAIN_ONLY.load(std::sync::atomic::Ordering::Relaxed)
}

/// Whether a secondary monitor's left island shows the Start button: not with "Start only on the main screen", unless the island
/// would hold nothing at all then (its search hidden too).
pub fn secondary_logo(search: Option<rf_win::dock::monitors::Search>) -> bool {
    !start_main_only() || search.is_none()
}

/// A secondary left island with its search and no Start button: the padding, the search, the padding.
fn width_without_logo(search: rf_win::dock::monitors::Search) -> f32 {
    use rf_win::dock::monitors::Search;
    SIDE_PAD + if search == Search::Field { SEARCH_W } else { SEARCH_BUTTON } + SIDE_PAD
}

/// Whether the condition line may be shown on this display: with it, the middle island must still fit, whole, between the left island
/// (that wide) and the right one. "Whole" is the middle island's own width at rest (more icons, more room), and never less than
/// [`MIN_MIDDLE_ROOM`]. All numbers are dock units: the display's width (work area over the monitor's scale times the dock's size), the
/// right island's width, the middle island's width and the left island's width WITH the line. When the answer is no (a narrow display,
/// a big dock size, many icons) the weather is the picture and the temperature, as before, and the icons keep their size.
pub fn condition_line_fits(display_units: f32, right_units: f32, middle_units: f32, left_units_with_line: f32) -> bool {
    use rf_win::dock::layout::{MARGIN_SIDE, MIN_GAP};
    let others = 2.0 * MARGIN_SIDE + 2.0 * MIN_GAP + right_units + left_units_with_line;
    display_units - others >= middle_units.max(MIN_MIDDLE_ROOM)
}

/// Whether a refresh that failed leaves the last good reading on the screen. Only for the weather from the PC's position: there a miss
/// (Windows has no position yet after a wake or a change of network) is common and passes, so the picture does not flicker away; a
/// typed city keeps the old behaviour (a failed request shows nothing). `since_good` is how long ago the shown reading was fetched
/// (`None`: nothing is shown). A refusal or an unknown place is not a miss and always clears it.
pub fn keeps_last_reading(location: bool, outcome: &rf_win::weather::Outcome, since_good: Option<Duration>) -> bool {
    location && matches!(outcome, rf_win::weather::Outcome::Failed) && since_good.is_some_and(|d| d < STALE_AFTER)
}

// ---- the right island: [network] [volume] | [time / date] [bell]

pub const BUTTON: f32 = 32.0;
pub const RIGHT_GAP: f32 = 4.0;
/// Space around the thin separator.
pub const RIGHT_SEP_GAP: f32 = 8.0;
pub const RIGHT_SEP_HEIGHT: f32 = 20.0;
/// What one character of the clock's lines takes (12 px text).
const CLOCK_CHAR: f32 = 7.0;
/// The clock block is never narrower than a ten character date ("12.11.2026"), so 9:59 -> 10:00 does not move the island.
const CLOCK_MIN_CHARS: usize = 10;
/// Padding inside the clock block, so its click target is not tight around the digits.
pub const CLOCK_PAD: f32 = 8.0;
/// The clock block's height (its click target).
pub const CLOCK_H: f32 = 36.0;

pub fn clock_width(lines: &ClockLines) -> f32 {
    let widest = clock_chars(&lines.time).max(clock_chars(&lines.date)).max(CLOCK_MIN_CHARS as f32);
    widest * CLOCK_CHAR + CLOCK_PAD
}

/// How many clock characters `text` takes. A Chinese, Japanese or Korean character is drawn a whole em wide, about as wide as the
/// text is tall, where a digit is a little over half that: it counts as [`WIDE_CHAR`] digits. Issue 4019: a Chinese date
/// ("2026/12/19 周六") was measured as thirteen digits, so its weekday did not fit and its last character wrapped under the clock.
fn clock_chars(text: &str) -> f32 {
    text.chars().map(|c| if wide(c) { WIDE_CHAR } else { 1.0 }).sum()
}

/// What a full-width character takes, in [`CLOCK_CHAR`]s: an em of 12 px against 7 px.
const WIDE_CHAR: f32 = CLOCK_DATE_SIZE / CLOCK_CHAR;

/// Whether `c` is drawn full-width (East Asian wide and full-width ranges: Hangul Jamo, the CJK blocks with kana and Hangul
/// syllables, compatibility ideographs and forms, full-width forms, and the supplementary ideograph planes).
fn wide(c: char) -> bool {
    matches!(c as u32,
        0x1100..=0x115F | 0x2E80..=0x303E | 0x3041..=0x33FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xA000..=0xA4CF | 0xAC00..=0xD7A3
        | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6 | 0x20000..=0x3FFFD)
}

/// The time line's font size in the horizontal clock (dock units): the date takes 12.
pub const CLOCK_TIME_SIZE: f32 = 13.0;
/// The date line's font size in the horizontal clock (dock units).
pub const CLOCK_DATE_SIZE: f32 = 12.0;
/// Line heights of the two clock lines in the horizontal clock (dock units).
pub const CLOCK_TIME_LINE: f32 = 16.0;
pub const CLOCK_DATE_LINE: f32 = 15.0;
/// What one character of the time line takes at [`CLOCK_TIME_SIZE`] (the 13 px line is wider than the 12 px one [`CLOCK_CHAR`]
/// measures, in the same proportion).
const CLOCK_TIME_CHAR: f32 = CLOCK_CHAR * CLOCK_TIME_SIZE / CLOCK_DATE_SIZE;
/// The vertical clock's lines never shrink below this share of the horizontal sizes: smaller stops being a clock you can read at a
/// glance, and the island would rather keep its width than lose the digits (issue 1932).
const CLOCK_VERT_MIN_SCALE: f32 = 0.55;
/// The vertical clock's lines never exceed the horizontal clock's sizes.
const CLOCK_VERT_MAX_SCALE: f32 = 1.0;

/// One line of the vertical (right-edge) clock: its text and whether it is a time line (the larger, primary colour) or a date line
/// (the smaller, secondary one). Issue 1932: on the right edge the island is a narrow column, so the horizontal two lines do not
/// fit whole and the toolkit wraps them mid-token (`10:34:` / `32 am`). The vertical clock breaks each line at its own separators
/// instead: the time at its seconds and at the AM/PM word, the date at its year.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerticalLine {
    pub text: String,
    pub time: bool,
}

/// Splits `text` at any of `seps`, keeping each separator with the piece after it for rejoining, and packs the pieces onto lines
/// no wider than `room` (dock units at the horizontal clock's sizes): a piece goes on the current line when it fits there whole,
/// else it starts a line of its own. A single piece wider than `room` stays whole on its own line (the caller shrinks it, see
/// [`vertical_scale`]); digits are never broken inside. Joining a line's pieces with their separators gives the text back.
fn pack(text: &str, seps: &[char], time: bool, room: f32) -> Vec<VerticalLine> {
    let char_w = if time { CLOCK_TIME_CHAR } else { CLOCK_CHAR };
    // (separator before the piece, piece)
    let mut pieces: Vec<(String, String)> = Vec::new();
    let (mut sep, mut piece) = (String::new(), String::new());
    for c in text.chars() {
        if seps.contains(&c) && !piece.is_empty() {
            pieces.push((std::mem::take(&mut sep), std::mem::take(&mut piece)));
            sep.push(c);
        } else {
            piece.push(c);
        }
    }
    if !piece.is_empty() {
        pieces.push((sep, piece));
    }
    let mut lines: Vec<VerticalLine> = Vec::new();
    let mut cur = String::new();
    for (sep, piece) in pieces {
        let joined = if cur.is_empty() { piece.clone() } else { format!("{cur}{sep}{piece}") };
        if cur.is_empty() || clock_chars(&joined) * char_w <= room {
            cur = joined;
        } else {
            lines.push(VerticalLine { text: std::mem::take(&mut cur), time });
            cur = piece;
        }
    }
    if !cur.is_empty() {
        lines.push(VerticalLine { text: cur, time });
    }
    if lines.is_empty() {
        lines.push(VerticalLine { text: text.to_string(), time });
    }
    lines
}

/// The vertical clock's lines for `lines` in a column `room` dock units wide (issue 1932): the time above the date, each broken
/// at its own separators so nothing wraps mid-token. `10:35:27 am` / `11/12/2026` in a 64-wide column is `10:35:27`, `am`, `11/12`,
/// `2026`; in a 40-wide one it is `10:35`, `27 am`, `11/12`, `2026` (the pieces pack back together where they fit). A column too
/// narrow for even the two-line groups would shatter a text into one token per line (`3`, `32`, `AM`, `12`, `18`, `2026`); there
/// (issue 3672) the text is packed again at the readable floor instead, which rejoins the pieces into the compact lines a
/// shrunken font then fits whole (`3:32`, `AM`, `12/18`, `2026`).
pub fn vertical_lines(lines: &ClockLines, room: f32) -> Vec<VerticalLine> {
    let mut out = recompacted(&lines.time, &[' ', ':', '.'], true, room);
    // (a clock without its date, `dock_clock_hide_date`, is the time's lines alone)
    if !lines.date.is_empty() {
        out.extend(recompacted(&lines.date, &[' ', '/', '.', '-'], false, room));
    }
    out
}

/// One text's vertical lines: the full-size pack, unless it shatters the text into more than the clock's two-line groups and
/// packing at [`CLOCK_VERT_MIN_SCALE`] rejoins it into fewer — the shrunken font draws those whole, where the full-size one
/// would wrap them mid-token (issue 3672).
fn recompacted(text: &str, seps: &[char], time: bool, room: f32) -> Vec<VerticalLine> {
    let at_full = pack(text, seps, time, room);
    if at_full.len() <= 2 {
        return at_full;
    }
    // the floor-scaled pack: the same room measured in the shrunken font's wider-per-column characters
    let at_floor = pack(text, seps, time, room / CLOCK_VERT_MIN_SCALE);
    if at_floor.len() < at_full.len() { at_floor } else { at_full }
}

/// The share of the horizontal clock's font sizes the vertical clock is drawn at in a column `room` wide: 1 when every packed
/// line fits whole, less when one piece alone is wider than the column (an unseparated pattern), never below
/// [`CLOCK_VERT_MIN_SCALE`] (issue 1932).
pub fn vertical_scale(lines: &ClockLines, room: f32) -> f32 {
    let widest = vertical_lines(lines, room)
        .iter()
        .map(|l| clock_chars(&l.text) * if l.time { CLOCK_TIME_CHAR } else { CLOCK_CHAR })
        .fold(0.0, f32::max);
    if widest <= 0.0 || !room.is_finite() || room <= 0.0 {
        return CLOCK_VERT_MAX_SCALE;
    }
    (room / widest).clamp(CLOCK_VERT_MIN_SCALE, CLOCK_VERT_MAX_SCALE)
}

/// The vertical clock block's height (dock units): its packed lines at [`vertical_scale`], the lengths the vertical right island
/// is made of (issue 1932).
pub fn vertical_height(lines: &ClockLines, room: f32) -> f32 {
    let scale = vertical_scale(lines, room);
    vertical_lines(lines, room)
        .iter()
        .map(|l| (if l.time { CLOCK_TIME_LINE } else { CLOCK_DATE_LINE }) * scale)
        .sum()
}

/// The width the vertical clock's text may take inside a side island `side_height` units thick: the thickness minus the island's
/// padding at both sides and the clock block's own padding (issue 1932).
pub fn vertical_room(side_height: f32) -> f32 {
    (side_height - 2.0 * SIDE_PAD - CLOCK_PAD).max(CLOCK_PAD)
}

/// The right island's width with its usual two buttons (network and volume): padding, two buttons, a separator between gaps, the
/// clock, the bell, padding.
pub fn right_width(lines: &ClockLines) -> f32 {
    right_width_for(lines, 2)
}

/// The right island's width with `buttons` of its own buttons before the clock (`rf_win::dock::status_order::shown`): the buttons with
/// a gap between two of them and the separator between its gaps after them; with none there is no separator either, and the clock
/// starts at the padding (or right after the tray strip, which ends with a separator of its own).
pub fn right_width_for(lines: &ClockLines, buttons: usize) -> f32 {
    right_width_with(lines, &vec![BUTTON; buttons])
}

/// As [`right_width_for`], with each of the island's own buttons as wide as `widths` says (the battery block's is wider).
pub fn right_width_with(lines: &ClockLines, widths: &[f32]) -> f32 {
    SIDE_PAD + status_block_of(widths) + clock_width(lines) + RIGHT_GAP + BUTTON + SIDE_PAD
}

/// The battery button's width with `dock_battery_block` (a horizontal dock): the block, 32 wide, with the same room at its sides as
/// the other symbols have in their 32-wide buttons (7), so its hover plate does not end at the block's edges.
pub const BATTERY_BLOCK_BUTTON: f32 = 46.0;

/// The "Show desktop" strip at the right end of the primary monitor's right island (issue 127): its width, and what it adds to the
/// island with the gap before it.
pub const SHOW_DESKTOP_W: f32 = 10.0;
pub const SHOW_DESKTOP_EXTRA: f32 = RIGHT_GAP + SHOW_DESKTOP_W;

/// What `buttons` of the island's own buttons take, with the separator and its gaps after them. Nothing for none.
pub fn status_block(buttons: usize) -> f32 {
    status_block_of(&vec![BUTTON; buttons])
}

/// As [`status_block`], with each button as wide as `widths` says.
pub fn status_block_of(widths: &[f32]) -> f32 {
    if widths.is_empty() { 0.0 } else { widths.iter().sum::<f32>() + (widths.len() - 1) as f32 * RIGHT_GAP + RIGHT_SEP_GAP + SEPARATOR_WIDTH + RIGHT_SEP_GAP }
}

/// A secondary monitor's right island: the clock and, when there is room, the bell. The tray strip, the network and the volume buttons
/// and the separator after them stay on the primary monitor's. Dock units.
pub fn right_width_secondary(clock_width: f32, bell: bool) -> f32 {
    SIDE_PAD + clock_width + if bell { RIGHT_GAP + BUTTON } else { 0.0 } + SIDE_PAD
}

/// The lengths along the edge of a secondary monitor's left and right island, with the search as `search` and with the bell or
/// without (dock units). On the right edge the islands stand: the search is a button under the Start button and the clock is a
/// block [`CLOCK_H`] high, whatever the words of the horizontal row take (issue 2192).
pub fn secondary_lengths(vertical: bool, search: rf_win::dock::monitors::Search, clock_width: f32, bell: bool) -> (f32, f32) {
    if !vertical {
        return (left_width_secondary(search), right_width_secondary(clock_width, bell));
    }
    let button = if shown_search(search).is_some() { LOGO_GAP + SEARCH_BUTTON } else { 0.0 };
    (2.0 * SIDE_PAD + LOGO + button, right_width_secondary(CLOCK_H, bell))
}

// ---- the middle island

/// The middle island's width at rest for this many icons and separators (`rf_win` has the formula; icons at rest are 44 px).
pub fn middle_width_at_rest(icons: usize, separators: usize) -> f32 {
    rf_win::dock::layout::middle_width(&vec![ICON_REST; icons], separators)
}

/// Where each slot lies at rest (`(x, width)` in logical px from the island's left edge, padding included) in an island that is
/// `width` wide: 44 px icons with 10 px gaps, or, on a screen too narrow for that, the gaps and then the icons give way. This is
/// `rf_win::dock::hover::slot_spans` whenever the island has its full width.
pub fn rest_layout(slots: &[Slot], width: f32) -> Vec<(f32, f32)> {
    let icons = slots.iter().filter(|s| **s == Slot::Icon).count();
    magnify::fit(slots, &vec![ICON_REST; icons], width)
}

/// The task buttons of the One bar with window titles (dock units).
pub const TASK_BTN_H: f32 = 38.0;
pub const TASK_PIN_W: f32 = 40.0;
pub const TASK_RUN_W: f32 = 168.0;
/// Minimum button width to show icon + title; narrower buttons collapse to icon-only.
pub const TASK_TITLE_MIN_W: f32 = 88.0;
pub const TASK_ICON: f32 = 20.0;
pub const TASK_PIN_ICON: f32 = 24.0;

/// Each icon slot's task button width: a running app gets a `[icon | title]` button, a pin or a place a compact one.
pub fn task_widths(slots: &[Slot], running_per_slot: &[bool]) -> Vec<f32> {
    slots
        .iter()
        .enumerate()
        .filter(|(_, s)| **s == Slot::Icon)
        .map(|(ix, _)| if running_per_slot.get(ix).copied().unwrap_or(false) { TASK_RUN_W } else { TASK_PIN_W })
        .collect()
}

/// The island's width at rest with task buttons: the same padding, gaps and separators as the icons'.
pub fn task_width_at_rest(slots: &[Slot], running_per_slot: &[bool]) -> f32 {
    rf_win::dock::layout::middle_width(&task_widths(slots, running_per_slot), slots.iter().filter(|s| **s == Slot::Separator).count())
}

/// Where each task button lies at rest in an island `width` wide; `magnify::fit` shrinks them in proportion when the room is short.
pub fn task_rest_layout(slots: &[Slot], running_per_slot: &[bool], width: f32) -> Vec<(f32, f32)> {
    magnify::fit(slots, &task_widths(slots, running_per_slot), width)
}

/// The middle island's row for `Settings::dock_combine` (issue 3428), from the list with an item for each app. "Always": that list,
/// untouched. "Never": a button for each window (`model::split_windows`). "When the Dock is full": the same, with the apps of
/// [`combined_when_full`] left as one button. What has no place in `room` is taken out ([`overflow`]) and is the second value.
pub fn row_for(combine: crate::settings::DockCombine, apps: Vec<DockItem>, seen: &mut Vec<isize>, foreground: isize, room: Option<f32>, titles: bool, open: &[isize]) -> (Vec<DockItem>, Vec<rf_win::dock::DockApp>) {
    use crate::settings::DockCombine;
    if combine == DockCombine::Always {
        return (apps, Vec::new());
    }
    let whole = match room {
        Some(room) if combine == DockCombine::Full => combined_when_full(&apps, room, titles),
        _ => Vec::new(),
    };
    let buttons = rf_win::dock::model::split_windows(apps, seen, foreground, open, &whole);
    match room {
        Some(room) => overflow(buttons, room, titles),
        None => (buttons, Vec::new()),
    }
}

/// How much more room the side islands must leave before a fitted row is fitted anew, in THEIR units (`host::side_per_middle_on`
/// gives the middle island's): a character of the clock ([`CLOCK_CHAR`]) and two units to spare, a whole pixel on any Dock.
pub const ROOM_SLACK: f32 = CLOCK_CHAR + 2.0;

/// The room a row is fitted to, from the room it was last fitted to and the room there is `now` (issue 3428). A clock line longer
/// than [`CLOCK_MIN_CHARS`] (seconds with AM/PM: "9:59:59 PM", "10:00:00 PM") makes the right island a character wider and
/// narrower as the time goes, and a row at the limit would combine and come apart with it: while the row is made of what it was
/// made of at that fit (`same_row`), up to `slack` more room is not taken. Less room, more than that, or another row: `now`.
pub fn fitted_room(last: Option<f32>, now: Option<f32>, same_row: bool, slack: f32) -> Option<f32> {
    match (last, now) {
        (Some(last), Some(now)) if same_row && now >= last && now - last <= slack => Some(last),
        _ => now,
    }
}

/// Whether a running app's button, drawn `w` wide on whole pixels, shows its title. With a button for each window (issue 3428) a
/// full row rests at [`TASK_TITLE_MIN_W`], which whole pixels can draw a little under (87.78 at a unit of 0.9): `laid` decides.
pub fn shows_title(w: f32, laid: f32, each_window: bool) -> bool {
    w >= TASK_TITLE_MIN_W || (each_window && laid > TASK_TITLE_MIN_W - 0.5)
}

/// The gap between the two running marks of [`mark_twice`].
pub const MARK_GAP: f32 = 3.0;

/// Whether an item carries the sign of an app whose windows are combined: only with "When the Dock is full", where an app is one
/// button because there is no room for more, and only while that button stands for two windows or more. With "Always" every app is
/// one button and none is marked; with "Never" none is combined.
pub fn combined_sign(combine: crate::settings::DockCombine, item: &DockItem) -> bool {
    combine == crate::settings::DockCombine::Full && matches!(item, DockItem::App(a) if a.windows.len() > 1)
}

/// The sign itself (issue 3428): the running mark twice. From the one mark (where it starts along the button and how long it is;
/// `wide`: the bar of the app in front): how long each of the two is, where the first starts and where the second does. A dot is
/// drawn twice, the pair centred where the one stood; the bar is cut into two halves. [`MARK_GAP`] lies between them.
pub fn mark_twice(start: f32, len: f32, wide: bool) -> (f32, f32, f32) {
    let part = if wide { (len - MARK_GAP) / 2.0 } else { len };
    let first = start + (len - (2.0 * part + MARK_GAP)) / 2.0;
    (part, first, first + part + MARK_GAP)
}

/// Where the overflow button stands in a list: right after the last window's button (or the last pin), so before the recent apps,
/// which are apps too but neither run nor are pinned.
fn overflow_place(items: &[DockItem]) -> usize {
    items.iter().rposition(|i| matches!(i, DockItem::App(a) if a.running() || a.pinned)).map_or(0, |ix| ix + 1)
}

/// The list [`row_for`] was given, in step with the row it made: an app with no button left is left out and the overflow button
/// stands where it does in the row, so each item is one run of the row (`model::runs`). The drag and the pin file go by it.
pub fn apps_in_row(mut apps: Vec<DockItem>, hidden: &[rf_win::dock::DockApp]) -> Vec<DockItem> {
    if !hidden.is_empty() {
        apps.retain(|i| !wholly_hidden(i, hidden));
        apps.insert(overflow_place(&apps), DockItem::Overflow);
    }
    apps
}

/// An app all of whose windows are among `hidden`, behind the overflow button.
fn wholly_hidden(item: &DockItem, hidden: &[rf_win::dock::DockApp]) -> bool {
    matches!(item, DockItem::App(a) if a.running() && a.windows.iter().all(|w| hidden.iter().any(|h| h.windows.contains(w))))
}

/// The apps of `apps` (as [`row_for`] was given it) that have no button left in the row, each with its number among the apps
/// (from 0, as Win+1.. counts them). Such an app keeps its number, so that no other app's number changes when a row fills up.
pub fn apps_away(apps: &[DockItem], hidden: &[rf_win::dock::DockApp]) -> Vec<(usize, rf_win::dock::DockApp)> {
    let numbered = apps.iter().filter_map(|i| if let DockItem::App(a) = i { Some((i, a)) } else { None }).enumerate();
    numbered.filter(|(_, (i, _))| !hidden.is_empty() && wholly_hidden(i, hidden)).map(|(n, (_, a))| (n, a.clone())).collect()
}

/// Where the app with the number `n` stands among the apps that have a button ([`apps_in_row`]); `None` for one of `away`
/// ([`apps_away`]), which has none.
pub fn number_in_row(n: usize, away: &[(usize, rf_win::dock::DockApp)]) -> Option<usize> {
    (!away.iter().any(|(at, _)| *at == n)).then(|| n - away.iter().filter(|(at, _)| *at < n).count())
}

/// "When the Dock is full": the apps (their keys) that go back to one button so that the row's least width fits `room`: the one
/// with the most windows first, of two with equally many the one further left (never by which window is in front).
pub fn combined_when_full(apps: &[DockItem], room: f32, titles: bool) -> Vec<String> {
    let windows = |item: &DockItem| if let DockItem::App(a) = item { a.windows.len().max(1) } else { 1 };
    // (what an app's further buttons take: each its least width and a gap)
    let further = |item: &DockItem| (windows(item) - 1) as f32 * (least_item_width(item, titles) + magnify::MIN_GAP);
    let mut over = least_width(apps, titles) + apps.iter().map(further).sum::<f32>() - room;
    let mut many: Vec<&DockItem> = apps.iter().filter(|i| windows(i) > 1).collect();
    // (stable: equally many windows stay in the row's order)
    many.sort_by_key(|i| std::cmp::Reverse(windows(i)));
    let mut whole = Vec::new();
    for item in many {
        if over <= 0.0 {
            break;
        }
        if let DockItem::App(a) = item {
            over -= further(item);
            whole.push(a.key.clone());
        }
    }
    whole
}

/// The least width an item is drawn at with a button for each window. With the titles an open window stays a button whose title
/// can be read ([`TASK_TITLE_MIN_W`]) and a pin is the icon it is; without them an icon keeps its size.
pub fn least_item_width(item: &DockItem, titles: bool) -> f32 {
    match item {
        DockItem::Separator => SEPARATOR_WIDTH,
        DockItem::App(a) if titles && a.running() => TASK_TITLE_MIN_W,
        _ if titles => TASK_PIN_W,
        _ => ICON_REST,
    }
}

/// The least width a row of these items can be drawn in: each at its least, with the least gaps between them.
pub fn least_width(items: &[DockItem], titles: bool) -> f32 {
    2.0 * DOCK_PADDING + items.iter().map(|i| least_item_width(i, titles)).sum::<f32>() + items.len().saturating_sub(1) as f32 * magnify::MIN_GAP
}

/// [`task_rest_layout`] with a button for each window: when the room is short only the buttons with a title give way, and only
/// down to [`TASK_TITLE_MIN_W`] (`magnify::fit` alone shrinks the pins with them and has no least width). A row that [`overflow`]
/// fitted needs no more than that. `linked`: the items that follow a button of their own app, which stand closer to it.
pub fn task_fit_layout(slots: &[Slot], running_per_slot: &[bool], width: f32, linked: &[bool]) -> Vec<(f32, f32)> {
    let mut widths = task_widths(slots, running_per_slot);
    let titled = widths.iter().filter(|w| **w > TASK_PIN_W).count();
    let over = magnify::natural_width(slots, &widths) - slots.len().saturating_sub(1) as f32 * (rf_win::dock::layout::ICON_GAP - magnify::MIN_GAP) - width;
    if over > 0.0 && titled > 0 {
        let narrowed = (TASK_RUN_W - over / titled as f32).max(TASK_TITLE_MIN_W);
        widths.iter_mut().filter(|w| **w > TASK_PIN_W).for_each(|w| *w = narrowed);
    }
    magnify::fit_linked(slots, &widths, width, linked)
}

/// What the smaller gaps between the buttons of one app (`linked`, `magnify::fit_linked`) take off a row's width at rest.
pub fn linked_saving(linked: &[bool]) -> f32 {
    linked.iter().skip(1).filter(|l| **l).count() as f32 * (rf_win::dock::layout::ICON_GAP - magnify::SAME_APP_GAP)
}

/// With a button for each window (issue 3428), the buttons with no room in `room` even at their least ([`least_width`]): the
/// row's last window buttons, never the one in front, never a pin that does not run. They are returned in the row's order, and
/// [`DockItem::Overflow`], the button they stand behind (its own place counted), goes in after the last window's button.
pub fn overflow(items: Vec<DockItem>, room: f32, titles: bool) -> (Vec<DockItem>, Vec<rf_win::dock::DockApp>) {
    let mut over = least_width(&items, titles) - room;
    if over <= 0.0 {
        return (items, Vec::new());
    }
    over += least_item_width(&DockItem::Overflow, titles) + magnify::MIN_GAP;
    let (mut shown, mut hidden) = (Vec::with_capacity(items.len() + 1), Vec::new());
    for item in items.into_iter().rev() {
        let least = least_item_width(&item, titles);
        match item {
            DockItem::App(a) if over > 0.0 && a.running() && !a.active => {
                over -= least + magnify::MIN_GAP;
                hidden.push(a);
            }
            other => shown.push(other),
        }
    }
    shown.reverse();
    hidden.reverse();
    if !hidden.is_empty() {
        shown.insert(overflow_place(&shown), DockItem::Overflow);
    }
    (shown, hidden)
}

/// One picture of the middle island, in LOGICAL px in the window's own coordinates (the window is bigger than the glass: `margins`
/// are the distances from its edges to the glass at rest, left, top, right, bottom).
#[derive(Clone, Debug, PartialEq)]
pub struct DockPicture {
    /// The glass: x, y, w, h. It widens symmetrically around the rest island's centre while icons grow and its height never changes.
    pub glass: [f32; 4],
    /// Every slot: x, width (the icons stand on one baseline, the viewer places them from the bottom).
    pub items: Vec<(f32, f32)>,
    /// The boxes (x, y, w, h) of the icons that stand out over the glass's top edge, and of the space between two such neighbours; they
    /// are the island's too, for the pointer.
    pub out_of_glass: Vec<[f32; 4]>,
}

/// The picture of a frame of the magnification. `baseline` is how far the icons' bottom edges are above the glass's bottom edge.
pub fn picture(frame: &Frame, slots: &[Slot], margins: [f32; 4], baseline: f32) -> DockPicture {
    let [ml, mt, ..] = margins;
    let glass = [ml + frame.left, mt, frame.width, MIDDLE_HEIGHT];
    let items: Vec<(f32, f32)> = frame.spans.iter().map(|&(x, w)| (ml + x, w)).collect();
    let bottom = mt + MIDDLE_HEIGHT - baseline;
    let icons = slots.iter().zip(&items).filter(|(s, _)| **s == Slot::Icon).map(|(_, &(x, w))| [x, bottom - w, w, w]);
    // The space between two neighbours, up to the lower one's top. Without it a pointer going from one icon to the next above the glass
    // left the window in the gap: the icons shrank, and grew again on the next icon. Nothing is added outside the outermost icons.
    let between = icons.clone().zip(icons.clone().skip(1)).map(|(a, b)| {
        let x = a[0] + a[2];
        let h = a[3].min(b[3]);
        [x, bottom - h, b[0] - x, h]
    });
    let out_of_glass = icons.chain(between).filter(|b| b[1] < mt).collect();
    DockPicture { glass, items, out_of_glass }
}

/// Logical px to device px for a rectangle (x, y, w, h).
pub fn to_device(r: [f32; 4], scale: f32) -> [f32; 4] {
    r.map(|v| v * scale)
}

/// An icon's left edge and side moved onto whole device pixels (dock units in and out; `unit` is device px per dock unit).
///
/// WHY (the dock's icons seemed to tremble while they grow and shrink): the toolkit rounds a picture's left and
/// right edges to device pixels each on its own, so an icon whose box slides by fractions of a pixel (its neighbour grows) is drawn
/// one pixel wider in one frame and one narrower in the next, a wobble of 3 % on a small dock's 36 px icon. Here the side is rounded
/// once and the left edge once, so the toolkit's rounding finds nothing to change and the side only ever follows the size.
pub fn whole_pixels(x: f32, w: f32, unit: f32) -> (f32, f32) {
    if unit <= 0.0 {
        return (x, w);
    }
    ((x * unit).round() / unit, (w * unit).round().max(1.0) / unit)
}

/// A window rectangle in device px as GPUI wants it: logical px (`x`, `y`, `w`, `h`) at this scale.
pub fn logical(r: Rect, scale: f32) -> (f32, f32, f32, f32) {
    let s = if scale > 0.0 { scale } else { 1.0 };
    (r.left as f32 / s, r.top as f32 / s, r.width() as f32 / s, r.height() as f32 / s)
}

/// How long the animation setting allows the magnification to come in and go out.
pub fn hover_duration(animations: bool) -> u32 {
    if animations { magnify::FADE_MS } else { 0 }
}

/// How far the dock's springs swing past their target with "Canlı animasyonlar" on (`spring::Spring::new`'s bounce: about 14 % of
/// the way past it, then back): the icons' growth as the pointer comes in and an icon's slide into its new place. 0 when it is off
/// (the dock's motions arrive without swinging, as they always have) or when the app's animations are off.
pub const LIVELY_BOUNCE: f32 = 0.45;

pub fn lively_bounce(settings: Option<&crate::settings::Settings>) -> f32 {
    match settings {
        Some(s) if s.dock_lively && crate::settings::animations() => LIVELY_BOUNCE,
        _ => 0.0,
    }
}

// ---- weather

/// The picture a weather code gets (the shell's font has no weather set; the dock draws these with its own icons).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeatherPicture {
    Sun,
    Moon,
    CloudSun,
    CloudMoon,
    Cloud,
    Fog,
    Drizzle,
    Rain,
    Snow,
    Thunder,
    Hail,
}

pub fn weather_picture(code: u8, is_day: bool) -> WeatherPicture {
    match rf_win::weather::condition(code) {
        Condition::Clear | Condition::MainlyClear => {
            if is_day {
                WeatherPicture::Sun
            } else {
                WeatherPicture::Moon
            }
        }
        Condition::PartlyCloudy => {
            if is_day {
                WeatherPicture::CloudSun
            } else {
                WeatherPicture::CloudMoon
            }
        }
        Condition::Overcast | Condition::Unknown => WeatherPicture::Cloud,
        Condition::Fog => WeatherPicture::Fog,
        Condition::Drizzle => WeatherPicture::Drizzle,
        Condition::Rain | Condition::FreezingRain | Condition::RainShowers => WeatherPicture::Rain,
        Condition::Snow | Condition::SnowGrains | Condition::SnowShowers => WeatherPicture::Snow,
        Condition::Thunderstorm => WeatherPicture::Thunder,
        Condition::ThunderstormHail => WeatherPicture::Hail,
    }
}

/// The first wait after a failure (a network that was down at start-up must not leave the island empty for half an hour), and the
/// longest one after repeated failures.
const RETRY_FIRST: Duration = Duration::from_secs(5 * 60);
const RETRY_LONGEST: Duration = Duration::from_secs(30 * 60);
/// A city the geocoder does not know stays unknown: it is asked about again only now and then, in case the service learned it.
const UNKNOWN_PLACE_RETRY: Duration = Duration::from_secs(60 * 60);

/// When the weather is asked again. `failures` counts the failures in a row up to and including this one (0 after a success).
/// Success: every 30 minutes. Failure: 5 minutes, doubling with each failure in a row up to 30 minutes. An unknown place: an hour.
pub fn next_weather_refresh(outcome: &rf_win::weather::Outcome, failures: u32) -> Duration {
    use rf_win::weather::Outcome;
    match outcome {
        Outcome::Weather(_) => rf_win::weather::REFRESH_EVERY,
        Outcome::UnknownPlace => UNKNOWN_PLACE_RETRY,
        Outcome::Failed => RETRY_FIRST.saturating_mul(1u32 << failures.saturating_sub(1).min(4)).min(RETRY_LONGEST),
    }
}

// ---- icons

/// The key an icon is cached under (`IconSource` is not hashable).
pub fn icon_key(src: &rf_win::dock::IconSource) -> String {
    format!("{src:?}")
}

/// The sizes the pictures of an icon are kept at, smallest first, for a dock unit `scale` (the monitor's scale times the dock's size, so
/// a small dock on a 100 % monitor needs fewer pixels than a big one) and the magnification's `peak` factor (1 when it is off): the
/// rest size, the peak size (44 dock units grown by the peak, in device px: the most an icon is ever drawn at, so every picture is
/// only ever scaled DOWN) and the steps between (`rf_win::dock::iconpick::level_sizes`).
pub fn icon_sizes(scale: f32, peak: f32) -> Vec<u32> {
    rf_win::dock::iconpick::level_sizes(rf_win::dock::iconpick::rest_px(scale), rf_win::dock::iconpick::peak_px(scale, peak))
}

/// Logical px of the small picture the hover preview's title row (16) and the app menu's name row (18) draw an app's icon at: the
/// dock keeps one picture of about this size beside its big ones, so those two do not reduce the dock's 44+ px picture by a factor of
/// three or four with one bilinear tap of the toolkit.
pub const SMALL_ICON: f32 = 20.0;

/// [`icon_sizes`] with the small picture in front (device px at the monitor's scale `monitor_scale`, not the dock's size: the menus do
/// not follow the dock's size). The smallest kept size is the rest size, 37 dock units or more, so the small one is always below it.
pub fn icon_sizes_with_small(unit: f32, peak: f32, monitor_scale: f32) -> Vec<u32> {
    let mut sizes = icon_sizes(unit, peak);
    let small = ((SMALL_ICON * if monitor_scale.is_finite() && monitor_scale > 0.0 { monitor_scale } else { 1.0 }).round() as u32).max(rf_win::dock::iconpick::MIN_PX);
    if sizes.first().is_some_and(|&rest| small < rest) {
        sizes.insert(0, small);
    }
    sizes
}

/// The letter a placeholder shows until (or instead of) the app's icon.
pub fn initial(name: &str) -> String {
    name.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "?".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rf_win::dock::hover::slot_spans;

    /// The islands are made before the host holds their dock, so the first width an island asks for is dropped. It must not be
    /// remembered as sent: the next frame has to ask again with the width the vertical edge really needs (issue 2192).
    #[test]
    fn a_width_the_host_did_not_take_is_asked_for_again() {
        // the Start island on the right edge: 88 units, not the 276 of the horizontal row it is not
        assert_eq!(remembered_width(276.0, 88.0, false), 276.0);
        assert_eq!(remembered_width(276.0, 88.0, true), 88.0);
        // once taken, the same width is not asked for again
        assert_eq!(remembered_width(88.0, 88.0, true), 88.0);
    }

    #[test]
    fn task_buttons_are_compact_for_pins_and_wide_for_running_apps() {
        let slots = [Slot::Icon, Slot::Icon, Slot::Separator, Slot::Icon];
        let running = [false, true, false, false];
        let width = task_width_at_rest(&slots, &running);
        assert!((width - rf_win::dock::layout::middle_width(&[TASK_PIN_W, TASK_RUN_W, TASK_PIN_W], 1)).abs() < 0.01);
        let spans = task_rest_layout(&slots, &running, width);
        assert_eq!(spans.len(), 4);
        assert!((spans[0].1 - TASK_PIN_W).abs() < 0.01);
        assert!((spans[1].1 - TASK_RUN_W).abs() < 0.01);
        assert!((spans[2].1 - SEPARATOR_WIDTH).abs() < 0.01);
        assert!((spans[3].1 - TASK_PIN_W).abs() < 0.01);
        // Crowded bar shrinks proportionally without overflowing
        let tight = task_rest_layout(&slots, &running, 160.0);
        let last = tight.last().unwrap();
        assert!(last.0 + last.1 <= 160.0 + 0.01);
    }

    #[test]
    fn an_icon_sliding_by_parts_of_a_pixel_keeps_its_side_and_a_growing_one_never_shrinks() {
        let unit = 0.75 * 1.25; // a small dock at 125 %
        // the same size at every place: the side drawn never changes
        let sides: Vec<f32> = (0..40).map(|i| whole_pixels(100.0 + i as f32 * 0.137, 38.3, unit).1 * unit).collect();
        assert!(sides.iter().all(|s| *s == sides[0]), "{sides:?}");
        // growing while it slides: the side drawn only grows, in whole pixels, and both edges are whole pixels
        let mut last = 0.0;
        for i in 0..60 {
            let (x, w) = whole_pixels(200.0 - i as f32 * 0.21, 36.0 + i as f32 * 0.14, unit);
            let (left, side) = (x * unit, w * unit);
            assert!((left - left.round()).abs() < 1e-3 && (side - side.round()).abs() < 1e-3);
            assert!(side >= last, "frame {i}: {side} after {last}");
            last = side;
        }
    }

    #[test]
    fn a_secondary_islands_are_the_primarys_without_what_stays_on_the_primary() {
        use rf_win::dock::monitors::Search;
        // the left one: logo and field, no weather (the primary's is that plus the weather)
        assert_eq!(left_width_secondary(Search::Field), left_width(None), "no weather: the same as the primary's without a weather reading");
        // the field shrunk to a button: SEARCH_W - SEARCH_BUTTON less, and still room for the logo and the button
        assert_eq!(left_width_secondary(Search::Field) - left_width_secondary(Search::Button), SEARCH_W - SEARCH_BUTTON);
        assert_eq!(left_width_secondary(Search::Button), SIDE_PAD + LOGO + LOGO_GAP + SEARCH_BUTTON + SIDE_PAD);
        // the right one: clock and bell, without the two buttons and the separator
        let lines = ClockLines { time: "14:05".into(), date: "12.11.2026".into() };
        let c = clock_width(&lines);
        assert_eq!(right_width_secondary(c, true), SIDE_PAD + c + RIGHT_GAP + BUTTON + SIDE_PAD);
        assert_eq!(right_width(&lines) - right_width_secondary(c, true), BUTTON + RIGHT_GAP + BUTTON + RIGHT_SEP_GAP + SEPARATOR_WIDTH + RIGHT_SEP_GAP);
        // without the bell: the bell and its gap are what goes
        assert_eq!(right_width_secondary(c, true) - right_width_secondary(c, false), RIGHT_GAP + BUTTON);
    }

    /// The most device px an icon is drawn at with the strongest magnification, at this dock unit.
    fn icon_request_px(scale: f32) -> u32 {
        rf_win::dock::iconpick::peak_px(scale, magnify::MAX_PEAK)
    }

    fn slots(n_icons: usize, sep_at: Option<usize>) -> Vec<Slot> {
        let mut v: Vec<Slot> = (0..n_icons).map(|_| Slot::Icon).collect();
        if let Some(i) = sep_at {
            v.insert(i, Slot::Separator);
        }
        v
    }

    #[test]
    fn the_left_island_grows_by_the_weather() {
        assert_eq!(left_width(None), 8.0 + 32.0 + 8.0 + 220.0 + 8.0);
        let with = left_width(Some("12°"));
        assert!(with > left_width(None) + WEATHER_GAP);
        // a longer text is wider
        assert!(left_width(Some("-12°")) > with);
        assert_eq!(weather_width_lines("12°", None), 18.0 + 6.0 + 3.0 * 8.5);
    }

    #[test]
    fn the_weather_block_is_as_wide_as_the_longer_of_its_two_lines() {
        // no condition line: exactly what it always was
                assert_eq!(left_width_lines(Some("12°"), None), left_width(Some("12°")));
        // a short word under a temperature: the temperature is the longer line
        assert_eq!(weather_width_lines("-12°", Some("Açık")), 18.0 + 6.0 + 4.0 * 8.5);
        // a long word: the word is
        let w = weather_width_lines("6°", Some("Parçalı bulutlu"));
        assert_eq!(w, 18.0 + 6.0 + 15.0 * 6.4);
        assert!(w > weather_width_lines("6°", None));
        // the island is the logo, the field and the block, with nothing shared between them
        let island = left_width_lines(Some("6°"), Some("Parçalı bulutlu"));
        assert_eq!(island, SIDE_PAD + LOGO + LOGO_GAP + SEARCH_W + WEATHER_GAP + w + SIDE_PAD);
        assert!(island > left_width_lines(Some("6°"), Some("Açık")));
        // without a temperature there is nothing at all, whatever the line
        assert_eq!(left_width_lines(None, Some("Açık")), left_width(None));
    }

    /// At every dock size the layout turns dock units into device px by the same unit, so the block's room for each line and the gap
    /// before it keep their proportions: the weather never reaches back into the field.
    #[test]
    fn at_every_dock_size_the_block_clears_the_search_field() {
        use rf_win::dock::layout::{self, Rect, Widths};
        use rf_win::dock::size::{self, DockSize};
        let units = left_width_lines(Some("-12°"), Some("Dondurucu yağmur"));
        let field_end = SIDE_PAD + LOGO + LOGO_GAP + SEARCH_W;
        let block = weather_width_lines("-12°", Some("Dondurucu yağmur"));
        assert_eq!(units, field_end + WEATHER_GAP + block + SIDE_PAD);
        for s in DockSize::ALL {
            for scale in [1.0, 1.25, 1.5, 2.0] {
                let unit = size::unit(scale, s.factor());
                let work = Rect::new(0, 0, 2560, 1400);
                let i = layout::islands(work, unit, Widths { left: units, middle: 400.0, right: 215.0 });
                // the island is the width the plan asked for (the side islands are never squeezed) ...
                assert_eq!(i.left.width(), layout::px(units, unit), "{s:?} at {scale}");
                // ... and the block starts after the field with the gap, and ends before the island's padding
                let start = layout::px(field_end + WEATHER_GAP, unit);
                let end = layout::px(units - SIDE_PAD, unit);
                assert!(end - start >= layout::px(block, unit) - 2, "{s:?} at {scale}: {start}..{end} for {}", layout::px(block, unit));
                assert!(start > layout::px(field_end, unit));
            }
        }
    }

    #[test]
    fn on_a_narrow_display_the_condition_line_is_the_first_thing_to_go() {
        let with = left_width_lines(Some("6°"), Some("Parçalı bulutlu"));
        let right = 215.0;
        let rest = middle_width_at_rest(2, 1);
        // 1920 px at 100 %, the four dock sizes: the display in dock units is 1920 / size
        for (display, fits) in [(1920.0, true), (1920.0 / 1.2, true), (1366.0, true), (1366.0 / 1.2, true), (1366.0 / 1.4, false), (1024.0, true), (900.0, false), (800.0, false)] {
            assert_eq!(condition_line_fits(display, right, rest, with), fits, "{display}");
        }
        // it goes before the weather itself would: without the line there is more room by exactly the line's width
        let without = left_width_lines(Some("6°"), None);
        let tight = 2.0 * 12.0 + 2.0 * 8.0 + right + without + MIN_MIDDLE_ROOM;
        assert!(condition_line_fits(tight + (with - without) + 0.01, right, rest, with));
        assert!(!condition_line_fits(tight + (with - without) - 1.0, right, rest, with));
        // ... and the temperature alone still fits where the line does not
        assert!(condition_line_fits(tight + (with - without) - 1.0, right, rest, without));
        // the right island's width counts
        assert!(!condition_line_fits(1366.0, 600.0, rest, with));
    }

    /// 1366 px at the default size. With the old fixed floor of 320 the line was judged to fit whatever the dock held, and a dock of
    /// fourteen icons (791 units wanted, against 703 of room) was squeezed by the text; with the middle island's real width the line
    /// goes first and the icons keep their size. Ten icons (565) still leave the line its room.
    #[test]
    fn many_icons_take_the_room_before_the_condition_line_does() {
        let with = left_width_lines(Some("6°"), Some("Parçalı bulutlu"));
        let right = 215.0;
        let (ten, fourteen) = (middle_width_at_rest(10, 1), middle_width_at_rest(14, 1));
        assert!(ten > MIN_MIDDLE_ROOM, "the case needs a middle island wider than the floor: {ten}");
        assert!(condition_line_fits(1366.0, right, middle_width_at_rest(2, 1), with), "few icons: room for the line");
        assert!(condition_line_fits(1366.0, right, ten, with), "ten icons: the middle island still fits whole beside the line");
        assert!(!condition_line_fits(1366.0, right, fourteen, with), "fourteen icons: no room, the line goes");
        assert!(condition_line_fits(1366.0, right, MIN_MIDDLE_ROOM, with), "the old fixed floor would have kept the line");
        // exactly at the edge: the middle island fits whole
        let edge = 2.0 * 12.0 + 2.0 * 8.0 + right + with + fourteen;
        assert!(condition_line_fits(edge, right, fourteen, with));
        assert!(!condition_line_fits(edge - 0.5, right, fourteen, with));
        // a middle island narrower than the floor still gets the floor
        assert_eq!(condition_line_fits(edge, right, 10.0, with), condition_line_fits(edge, right, MIN_MIDDLE_ROOM, with));
    }

    #[test]
    fn the_text_column_is_exactly_what_the_block_is_wider_than_the_picture() {
        for (t, c) in [("6°", None), ("-12°", Some("Açık")), ("6°", Some("Parçalı bulutlu")), ("21°", Some("Gök gürültülü"))] {
            assert_eq!(WEATHER_ICON + WEATHER_TEXT_GAP + weather_text_width(t, c), weather_width_lines(t, c), "{t} {c:?}");
        }
    }

    #[test]
    fn a_missed_refresh_keeps_the_reading_only_for_the_position_and_only_for_a_while() {
        use rf_win::weather::Outcome;
        let fresh = Some(Duration::from_secs(40 * 60));
        let stale = Some(STALE_AFTER);
        // the position: a miss keeps what is shown ...
        assert!(keeps_last_reading(true, &Outcome::Failed, fresh));
        // ... but not when nothing is shown, and not for ever
        assert!(!keeps_last_reading(true, &Outcome::Failed, None));
        assert!(!keeps_last_reading(true, &Outcome::Failed, stale));
        assert!(keeps_last_reading(true, &Outcome::Failed, Some(STALE_AFTER - Duration::from_secs(1))));
        // a refusal or an unknown place is not a miss
        assert!(!keeps_last_reading(true, &Outcome::UnknownPlace, fresh));
        // a typed city behaves as it always did: a failed request shows nothing
        assert!(!keeps_last_reading(false, &Outcome::Failed, fresh));
    }

    #[test]
    fn the_right_island_does_not_move_when_the_hour_gets_a_digit() {
        let nine = ClockLines { time: "9:59".into(), date: "12.11.2026".into() };
        let ten = ClockLines { time: "10:00".into(), date: "12.11.2026".into() };
        assert_eq!(right_width(&nine), right_width(&ten));
        // a long locale pattern widens it
        let long = ClockLines { time: "10:00:00 PM".into(), date: "12.11.2026".into() };
        assert!(right_width(&long) > right_width(&ten));
    }

    /// Issue 1932: the vertical clock breaks at separators, never inside digits; the pieces rejoin to each line whole, and a
    /// column that fits the whole lines keeps the horizontal clock's two lines at the horizontal sizes.
    #[test]
    fn the_vertical_clock_breaks_at_separators_and_rejoins_whole() {
        let us = ClockLines { time: "10:34:32 am".into(), date: "11/12/2026".into() };
        // the reporter's machine at rest: a 72-thick island leaves 48 units of room
        let room = vertical_room(72.0);
        assert_eq!(room, 48.0);
        let lines = vertical_lines(&us, room);
        let texts: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(texts, ["10:34", "32 am", "11/12", "2026"], "{lines:?}");
        // joining the time pieces (with whatever separator each break took) and the date pieces gives each line back
        let joined = |time: bool| {
            lines.iter().filter(|l| l.time == time).map(|l| l.text.clone()).collect::<Vec<_>>().join("|")
        };
        assert_eq!(joined(true).replace('|', ":"), "10:34:32 am", "the space before am is one of the breaks");
        assert_eq!(joined(false).replace('|', "/"), "11/12/2026");
        // a wider column keeps the time whole and drops only the AM/PM word and the year
        let wide: Vec<String> = vertical_lines(&us, 64.0).iter().map(|l| l.text.clone()).collect();
        assert_eq!(wide, ["10:34:32", "am", "11/12", "2026"]);
        // a turkish date breaks at its dots the same way
        let tr = ClockLines { time: "14:05:07".into(), date: "12.11.2026".into() };
        let tr_lines: Vec<String> = vertical_lines(&tr, 48.0).iter().map(|l| l.text.clone()).collect();
        assert_eq!(tr_lines, ["14:05", "07", "12.11", "2026"]);
        // twelve-hour noon and a one-digit hour: the pieces still rejoin
        let one = ClockLines { time: "9:05 PM".into(), date: "1/2/2026".into() };
        assert_eq!(vertical_lines(&one, 48.0).iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["9:05", "PM", "1/2", "2026"]);
    }

    /// Issue 4019: a Chinese date with its weekday is measured with its two wide characters at their width, so it fits on its line.
    #[test]
    fn a_chinese_weekday_is_measured_at_its_width() {
        let zh = ClockLines { time: "14:08:30".into(), date: "2026/12/19 周六".into() };
        let ascii = ClockLines { time: "14:08:30".into(), date: "2026/12/19 xx".into() };
        assert!(clock_width(&zh) > clock_width(&ascii));
        // 11 narrow characters and two a whole 12 px em wide, plus the padding
        assert!((clock_width(&zh) - (11.0 * CLOCK_CHAR + 2.0 * CLOCK_DATE_SIZE + CLOCK_PAD)).abs() < 0.01);
        assert!(super::wide('周') && super::wide('한') && super::wide('ア') && !super::wide('9') && !super::wide('ş'));
    }

    /// Issue 3672: a column too narrow for the two-line groups no longer shatters the clock into one token per line; the text
    /// packs again at the readable floor into the compact lines (`3:32` / `AM`, `12/18` / `2026`) that the shrunken font then
    /// draws whole, and the computed scale keeps every line inside the column.
    #[test]
    fn a_narrow_column_packs_the_shattered_clock_compact_again() {
        let us = ClockLines { time: "3:32 AM".into(), date: "12/18/2026".into() };
        // the default 48-thick island leaves 24 units of room: the full-size pack is one token per line
        let room = vertical_room(48.0);
        assert_eq!(room, 24.0);
        let lines = vertical_lines(&us, room);
        assert_eq!(lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["3:32", "AM", "12/18", "2026"], "{lines:?}");
        // the font shrinks just enough for the widest line, never past the floor, and no line then wraps
        let scale = vertical_scale(&us, room);
        assert!(scale >= CLOCK_VERT_MIN_SCALE && scale < 1.0, "{scale}");
        for l in &lines {
            let w = l.text.chars().count() as f32 * if l.time { CLOCK_TIME_CHAR } else { CLOCK_CHAR };
            assert!(w * scale <= room + 0.01, "{l:?} at {scale}");
        }
        // the height follows the compact lines at that scale
        let want = (2.0 * CLOCK_TIME_LINE + 2.0 * CLOCK_DATE_LINE) * scale;
        assert!((vertical_height(&us, room) - want).abs() < 0.01);
        // where even the floor cannot rejoin anything (an unseparated pattern), the pack is as it was
        let plain = ClockLines { time: "140507".into(), date: "20261112".into() };
        assert_eq!(vertical_lines(&plain, 24.0).len(), 2);
    }

    /// A clock without its date is the time's lines alone, on the right edge too, and keeps the width it had with the date (the
    /// island does not jump when the switch moves, nor at 9:59 to 10:00).
    #[test]
    fn a_clock_without_its_date_is_the_time_alone() {
        let us = ClockLines { time: "9:51:23".into(), date: String::new() };
        let texts: Vec<String> = vertical_lines(&us, 64.0).iter().map(|l| l.text.clone()).collect();
        assert_eq!(texts, ["9:51:23"]);
        assert_eq!(vertical_height(&us, 64.0), CLOCK_TIME_LINE);
        let with_date = ClockLines { date: "2026-12-17".into(), ..us.clone() };
        assert_eq!(clock_width(&us), clock_width(&with_date));
        assert_eq!(clock_width(&us), clock_width(&ClockLines { time: "10:00:00".into(), date: String::new() }));
    }

    /// Issue 1932: an unseparated pattern stays whole and the clock shrinks to fit it, never below the readable floor; a
    /// separated one at the usual thickness needs no shrinking.
    #[test]
    fn the_vertical_clock_shrinks_an_unseparated_line_and_no_other() {
        let plain = ClockLines { time: "140507".into(), date: "20261112".into() };
        let lines = vertical_lines(&plain, 48.0);
        assert_eq!(lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["140507", "20261112"], "whole, unbroken");
        let scale = vertical_scale(&plain, 48.0);
        assert!(scale < 1.0 && scale >= 0.55, "shrunk to fit, not past readability: {scale}");
        // the height follows the packed lines at that scale, and every line at that scale fits the room
        let height = vertical_height(&plain, 48.0);
        let want = (CLOCK_TIME_LINE + CLOCK_DATE_LINE) * scale;
        assert!((height - want).abs() < 0.01, "{height} vs {want}");
        let us = ClockLines { time: "10:34:32 am".into(), date: "11/12/2026".into() };
        assert_eq!(vertical_scale(&us, 48.0), 1.0, "the separated reporter's clock fits whole at the usual size");
        assert_eq!(vertical_height(&us, 48.0), 2.0 * CLOCK_TIME_LINE + 2.0 * CLOCK_DATE_LINE);
        // an empty line never divides by zero and keeps the full size
        let empty = ClockLines { time: String::new(), date: String::new() };
        assert_eq!(vertical_scale(&empty, 48.0), 1.0);
        assert_eq!(vertical_room(30.0), CLOCK_PAD, "a thinner-than-padding island still leaves the padding");
    }

    /// On the right edge the side islands stand: a secondary monitor's are as long as Start over the search button, and the clock
    /// block with the bell, whatever the horizontal row's widths are (issue 2192).
    #[test]
    fn a_vertical_secondary_dock_is_measured_along_its_edge() {
        use rf_win::dock::monitors::Search;
        let clock = clock_width(&ClockLines { time: "8:52 am".into(), date: "13/12/2026".into() });
        // padding, Start, gap, search button, padding; padding, clock block, gap, bell, padding: a field has no room on this edge
        assert_eq!(secondary_lengths(true, Search::Field, clock, true), (88.0, 88.0));
        assert_eq!(secondary_lengths(true, Search::Button, clock, true), (88.0, 88.0));
        assert_eq!(secondary_lengths(true, Search::Button, clock, false).1, 52.0);
        // the horizontal dock is measured as before
        assert_eq!(secondary_lengths(false, Search::Field, clock, true).1, right_width_secondary(clock, true));
    }

    #[test]
    fn at_rest_the_layout_is_the_one_rf_win_hit_tests() {
        let s = slots(5, Some(3));
        let width = middle_width_at_rest(5, 1);
        let mine = rest_layout(&s, width);
        let theirs = slot_spans(&s, &[ICON_REST; 5]);
        assert_eq!(mine.len(), theirs.len());
        for (a, b) in mine.iter().zip(&theirs) {
            assert!((a.0 - b.0).abs() < 0.001 && (a.1 - b.1).abs() < 0.001, "{a:?} vs {b:?}");
        }
    }

    #[test]
    fn a_nearly_empty_dock_shrinks_its_icons_rather_than_overflow() {
        // one icon alone in an island too narrow for it: it shrinks to the room it has
        let one = rest_layout(&[Slot::Icon], 40.0);
        assert!(one[0].1 <= 16.0 + 0.01, "{one:?}");
        // the places only: two icons and the separator, in their own width
        let s = slots(2, Some(0));
        let w = middle_width_at_rest(2, 1);
        let spans = rest_layout(&s, w);
        let (x, ww) = *spans.last().unwrap();
        assert!(x + ww <= w - rf_win::dock::layout::DOCK_PADDING + 0.01);
    }

    #[test]
    fn nothing_to_lay_out() {
        assert!(rest_layout(&[], 100.0).is_empty());
    }

    /// The island is narrower than its items want (the side islands and the screen leave it less): they still lie inside it.
    #[test]
    fn in_a_squeezed_island_the_icons_lie_inside_it() {
        // 8 icons need 12 + 8*44 + 7*10 + 12 = 446 px; the screen leaves only 300
        let s = slots(8, None);
        let spans = rest_layout(&s, 300.0);
        let (last_x, last_w) = *spans.last().unwrap();
        assert!(last_x + last_w <= 300.0 - rf_win::dock::layout::DOCK_PADDING + 0.01, "every icon is inside the window: {spans:?}");
    }

    /// One picture of the dock: the glass is the rest island plus what the magnification adds on both sides, its height is the
    /// island's; the items are in the window's coordinates; the icons that stand out of the glass are listed for the pointer.
    #[test]
    fn a_picture_of_the_dock_is_in_the_windows_coordinates() {
        let s = slots(7, None);
        let w = middle_width_at_rest(7, 0);
        let rest = rest_layout(&s, w);
        let margins = [68.0, 28.0, 68.0, 28.0];
        let baseline = 12.0;
        // at rest: the glass is the island, nothing stands out
        let at_rest = picture(&Frame::at_rest(&rest, w), &s, margins, baseline);
        assert_eq!(at_rest.glass, [68.0, 28.0, w, 72.0]);
        assert!(at_rest.out_of_glass.is_empty());
        assert_eq!(at_rest.items[0], (68.0 + rest[0].0, 44.0));
        // the pointer on the middle icon: wider glass, centred on the island's centre, an icon out of the top
        let centre = rest[3].0 + rest[3].1 / 2.0;
        let f = magnify::frame(&s, &rest, w, centre, 1.0, magnify::Strength::Full, w + 80.0);
        let pic = picture(&f, &s, margins, baseline);
        assert!(pic.glass[2] > w && pic.glass[3] == 72.0);
        assert!((pic.glass[0] + pic.glass[2] / 2.0 - (68.0 + w / 2.0)).abs() < 0.01, "symmetric around the rest island's centre");
        assert!(!pic.out_of_glass.is_empty());
        for b in &pic.out_of_glass {
            assert!(b[1] < 28.0, "only icons over the glass's top edge");
            assert_eq!(b[1] + b[3], 28.0 + 72.0 - baseline, "standing on the baseline");
            assert!(b[1] >= 0.0, "inside the window's headroom: {b:?}");
        }
        // the biggest icon: 8.2 px over the glass
        let big = pic.out_of_glass.iter().map(|b| b[3]).fold(0.0, f32::max);
        assert!((big - 44.0 * 1.55).abs() < 0.01);
        // the device rectangle at 150 %
        assert_eq!(to_device([10.0, 20.0, 30.0, 40.0], 1.5), [15.0, 30.0, 45.0, 60.0]);
    }

    /// A pointer that goes from icon to icon above the glass stays on the dock all the way: in a gap it would leave the window, and the
    /// icons would shrink and grow again at every step. Beyond the outermost icons that stand out nothing is taken.
    #[test]
    fn the_pointer_stays_on_the_dock_between_two_grown_icons() {
        // (icons only, and with a separator among the icons the pointer passes)
        for s in [slots(7, None), slots(7, Some(3))] {
            let w = middle_width_at_rest(7, s.len() - 7);
            let rest = rest_layout(&s, w);
            let margins = [68.0, 28.0, 68.0, 28.0];
            let (first, last) = (rest[2].0 + rest[2].1 / 2.0, rest[5].0 + rest[5].1 / 2.0);
            // 5 px over the glass: under the tops of both icons when the pointer is half way between them
            let y = margins[1] - 5.0;
            for step in 0..=(last - first) as i32 {
                let x = first + step as f32;
                let f = magnify::frame(&s, &rest, w, x, 1.0, magnify::Strength::Full, w + 80.0);
                let pic = picture(&f, &s, margins, 14.0);
                let at = margins[0] + x;
                assert!(
                    pic.out_of_glass.iter().any(|b| b[0] <= at && at <= b[0] + b[2] && b[1] <= y && y <= b[1] + b[3]),
                    "the pointer left the dock at {at}: {:?}",
                    pic.out_of_glass
                );
                // the icons over the glass's top edge are the ones bigger than 72 - 14
                let out: Vec<(f32, f32)> = pic.items.iter().copied().filter(|&(_, w)| w > 58.0).collect();
                let left = pic.out_of_glass.iter().map(|b| b[0]).fold(f32::INFINITY, f32::min);
                let right = pic.out_of_glass.iter().map(|b| b[0] + b[2]).fold(0.0, f32::max);
                assert!((left - out[0].0).abs() < 0.01, "nothing left of the first icon that stands out");
                assert!((right - out[out.len() - 1].0 - out[out.len() - 1].1).abs() < 0.01, "nothing right of the last one");
            }
        }
    }

    #[test]
    fn device_pixels_become_logical_ones() {
        let r = Rect::from_xywh(300, 900, 150, 108);
        assert_eq!(logical(r, 1.5), (200.0, 600.0, 100.0, 72.0));
        // a broken scale never divides by zero
        assert_eq!(logical(r, 0.0), (300.0, 900.0, 150.0, 108.0));
    }

    #[test]
    fn the_animation_setting_turns_the_grow_into_a_jump() {
        assert_eq!(hover_duration(true), 160);
        assert_eq!(hover_duration(false), 0);
    }

    #[test]
    fn weather_codes_get_pictures() {
        assert_eq!(weather_picture(0, true), WeatherPicture::Sun);
        assert_eq!(weather_picture(0, false), WeatherPicture::Moon);
        assert_eq!(weather_picture(2, true), WeatherPicture::CloudSun);
        assert_eq!(weather_picture(2, false), WeatherPicture::CloudMoon);
        assert_eq!(weather_picture(3, true), WeatherPicture::Cloud);
        assert_eq!(weather_picture(45, true), WeatherPicture::Fog);
        assert_eq!(weather_picture(53, true), WeatherPicture::Drizzle);
        assert_eq!(weather_picture(63, true), WeatherPicture::Rain);
        assert_eq!(weather_picture(82, false), WeatherPicture::Rain);
        assert_eq!(weather_picture(73, true), WeatherPicture::Snow);
        assert_eq!(weather_picture(95, true), WeatherPicture::Thunder);
        assert_eq!(weather_picture(99, true), WeatherPicture::Hail);
        // a code nobody documented still gets a picture
        assert_eq!(weather_picture(200, true), WeatherPicture::Cloud);
    }

    #[test]
    fn the_weather_is_asked_again_by_how_the_last_ask_ended() {
        use rf_win::weather::{Observation, Outcome};
        let ok = Outcome::Weather(Observation { temp_c: 1.0, code: 0, is_day: true });
        assert_eq!(next_weather_refresh(&ok, 0), Duration::from_secs(30 * 60));
        // a failure: sooner, then slower and slower, never beyond the normal rate
        let waits: Vec<u64> = (1..=8).map(|n| next_weather_refresh(&Outcome::Failed, n).as_secs()).collect();
        assert_eq!(waits, vec![300, 600, 1200, 1800, 1800, 1800, 1800, 1800]);
        assert!(waits[0] < 30 * 60);
        assert_eq!(next_weather_refresh(&Outcome::Failed, 0), Duration::from_secs(300), "no count yet: the first wait");
        assert_eq!(next_weather_refresh(&Outcome::Failed, u32::MAX), Duration::from_secs(1800), "no overflow");
        // a city nobody knows is not asked about every few minutes
        assert_eq!(next_weather_refresh(&Outcome::UnknownPlace, 0), Duration::from_secs(3600));
    }

    #[test]
    fn icons_are_asked_for_at_the_biggest_size_they_get() {
        // 44 px grown 1.55 times: 68.2, rounded up
        assert_eq!(icon_request_px(1.0), 69);
        assert_eq!(icon_request_px(1.5), 103);
        assert_eq!(icon_request_px(2.0), 137);
        assert_eq!(icon_request_px(0.0), 69);
        assert_eq!(icon_request_px(100.0), 512);
        // never smaller than an icon at the biggest size is wide at this scale
        for scale in [1.0f32, 1.25, 1.5, 1.75, 2.0, 3.0] {
            assert!(icon_request_px(scale) as f32 >= ICON_REST * magnify::MAX_PEAK * scale - 0.001);
        }
    }

    #[test]
    fn icons_are_asked_for_at_the_size_the_dock_unit_draws_them() {
        // the unit is the monitor's scale times the dock's size: a small dock (0.85) on a 100 % monitor needs fewer pixels, a big one more
        assert_eq!(icon_request_px(0.85), 58);
        assert_eq!(icon_request_px(1.4), 96);
        assert_eq!(icon_request_px(1.25 * 1.2), 103);
        // the kept sizes: rest, peak, a step between; one when the magnification is off; two for the subtle one
        assert_eq!(icon_sizes(1.0, magnify::MAX_PEAK), vec![44, 55, 69]);
        assert_eq!(icon_sizes(1.0, 1.0), vec![44]);
        assert_eq!(icon_sizes(1.0, magnify::Strength::Subtle.peak()), vec![44, 55]);
        assert_eq!(icon_sizes(1.5, magnify::MAX_PEAK), vec![66, 82, 103]);
        assert_eq!(*icon_sizes(2.0, magnify::MAX_PEAK).last().unwrap(), icon_request_px(2.0));
    }

    #[test]
    fn the_picture_drawn_is_one_to_one_at_rest_and_at_the_peak_and_never_reduced_much_between() {
        use rf_win::dock::iconpick::{MAX_STEP, pick_level};
        // The layout (rest widths, the magnification's frames) decides the width an icon is drawn at; the kept sizes are chosen from the
        // unit and the peak alone. This ties the two together, for every dock size x monitor scale a user can have.
        let slots: Vec<Slot> = vec![Slot::Icon, Slot::Icon, Slot::Separator, Slot::Icon, Slot::Icon, Slot::Icon];
        let rest = rest_layout(&slots, 5.0 * 54.0 + 20.0);
        for unit in [0.85f32, 1.0, 1.1, 1.2, 1.25, 1.4, 1.5, 1.7, 1.75, 2.0, 2.4, 3.0] {
            for strength in [magnify::Strength::Subtle, magnify::Strength::Full] {
                let sizes = icon_sizes_with_small(unit, strength.peak(), unit);
                let pick = |w: f32| sizes[pick_level(&sizes, w * unit)] as f32;
                // at rest every icon is drawn at 44 units: the rest picture, pixel for pixel (within the rounding of a pixel)
                for &(_, w) in rest.iter().zip(&slots).filter(|(_, s)| **s == Slot::Icon).map(|(r, _)| r) {
                    assert!((pick(w) - w * unit).abs() <= 1.0, "rest at {unit}: drawn {} px, picture {} px, {sizes:?}", w * unit, pick(w));
                }
                // under the pointer at the full height of the bell: the icon is as big as it gets, and the top picture is the one
                let rest_width = 5.0 * 54.0 + 20.0;
                let centre_of_third = rest[3].0 + rest[3].1 / 2.0;
                let top = magnify::frame(&slots, &rest, rest_width, centre_of_third, 1.0, strength, 10_000.0);
                let biggest = top.spans.iter().zip(&slots).filter(|(_, s)| **s == Slot::Icon).map(|(s, _)| s.1).fold(0.0f32, f32::max);
                assert!((biggest - ICON_REST * strength.peak()).abs() < 0.01, "{biggest}");
                assert!((pick(biggest) - biggest * unit).abs() <= 1.0, "peak at {unit}: drawn {} px, picture {} px, {sizes:?}", biggest * unit, pick(biggest));
                assert_eq!(*sizes.last().unwrap() as f32, pick(biggest), "the peak is drawn with the largest picture");
                // in between, whatever the pointer and the height of the bell: not enlarged by more than a pixel, reduced by a quarter at most
                for step in 0..=20 {
                    let height = step as f32 / 20.0;
                    for x in (0..=24).map(|i| i as f32 * rest_width / 24.0) {
                        let f = magnify::frame(&slots, &rest, rest_width, x, height, strength, 10_000.0);
                        for (&(_, w), _) in f.spans.iter().zip(&slots).filter(|(_, s)| **s == Slot::Icon) {
                            let (drawn, kept) = (w * unit, pick(w));
                            assert!(kept + 1.0 >= drawn, "enlarged at {unit}: drawn {drawn}, picture {kept}, {sizes:?}");
                            assert!(kept / drawn <= MAX_STEP + 0.05, "reduced too much at {unit}: drawn {drawn}, picture {kept}, {sizes:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_small_picture_for_the_menus_is_below_the_rest_size_and_only_added_when_it_is() {
        // a 20 px picture at 100 %, 40 at 200 %: the preview's title (16) and the app menu's name row (18) are drawn at about that
        assert_eq!(icon_sizes_with_small(1.0, magnify::MAX_PEAK, 1.0), vec![20, 44, 55, 69]);
        assert_eq!(icon_sizes_with_small(2.0, magnify::MAX_PEAK, 2.0), vec![40, 88, 110, 137]);
        // a dock size of 0.85 on a 100 % monitor: the rest picture is 37 px, still above it (38 is the peak, rounded up)
        assert_eq!(icon_sizes_with_small(0.85, 1.0, 1.0), vec![20, 37, 38]);
        // nonsense scale of the monitor reads as 100 %
        assert_eq!(icon_sizes_with_small(1.0, 1.0, f32::NAN)[0], 20);
        // a rest picture that is not above it leaves the set alone
        assert_eq!(icon_sizes_with_small(0.3, 1.0, 1.0), icon_sizes(0.3, 1.0));
    }

    #[test]
    fn a_secondary_left_island_without_start_is_its_search_alone() {
        use rf_win::dock::monitors::Search;
        // (the statics are the process's: this test sets and puts back the switch, and the search's mode is left at its default)
        set_start_main_only(true);
        assert!(!secondary_logo(Some(Search::Field)));
        assert!(secondary_logo(None), "with the search hidden too the button stays: the island is never empty");
        assert_eq!(width_without_logo(Search::Field), left_width_with(Some(Search::Field), None, None) - LOGO - LOGO_GAP);
        assert_eq!(width_without_logo(Search::Button), left_width_with(Some(Search::Button), None, None) - LOGO - LOGO_GAP);
        set_start_main_only(false);
        assert!(secondary_logo(Some(Search::Field)));
    }

    #[test]
    fn icon_keys_tell_sources_apart() {
        use rf_win::dock::IconSource;
        let a = icon_key(&IconSource::File("C:\\a.exe".into()));
        let b = icon_key(&IconSource::File("C:\\b.exe".into()));
        let c = icon_key(&IconSource::Packaged("a!b".into()));
        assert_ne!(a, b);
        assert_ne!(a, c);
        assert_eq!(a, icon_key(&IconSource::File("C:\\a.exe".into())));
    }

    #[test]
    fn placeholders_show_a_letter() {
        assert_eq!(initial("chrome"), "C");
        assert_eq!(initial("  1Password"), "1");
        assert_eq!(initial("İstanbul"), "İ");
        assert_eq!(initial(""), "?");
        assert_eq!(initial("--"), "?");
    }
}

/// Issue 3428: a full row with a button for each window.
#[cfg(test)]
mod overflow_tests {
    use super::*;
    use rf_win::dock::{DockApp, IconSource, Place, model};

    fn button(name: &str, window: Option<isize>, active: bool) -> DockItem {
        DockItem::App(DockApp { key: name.to_lowercase(), name: name.into(), pinned: window.is_none(), launch: None, icon: IconSource::Window(0), windows: window.into_iter().collect(), active })
    }

    /// A pin that does not run, A's two windows (the second in front), B's three, the line and the two places.
    fn row() -> Vec<DockItem> {
        vec![button("P", None, false), button("A", Some(1), false), button("A", Some(2), true), button("B", Some(3), false), button("B", Some(4), false), button("B", Some(5), false), DockItem::Separator, DockItem::Place(Place::RecycleBin), DockItem::Place(Place::Downloads)]
    }

    fn names(items: &[DockItem]) -> String {
        items
            .iter()
            .map(|i| match i {
                DockItem::App(a) => format!("{}{}", a.name, a.windows.first().map_or(String::new(), |w| w.to_string())),
                DockItem::Separator => "|".into(),
                DockItem::Place(_) => "place".into(),
                DockItem::Overflow => "more".into(),
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn hidden_names(hidden: &[DockApp]) -> Vec<isize> {
        hidden.iter().flat_map(|a| a.windows.clone()).collect()
    }

    /// An app that runs, with all its windows (the list before the windows get a button each).
    fn app(name: &str, windows: &[isize], active: bool) -> DockItem {
        DockItem::App(DockApp { key: name.to_lowercase(), name: name.into(), pinned: false, launch: None, icon: IconSource::Window(0), windows: windows.to_vec(), active })
    }

    #[test]
    fn the_least_width_is_each_item_at_its_own_least_with_the_least_gaps() {
        // with the titles an open window keeps a title that can be read, a pin and a place are icons
        assert_eq!(least_width(&row(), true), 24.0 + 5.0 * TASK_TITLE_MIN_W + 3.0 * TASK_PIN_W + 1.0 + 8.0 * 2.0);
        // without them no icon is squeezed
        assert_eq!(least_width(&row(), false), 24.0 + 8.0 * ICON_REST + 1.0 + 8.0 * 2.0);
        assert_eq!(least_width(&[], true), 24.0);
    }

    #[test]
    fn the_last_window_buttons_without_room_stand_behind_a_button_after_the_last_app() {
        // room for all at their least: nothing is hidden and no button is added
        let (shown, hidden) = overflow(row(), 601.0, true);
        assert_eq!((shown, hidden.len()), (row(), 0));
        // one unit short: the last window button goes, and the overflow button's own place is paid for by it
        let (shown, hidden) = overflow(row(), 600.0, true);
        assert_eq!(names(&shown), "P A1 A2 B3 B4 more | place place");
        assert_eq!(hidden_names(&hidden), [5]);
        assert!(least_width(&shown, true) <= 600.0, "what is left fits");
        let (shown, hidden) = overflow(row(), 500.0, true);
        assert_eq!(names(&shown), "P A1 A2 B3 more | place place");
        assert_eq!(hidden_names(&hidden), [4, 5]);
        assert!(least_width(&shown, true) <= 500.0);
        // very little room: the window in front and the pin stay, whatever the room; the hidden ones keep the row's order
        let (shown, hidden) = overflow(row(), 100.0, true);
        assert_eq!(names(&shown), "P A2 more | place place");
        assert_eq!(hidden_names(&hidden), [1, 3, 4, 5]);
        // without titles: icons at their own size, then the overflow
        assert_eq!(overflow(row(), 393.0, false).1.len(), 0);
        assert_eq!(hidden_names(&overflow(row(), 392.0, false).1), [4, 5]);
        // nothing to hide: the row is left as it is (it shrinks as it always did)
        let pins = vec![button("P", None, false), button("Q", None, false)];
        assert_eq!(overflow(pins.clone(), 10.0, true), (pins, Vec::new()));
        assert_eq!(overflow(Vec::new(), 0.0, true), (Vec::new(), Vec::new()));
    }

    /// Off means off: with "Always" the row is the very list it was given, whatever the room, and nothing is kept or made beside it.
    #[test]
    fn with_always_the_row_is_the_list_it_was_given() {
        use crate::settings::DockCombine;
        let apps = vec![button("P", None, false), app("A", &[1, 2, 3], true), app("B", &[4], false), DockItem::Separator, DockItem::Place(Place::RecycleBin)];
        let mut seen = Vec::new();
        for room in [None, Some(0.0), Some(50.0), Some(5000.0)] {
            for titles in [true, false] {
                let given = apps.clone();
                let at = given.as_ptr();
                let (row, hidden) = row_for(DockCombine::Always, given, &mut seen, 2, room, titles, &[1, 2, 3, 4]);
                assert_eq!((&row, hidden.capacity()), (&apps, 0));
                assert_eq!(row.as_ptr(), at, "the very list it was given: nothing is copied");
            }
        }
        assert!(seen.is_empty(), "nothing is kept");
        assert_eq!(apps_in_row(Vec::new(), &[]).capacity(), 0, "and no list with an item for each app is made beside it");
    }

    /// Each monitor's Dock by itself (the apps shown where their windows are): split, first button, order and overflow come from
    /// the windows on that monitor.
    #[test]
    fn each_monitors_dock_works_from_the_windows_on_that_monitor() {
        use crate::settings::DockCombine;
        use rf_win::dock::monitors::{AppsWhere, filter_groups};
        use rf_win::dock::{Launch, PinnedApp};
        use rf_win::tasklist::Task;
        let pins = vec![PinnedApp { name: "A".into(), aumid: Some("a".into()), exe: None, launch: Launch::Packaged("a".into()), icon: IconSource::Packaged("a".into()) }];
        let groups = |windows: &[isize]| vec![("a".to_string(), windows.iter().map(|&hwnd| Task { hwnd, title: format!("w{hwnd}"), pid: 1, exe: None, app_id: Some("a".into()), minimized: false, relaunch: None }).collect::<Vec<_>>())];
        // the row of one monitor's Dock: the windows `here` are on it, the others on the second monitor
        let dock_with = |combine: DockCombine, rule: AppsWhere, monitor: isize, windows: &[isize], on_first: &[isize], seen: &mut Vec<isize>, room: f32| {
            let on_first = on_first.to_vec();
            let shown = filter_groups(rule, monitor, groups(windows), move |t: &Task| Some(if on_first.contains(&t.hwnd) { 1 } else { 2 }));
            // (every open window, on whichever monitor, as the island has it from the docks' one listing)
            row_for(combine, model::merge(&pins, shown, 0), seen, 0, Some(room), true, windows)
        };
        let dock = |rule: AppsWhere, monitor: isize, windows: &[isize], on_first: &[isize], seen: &mut Vec<isize>, room: f32| dock_with(DockCombine::Never, rule, monitor, windows, on_first, seen, room);
        let windows_of = |items: &[DockItem]| -> Vec<isize> { items.iter().filter_map(|i| if let DockItem::App(a) = i { a.windows.first().copied() } else { None }).collect() };
        // (the buttons that follow no other of their app: the one the app's badge is drawn on)
        let firsts = |items: &[DockItem]| (0..items.len()).filter(|ix| matches!(items[*ix], DockItem::App(_)) && !model::follows(items, *ix)).count();
        let (mut first, mut second) = (Vec::new(), Vec::new());
        // five windows, two on the first monitor and three on the second: each Dock has its own buttons and its own first one
        let all = [1, 2, 3, 4, 5];
        let (a, _) = dock(AppsWhere::WindowMonitor, 1, &all, &[1, 2], &mut first, 2000.0);
        let (b, _) = dock(AppsWhere::WindowMonitor, 2, &all, &[1, 2], &mut second, 2000.0);
        assert_eq!((windows_of(&a), windows_of(&b)), (vec![1, 2], vec![3, 4, 5]));
        assert_eq!((firsts(&a), firsts(&b)), (1, 1), "a first button on each");
        // the second Dock is full and the first is not: only the second has an overflow button
        let (a, hidden_a) = dock(AppsWhere::WindowMonitor, 1, &[1, 2, 4, 5, 6], &[2], &mut first, 420.0);
        let (b, hidden_b) = dock(AppsWhere::WindowMonitor, 2, &[1, 2, 4, 5, 6], &[2], &mut second, 420.0);
        assert!(hidden_a.is_empty() && !a.contains(&DockItem::Overflow));
        assert!(b.contains(&DockItem::Overflow) && windows_of(&b).len() + hidden_b.len() == 4);
        // "When the Dock is full" in the same rooms: the app is one button on the full Dock and a button for each window on the other
        let (a, _) = dock_with(DockCombine::Full, AppsWhere::WindowMonitor, 1, &[1, 2, 4, 5, 6, 7], &[2, 7], &mut first, 420.0);
        let (b, hidden_b) = dock_with(DockCombine::Full, AppsWhere::WindowMonitor, 2, &[1, 2, 4, 5, 6, 7], &[2, 7], &mut second, 420.0);
        assert_eq!(windows_of(&a), [2, 7]);
        assert!(matches!(&b[0], DockItem::App(app) if app.windows.len() == 4) && hidden_b.is_empty() && !b.contains(&DockItem::Overflow));
        // its last window here goes to the other monitor: the pin is idle here, as it always was
        let (a, _) = dock(AppsWhere::WindowMonitor, 1, &[1, 2, 4, 5, 6], &[], &mut first, 2000.0);
        assert!(matches!(&a[0], DockItem::App(app) if app.pinned && !app.running()));
        // every app on every Dock: both have all the windows
        let (a, _) = dock(AppsWhere::Everywhere, 1, &all, &[1, 2], &mut Vec::new(), 2000.0);
        assert_eq!(windows_of(&a), all);
    }

    /// "When the Dock is full" (issue 3428). A pin, A with three windows (the second in front), B with one, C with five, D with
    /// three, the line and a place.
    #[test]
    fn when_the_dock_is_full_the_app_with_the_most_windows_goes_back_to_one_button_first() {
        use crate::settings::DockCombine;
        let apps = || vec![button("P", None, false), app("A", &[1, 2, 3], true), app("B", &[4], false), app("C", &[5, 6, 7, 8, 9], false), app("D", &[10, 11, 12], false), DockItem::Separator, DockItem::Place(Place::RecycleBin)];
        let none: Vec<String> = Vec::new();
        // every window a button, with titles: twelve buttons that keep a title, the pin, the line, the place, fourteen gaps
        let all = 24.0 + 12.0 * TASK_TITLE_MIN_W + TASK_PIN_W + 1.0 + TASK_PIN_W + 14.0 * 2.0;
        assert_eq!(combined_when_full(&apps(), all, true), none, "room for all: nothing is combined");
        assert_eq!(combined_when_full(&apps(), all - 1.0, true), ["c"], "the app with the most windows first");
        // C's five buttons as one save four buttons and their gaps; then A and D have three each: the one further left goes first
        let c_saves = 4.0 * (TASK_TITLE_MIN_W + 2.0);
        assert_eq!(combined_when_full(&apps(), all - c_saves, true), ["c"]);
        assert_eq!(combined_when_full(&apps(), all - c_saves - 1.0, true), ["c", "a"]);
        assert_eq!(combined_when_full(&apps(), 300.0, true), ["c", "a", "d"], "B has one window: nothing to combine");
        // which window is in front, and the order the app lists its windows in, change nothing
        let used = vec![button("P", None, false), app("A", &[3, 1, 2], false), app("B", &[4], false), app("C", &[5, 6, 7, 8, 9], false), app("D", &[12, 10, 11], true), DockItem::Separator, DockItem::Place(Place::RecycleBin)];
        assert_eq!(combined_when_full(&used, all - c_saves - 1.0, true), ["c", "a"]);
        // without titles the icons keep their size, and the limit is theirs
        let icons = 24.0 + 14.0 * ICON_REST + 1.0 + 14.0 * 2.0;
        assert_eq!(combined_when_full(&apps(), icons, false), none);
        assert_eq!(combined_when_full(&apps(), icons - 1.0, false), ["c"]);
        // the row: a combined app is the app's own item, with all its windows; the others have a button for each window
        let row = |room: f32, seen: &mut Vec<isize>| row_for(DockCombine::Full, apps(), seen, 2, Some(room), true, &[]);
        let mut seen = Vec::new();
        let (items, hidden) = row(all - 1.0, &mut seen);
        assert_eq!(names(&items), "P A1 A2 A3 B4 C5 D10 D11 D12 | place");
        assert!(hidden.is_empty() && items.contains(&apps()[3]), "C is the very item it is with \"Always\"");
        // they come apart again when there is room, in the order they had
        let (items, _) = row(all, &mut seen);
        assert_eq!(names(&items), "P A1 A2 A3 B4 C5 C6 C7 C8 C9 D10 D11 D12 | place");
        // the same windows in the same room are the same row, whichever way the room was reached: nothing flips at the limit
        let mut rows = std::collections::HashMap::new();
        let rooms: Vec<i32> = (200..=1300).step_by(5).collect();
        for room in rooms.iter().chain(rooms.iter().rev()).chain(&rooms) {
            let got = row(*room as f32, &mut seen);
            let first = rows.entry(*room).or_insert_with(|| got.clone()).clone();
            assert_eq!(first, got, "room {room}");
        }
        // and more room never combines more
        let combined = |room: i32| combined_when_full(&apps(), room as f32, true).len();
        assert!(rooms.windows(2).all(|r| combined(r[0]) >= combined(r[1])));
        // every app one button and still no room: the overflow button takes what is left, the window in front stays in the row,
        // and every window is in the row or behind the button
        let (items, hidden) = row(300.0, &mut seen);
        assert!(items.contains(&DockItem::Overflow) && items.iter().any(|i| matches!(i, DockItem::App(a) if a.windows.contains(&2))), "{}", names(&items));
        let in_row: usize = items.iter().map(|i| if let DockItem::App(a) = i { a.windows.len() } else { 0 }).sum();
        assert_eq!(in_row + hidden_names(&hidden).len(), 12);
        // one app with many windows: one button when they do not fit, all of them when they do
        let many = || vec![app("M", &(1..=30).collect::<Vec<isize>>(), true)];
        let (items, hidden) = row_for(DockCombine::Full, many(), &mut Vec::new(), 1, Some(1400.0), true, &[]);
        assert_eq!((items, hidden.len()), (many(), 0));
        assert_eq!(row_for(DockCombine::Full, many(), &mut Vec::new(), 1, Some(5000.0), true, &[]).0.len(), 30);
        // no room known yet (the Dock is still being laid out): a button for each window, nothing combined on a guess
        assert_eq!(row_for(DockCombine::Full, apps(), &mut Vec::new(), 2, None, true, &[]).0.len(), 15);
    }

    /// A window keeps its place in a Dock's row for as long as it is open anywhere, the first one too, with a button for each
    /// window and with "When the Dock is full": after a while on another monitor, after its app stood on the left island, and
    /// after a full row. Only a closed window is forgotten.
    #[test]
    fn a_window_that_was_away_comes_back_to_its_place_the_first_one_too() {
        use crate::settings::DockCombine;
        for combine in [DockCombine::Never, DockCombine::Full] {
            let mut seen = Vec::new();
            let mut row = |a: &[isize], open: &[isize], room: f32| {
                let apps: Vec<DockItem> = [app("A", a, false), app("B", &[9], false)].into_iter().filter(|i| matches!(i, DockItem::App(x) if x.running())).collect();
                let (items, hidden) = row_for(combine, apps, &mut seen, 0, Some(room), true, open);
                (items.iter().filter_map(|i| if let DockItem::App(x) = i { (x.name == "A").then(|| x.windows.clone()) } else { None }).flatten().collect::<Vec<isize>>(), (0..items.len()).filter(|ix| model::follows(&items, *ix)).count(), hidden.len())
            };
            assert_eq!(row(&[1, 2, 3], &[1, 2, 3, 9], 2000.0).0, [1, 2, 3], "{combine:?}");
            // the first window goes to another monitor: the next one is the first here, and one button follows it
            assert_eq!(row(&[3, 2], &[3, 2, 1, 9], 2000.0), (vec![2, 3], 1, 0), "{combine:?}");
            // it comes back, in front: where it stood, and the first again
            assert_eq!(row(&[1, 3, 2], &[1, 3, 2, 9], 2000.0), (vec![1, 2, 3], 2, 0), "{combine:?}");
            // the app on the left island (not in this row), its windows used there, then back in the row
            row(&[], &[2, 1, 3, 9], 2000.0);
            assert_eq!(row(&[3, 1, 2], &[3, 1, 2, 9], 2000.0).0, [1, 2, 3], "{combine:?}");
            // a row too full for them (one button for the app, or some behind the overflow button), then room again
            row(&[3, 1, 2], &[3, 1, 2, 9], 150.0);
            assert_eq!(row(&[2, 3, 1], &[2, 3, 1, 9], 2000.0).0, [1, 2, 3], "{combine:?}");
            // a window that was open on another monitor all along comes here for the first time: at the right of its app's
            assert_eq!(row(&[7, 2, 3, 1], &[7, 2, 3, 1, 9], 2000.0).0, [1, 2, 3, 7], "{combine:?}");
            // closed is forgotten: window 1 closes, and a window opened later is a new one at the right
            row(&[7, 2, 3], &[7, 2, 3, 9], 2000.0);
            assert_eq!(row(&[8, 7, 2, 3], &[8, 7, 2, 3, 9], 2000.0).0, [2, 3, 7, 8], "{combine:?}");
        }
    }

    /// What a drag, the numbers of Win+1.. and the pin file go by (`apps_in_row`) is in step with the row whatever the room: an item
    /// for each run of the row, the same app or the same thing, in the same order, the overflow button among them. And that button
    /// stands right after the last window's button, before the recent apps.
    #[test]
    fn the_list_with_an_item_for_each_app_is_in_step_with_the_row_and_the_overflow_button_stands_before_the_recent_apps() {
        use crate::settings::DockCombine;
        let recent = DockItem::App(DockApp { key: "r".into(), name: "R".into(), pinned: false, launch: None, icon: IconSource::Window(0), windows: Vec::new(), active: false });
        let whole = vec![button("P", None, false), app("A", &[1, 2, 3], true), app("B", &[4], false), app("C", &[5, 6, 7, 8, 9], false), DockItem::Separator, recent.clone(), DockItem::Separator, DockItem::Place(Place::RecycleBin)];
        let kind = |i: &DockItem| if let DockItem::App(a) = i { DockItem::App(DockApp { windows: Vec::new(), active: false, ..a.clone() }) } else { i.clone() };
        for combine in [DockCombine::Never, DockCombine::Full] {
            for titles in [true, false] {
                for room in (0..=900).step_by(7) {
                    let (items, hidden) = row_for(combine, whole.clone(), &mut Vec::new(), 2, Some(room as f32), titles, &[]);
                    let apps = apps_in_row(whole.clone(), &hidden);
                    let firsts: Vec<DockItem> = model::runs(&items).iter().map(|&(first, _)| kind(&items[first])).collect();
                    assert_eq!(firsts, apps.iter().map(kind).collect::<Vec<_>>(), "{combine:?}, room {room}");
                    // every window is in the row or behind the button, once; the one in front is in the row; "Never" combines none
                    let mut windows: Vec<isize> = items.iter().filter_map(|i| if let DockItem::App(a) = i { Some(a) } else { None }).chain(&hidden).flat_map(|a| a.windows.clone()).collect();
                    assert!(items.iter().any(|i| matches!(i, DockItem::App(a) if a.windows.contains(&2))), "room {room}");
                    windows.sort();
                    assert_eq!(windows, [1, 2, 3, 4, 5, 6, 7, 8, 9], "{combine:?}, room {room}");
                    assert!(combine == DockCombine::Full || items.iter().all(|i| !matches!(i, DockItem::App(a) if a.windows.len() > 1)), "room {room}");
                    assert_eq!(items.contains(&DockItem::Overflow), !hidden.is_empty(), "room {room}");
                    if let Some(at) = items.iter().position(|i| *i == DockItem::Overflow) {
                        assert!(matches!(&items[at.saturating_sub(1)], DockItem::App(a) if a.running() || a.pinned), "room {room}: after a window's button or a pin");
                        assert!(at < items.iter().position(|i| *i == recent).unwrap(), "room {room}: before the recent apps");
                    }
                }
            }
        }
        // an app with all its windows behind the button has no item; one with some of them there has, with all its windows
        let (items, hidden) = row_for(DockCombine::Never, whole.clone(), &mut Vec::new(), 2, Some(420.0), true, &[]);
        assert_eq!((names(&items), hidden_names(&hidden)), ("P A1 A2 more | R | place".to_string(), vec![3, 4, 5, 6, 7, 8, 9]));
        assert_eq!(apps_in_row(whole.clone(), &hidden), [whole[0].clone(), whole[1].clone(), DockItem::Overflow, DockItem::Separator, recent, DockItem::Separator, whole[7].clone()]);
    }

    /// The clock makes the right island a character wider and narrower as the time goes: a row at the limit must not combine and
    /// come apart with it. But the fit that is kept for that is the row's as it is: when a window opens or closes, or anything
    /// else the row is made of changes, it is fitted to the room there is, and a tray icon's width is more than the clock's.
    #[test]
    fn the_clock_alone_does_not_turn_a_row_at_the_limit_and_anything_else_fits_it_to_the_room_there_is() {
        let fitted = |last, now, same_row| fitted_room(last, now, same_row, ROOM_SLACK);
        assert_eq!(fitted(None, Some(600.0), true), Some(600.0), "the first fit");
        assert_eq!(fitted(Some(600.0), Some(593.0), true), Some(593.0), "less room: at once");
        assert_eq!(fitted(Some(593.0), Some(600.0), true), Some(593.0), "the digit goes again: the fit stays");
        assert_eq!(fitted(Some(593.0), Some(600.0), false), Some(600.0), "another row: the room there is");
        assert_eq!(fitted(Some(593.0), Some(593.0 + ROOM_SLACK), true), Some(593.0));
        assert_eq!(fitted(Some(593.0), Some(594.0 + ROOM_SLACK), true), Some(594.0 + ROOM_SLACK), "more than the clock makes");
        assert_eq!(fitted(Some(593.0), None, true), None);
        // a digit is as wide as the clock draws it, whatever the size of the side islands: the slack is counted in their units
        assert!(ROOM_SLACK > CLOCK_CHAR && ROOM_SLACK < 2.0 * CLOCK_CHAR, "one digit, not two");
        assert_eq!(fitted_room(Some(593.0), Some(593.0 + 1.5 * CLOCK_CHAR), true, ROOM_SLACK * 1.5), Some(593.0), "side islands half as large again");
        use crate::settings::DockCombine;
        let apps = |a: &[isize]| vec![app("A", a, true), app("B", &[4], false)];
        let limit = |a: &[isize]| least_width(&model::split_windows(apps(a), &mut Vec::new(), 2, &[], &[]), true);
        // (the room and the row: `same_row` is what `apply` finds, the same windows as at the last fit)
        let mut room = None;
        let mut fit = |a: &[isize], now: f32, same_row: bool| {
            room = fitted_room(room, Some(now), same_row, ROOM_SLACK);
            row_for(DockCombine::Full, apps(a), &mut Vec::new(), 2, room, true, &[]).0.len()
        };
        // the clock going back and forth turns the row once at most
        let three = limit(&[1, 2, 3]);
        assert_eq!([three, three - 7.0, three, three - 7.0, three].map(|now| fit(&[1, 2, 3], now, true)), [4, 2, 2, 2, 2]);
        // a tray icon comes and goes: the row gives way and comes back
        assert_eq!([three - 7.0, three - 35.0, three - 7.0, three + 21.0].map(|now| fit(&[1, 2, 3], now, true)), [2, 2, 2, 4]);
        assert_eq!([three, three - 28.0, three].map(|now| fit(&[1, 2, 3], now, true)), [4, 2, 4]);
        // the kept fit does not outlast its row: a window closes while the row is combined, and what is left has room
        assert_eq!(fit(&[1, 2, 3], three - 7.0, true), 2);
        assert_eq!(fit(&[1, 2], three - 7.0, false), 3, "the two that are left fit");
        // and a window that opens is fitted to the room there is, not to the one kept
        assert_eq!(fit(&[1, 2], limit(&[1, 2]) - 7.0, false), 2);
        assert_eq!(fit(&[1, 2, 3], three, false), 4, "all three fit in the room there is now");
    }

    /// An open window is a button with its title at every size of the Dock (80 to 150 %) and scale of the display (100 to 175 %):
    /// a full row has such buttons at their least width, and whole pixels can draw that a part of a pixel narrower.
    #[test]
    fn a_titled_button_at_its_least_width_keeps_its_title_at_every_size_and_scale() {
        let drawn: Vec<f32> = (80..=150).step_by(5).flat_map(|size| [1.0, 1.25, 1.5, 1.75].map(|scale| whole_pixels(102.3, TASK_TITLE_MIN_W, size as f32 / 100.0 * scale).1)).collect();
        assert!(drawn.iter().any(|w| *w < TASK_TITLE_MIN_W) && drawn.iter().all(|w| shows_title(*w, TASK_TITLE_MIN_W, true)), "{drawn:?}");
        // with an app a button ("Always") the width as it is drawn decides; a button laid out narrower is an icon either way
        assert!(drawn.iter().all(|w| shows_title(*w, TASK_TITLE_MIN_W, false) == (*w >= TASK_TITLE_MIN_W)) && !shows_title(87.0, 87.0, true));
    }

    /// Win+1.. counts the apps. One whose windows all stand behind the overflow button keeps its number, so the numbers of the
    /// apps after it (the recent apps too) stay what they are with room for all.
    #[test]
    fn an_app_with_no_button_left_keeps_its_number() {
        use crate::settings::DockCombine;
        let recent = DockItem::App(DockApp { key: "r".into(), name: "R".into(), pinned: false, launch: None, icon: IconSource::Window(0), windows: Vec::new(), active: false });
        let whole = vec![button("P", None, false), app("A", &[1, 2, 3], true), app("B", &[4], false), app("C", &[5, 6], false), DockItem::Separator, recent, DockItem::Separator, DockItem::Place(Place::RecycleBin)];
        // room for all: nothing is away, every number is its place in the list
        let (_, hidden) = row_for(DockCombine::Never, whole.clone(), &mut Vec::new(), 2, Some(5000.0), true, &[]);
        let away = apps_away(&whole, &hidden);
        assert!(away.is_empty() && (0..5).all(|n| number_in_row(n, &away) == Some(n)));
        // P, A's first two windows and the overflow button: B and C have no button, A has one of its windows behind it
        let (items, hidden) = row_for(DockCombine::Never, whole.clone(), &mut Vec::new(), 2, Some(420.0), true, &[]);
        assert_eq!(names(&items), "P A1 A2 more | R | place");
        let away = apps_away(&whole, &hidden);
        assert_eq!(away.iter().map(|(n, a)| (*n, a.name.as_str(), a.windows.len())).collect::<Vec<_>>(), [(2, "B", 1), (3, "C", 2)]);
        // P is 0 and A is 1 as before, B and C answer from behind the button, and the recent app is still 4
        let apps = apps_in_row(whole.clone(), &hidden);
        assert_eq!((0..5).map(|n| number_in_row(n, &away)).collect::<Vec<_>>(), [Some(0), Some(1), None, None, Some(2)]);
        // (the places go by the apps of that list: the overflow button, the line and the place are no apps)
        let nth = |place: usize| apps.iter().filter(|i| matches!(i, DockItem::App(_))).nth(place).cloned();
        assert_eq!((nth(1), nth(2)), (Some(whole[1].clone()), Some(whole[5].clone())), "A whole, with the window behind the button; then R");
    }

    /// The sign of a combined app: the running mark twice, only with "When the Dock is full" and only on a button that stands for
    /// two windows or more.
    #[test]
    fn a_button_that_stands_for_several_combined_windows_has_the_running_mark_twice() {
        use crate::settings::DockCombine;
        let (one, three, pin) = (app("B", &[4], false), app("A", &[1, 2, 3], true), button("P", None, false));
        assert!(combined_sign(DockCombine::Full, &three));
        assert!(!combined_sign(DockCombine::Full, &one) && !combined_sign(DockCombine::Full, &pin) && !combined_sign(DockCombine::Full, &DockItem::Overflow));
        assert!(!combined_sign(DockCombine::Always, &three), "\"Always\" looks as it always did");
        assert!(!combined_sign(DockCombine::Never, &three));
        // it goes when the app comes apart: in a row with room every button of A's stands for one window
        let (row, _) = row_for(DockCombine::Full, vec![three.clone(), one.clone()], &mut Vec::new(), 2, Some(5000.0), true, &[]);
        assert!(row.iter().all(|i| !combined_sign(DockCombine::Full, i)));
        let (row, _) = row_for(DockCombine::Full, vec![three, one], &mut Vec::new(), 2, Some(300.0), true, &[]);
        assert_eq!(row.iter().map(|i| combined_sign(DockCombine::Full, i)).collect::<Vec<_>>(), [true, false]);
        // a dot twice, the pair centred where the one stood; the bar of the app in front cut in two halves that fill its place
        assert_eq!(mark_twice(20.0, 4.0, false), (4.0, 16.5, 23.5));
        assert_eq!(mark_twice(10.0, 23.0, true), (10.0, 10.0, 23.0));
    }

    #[test]
    fn with_a_button_for_each_window_the_titles_give_way_before_the_pins_do() {
        let slots = vec![Slot::Icon; 5];
        let running = [false, false, true, true, true];
        let widths = |width: f32| task_fit_layout(&slots, &running, width, &[]).iter().map(|&(_, w)| w).collect::<Vec<_>>();
        // room for all: the usual layout
        let full = task_width_at_rest(&slots, &running);
        assert_eq!(task_fit_layout(&slots, &running, full, &[]), task_rest_layout(&slots, &running, full));
        assert_eq!(task_fit_layout(&slots, &running, full - 30.0, &[]), task_rest_layout(&slots, &running, full - 30.0), "the gaps give way first");
        // short: the pins keep their width, the title buttons share what is left, and the row ends at the padding
        let spans = task_fit_layout(&slots, &running, 500.0, &[]);
        assert!((spans[0].1 - TASK_PIN_W).abs() < 0.01 && (spans[1].1 - TASK_PIN_W).abs() < 0.01);
        assert!((spans[2].1 - (500.0 - 24.0 - 80.0 - 8.0) / 3.0).abs() < 0.01 && spans[2].1 == spans[4].1);
        assert!((spans[4].0 + spans[4].1 - (500.0 - 12.0)).abs() < 0.01);
        // shorter still: a title button stops where its title can still be read; the pins are as they were
        let least = widths(24.0 + 2.0 * TASK_PIN_W + 3.0 * TASK_TITLE_MIN_W + 8.0);
        assert!(least[..2].iter().all(|w| (*w - TASK_PIN_W).abs() < 0.01) && least[2..].iter().all(|w| (*w - TASK_TITLE_MIN_W).abs() < 0.01), "{least:?}");
        // (no room at all: nothing to divide by, nothing negative)
        assert!(widths(0.0).iter().all(|w| *w >= 0.0 && w.is_finite()));
        assert!(task_fit_layout(&[], &[], 0.0, &[]).is_empty());
    }

    /// The buttons of one app stand closer together (`magnify::fit_linked`): the row's width at rest and its least width count
    /// the same gaps as the layout. A pin, A's three windows and B's one.
    #[test]
    fn a_row_with_the_buttons_of_one_app_closer_together_still_fits_its_room() {
        use rf_win::dock::{layout::ICON_GAP, magnify::SAME_APP_GAP};
        let (slots, running, linked) = (vec![Slot::Icon; 5], [false, true, true, true, true], [false, false, true, true, false]);
        // at rest the row is narrower by what the two inner gaps save, and ends at the padding
        assert_eq!((linked_saving(&linked), linked_saving(&[])), (2.0 * (ICON_GAP - SAME_APP_GAP), 0.0));
        let full = task_width_at_rest(&slots, &running) - linked_saving(&linked);
        let spans = task_fit_layout(&slots, &running, full, &linked);
        assert!((spans[4].0 + spans[4].1 - (full - 12.0)).abs() < 0.01 && spans.iter().all(|s| s.1 == spans[1].1 || s.1 == TASK_PIN_W));
        // the least width counts the least gaps for every button, linked or not: a row that fits it fits with the links too
        let least = 24.0 + TASK_PIN_W + 4.0 * TASK_TITLE_MIN_W + 4.0 * magnify::MIN_GAP;
        let spans = task_fit_layout(&slots, &running, least, &linked);
        assert!(spans[1..].iter().all(|s| (s.1 - TASK_TITLE_MIN_W).abs() < 0.01) && spans[4].0 + spans[4].1 <= least - 12.0 + 0.01);
    }
}

#[cfg(test)]
mod search_setting_tests {
    use super::*;
    use crate::settings::DockSearch;
    use rf_win::dock::monitors::Search;

    /// The search setting only ever makes the search smaller than the monitor allows, and the island is as wide as what it shows.
    #[test]
    fn the_search_setting_shrinks_the_left_island() {
        assert_eq!(search_for(DockSearch::Field, Search::Field), Some(Search::Field));
        assert_eq!(search_for(DockSearch::Field, Search::Button), Some(Search::Button), "a narrow monitor keeps its button");
        assert_eq!(search_for(DockSearch::Icon, Search::Field), Some(Search::Button));
        assert_eq!(search_for(DockSearch::Hidden, Search::Field), None);
        let field = left_width_with(Some(Search::Field), Some("12°"), None);
        let icon = left_width_with(Some(Search::Button), Some("12°"), None);
        let none = left_width_with(None, Some("12°"), None);
        assert_eq!(field - icon, SEARCH_W - SEARCH_BUTTON);
        assert_eq!(icon - none, LOGO_GAP + SEARCH_BUTTON);
        assert_eq!(left_width_with(None, None, None), SIDE_PAD + LOGO + SIDE_PAD, "the logo alone");
        assert_eq!(left_width_with(Some(Search::Field), Some("12°"), None), SEARCH_LEFT + SEARCH_W + WEATHER_GAP + weather_width_lines("12°", None) + SIDE_PAD);
    }
}
