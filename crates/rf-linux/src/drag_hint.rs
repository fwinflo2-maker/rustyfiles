//! What a drop would do where the pointer is, for the card beside the pointer of a drag inside the window (rf-app's
//! `drag_ghost`): on Windows the system's drag image shows it, here nothing would. The drop targets say it at each move.

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

pub const NONE: u32 = 0;
pub const COPY: u32 = 1;
pub const MOVE: u32 = 2;
pub const LINK: u32 = 4;
/// The items' own folder: a drop there does nothing, but with Ctrl it duplicates them.
pub const OWN_FOLDER: u32 = 8;
/// Beside COPY or MOVE: the drop is a transfer that follows Ctrl and Shift. Without it the target does one thing whatever is
/// held (the Recycle Bin deletes, a program opens the files).
const BY_KEYS: u32 = 16;

static HINT: AtomicU32 = AtomicU32::new(NONE);
// Ctrl (1) and Shift (2) as they were held when the button was let go: the drop has no window to ask.
static KEYS: AtomicU32 = AtomicU32::new(0);

pub fn set(hint: u32) {
    HINT.store(hint, Relaxed)
}
/// [`set`] for a drop that copies or moves as the keys say, `hint` when none is held.
pub fn set_by_keys(hint: u32) {
    HINT.store(hint | BY_KEYS, Relaxed)
}
pub fn clear() {
    HINT.store(NONE, Relaxed)
}
pub fn current() -> u32 {
    HINT.load(Relaxed)
}

pub fn set_drop_keys(ctrl: bool, shift: bool) {
    KEYS.store(ctrl as u32 | (shift as u32) << 1, Relaxed)
}
/// Taken by the drop, so that no later drop finds them.
pub fn take_drop_keys() -> (bool, bool) {
    let keys = KEYS.swap(0, Relaxed);
    (keys & 1 != 0, keys & 2 != 0)
}

/// What the card shows for `hint` with these keys held: COPY, MOVE or NONE.
pub fn shown(hint: u32, ctrl: bool, shift: bool) -> u32 {
    if hint == OWN_FOLDER {
        return if ctrl && !shift { COPY } else { NONE };
    }
    match hint & (COPY | MOVE) {
        NONE => NONE,
        _ if hint & BY_KEYS != 0 && ctrl && !shift => COPY,
        _ if hint & BY_KEYS != 0 && shift && !ctrl => MOVE,
        effect => effect,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (no key, Ctrl, Shift, both)
    fn row(hint: u32) -> [u32; 4] {
        [(false, false), (true, false), (false, true), (true, true)].map(|(ctrl, shift)| shown(hint, ctrl, shift))
    }

    #[test]
    fn the_keys_change_only_a_drop_that_follows_them() {
        assert_eq!(row(MOVE | BY_KEYS), [MOVE, COPY, MOVE, MOVE]);
        assert_eq!(row(COPY | BY_KEYS), [COPY, COPY, MOVE, COPY]);
        // the Recycle Bin; a program; a pin
        assert_eq!(row(MOVE), [MOVE; 4]);
        assert_eq!(row(COPY), [COPY; 4]);
        assert_eq!(row(LINK), [NONE; 4]);
        assert_eq!(row(NONE), [NONE; 4]);
        assert_eq!(row(OWN_FOLDER), [NONE, COPY, NONE, NONE]);
    }

    #[test]
    fn a_drop_takes_the_keys_once() {
        set_drop_keys(true, false);
        assert_eq!(take_drop_keys(), (true, false));
        assert_eq!(take_drop_keys(), (false, false));
        set_drop_keys(false, true);
        assert_eq!(take_drop_keys(), (false, true));
    }
}
