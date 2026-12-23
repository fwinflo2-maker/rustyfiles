//! Vim's keys in the file list (Settings → `vim_keys`, issue 2334): the commands, the keys each one has (its own or the ones given to
//! it in Settings → `vim_map`), and what a key press does. The list carries it out (`FolderView::vim_do`), with the commands the
//! ordinary keys use.

use gpui_kit::{App, Keystroke, Window};
use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};

/// How long the first key of a pair (gg, gt, gT, yy, dd) waits for the second one: Vim's own `timeoutlen`.
pub(crate) const PAIR_WAIT: Duration = Duration::from_millis(1000);

/// What the shortcut editor calls the command `id` while its keys are recorded: this and the id.
pub(crate) const CAPTURE: &str = "vim:";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum VimKey {
    /// h: the parent folder, or the item to the left where items stand side by side.
    Left,
    Down,
    Up,
    /// l: into the folder, or the item to the right where items stand side by side.
    Right,
    First,
    Last,
    HalfDown,
    HalfUp,
    Parent,
    Search,
    Copy,
    Cut,
    Paste,
    NextTab,
    PrevTab,
}

impl VimKey {
    /// Whether the key held down goes on doing it: the moves do, and p pastes once per press.
    pub(crate) fn repeats(self) -> bool {
        matches!(self, VimKey::Left | VimKey::Down | VimKey::Up | VimKey::Right | VimKey::HalfDown | VimKey::HalfUp)
    }
}

pub(crate) struct Command {
    pub key: VimKey,
    /// Its name in settings.toml → `[vim_map]`.
    pub id: &'static str,
    /// Its own keys, as `vim_map` writes them: one character, two typed one after the other, or `ctrl-` and a key.
    pub keys: &'static str,
    /// The same keys as Settings shows them.
    pub shown: &'static str,
    /// Its name in Settings (Turkish, through `i18n::t`).
    pub label: &'static str,
}

const fn command(key: VimKey, id: &'static str, keys: &'static str, shown: &'static str, label: &'static str) -> Command {
    Command { key, id, keys, shown, label }
}

pub(crate) const COMMANDS: &[Command] = &[
    command(VimKey::Down, "down", "j", "j", "Aşağı"),
    command(VimKey::Up, "up", "k", "k", "Yukarı"),
    command(VimKey::Left, "left", "h", "h", "Üst klasör ya da sol"),
    command(VimKey::Right, "right", "l", "l", "Klasörün içi ya da sağ"),
    command(VimKey::First, "first", "gg", "gg", "İlk öğe"),
    command(VimKey::Last, "last", "G", "G", "Son öğe"),
    command(VimKey::HalfDown, "half_down", "ctrl-d", "Ctrl+D", "Yarım sayfa aşağı"),
    command(VimKey::HalfUp, "half_up", "ctrl-u", "Ctrl+U", "Yarım sayfa yukarı"),
    command(VimKey::Copy, "copy", "yy", "yy", "Kopyala"),
    command(VimKey::Cut, "cut", "dd", "dd", "Kes"),
    command(VimKey::Paste, "paste", "p", "p", "Yapıştır"),
    command(VimKey::Parent, "parent", "-", "-", "Üst klasör"),
    command(VimKey::Search, "search", "/", "/", "Ara"),
    command(VimKey::NextTab, "next_tab", "gt", "gt", "Sonraki sekme"),
    command(VimKey::PrevTab, "prev_tab", "gT", "gT", "Önceki sekme"),
];

pub(crate) type Map = BTreeMap<String, String>;

/// The keys of `c`: the ones `map` gives it ("" is none: the command is off), else its own.
pub(crate) fn keys_of<'a>(map: &'a Map, c: &Command) -> &'a str {
    map.get(c.id).map(String::as_str).filter(|k| usable(k)).unwrap_or(c.keys)
}

/// Keys written by hand in settings.toml can be anything: what no key press gives is passed over.
fn usable(keys: &str) -> bool {
    match keys.strip_prefix("ctrl-") {
        Some(key) => !key.is_empty(),
        None => keys.chars().count() <= 2 && !keys.chars().any(|c| c.is_whitespace() || c.is_control()),
    }
}

/// What a typed character does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    Do(VimKey),
    /// The first key of a pair: the next one decides.
    Wait(char),
    Nothing,
}

/// What `typed` does after `first`, the key of a pair that still waits.
pub(crate) fn step(map: &Map, first: Option<char>, typed: &str) -> Step {
    let keys: String = first.into_iter().chain(typed.chars()).collect();
    if keys.is_empty() {
        return Step::Nothing;
    }
    if let Some(c) = COMMANDS.iter().find(|c| keys_of(map, c) == keys) {
        return Step::Do(c.key);
    }
    // (a pair that is none: both keys are dropped, as in Vim)
    let mut typed = keys.chars();
    match (typed.next(), typed.next()) {
        (Some(one), None) if COMMANDS.iter().any(|c| begins(&keys, keys_of(map, c))) => Step::Wait(one),
        _ => Step::Nothing,
    }
}

/// Whether `keys` is the first key of the pair `pair`.
fn begins(keys: &str, pair: &str) -> bool {
    !keys.is_empty() && pair.chars().count() == 2 && keys.chars().count() == 1 && pair.starts_with(keys)
}

/// The command on a key pressed with Ctrl (Ctrl+D and Ctrl+U, unless changed).
pub(crate) fn chord(map: &Map, key: &Keystroke) -> Option<VimKey> {
    let keys = with_ctrl(key)?;
    COMMANDS.iter().find(|c| keys_of(map, c) == keys).map(|c| c.key)
}

/// "ctrl-d" for Ctrl, with or without Shift, and a key.
fn with_ctrl(key: &Keystroke) -> Option<String> {
    let m = &key.modifiers;
    (m.control && !m.alt && !m.platform).then(|| crate::keymap_editor::keys_of(key)).flatten()
}

/// The commands that share keys with another one, or whose keys begin another one's (g would never let gg be typed): the name the
/// shortcut editor has for each, and the other command's label.
pub(crate) fn clashes(map: &Map) -> HashMap<String, &'static str> {
    let mut out = HashMap::new();
    for c in COMMANDS {
        let keys = keys_of(map, c);
        let other = COMMANDS.iter().find(|o| {
            let theirs = keys_of(map, o);
            o.id != c.id && !keys.is_empty() && (keys == theirs || begins(keys, theirs) || begins(theirs, keys))
        });
        if let Some(o) = other {
            out.insert(format!("{CAPTURE}{}", c.id), o.label);
        }
    }
    out
}

/// `keys` as Settings shows them.
pub(crate) fn shown(keys: &str) -> String {
    match keys {
        "" => "—".into(),
        // (G and g are two keys here, so only the ones with Ctrl are written as the other shortcuts are)
        k if k.starts_with("ctrl-") => crate::keymap_editor::pretty(k),
        k => k.into(),
    }
}

/// What a key pressed while a command's keys are recorded gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Recorded {
    /// No key a command can have (an arrow, a key with Alt): the recording goes on.
    Ignored,
    /// A character: it is the whole of it unless another one follows within [`PAIR_WAIT`].
    First(char),
    Keys(String),
}

pub(crate) fn recorded(first: Option<char>, key: &Keystroke) -> Recorded {
    let m = &key.modifiers;
    if !m.modified() && matches!(key.key.as_str(), "delete" | "backspace") {
        return Recorded::Keys(String::new());
    }
    if let Some(keys) = with_ctrl(key) {
        return Recorded::Keys(keys);
    }
    // (Ctrl and Alt together are AltGr, whose characters are text)
    if m.platform || m.control != m.alt {
        return Recorded::Ignored;
    }
    let mut typed = key.key_char.iter().flat_map(|s| s.chars());
    match (typed.next(), typed.next(), first) {
        (Some(c), None, _) if c.is_whitespace() || c.is_control() => Recorded::Ignored,
        (Some(c), None, None) => Recorded::First(c),
        (Some(c), None, Some(first)) => Recorded::Keys(format!("{first}{c}")),
        _ => Recorded::Ignored,
    }
}

thread_local! {
    /// The first character of the keys being recorded, while a second one may still come.
    static RECORDED_FIRST: Cell<Option<char>> = const { Cell::new(None) };
}

/// A command's keys are about to be recorded (`keymap_editor::start`).
pub(crate) fn begin_recording() {
    RECORDED_FIRST.set(None);
}

/// A key pressed while the keys of the command `id` are recorded; `started` tells this recording from a later one.
pub(crate) fn record(id: &str, started: Instant, key: &Keystroke, window: &mut Window, cx: &mut App) {
    match recorded(RECORDED_FIRST.get(), key) {
        Recorded::Ignored => {}
        Recorded::Keys(keys) => finish(id, started, &keys, cx),
        Recorded::First(c) => {
            RECORDED_FIRST.set(Some(c));
            let id = id.to_string();
            cx.spawn(async move |cx| {
                cx.background_executor().timer(PAIR_WAIT).await;
                cx.update(|cx| finish(&id, started, &c.to_string(), cx));
            })
            .detach();
        }
    }
    window.refresh();
}

/// Ends the recording and keeps `keys`, unless it has ended already (the second key of a pair came, or Esc).
fn finish(id: &str, started: Instant, keys: &str, cx: &mut App) {
    let capture = cx.global_mut::<crate::keymap_editor::KeyCapture>();
    if capture.0.as_ref().is_none_or(|(_, at)| *at != started) {
        return;
    }
    capture.0 = None;
    begin_recording();
    let own = COMMANDS.iter().any(|c| c.id == id && c.keys == keys);
    crate::settings::update(cx, |s| {
        if own {
            s.vim_map.remove(id);
        } else {
            s.vim_map.insert(id.to_string(), keys.to_string());
        }
    });
    cx.refresh_windows();
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::OperatingSystem;

    fn map(own: &[(&str, &str)]) -> Map {
        own.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
    }

    fn press(keys: &str) -> Keystroke {
        let mut k = Keystroke::parse_with_os(keys, OperatingSystem::Windows).unwrap();
        // (what Windows types with it: the parser leaves it out)
        if !k.modifiers.control && !k.modifiers.alt && k.key.chars().count() == 1 {
            k.key_char = Some(if k.modifiers.shift { k.key.to_uppercase() } else { k.key.clone() });
        }
        k
    }

    /// What the characters of `keys` do, typed one after the other.
    fn typed_with(m: &Map, keys: &str) -> Vec<VimKey> {
        let mut first = None;
        let mut done = Vec::new();
        for c in keys.chars() {
            match step(m, first.take(), &c.to_string()) {
                Step::Do(k) => done.push(k),
                Step::Wait(c) => first = Some(c),
                Step::Nothing => {}
            }
        }
        done
    }

    fn typed(keys: &str) -> Vec<VimKey> {
        typed_with(&Map::new(), keys)
    }

    #[test]
    fn single_keys_act_at_once() {
        use VimKey::*;
        assert_eq!(typed("hjkl"), [Left, Down, Up, Right]);
        assert_eq!(typed("G-/p"), [Last, Parent, Search, Paste]);
    }

    #[test]
    fn pairs_need_both_keys() {
        use VimKey::*;
        assert_eq!(step(&Map::new(), None, "d"), Step::Wait('d'), "one d cuts nothing");
        assert_eq!(typed("ggyydd"), [First, Copy, Cut]);
        assert_eq!(typed("gtgT"), [NextTab, PrevTab]);
    }

    #[test]
    fn a_broken_pair_does_nothing_and_is_forgotten() {
        use VimKey::*;
        // (Vim's dj cuts two lines: here it neither cuts nor moves)
        assert_eq!(typed("dj"), []);
        assert_eq!(typed("dyd"), [], "the d before the y does not count");
        assert_eq!(typed("djj"), [Down]);
    }

    #[test]
    fn other_characters_do_nothing() {
        for c in ["a", "Y", "D", "J", "1", "字", ""] {
            assert_eq!(step(&Map::new(), None, c), Step::Nothing, "{c}");
        }
    }

    #[test]
    fn half_pages_are_ctrl_d_and_ctrl_u_alone() {
        let k = |s: &str| chord(&Map::new(), &press(s));
        assert_eq!(k("ctrl-d"), Some(VimKey::HalfDown));
        assert_eq!(k("ctrl-u"), Some(VimKey::HalfUp));
        for other in ["d", "u", "ctrl-shift-d", "ctrl-alt-d", "ctrl-f"] {
            assert_eq!(k(other), None, "{other}");
        }
    }

    #[test]
    fn a_command_takes_the_keys_given_to_it_and_leaves_its_own() {
        use VimKey::*;
        let m = map(&[("cut", "x"), ("copy", "yc"), ("search", "ctrl-f"), ("half_down", "J")]);
        assert_eq!(typed_with(&m, "xycJ"), [Cut, Copy, HalfDown]);
        assert_eq!(typed_with(&m, "ddyy/"), [], "the keys they had");
        assert_eq!(chord(&m, &press("ctrl-f")), Some(Search));
        assert_eq!(chord(&m, &press("ctrl-d")), None);
        assert_eq!(typed_with(&m, "jggp"), [Down, First, Paste], "the others stay");
    }

    #[test]
    fn a_command_with_empty_keys_is_off() {
        let m = map(&[("cut", ""), ("half_down", "")]);
        assert_eq!(typed_with(&m, "dd"), []);
        assert_eq!(step(&m, None, "d"), Step::Nothing, "no pair begins with d any more");
        assert_eq!(chord(&m, &press("ctrl-d")), None);
        assert_eq!(typed_with(&m, "yy"), [VimKey::Copy]);
    }

    #[test]
    fn keys_written_wrong_in_the_file_leave_the_command_its_own() {
        for wrong in ["ggg", " ", "g ", "ctrl-", "alt-x", "\n"] {
            assert_eq!(typed_with(&map(&[("first", wrong)]), "gg"), [VimKey::First], "{wrong:?}");
        }
    }

    #[test]
    fn commands_with_the_same_keys_or_one_beginning_another_are_reported() {
        assert!(clashes(&Map::new()).is_empty(), "the commands' own keys");
        let same = clashes(&map(&[("cut", "p")]));
        assert_eq!((same.get("vim:cut"), same.get("vim:paste")), (Some(&"Yapıştır"), Some(&"Kes")));
        // (g acts at once, so gg, gt and gT can no longer be typed)
        let begins = clashes(&map(&[("paste", "g")]));
        assert!(["vim:paste", "vim:first", "vim:next_tab", "vim:prev_tab"].iter().all(|c| begins.contains_key(*c)));
        assert_eq!(begins.len(), 4);
        assert!(clashes(&map(&[("cut", ""), ("copy", "")])).is_empty(), "two commands that are off");
    }

    #[test]
    fn recording_takes_a_character_a_pair_or_ctrl_with_a_key() {
        assert_eq!(recorded(None, &press("x")), Recorded::First('x'));
        assert_eq!(recorded(None, &press("shift-g")), Recorded::First('G'));
        assert_eq!(recorded(Some('g'), &press("e")), Recorded::Keys("ge".into()));
        assert_eq!(recorded(None, &press("ctrl-f")), Recorded::Keys("ctrl-f".into()));
        assert_eq!(recorded(Some('g'), &press("ctrl-f")), Recorded::Keys("ctrl-f".into()));
        assert_eq!(recorded(None, &press("delete")), Recorded::Keys(String::new()), "Delete turns the command off");
        for other in ["down", "f2", "space", "enter", "alt-x"] {
            assert_eq!(recorded(None, &press(other)), Recorded::Ignored, "{other}");
        }
    }

    #[test]
    fn settings_shows_the_keys_as_they_are_pressed() {
        for c in COMMANDS {
            assert_eq!(shown(c.keys), c.shown);
            assert_eq!(keys_of(&Map::new(), c), c.keys);
        }
        assert_eq!(shown(""), "—");
        assert_eq!(shown("ctrl-shift-f"), "Ctrl+Shift+F");
    }
}
