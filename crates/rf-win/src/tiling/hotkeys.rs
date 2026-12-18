//! Global configurable hotkey registration (`RegisterHotKey`) for tiling commands.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;

use parking_lot::Mutex;
use rf_core::tiling::{Direction, TilingKeybindings, WindowId, WmCommand, WorkspaceId};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey,
    UnregisterHotKey, VkKeyScanW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, MSG,
    PM_NOREMOVE, PeekMessageW, PostMessageW, PostThreadMessageW, RegisterClassW, TranslateMessage,
    WINDOW_EX_STYLE, WM_APP, WM_HOTKEY, WM_QUIT, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::w;

const WM_REBIND: u32 = WM_APP + 51;
const ID_BASE: i32 = 0x5400; // "T0"

/// Parses a GPUI-style shortcut string (`"alt-h"`, `"alt-shift-comma"`, `"win-ctrl-1"`)
/// into `(HOT_KEY_MODIFIERS, virtual_key)`.
pub fn parse_shortcut(keys: &str) -> Option<(HOT_KEY_MODIFIERS, u32)> {
    let text = keys.trim().to_ascii_lowercase();
    if text.is_empty() {
        return None;
    }
    let (mods_part, key) = match text.strip_suffix("--") {
        Some(m) => (m.to_string(), "-".to_string()),
        None => match text.rsplit_once('-') {
            Some((m, k)) => (m.to_string(), k.to_string()),
            None => return None,
        },
    };
    let mut mods = HOT_KEY_MODIFIERS(0);
    for m in mods_part.split('-').filter(|s| !s.is_empty()) {
        mods |= match m {
            "ctrl" | "control" => MOD_CONTROL,
            "alt" => MOD_ALT,
            "shift" => MOD_SHIFT,
            "win" | "super" => MOD_WIN,
            _ => return None,
        };
    }
    if mods.0 == 0 {
        return None;
    }
    let vk = match key.as_str() {
        "space" => 0x20,
        "enter" | "return" => 0x0D,
        "tab" => 0x09,
        "backspace" => 0x08,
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
        "comma" | "," => 0xBC,
        "period" | "." => 0xBE,
        "minus" | "-" => 0xBD,
        "equal" | "=" => 0xBB,
        "semicolon" | ";" => 0xBA,
        "slash" | "/" => 0xBF,
        "backslash" | "\\" => 0xDC,
        "bracketleft" | "[" => 0xDB,
        "bracketright" | "]" => 0xDD,
        "quote" | "'" => 0xDE,
        "grave" | "`" => 0xC0,
        k if k.len() >= 2
            && k.starts_with('f')
            && k[1..].parse::<u32>().is_ok_and(|n| (1..=24).contains(&n)) =>
        {
            0x6F + k[1..].parse::<u32>().ok()?
        }
        k if k.chars().count() == 1 => {
            let c = k.chars().next()?;
            if c.is_ascii_alphanumeric() {
                c.to_ascii_uppercase() as u32
            } else {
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

fn binding_table(kb: &TilingKeybindings) -> Vec<(String, WmCommand)> {
    vec![
        (kb.focus_left.clone(), WmCommand::FocusDirection(Direction::Left)),
        (kb.focus_right.clone(), WmCommand::FocusDirection(Direction::Right)),
        (kb.focus_up.clone(), WmCommand::FocusDirection(Direction::Up)),
        (kb.focus_down.clone(), WmCommand::FocusDirection(Direction::Down)),
        (kb.move_left.clone(), WmCommand::MoveDirection(Direction::Left)),
        (kb.move_right.clone(), WmCommand::MoveDirection(Direction::Right)),
        (kb.move_up.clone(), WmCommand::MoveDirection(Direction::Up)),
        (kb.move_down.clone(), WmCommand::MoveDirection(Direction::Down)),
        (kb.resize_left.clone(), WmCommand::ResizeDirection(Direction::Left)),
        (kb.resize_right.clone(), WmCommand::ResizeDirection(Direction::Right)),
        (kb.resize_up.clone(), WmCommand::ResizeDirection(Direction::Up)),
        (kb.resize_down.clone(), WmCommand::ResizeDirection(Direction::Down)),
        (kb.toggle_floating.clone(), WmCommand::ToggleFloating),
        (kb.toggle_fullscreen.clone(), WmCommand::ToggleFullscreen),
        (kb.cycle_layout.clone(), WmCommand::CycleLayout { forward: true }),
        (kb.toggle_split.clone(), WmCommand::ToggleSplit),
        (kb.retile.clone(), WmCommand::Retile),
        (kb.workspace_1.clone(), WmCommand::SwitchWorkspace(WorkspaceId(1))),
        (kb.workspace_2.clone(), WmCommand::SwitchWorkspace(WorkspaceId(2))),
        (kb.workspace_3.clone(), WmCommand::SwitchWorkspace(WorkspaceId(3))),
        (kb.workspace_4.clone(), WmCommand::SwitchWorkspace(WorkspaceId(4))),
        (kb.workspace_5.clone(), WmCommand::SwitchWorkspace(WorkspaceId(5))),
        (kb.workspace_6.clone(), WmCommand::SwitchWorkspace(WorkspaceId(6))),
        (kb.move_to_workspace_1.clone(), WmCommand::MoveWindowToWorkspace(WorkspaceId(1))),
        (kb.move_to_workspace_2.clone(), WmCommand::MoveWindowToWorkspace(WorkspaceId(2))),
        (kb.move_to_workspace_3.clone(), WmCommand::MoveWindowToWorkspace(WorkspaceId(3))),
        (kb.move_to_workspace_4.clone(), WmCommand::MoveWindowToWorkspace(WorkspaceId(4))),
        (kb.move_to_workspace_5.clone(), WmCommand::MoveWindowToWorkspace(WorkspaceId(5))),
        (kb.move_to_workspace_6.clone(), WmCommand::MoveWindowToWorkspace(WorkspaceId(6))),
        (kb.focus_prev_monitor.clone(), WmCommand::FocusMonitor { forward: false }),
        (kb.focus_next_monitor.clone(), WmCommand::FocusMonitor { forward: true }),
        (kb.move_to_prev_monitor.clone(), WmCommand::MoveWindowToMonitor { forward: false }),
        (kb.move_to_next_monitor.clone(), WmCommand::MoveWindowToMonitor { forward: true }),
    ]
}

struct HotkeyShared {
    hwnd: AtomicIsize,
    thread_id: AtomicU32,
    stop: AtomicBool,
    pending: Mutex<Option<Option<TilingKeybindings>>>,
    tx: Sender<WmCommand>,
}

thread_local! {
    static THREAD_SHARED: std::cell::RefCell<Option<Arc<HotkeyShared>>> = const { std::cell::RefCell::new(None) };
    static REGISTERED: std::cell::RefCell<Vec<(i32, WmCommand)>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn apply_bindings(hwnd: HWND, kb: Option<&TilingKeybindings>) {
    REGISTERED.with(|reg| {
        let mut reg = reg.borrow_mut();
        for &(id, _) in reg.iter() {
            unsafe {
                let _ = UnregisterHotKey(Some(hwnd), id);
            }
        }
        reg.clear();

        let Some(kb) = kb else {
            return;
        };
        for (idx, (shortcut, cmd)) in binding_table(kb).into_iter().enumerate() {
            let Some((mods, vk)) = parse_shortcut(&shortcut) else {
                continue;
            };
            let id = ID_BASE + idx as i32;
            if unsafe { RegisterHotKey(Some(hwnd), id, mods | MOD_NOREPEAT, vk) }.is_ok() {
                reg.push((id, cmd));
            } else {
                log::debug!("tiling hotkey '{shortcut}' already taken by another app");
            }
        }
    });
}

unsafe extern "system" fn hotkey_wndproc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    match msg {
        WM_HOTKEY => {
            let id = wp.0 as i32;
            let cmd = REGISTERED.with(|reg| {
                reg.borrow()
                    .iter()
                    .find(|(k, _)| *k == id)
                    .map(|(_, c)| c.clone())
            });
            if let Some(cmd) = cmd {
                THREAD_SHARED.with(|s| {
                    if let Some(shared) = s.borrow().as_ref() {
                        // Ensure the current command operates cleanly even without unused WindowId.
                        let _ = shared.tx.send(cmd);
                    }
                });
            }
            LRESULT(0)
        }
        WM_REBIND => {
            let next = THREAD_SHARED.with(|s| {
                s.borrow()
                    .as_ref()
                    .and_then(|shared| shared.pending.lock().take())
            });
            if let Some(kb) = next {
                apply_bindings(hwnd, kb.as_ref());
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

/// Manages global Win32 tiling hotkeys on a dedicated message-loop thread.
pub struct HotkeyManager {
    shared: Arc<HotkeyShared>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl HotkeyManager {
    pub fn start(tx: Sender<WmCommand>, initial: Option<TilingKeybindings>) -> anyhow::Result<Self> {
        let shared = Arc::new(HotkeyShared {
            hwnd: AtomicIsize::new(0),
            thread_id: AtomicU32::new(0),
            stop: AtomicBool::new(false),
            pending: Mutex::new(Some(initial)),
            tx,
        });
        let worker = shared.clone();
        let _unused = WindowId(0);

        let thread = std::thread::Builder::new()
            .name("rf-tiling-hotkeys".into())
            .spawn(move || unsafe {
                THREAD_SHARED.with(|s| *s.borrow_mut() = Some(worker.clone()));
                let inst = GetModuleHandleW(None).unwrap_or_default();
                let class = w!("rustyfiles.TilingHotkeys");
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(hotkey_wndproc),
                    hInstance: inst.into(),
                    lpszClassName: class,
                    ..Default::default()
                };
                RegisterClassW(&wc);
                let hwnd = CreateWindowExW(
                    WINDOW_EX_STYLE(WS_EX_TOOLWINDOW.0),
                    class,
                    w!(""),
                    WS_POPUP,
                    0,
                    0,
                    0,
                    0,
                    None,
                    None,
                    Some(inst.into()),
                    None,
                )
                .unwrap_or_default();

                if !hwnd.0.is_null() {
                    worker.hwnd.store(hwnd.0 as isize, Ordering::SeqCst);
                    if let Some(kb) = worker.pending.lock().take() {
                        apply_bindings(hwnd, kb.as_ref());
                    }
                }

                let mut probe = MSG::default();
                let _ = PeekMessageW(&mut probe, None, 0, 0, PM_NOREMOVE);
                let tid = GetCurrentThreadId();
                worker.thread_id.store(tid, Ordering::SeqCst);
                if worker.stop.load(Ordering::SeqCst) {
                    let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
                }

                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }

                if !hwnd.0.is_null() {
                    apply_bindings(hwnd, None);
                    let _ = DestroyWindow(hwnd);
                }
                THREAD_SHARED.with(|s| *s.borrow_mut() = None);
            })?;

        Ok(Self {
            shared,
            thread: Some(thread),
        })
    }

    pub fn rebind(&self, kb: Option<TilingKeybindings>) {
        *self.shared.pending.lock() = Some(kb);
        let h = self.shared.hwnd.load(Ordering::SeqCst);
        if h != 0 {
            unsafe {
                let _ = PostMessageW(Some(HWND(h as *mut c_void)), WM_REBIND, WPARAM(0), LPARAM(0));
            }
        }
    }
}

impl Drop for HotkeyManager {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        let tid = self.shared.thread_id.load(Ordering::SeqCst);
        if tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
        if let Some(t) = self.thread.take() {
            if t.thread().id() != std::thread::current().id() {
                let _ = t.join();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tiling_shortcuts() {
        assert_eq!(parse_shortcut("alt-h"), Some((MOD_ALT, b'H' as u32)));
        assert_eq!(parse_shortcut("alt-shift-comma"), Some((MOD_ALT | MOD_SHIFT, 0xBC)));
        assert_eq!(parse_shortcut("win-ctrl-1"), Some((MOD_WIN | MOD_CONTROL, 0x31)));
        assert_eq!(parse_shortcut("h"), None);
        assert_eq!(parse_shortcut(""), None);
    }
}
