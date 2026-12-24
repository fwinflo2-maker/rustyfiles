//! The USB stop hotkeys (#3065, off by default): one global shortcut whose press toggles the first removable USB drive —
//! force-stops it (the drive leaves the active list and stays greyed in the sidebar), or, while a stopped drive is held,
//! reconnects that drive instead. The press works whichever app is in front (`rf_win::hotkey`'s second hotkey), and the
//! wiring mirrors the quick search's (`quick_search.rs`): a channel from the hotkey thread to GPUI, `sync` on settings
//! apply, `problem` for the Settings hint.
//!
//! With several USB SSDs connected that single shortcut only reaches one drive, so Settings › HyperSearch also lets
//! each removable drive have its own shortcut (`usb_drive_hotkeys` in settings, one hotkey slot per drive letter in
//! `rf_win::hotkey`): its press stops or reconnects that exact drive and never touches another.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::*;

use crate::settings::{Settings, UsbDriveHotkey};
use crate::t;

/// The shortcut editor records into the USB stop hotkey under this name (keymap_editor).
pub const CAPTURE_ACTION: &str = "@usb-stop";
/// The shortcut editor records a per-drive shortcut under this prefix followed by the drive letter ("@usb-stop-drive:E").
pub const DRIVE_CAPTURE_PREFIX: &str = "@usb-stop-drive:";

/// The capture action name of the shortcut that belongs to drive `letter`.
pub fn drive_capture_action(letter: char) -> String {
    format!("{DRIVE_CAPTURE_PREFIX}{}", letter.to_ascii_uppercase())
}

/// The drive letter a per-drive capture action names, or `None` when `action` is not one.
pub fn capture_drive(action: &str) -> Option<char> {
    let rest = action.strip_prefix(DRIVE_CAPTURE_PREFIX)?;
    let mut chars = rest.chars();
    let c = chars.next()?;
    (chars.next().is_none() && c.is_ascii_alphabetic()).then(|| c.to_ascii_uppercase())
}

/// The generic shortcut held now (None: none) and whether registering it failed.
static HELD: Mutex<Option<(Option<String>, Option<rf_win::hotkey::HotkeyError>)>> = Mutex::new(None);

/// A drive letter's slot in `rf_win::hotkey`: 0 = A: .. 25 = Z:.
fn drive_slot(letter: char) -> Option<usize> {
    let letter = letter.to_ascii_uppercase();
    if !letter.is_ascii_uppercase() {
        return None;
    }
    let slot = (letter as u8 - b'A') as usize;
    (slot < rf_win::hotkey::USB_DRIVE_SLOTS).then_some(slot)
}

/// One entry per drive letter: the shortcut held for it (None: none) and whether registering it failed; an entry
/// that is `None` means the next `sync` registers that slot again.
static DRIVE_HELD: Mutex<Vec<Option<(Option<String>, Option<rf_win::hotkey::HotkeyError>)>>> = Mutex::new(Vec::new());

fn ensure_drive_held(held: &mut Vec<Option<(Option<String>, Option<rf_win::hotkey::HotkeyError>)>>) {
    while held.len() < rf_win::hotkey::USB_DRIVE_SLOTS {
        held.push(Some((None, None)));
    }
}

/// A stop or a reconnect started by a hotkey is still running: a second press meanwhile does nothing (the drives are
/// read in the background first, so the gap before `busy` is set needs a guard of its own).
static WORKING: AtomicBool = AtomicBool::new(false);

/// Settings applied: holds the configured hotkeys (or none). Registering waits for the hotkey
/// thread, a few microseconds.
pub fn sync(s: &Settings) {
    if !crate::quick_search::hotkey_owner() {
        return;
    }
    let want = s.usb_stop_hotkey.then(|| s.usb_stop_hotkey_keys.clone()).filter(|k| !k.trim().is_empty());
    {
        let mut held = HELD.lock().unwrap();
        // (a shortcut another app held is tried again: that app may have let it go)
        if !held.as_ref().is_some_and(|(k, e)| *k == want && e.is_none()) {
            let r = rf_win::hotkey::set_second(want.as_deref());
            if let Err(e) = &r {
                log::warn!("usb stop hotkey {want:?}: {e:?}");
            }
            *held = Some((want, r.err()));
        }
    }
    let bindings = crate::settings::clean_usb_drive_hotkeys(&s.usb_drive_hotkeys);
    let mut held = DRIVE_HELD.lock().unwrap();
    ensure_drive_held(&mut held);
    for (slot, entry) in held.iter_mut().enumerate() {
        let letter = (b'A' + slot as u8) as char;
        let want = bindings.iter().find(|b| b.letter().and_then(drive_slot) == Some(slot)).map(|b| b.keys.clone());
        // (a shortcut another app, or another of our hotkeys, held is tried again; when it is still taken the press
        // goes to whichever slot registered it first, so a second action never steals a shortcut that works)
        if entry.as_ref().is_some_and(|(k, e)| *k == want && e.is_none()) {
            continue;
        }
        let r = rf_win::hotkey::set_usb_drive_slot(slot, want.as_deref());
        if let Err(e) = &r {
            log::warn!("usb drive hotkey {letter}: {want:?}: {e:?}");
        }
        *entry = Some((want, r.err()));
    }
}

/// Lets the next `sync` register the generic shortcut again (after the shortcut editor let go of the keys).
pub fn resync(cx: &App) {
    *HELD.lock().unwrap() = None;
    sync(cx.global::<Settings>());
}

/// Lets the next `sync` register the shortcut of drive `letter` again (after the shortcut editor let go of its keys).
pub fn resync_drive(letter: char, cx: &App) {
    if !crate::quick_search::hotkey_owner() {
        return;
    }
    if let Some(slot) = drive_slot(letter) {
        let mut held = DRIVE_HELD.lock().unwrap();
        ensure_drive_held(&mut held);
        held[slot] = None;
    }
    sync(cx.global::<Settings>());
}

/// The shortcut editor is recording a new hotkey: the old one must not swallow the keys.
pub fn release_for_capture() {
    if !crate::quick_search::hotkey_owner() {
        return;
    }
    let _ = rf_win::hotkey::set_second(None);
    *HELD.lock().unwrap() = Some((None, None));
}

/// The shortcut editor is recording a new shortcut for drive `letter`: its old one must not swallow the keys.
/// Other drives keep their shortcuts while the keys are recorded.
pub fn release_drive_for_capture(letter: char) {
    if !crate::quick_search::hotkey_owner() {
        return;
    }
    let Some(slot) = drive_slot(letter) else {
        return;
    };
    let _ = rf_win::hotkey::set_usb_drive_slot(slot, None);
    let mut held = DRIVE_HELD.lock().unwrap();
    ensure_drive_held(&mut held);
    held[slot] = Some((None, None));
}

/// Why the configured generic hotkey does not work, if it doesn't.
pub fn problem() -> Option<rf_win::hotkey::HotkeyError> {
    HELD.lock().unwrap().as_ref().and_then(|(_, e)| e.clone())
}

/// Why the configured per-drive hotkey of `letter` does not work, if it doesn't.
pub fn drive_problem(letter: char) -> Option<rf_win::hotkey::HotkeyError> {
    let slot = drive_slot(letter)?;
    let held = DRIVE_HELD.lock().unwrap();
    held.get(slot).and_then(|entry| entry.as_ref()).and_then(|(_, e)| e.clone())
}

/// Sets the shortcut saved for drive `letter` (it replaces an earlier one), or clears it with `None` or blank keys.
pub fn set_drive_binding(s: &mut Settings, letter: char, keys: Option<&str>) {
    if !letter.is_ascii_alphabetic() {
        return;
    }
    let letter = letter.to_ascii_uppercase();
    s.usb_drive_hotkeys.retain(|b| b.letter() != Some(letter));
    if let Some(keys) = keys.map(str::trim).filter(|k| !k.is_empty()) {
        s.usb_drive_hotkeys.push(UsbDriveHotkey { letter: letter.to_string(), keys: keys.to_string() });
    }
    s.usb_drive_hotkeys = crate::settings::clean_usb_drive_hotkeys(&s.usb_drive_hotkeys);
}

/// Routes hotkey presses to the app (call once at startup).
pub fn init(cx: &mut App) {
    if !crate::quick_search::hotkey_owner() {
        return;
    }
    let (tx, mut rx) = futures::channel::mpsc::unbounded::<()>();
    rf_win::hotkey::set_second_handler(move || {
        let _ = tx.unbounded_send(());
    });
    cx.spawn(async move |cx| {
        use futures::StreamExt;
        while rx.next().await.is_some() {
            log::info!("usb stop hotkey: the hotkey was pressed");
            cx.update(toggle);
        }
    })
    .detach();
    let (drive_tx, mut drive_rx) = futures::channel::mpsc::unbounded::<char>();
    for slot in 0..rf_win::hotkey::USB_DRIVE_SLOTS {
        let letter = (b'A' + slot as u8) as char;
        let tx = drive_tx.clone();
        rf_win::hotkey::set_usb_drive_handler(slot, move || {
            let _ = tx.unbounded_send(letter);
        });
    }
    cx.spawn(async move |cx| {
        use futures::StreamExt;
        while let Some(letter) = drive_rx.next().await {
            log::info!("usb drive hotkey {letter}: the hotkey was pressed");
            cx.update(move |cx| toggle_drive(letter, cx));
        }
    })
    .detach();
}

/// What one press does to a drive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// Bring the stopped drive of this letter back.
    Resume(char),
    /// Force-stop the removable drive of this letter.
    Stop(char),
}

/// The generic press's target: a stopped drive is reconnected first (bringing back beats stopping another), else the first
/// removable drive is stopped, else — with the demo hook on (`RUSTYFILES_EJECT_FAKE=1`, the switch
/// [`crate::admin_helper::eject_fake`]) — the made-up `Z:` drive is stopped, since the real drive read never lists it.
pub fn toggle_target(stopped: &[char], removable: &[char], fake: bool) -> Option<Target> {
    if let Some(&letter) = stopped.first() {
        return Some(Target::Resume(letter.to_ascii_uppercase()));
    }
    if let Some(&letter) = removable.first() {
        return Some(Target::Stop(letter.to_ascii_uppercase()));
    }
    if fake {
        return Some(Target::Stop('Z'));
    }
    None
}

/// The press of one drive's own hotkey: that drive is stopped → reconnect it; else it is a removable drive connected
/// now → force-stop it; else nothing, never another drive. The demo hook (`RUSTYFILES_EJECT_FAKE=1`) makes the
/// made-up `Z:` drive count as connected, as it does for the single shortcut.
pub fn drive_target(letter: char, stopped: &[char], removable: &[char], fake: bool) -> Option<Target> {
    let letter = letter.to_ascii_uppercase();
    if stopped.iter().any(|l| l.to_ascii_uppercase() == letter) {
        return Some(Target::Resume(letter));
    }
    if removable.iter().any(|l| l.to_ascii_uppercase() == letter) || (fake && letter == 'Z') {
        return Some(Target::Stop(letter));
    }
    None
}

/// One generic press: read the removable drives off the interface's thread (the read blocks briefly), then act on the answer.
pub fn toggle(cx: &mut App) {
    if WORKING.swap(true, Ordering::Relaxed) {
        return;
    }
    // (a drive being reconnected from the sidebar, or stopped from here, already has the floor)
    if crate::stopped_drives::busy(cx).is_some() {
        WORKING.store(false, Ordering::Relaxed);
        return;
    }
    let work = cx.background_spawn(async move { rf_win::volume::removable_drives() });
    cx.spawn(async move |cx| {
        let removable = work.await;
        cx.update(|cx| act(cx, removable, None));
    })
    .detach();
}

/// One press of drive `letter`'s own hotkey: read the removable drives off the interface's thread, then act on that drive only.
pub fn toggle_drive(letter: char, cx: &mut App) {
    if !letter.is_ascii_alphabetic() {
        return;
    }
    let letter = letter.to_ascii_uppercase();
    if WORKING.swap(true, Ordering::Relaxed) {
        return;
    }
    if crate::stopped_drives::busy(cx).is_some() {
        WORKING.store(false, Ordering::Relaxed);
        return;
    }
    let work = cx.background_spawn(async move { rf_win::volume::removable_drives() });
    cx.spawn(async move |cx| {
        let removable = work.await;
        cx.update(|cx| act(cx, removable, Some(letter)));
    })
    .detach();
}

fn act(cx: &mut App, mut removable: Vec<(char, String)>, specific: Option<char>) {
    // (a reconnect from the sidebar may have started while the drives were read: that press loses)
    if crate::stopped_drives::busy(cx).is_some() {
        WORKING.store(false, Ordering::Relaxed);
        return;
    }
    let fake_drives = crate::admin_helper::fake_usb_drives();
    for (letter, label) in &fake_drives {
        if !removable.iter().any(|(held, _)| held.eq_ignore_ascii_case(letter)) {
            removable.push((*letter, label.clone()));
        }
    }
    let stopped = crate::stopped_drives::list(cx);
    let stopped_letters: Vec<char> = stopped.iter().map(|d| d.letter).collect();
    let removable_letters: Vec<char> = removable.iter().map(|(letter, _)| *letter).collect();
    // `drive_target`'s fake flag is for the legacy `Z:` of `RUSTYFILES_EJECT_FAKE=1`; the fake drives in this run are
    // already appended to `removable` above.
    let fake = fake_drives.iter().any(|(letter, _)| *letter == 'Z');
    let target = match specific {
        Some(letter) => drive_target(letter, &stopped_letters, &removable_letters, fake),
        None => toggle_target(&stopped_letters, &removable_letters, fake),
    };
    let Some(target) = target else {
        if let Some(letter) = specific {
            log::info!("usb drive hotkey {letter}: neither connected nor stopped");
        } else {
            log::info!("usb stop hotkey: no removable drive to stop and no stopped drive to reconnect");
        }
        WORKING.store(false, Ordering::Relaxed);
        return;
    };
    let origin = match specific {
        Some(letter) => format!("usb drive hotkey {letter}"),
        None => "usb stop hotkey".to_string(),
    };
    match target {
        Target::Resume(letter) => {
            let Some(drive) = stopped.iter().find(|d| d.letter.eq_ignore_ascii_case(&letter)) else {
                WORKING.store(false, Ordering::Relaxed);
                return;
            };
            let device_id = drive.device_id.clone();
            crate::stopped_drives::set_busy(Some(letter), cx);
            let work = cx.background_spawn(async move { crate::admin_helper::usb_resume(&device_id) });
            cx.spawn(async move |cx| {
                let done = work.await;
                cx.update(|cx| {
                    WORKING.store(false, Ordering::Relaxed);
                    crate::stopped_drives::set_busy(None, cx);
                    match done {
                        Ok(()) => {
                            log::info!("{origin}: {letter}: reconnected the USB device");
                            crate::stopped_drives::remove(letter, cx);
                            crate::workspace::refresh_places_everywhere(cx);
                        }
                        Err(e) => {
                            log::warn!("{origin}: {letter}: reconnect failed: {e}");
                            if !e.is_empty() {
                                notice(t!("Bağlantı kesildi"), e, cx);
                            }
                        }
                    }
                });
            })
            .detach();
        }
        Target::Stop(letter) => {
            // (the label the drive has now, for its greyed row once it leaves the active list; the same fallbacks the
            // sidebar's force-stop uses: the demo drive is "DENEME", any other unnamed drive a plain "USB Drive")
            let label = removable
                .iter()
                .find(|(l, _)| l.eq_ignore_ascii_case(&letter))
                .map(|(_, label)| label.trim().to_string())
                .filter(|l| !l.is_empty())
                .unwrap_or_else(|| {
                    if fake {
                        "DENEME".to_string()
                    } else {
                        crate::i18n::t("USB Sürücü").to_string()
                    }
                });
            crate::stopped_drives::set_busy(Some(letter), cx);
            let work = cx.background_spawn(async move { crate::admin_helper::usb_stop(letter) });
            cx.spawn(async move |cx| {
                let done = work.await;
                cx.update(|cx| {
                    WORKING.store(false, Ordering::Relaxed);
                    crate::stopped_drives::set_busy(None, cx);
                    match done {
                        Ok(device_id) => {
                            log::info!("{origin}: {letter}: force-stopped USB device ({device_id})");
                            crate::stopped_drives::add(crate::stopped_drives::StoppedDrive { letter, label, device_id }, cx);
                            crate::workspace::refresh_places_everywhere(cx);
                        }
                        Err(e) => {
                            log::warn!("{origin}: {letter}: force stop failed: {e}");
                            if !e.is_empty() {
                                notice(t!("Güvenle çıkar"), e, cx);
                            }
                        }
                    }
                });
            })
            .detach();
        }
    }
}

/// Shows the answer in the first open main window, as the sidebar's eject does; with no window open (the app running in
/// the background) there is nothing to draw it in, so the log keeps it.
fn notice(title: &'static str, message: String, cx: &mut App) {
    if let Some((handle, _)) = crate::workspace::open_workspaces(cx).into_iter().next() {
        let _ = handle.update(cx, |_, window, cx| crate::prompt::notice(title, message, window, cx));
    } else {
        log::warn!("usb stop hotkey: no window to show the notice in: {message}");
    }
}

#[cfg(test)]
mod tests {
    // (not `super::*`: gpui's own `test` attribute would come with it)
    use super::{Target, capture_drive, drive_capture_action, drive_target, set_drive_binding, toggle_target};

    #[test]
    fn a_stopped_drive_is_reconnected_before_another_is_stopped() {
        assert_eq!(toggle_target(&['E', 'F'], &['G'], false), Some(Target::Resume('E')));
        // (even with the demo drive around: bringing a drive back beats stopping one)
        assert_eq!(toggle_target(&['E'], &[], true), Some(Target::Resume('E')));
        assert_eq!(toggle_target(&['e'], &['g'], false), Some(Target::Resume('E')));
    }

    #[test]
    fn the_first_removable_drive_is_stopped() {
        assert_eq!(toggle_target(&[], &['G', 'H'], false), Some(Target::Stop('G')));
        // (a real removable drive wins over the made-up one)
        assert_eq!(toggle_target(&[], &['G'], true), Some(Target::Stop('G')));
    }

    #[test]
    fn the_demo_drive_is_the_fallback() {
        assert_eq!(toggle_target(&[], &[], true), Some(Target::Stop('Z')));
    }

    #[test]
    fn nothing_to_stop_or_resume() {
        assert_eq!(toggle_target(&[], &[], false), None);
    }

    #[test]
    fn a_drives_own_hotkey_stops_that_drive_only() {
        // F is stopped even though E comes first in the drive list
        assert_eq!(drive_target('F', &[], &['E', 'F', 'G'], false), Some(Target::Stop('F')));
        assert_eq!(drive_target('f', &[], &['e', 'f'], false), Some(Target::Stop('F')));
        // the demo drive Z counts as connected only with the demo hook on
        assert_eq!(drive_target('Z', &[], &[], true), Some(Target::Stop('Z')));
        assert_eq!(drive_target('Z', &[], &['E'], false), None);
        // a real drive is stopped with the hook on too
        assert_eq!(drive_target('E', &[], &['E'], true), Some(Target::Stop('E')));
    }

    #[test]
    fn a_drives_own_hotkey_reconnects_that_drive_only() {
        // E is stopped first, yet F's hotkey brings F back
        assert_eq!(drive_target('F', &['E', 'F'], &['G'], false), Some(Target::Resume('F')));
        assert_eq!(drive_target('f', &['e', 'f'], &[], false), Some(Target::Resume('F')));
        // a stopped drive reconnects even with other drives connected or the demo hook on
        assert_eq!(drive_target('E', &['E'], &['F'], true), Some(Target::Resume('E')));
        // reconnecting beats stopping the same drive while it is still listed as removable
        assert_eq!(drive_target('E', &['E'], &['E'], false), Some(Target::Resume('E')));
    }

    #[test]
    fn a_drives_own_hotkey_does_nothing_for_another_drive() {
        // G is neither connected nor stopped: E (stopped) and F (removable) are left alone
        assert_eq!(drive_target('G', &['E'], &['F'], false), None);
        assert_eq!(drive_target('G', &['E'], &[], true), None);
        assert_eq!(drive_target('G', &[], &[], false), None);
    }

    #[test]
    fn drive_capture_actions_name_the_drive() {
        assert_eq!(drive_capture_action('e'), "@usb-stop-drive:E");
        assert_eq!(capture_drive(&drive_capture_action('F')), Some('F'));
        assert_eq!(capture_drive("@usb-stop-drive:Z"), Some('Z'));
        assert_eq!(capture_drive("@usb-stop"), None);
        assert_eq!(capture_drive("@usb-stop-drive:"), None);
        assert_eq!(capture_drive("@usb-stop-drive:EE"), None);
        assert_eq!(capture_drive("@usb-stop-drive:7"), None);
    }

    #[test]
    fn drive_bindings_are_set_replaced_and_cleared_by_letter() {
        use crate::settings::{Settings, UsbDriveHotkey};
        let mut s = Settings::default();
        set_drive_binding(&mut s, 'E', Some("ctrl-alt-1"));
        set_drive_binding(&mut s, 'f', Some("ctrl-alt-2"));
        assert_eq!(
            s.usb_drive_hotkeys,
            vec![
                UsbDriveHotkey { letter: "E".into(), keys: "ctrl-alt-1".into() },
                UsbDriveHotkey { letter: "F".into(), keys: "ctrl-alt-2".into() },
            ]
        );
        // assigning another shortcut to the same drive replaces it instead of adding a second row
        set_drive_binding(&mut s, 'e', Some(" ctrl-alt-3 "));
        assert_eq!(
            s.usb_drive_hotkeys,
            vec![
                UsbDriveHotkey { letter: "F".into(), keys: "ctrl-alt-2".into() },
                UsbDriveHotkey { letter: "E".into(), keys: "ctrl-alt-3".into() },
            ]
        );
        // clearing removes it and leaves the other drive alone
        set_drive_binding(&mut s, 'E', None);
        assert_eq!(s.usb_drive_hotkeys, vec![UsbDriveHotkey { letter: "F".into(), keys: "ctrl-alt-2".into() }]);
        // blank keys clear as well
        set_drive_binding(&mut s, 'F', Some("  "));
        assert!(s.usb_drive_hotkeys.is_empty());
        // a non-letter is ignored
        set_drive_binding(&mut s, '7', Some("ctrl-alt-1"));
        assert!(s.usb_drive_hotkeys.is_empty());
    }
}
