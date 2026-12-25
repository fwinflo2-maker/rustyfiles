//! Keystrokes the dock sends on the user's behalf: the Windows key, Win+A and Win+N.
//!
//! The sequence rules are pure and shared with the Windows module; sending goes through `SendInput` there. On Linux the chords are
//! built the same way and sending is a safe no-op returning false until a shortcut protocol exists (stage 2).

/// One step of a key sequence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyStep {
    /// Virtual-key code.
    pub vk: u16,
    pub up: bool,
}

pub const VK_LWIN: u16 = 0x5B;
pub const VK_A: u16 = 0x41;
pub const VK_N: u16 = 0x4E;

/// The steps of "hold the Windows key, tap `key`, release the Windows key" (no `key`: the Windows key alone).
pub fn win_chord(key: Option<u16>) -> Vec<KeyStep> {
    let mut v = vec![KeyStep { vk: VK_LWIN, up: false }];
    if let Some(k) = key {
        v.push(KeyStep { vk: k, up: false });
        v.push(KeyStep { vk: k, up: true });
    }
    v.push(KeyStep { vk: VK_LWIN, up: true });
    v
}

/// Whether every key that goes down comes up again, last pressed first released (the sequence leaves nothing held).
pub fn is_balanced(steps: &[KeyStep]) -> bool {
    let mut held: Vec<u16> = Vec::new();
    for s in steps {
        if s.up {
            match held.iter().rposition(|&k| k == s.vk) {
                Some(i) => {
                    held.remove(i);
                }
                None => return false,
            }
        } else {
            held.push(s.vk);
        }
    }
    held.is_empty()
}

/// The Start menu: a tap of the Windows key.
pub fn start_menu_steps() -> Vec<KeyStep> {
    win_chord(None)
}

/// Quick settings: Win+A.
pub fn quick_settings_steps() -> Vec<KeyStep> {
    win_chord(Some(VK_A))
}

/// The notification centre and the calendar: Win+N on Windows 11, Win+A before.
pub fn notification_center_steps() -> Vec<KeyStep> {
    notification_center_steps_for_build(crate::osver::build())
}

/// [`notification_center_steps`] for a build number. Pure.
pub fn notification_center_steps_for_build(build: u32) -> Vec<KeyStep> {
    if build >= crate::osver::WIN11_BUILD {
        win_chord(Some(VK_N))
    } else {
        win_chord(Some(VK_A))
    }
}

/// Sends the steps. On Linux nothing is sent yet: false.
pub fn send(steps: &[KeyStep]) -> bool {
    if steps.is_empty() || !is_balanced(steps) {
        return false;
    }
    log::debug!("dock: sending key chords is not supported on Linux yet");
    false
}

/// The user clicked the Windows logo: open the Start menu.
pub fn start_menu() -> bool {
    send(&start_menu_steps())
}

/// Windows' own menu of system tools: Win+X.
pub fn power_user_menu() -> bool {
    send(&win_chord(Some(0x58)))
}

/// The user clicked the network or the volume glyph: open quick settings.
pub fn quick_settings() -> bool {
    send(&quick_settings_steps())
}

/// The user clicked the clock or the bell: open the notification centre.
pub fn notification_center() -> bool {
    send(&notification_center_steps())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(vk: u16, up: bool) -> KeyStep {
        KeyStep { vk, up }
    }

    #[test]
    fn the_start_menu_is_a_tap_of_the_windows_key() {
        assert_eq!(start_menu_steps(), vec![k(VK_LWIN, false), k(VK_LWIN, true)]);
    }

    #[test]
    fn quick_settings_and_notifications_are_win_chords_released_in_reverse() {
        assert_eq!(quick_settings_steps(), vec![k(VK_LWIN, false), k(VK_A, false), k(VK_A, true), k(VK_LWIN, true)]);
        assert_eq!(notification_center_steps_for_build(22631), vec![k(VK_LWIN, false), k(VK_N, false), k(VK_N, true), k(VK_LWIN, true)]);
    }

    #[test]
    fn windows_10_gets_win_a_for_notifications_because_win_n_does_not_exist_there() {
        let win_a = vec![k(VK_LWIN, false), k(VK_A, false), k(VK_A, true), k(VK_LWIN, true)];
        let win_n = vec![k(VK_LWIN, false), k(VK_N, false), k(VK_N, true), k(VK_LWIN, true)];
        assert_eq!(notification_center_steps_for_build(19045), win_a);
        assert_eq!(notification_center_steps_for_build(21999), win_a);
        assert_eq!(notification_center_steps_for_build(0), win_a);
        assert_eq!(notification_center_steps_for_build(22000), win_n);
    }

    #[test]
    fn every_sequence_leaves_nothing_held() {
        for s in [start_menu_steps(), quick_settings_steps(), notification_center_steps(), win_chord(Some(0x41))] {
            assert!(is_balanced(&s), "{s:?}");
        }
    }

    #[test]
    fn unbalanced_sequences_are_recognised_and_never_sent() {
        assert!(!is_balanced(&[k(VK_LWIN, false)]));
        assert!(!is_balanced(&[k(VK_LWIN, true)]));
        assert!(!is_balanced(&[k(VK_LWIN, false), k(VK_A, false), k(VK_LWIN, true)]));
        assert!(!send(&[]));
        assert!(!send(&[k(VK_LWIN, false)]));
    }
}
