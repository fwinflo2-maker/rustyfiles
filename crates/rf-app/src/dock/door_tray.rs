//! The tray icons for an add-on that shows the side islands' row itself (`sides`): with those islands away the icons have no other place,
//! and the add-on wants them inside its own window, not in a panel of ours beside it.
//!
//! * `tray tell` writes `dock-tray.json` in the settings folder: the dock's process and, in the user's order, each icon's key, tip and
//!   picture. Only when it is asked for, and only when something changed since: with nobody looking, nothing is written.
//! * `tray click <left|right> <key>` is a click on that icon where the pointer is, which is over the add-on's picture of it. The key goes
//!   with the identity it had in the file that was told: another icon that took the key since is never clicked.

use std::cell::RefCell;
use std::sync::Mutex;

use gpui::App;
use rf_win::dock::tray_order::StableId;
use rf_win::dock::tray_strip::ClickKind;

use super::tray_source::{self, IconKey, TrayClick, TrayIcon};

/// What `tray <what>` says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Word {
    Tell,
    Click { right: bool, key: IconKey },
}

impl Word {
    pub fn parse(what: &str) -> Option<Word> {
        let mut parts = what.split_whitespace();
        let word = match parts.next()? {
            "tell" => Word::Tell,
            "click" => {
                let right = match parts.next()? {
                    "left" => false,
                    "right" => true,
                    _ => return None,
                };
                Word::Click { right, key: parts.next()?.parse().ok()? }
            }
            _ => return None,
        };
        parts.next().is_none().then_some(word)
    }
}

thread_local! {
    /// The icons as they were last told: key, identity and generation.
    static TOLD: RefCell<Option<Vec<(IconKey, StableId, u64)>>> = const { RefCell::new(None) };
}

pub fn say(word: Word, cx: &mut App) {
    match word {
        Word::Tell => {
            let icons = super::tray_strip::in_order(cx).unwrap_or_default();
            let now: Vec<_> = icons.iter().map(|i| (i.key, i.id.clone(), i.generation)).collect();
            if TOLD.with(|t| t.borrow_mut().replace(now.clone())).as_ref() == Some(&now) {
                return;
            }
            cx.background_executor()
                .spawn(async move {
                    if let Err(e) = store(&icons) {
                        log::warn!("dock: cannot write dock-tray.json: {e}");
                    }
                })
                .detach();
        }
        Word::Click { right, key } => {
            let id = TOLD.with(|t| t.borrow().iter().flatten().find(|(k, ..)| *k == key).map(|(_, id, _)| id.clone()));
            let (Some(id), Some(at)) = (id, rf_win::dock::panel::cursor()) else { return };
            let kind = if right { ClickKind::Right } else { ClickKind::Left };
            if !tray_source::deliver_click(key, TrayClick { kind, at, id }) {
                log::debug!("tray: a click of an add-on on an icon that is not there any more");
            }
        }
    }
}

fn told(icons: &[TrayIcon]) -> serde_json::Value {
    let icon = |i: &TrayIcon| {
        let pic = i.picture.as_ref().filter(|p| p.is_whole());
        serde_json::json!({
            "key": i.key,
            "tip": i.tip,
            "width": pic.map_or(0, |p| p.width),
            "height": pic.map_or(0, |p| p.height),
            // (straight alpha, red first, two hex digits a byte: a few kilobytes an icon, and nothing to decode wrongly)
            "rgba": pic.map_or(String::new(), |p| hex(&p.rgba)),
        })
    };
    serde_json::json!({ "pid": std::process::id(), "icons": icons.iter().map(icon).collect::<Vec<_>>() })
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    bytes.iter().flat_map(|b| [DIGITS[(b >> 4) as usize] as char, DIGITS[(b & 15) as usize] as char]).collect()
}

fn store(icons: &[TrayIcon]) -> std::io::Result<()> {
    // (two of them at once would write into the same half file)
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|p| p.into_inner());
    let Some(dir) = rf_settings::app_dir() else { return Ok(()) };
    // written beside and moved over it: a reader never sees half a file
    let (new, file) = (dir.join("dock-tray.json.new"), dir.join("dock-tray.json"));
    std::fs::write(&new, serde_json::to_vec(&told(icons))?)?;
    std::fs::rename(new, file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn the_words_are_understood_and_anything_else_is_nothing() {
        assert_eq!(Word::parse("tell\r"), Some(Word::Tell));
        assert_eq!(Word::parse("click right 77"), Some(Word::Click { right: true, key: 77 }));
        for no in ["", "click", "click left", "click middle 7", "click left x", "click left 7 8", "tell me"] {
            assert_eq!(Word::parse(no), None, "{no}");
        }
    }

    #[test]
    fn an_icon_without_a_whole_picture_is_told_without_one() {
        let icon = |rgba: Vec<u8>| TrayIcon {
            key: 5,
            id: StableId::from_program("C:\\x.exe", 1),
            tip: "Mail".into(),
            picture: Some(Arc::new(tray_source::Bitmap { width: 1, height: 1, rgba })),
            generation: 1,
        };
        let v = told(&[icon(vec![0, 15, 16, 255]), icon(vec![1])]);
        assert_eq!((v["icons"][0]["rgba"].as_str(), v["icons"][0]["width"].as_u64()), (Some("000f10ff"), Some(1)));
        assert_eq!((v["icons"][1]["rgba"].as_str(), v["icons"][1]["width"].as_u64()), (Some(""), Some(0)));
    }
}
