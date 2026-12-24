//! Global keyboard shortcuts (RegisterHotKey) on one hidden window: the first for the quick
//! search, the second for stopping/resuming a USB drive (#3065), the third for the snip, and one
//! slot per drive letter for the per-drive USB stop/reconnect shortcuts. Each works whichever app
//! is in front. They live on a thread of their own, because a hotkey belongs to the thread that
//! registered it and arrives as WM_HOTKEY in that thread's queue.

use std::sync::OnceLock;
use std::sync::mpsc::{Sender, channel};

use parking_lot::Mutex;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey, UnregisterHotKey, VkKeyScanW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, MSG, PostMessageW, RegisterClassW, TranslateMessage, WINDOW_EX_STYLE,
    WM_APP, WM_HOTKEY, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::w;

const ID: i32 = 0x5251; // "RQ"
const ID_SECOND: i32 = 0x5252; // "RR"
const ID_THIRD: i32 = 0x5253; // "RS"
const ID_USB_DRIVE: i32 = 0x5260; // one per drive letter A..Z
const WM_SET_SLOT: u32 = WM_APP + 31;
const WM_SET_PAUSED: u32 = WM_APP + 32;

/// One hotkey slot per drive letter (0 = A:, 25 = Z:) for the per-drive USB shortcuts.
pub const USB_DRIVE_SLOTS: usize = 26;
const SLOT_COUNT: usize = 3 + USB_DRIVE_SLOTS;

/// Why a shortcut can't be the hotkey.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotkeyError {
    /// Not a shortcut we can register (no modifier, unknown key).
    Invalid,
    /// Another app (or Windows) has it.
    Taken,
}

type Pending = Option<(Option<(HOT_KEY_MODIFIERS, u32)>, Sender<Result<(), HotkeyError>>)>;

/// One hotkey: its command for the hotkey thread and where a press goes, kept apart so setting one slot never disturbs another.
struct Slot {
    pending: Mutex<Pending>,
    on_press: Mutex<Option<Box<dyn Fn() + Send>>>,
}

impl Slot {
    fn new() -> Self {
        Slot { pending: Mutex::new(None), on_press: Mutex::new(None) }
    }
}

struct Hotkey {
    hwnd: isize,
    slots: [Slot; SLOT_COUNT],
    /// What each slot currently holds. Windows lets one thread register the same shortcut more than
    /// once, so without this table two USB drives could both claim one key and both act on a press.
    registered: Mutex<[Option<(HOT_KEY_MODIFIERS, u32)>; SLOT_COUNT]>,
    paused: Mutex<bool>,
    pause_pending: Mutex<Option<(bool, Sender<()>)>>,
}

/// The `RegisterHotKey` id of a slot: the three original ids stay as they were, the drive letters follow them.
fn slot_id(slot: usize) -> i32 {
    match slot {
        0 => ID,
        1 => ID_SECOND,
        2 => ID_THIRD,
        n => ID_USB_DRIVE + (n - 3) as i32,
    }
}

fn slot_of_id(id: i32) -> Option<usize> {
    if id == ID {
        Some(0)
    } else if id == ID_SECOND {
        Some(1)
    } else if id == ID_THIRD {
        Some(2)
    } else {
        let offset = id.checked_sub(ID_USB_DRIVE)?;
        (0..USB_DRIVE_SLOTS as i32).contains(&offset).then_some(3 + offset as usize)
    }
}

fn hotkey() -> &'static Hotkey {
    static H: OnceLock<Hotkey> = OnceLock::new();
    H.get_or_init(|| {
        let (tx, rx) = channel::<isize>();
        std::thread::Builder::new()
            .name("rf-hotkey".into())
            .spawn(move || unsafe {
                let inst = GetModuleHandleW(None).unwrap_or_default();
                let class = w!("rustyfiles.Hotkey");
                let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: inst.into(), lpszClassName: class, ..Default::default() };
                RegisterClassW(&wc);
                let hwnd = CreateWindowExW(WINDOW_EX_STYLE(WS_EX_TOOLWINDOW.0), class, w!(""), WS_POPUP, 0, 0, 0, 0, None, None, Some(inst.into()), None)
                    .map(|h| h.0 as isize)
                    .unwrap_or(0);
                let _ = tx.send(hwnd);
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            })
            .expect("spawn hotkey thread");
        Hotkey {
            hwnd: rx.recv().unwrap_or(0),
            slots: std::array::from_fn(|_| Slot::new()),
            registered: Mutex::new([None; SLOT_COUNT]),
            paused: Mutex::new(false),
            pause_pending: Mutex::new(None),
        }
    })
}

/// Applies one pending "hold this shortcut (or none)" command for slot `slot`.
fn apply_pending(hwnd: HWND, slot: usize) {
    if let Some((keys, reply)) = hotkey().slots[slot].pending.lock().take() {
        let id = slot_id(slot);
        let paused = *hotkey().paused.lock();
        if !paused {
            unsafe {
                let _ = UnregisterHotKey(Some(hwnd), id);
            }
        }
        let mut registered = hotkey().registered.lock();
        registered[slot] = None;
        let r = match keys {
            None => Ok(()),
            Some((mods, vk)) => {
                if registered.iter().enumerate().any(|(other, held)| other != slot && *held == Some((mods, vk))) {
                    Err(HotkeyError::Taken)
                } else if paused {
                    registered[slot] = Some((mods, vk));
                    Ok(())
                } else {
                    match unsafe { RegisterHotKey(Some(hwnd), id, mods | MOD_NOREPEAT, vk) } {
                        Ok(()) => {
                            registered[slot] = Some((mods, vk));
                            Ok(())
                        }
                        Err(_) => Err(HotkeyError::Taken),
                    }
                }
            }
        };
        drop(registered);
        let _ = reply.send(r);
    }
}

/// Temporarily unregisters every held shortcut from Windows while paused, and puts them back when resumed.
fn apply_pause(hwnd: HWND) {
    if let Some((want, reply)) = hotkey().pause_pending.lock().take() {
        let mut paused = hotkey().paused.lock();
        if *paused != want {
            *paused = want;
            let registered = hotkey().registered.lock();
            if want {
                for (slot, held) in registered.iter().enumerate() {
                    if held.is_some() {
                        unsafe {
                            let _ = UnregisterHotKey(Some(hwnd), slot_id(slot));
                        }
                    }
                }
            } else {
                for (slot, held) in registered.iter().enumerate() {
                    if let Some((mods, vk)) = *held {
                        unsafe {
                            let _ = RegisterHotKey(Some(hwnd), slot_id(slot), mods | MOD_NOREPEAT, vk);
                        }
                    }
                }
            }
        }
        let _ = reply.send(());
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_HOTKEY => match slot_of_id(wp.0 as i32) {
            Some(slot) => {
                if let Some(f) = hotkey().slots[slot].on_press.lock().as_ref() {
                    f();
                }
                LRESULT(0)
            }
            None => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
        },
        WM_SET_SLOT => {
            let slot = wp.0;
            if slot < SLOT_COUNT {
                apply_pending(hwnd, slot);
            }
            LRESULT(0)
        }
        WM_SET_PAUSED => {
            apply_pause(hwnd);
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

/// Where a press goes (called on the hotkey thread; the newest caller wins).
pub fn set_handler(f: impl Fn() + Send + 'static) {
    *hotkey().slots[0].on_press.lock() = Some(Box::new(f));
}

/// Where a press of the second hotkey goes (called on the hotkey thread; the newest caller wins).
pub fn set_second_handler(f: impl Fn() + Send + 'static) {
    *hotkey().slots[1].on_press.lock() = Some(Box::new(f));
}

/// Where a press of the third hotkey (the snip's Win+Shift+S) goes (called on the hotkey thread; the newest caller wins).
pub fn set_third_handler(f: impl Fn() + Send + 'static) {
    *hotkey().slots[2].on_press.lock() = Some(Box::new(f));
}

/// Where a press of the USB drive slot goes (0 = A: .. 25 = Z:); out-of-range slots are ignored.
pub fn set_usb_drive_handler(slot: usize, f: impl Fn() + Send + 'static) {
    if slot < USB_DRIVE_SLOTS {
        *hotkey().slots[3 + slot].on_press.lock() = Some(Box::new(f));
    }
}

fn set_slot(slot: usize, keys: Option<&str>) -> Result<(), HotkeyError> {
    let parsed = match keys {
        None => None,
        Some(k) => Some(parse(k).ok_or(HotkeyError::Invalid)?),
    };
    let h = hotkey();
    if h.hwnd == 0 {
        return Err(HotkeyError::Taken);
    }
    let (tx, rx) = channel();
    *h.slots[slot].pending.lock() = Some((parsed, tx));
    unsafe {
        let _ = PostMessageW(Some(HWND(h.hwnd as *mut _)), WM_SET_SLOT, WPARAM(slot), LPARAM(0));
    }
    rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap_or(Err(HotkeyError::Taken))
}

/// Makes `keys` (GPUI's syntax, as the shortcut editor records it: "alt-space",
/// "ctrl-shift-k") the hotkey, or drops it (`None`). Waits for the answer: `Taken` when another
/// app holds the shortcut.
pub fn set(keys: Option<&str>) -> Result<(), HotkeyError> {
    set_slot(0, keys)
}

/// The second hotkey (USB stop/resume): makes `keys` the hotkey, or drops it (`None` unregisters
/// it). Same answer as [`set`].
pub fn set_second(keys: Option<&str>) -> Result<(), HotkeyError> {
    set_slot(1, keys)
}

/// The third hotkey (the snip's Win+Shift+S while no Explorer is the shell): makes `keys` the hotkey, or drops it. Same answer as
/// [`set`].
pub fn set_third(keys: Option<&str>) -> Result<(), HotkeyError> {
    set_slot(2, keys)
}

/// One per-drive USB hotkey slot (0 = A: .. 25 = Z:): makes `keys` the hotkey of that slot, or drops
/// it (`None`). A slot outside [`USB_DRIVE_SLOTS`] is [`HotkeyError::Invalid`]. Same answer as [`set`].
pub fn set_usb_drive_slot(slot: usize, keys: Option<&str>) -> Result<(), HotkeyError> {
    if slot >= USB_DRIVE_SLOTS {
        return Err(HotkeyError::Invalid);
    }
    set_slot(3 + slot, keys)
}

/// Suspends all registered global hotkeys while `paused` is true and re-registers them when false.
/// Used while Settings is recording a shortcut so our own hotkeys do not swallow the pressed keys.
pub fn set_paused(paused: bool) {
    let h = hotkey();
    if h.hwnd == 0 {
        return;
    }
    let (tx, rx) = channel();
    *h.pause_pending.lock() = Some((paused, tx));
    unsafe {
        let _ = PostMessageW(Some(HWND(h.hwnd as *mut _)), WM_SET_PAUSED, WPARAM(0), LPARAM(0));
    }
    let _ = rx.recv_timeout(std::time::Duration::from_secs(2));
}

/// "alt-space" → (MOD_ALT, VK_SPACE). A modifier is required (a bare key would be taken from
/// every app).
pub fn parse(keys: &str) -> Option<(HOT_KEY_MODIFIERS, u32)> {
    let keys = keys.trim().to_ascii_lowercase();
    let (mods_part, key) = match keys.strip_suffix("--") {
        Some(m) => (m.to_string(), "-".to_string()),
        None => match keys.rsplit_once('-') {
            Some((m, k)) => (m.to_string(), k.to_string()),
            None => (String::new(), keys.clone()),
        },
    };
    let mut mods = HOT_KEY_MODIFIERS(0);
    for m in mods_part.split('-').filter(|m| !m.is_empty()) {
        mods |= match m {
            "ctrl" => MOD_CONTROL,
            "alt" => MOD_ALT,
            "shift" => MOD_SHIFT,
            "win" => MOD_WIN,
            _ => return None,
        };
    }
    if mods.0 == 0 {
        return None;
    }
    let vk = match key.as_str() {
        "space" => 0x20,
        "enter" => 0x0D,
        "tab" => 0x09,
        "backspace" => 0x08,
        "escape" => return None,
        "home" => 0x24,
        "end" => 0x23,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "insert" => 0x2D,
        "delete" => 0x2E,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        k if k.len() >= 2 && k.starts_with('f') && k[1..].parse::<u32>().is_ok_and(|n| (1..=24).contains(&n)) => 0x6F + k[1..].parse::<u32>().ok()?,
        k if k.chars().count() == 1 => {
            let c = k.chars().next()?;
            if c.is_ascii_alphanumeric() {
                c.to_ascii_uppercase() as u32
            } else {
                // a punctuation key: where it sits on the current keyboard layout
                let r = unsafe { VkKeyScanW(c as u16) };
                if r == -1 {
                    return None;
                }
                (r & 0xFF) as u32
            }
        }
        _ => return None,
    };
    Some((mods, vk))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_shortcuts() {
        assert_eq!(parse("alt-space"), Some((MOD_ALT, 0x20)));
        assert_eq!(parse("ctrl-shift-k"), Some((MOD_CONTROL | MOD_SHIFT, 0x4B)));
        assert_eq!(parse("win-alt-f5"), Some((MOD_WIN | MOD_ALT, 0x74)));
        assert_eq!(parse("ctrl-1"), Some((MOD_CONTROL, 0x31)));
        // no modifier, or not a key
        assert_eq!(parse("space"), None);
        assert_eq!(parse("ctrl-nothing"), None);
        assert_eq!(parse("ctrl-escape"), None);
    }

    /// Registers a shortcut nobody uses, then takes it back (no key is pressed).
    #[test]
    fn registers_and_drops() {
        assert_eq!(set(Some("ctrl-alt-shift-f23")), Ok(()));
        assert_eq!(set(None), Ok(()));
        assert_eq!(set(Some("space")), Err(HotkeyError::Invalid));
    }

    /// The second hotkey registers and unregisters on its own, without touching the first.
    #[test]
    fn registers_and_drops_the_second() {
        assert_eq!(set_second(Some("ctrl-alt-shift-f22")), Ok(()));
        assert_eq!(set_second(None), Ok(()));
        assert_eq!(set_second(Some("space")), Err(HotkeyError::Invalid));
    }

    /// The per-drive slots hold their shortcuts side by side with the first and second hotkeys, each drops on
    /// its own, and a shortcut another slot holds is Taken rather than stolen.
    #[test]
    fn usb_drive_slots_register_and_drop_independently() {
        // only drive slots here: the generic and second slots belong to their own tests, which run in parallel
        assert_eq!(set_usb_drive_slot(0, Some("ctrl-alt-shift-f21")), Ok(()));
        assert_eq!(set_usb_drive_slot(2, Some("ctrl-alt-shift-f19")), Ok(()));
        assert_eq!(set_usb_drive_slot(3, Some("ctrl-alt-shift-f18")), Ok(()));
        assert_eq!(set_usb_drive_slot(25, Some("ctrl-alt-shift-f14")), Ok(()));
        // dropping one slot frees its shortcut without disturbing the others
        assert_eq!(set_usb_drive_slot(2, None), Ok(()));
        assert_eq!(set_usb_drive_slot(2, Some("ctrl-alt-shift-f19")), Ok(()));
        assert_eq!(set_usb_drive_slot(2, None), Ok(()));
        assert_eq!(set_usb_drive_slot(1, Some("ctrl-alt-shift-f19")), Ok(()));
        // a shortcut another slot still holds is Taken (no slot steals it)
        assert_eq!(set_usb_drive_slot(4, Some("ctrl-alt-shift-f19")), Err(HotkeyError::Taken));
        assert_eq!(set_usb_drive_slot(1, Some("ctrl-alt-shift-f21")), Err(HotkeyError::Taken));
        // invalid keys, or a slot that does not exist, leave the registered slot alone
        assert_eq!(set_usb_drive_slot(3, Some("space")), Err(HotkeyError::Invalid));
        assert_eq!(set_usb_drive_slot(USB_DRIVE_SLOTS, Some("ctrl-alt-shift-f13")), Err(HotkeyError::Invalid));
        assert_eq!(set_usb_drive_slot(4, None), Ok(()));
        // clean up
        assert_eq!(set_usb_drive_slot(1, None), Ok(()));
        assert_eq!(set_usb_drive_slot(3, None), Ok(()));
        assert_eq!(set_usb_drive_slot(0, None), Ok(()));
        assert_eq!(set_usb_drive_slot(25, None), Ok(()));
    }

    /// Pausing unregisters held shortcuts from Windows so recording another shortcut receives the keys,
    /// while still keeping conflict tracking intact and restoring registrations on resume.
    #[test]
    fn pause_unregisters_and_restores_held_hotkeys() {
        let key = "ctrl-alt-shift-f17";
        let (mods, vk) = parse(key).unwrap();
        assert_eq!(set_usb_drive_slot(5, Some(key)), Ok(()));
        // While active, another registration on the current thread cannot take the same key.
        assert!(unsafe { RegisterHotKey(None, 0x6001, mods | MOD_NOREPEAT, vk) }.is_err());

        set_paused(true);
        // While paused, Windows no longer holds the hotkey, so this thread can register and free it.
        assert!(unsafe { RegisterHotKey(None, 0x6001, mods | MOD_NOREPEAT, vk) }.is_ok());
        unsafe {
            let _ = UnregisterHotKey(None, 0x6001);
        }
        // Conflict detection against another slot still sees the held shortcut.
        assert_eq!(set_usb_drive_slot(6, Some(key)), Err(HotkeyError::Taken));

        set_paused(false);
        // After resuming, Windows holds the shortcut again.
        assert!(unsafe { RegisterHotKey(None, 0x6001, mods | MOD_NOREPEAT, vk) }.is_err());
        assert_eq!(set_usb_drive_slot(6, Some(key)), Err(HotkeyError::Taken));
        assert_eq!(set_usb_drive_slot(5, None), Ok(()));
    }
}
