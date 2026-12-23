//! Show Desktop and Minimize All, carried out. The decisions (which windows, what to remember, in which order to restore) are
//! `rf_core::desktop::cover::showdesktop`; this file asks the system what windows there are, minimizes and restores them, and raises
//! or lowers the cover windows. The system is behind the [`WindowOps`] trait, so that the whole sequence is tested over a fake.
//!
//! NOT BOUND TO A KEY in this increment: nothing calls [`Driver`] yet but the tests. The real [`SystemOps`] is compiled and never run
//! against the user's windows.

use rf_core::desktop::cover::Hwnd;
use rf_core::desktop::cover::showdesktop::{Action, Kind, Now, Screens, State, Win, is_candidate};

/// What the driver needs of the system.
pub trait WindowOps {
    /// The top-level windows from the top of the z-order to the bottom.
    fn z_order(&self) -> Vec<Win>;
    /// What is true of these windows now.
    fn now(&self, windows: &[Hwnd]) -> Vec<Now>;
    /// Minimizes without activating anything.
    fn minimize(&self, hwnd: Hwnd);
    /// Brings a minimized window back, without activating it.
    fn restore(&self, hwnd: Hwnd);
    /// Puts windows that were brought back in this order, the first on top and active (issue 461: restored one by one and each
    /// in its own time, they came back in a random order).
    fn order(&self, top_to_bottom: &[Hwnd]);
    /// The cover windows go above the windows that stayed (`true`) or back to their place (`false`).
    fn raise_desktop(&self, raised: bool);
    /// The screen (its device name: Windows may hand a monitor a new handle after a replug or sleep) the mouse is on.
    fn cursor_screen(&self) -> Option<String>;
    /// The screen a window is on.
    fn screen_of(&self, hwnd: Hwnd) -> Option<String>;
    /// The window with the keyboard (the owner, for a dialog).
    fn foreground(&self) -> Option<Hwnd>;
    /// Gives the keyboard to the desktop of this screen, without moving any window.
    fn focus_desktop(&self, screen: &str);
}

/// Show Desktop / Minimize All over some [`WindowOps`].
pub struct Driver<O: WindowOps> {
    pub ops: O,
    state: State,
    /// What was put away on one screen only (`toggle_on_cursor_screen`).
    screens: Screens,
}

impl<O: WindowOps> Driver<O> {
    pub fn new(ops: O) -> Driver<O> {
        Driver { ops, state: State::default(), screens: Screens::default() }
    }

    /// Something we minimized has not been brought back.
    pub fn showing(&self) -> bool {
        self.state.showing()
    }

    fn run(&self, action: Action) {
        match action {
            Action::Minimize { windows, raise_desktop } => {
                for h in windows {
                    self.ops.minimize(h);
                }
                if raise_desktop {
                    self.ops.raise_desktop(true);
                }
            }
            Action::Restore { windows, lower_desktop } => {
                // (the desktop goes down first, so that the windows come back above it and not under it)
                if lower_desktop {
                    self.ops.raise_desktop(false);
                }
                for &h in &windows {
                    self.ops.restore(h);
                }
                // (restored from the bottom up: the order they had is that list read backwards)
                let top_to_bottom: Vec<Hwnd> = windows.iter().rev().copied().collect();
                if !top_to_bottom.is_empty() {
                    self.ops.order(&top_to_bottom);
                }
            }
            Action::Nothing => {}
        }
    }

    /// Win+D.
    pub fn toggle_show_desktop(&mut self) {
        let z = self.ops.z_order();
        let now = self.ops.now(self.state.remembered());
        let action = self.state.toggle_show_desktop(&z, &now);
        self.run(action);
    }

    /// Win+D for the screen the mouse is on, the other screens left as they are.
    pub fn toggle_on_cursor_screen(&mut self) {
        // (every screen's desktop was shown before the setting went on: that is undone first, or our desktop would stay raised)
        if self.state.showing() {
            let now = self.ops.now(self.state.remembered());
            let action = self.state.undo(&now);
            let brought_back = matches!(&action, Action::Restore { windows, .. } if !windows.is_empty());
            self.run(action);
            if brought_back {
                return;
            }
        }
        let Some(screen) = self.ops.cursor_screen() else { return };
        let mut z = self.ops.z_order();
        z.retain(|w| is_candidate(w, Kind::ShowDesktop) && self.ops.screen_of(w.hwnd).as_deref() == Some(screen.as_str()));
        let now = self.ops.now(self.screens.remembered(&screen));
        let action = self.screens.toggle(&screen, &z, &now);
        // (minimizing without activating leaves the keyboard on a window no longer seen: typing and Alt+F4 would reach it)
        let lose_focus = matches!(&action, Action::Minimize { windows, .. } if self.ops.foreground().is_some_and(|f| windows.contains(&f)));
        self.run(action);
        if lose_focus {
            self.ops.focus_desktop(&screen);
        }
    }

    /// Brings back what was put away one screen at a time (the setting went off).
    pub fn restore_screens(&mut self) {
        let now = self.ops.now(&self.screens.all_remembered());
        let action = self.screens.restore_all(&now);
        self.run(action);
    }

    /// Win+M.
    pub fn minimize_all(&mut self) {
        let z = self.ops.z_order();
        let action = self.state.minimize_all(&z);
        self.run(action);
    }

    /// Shift+Win+M.
    pub fn undo_minimize_all(&mut self) {
        let now = self.ops.now(self.state.remembered());
        let action = self.state.undo(&now);
        self.run(action);
    }
}

/// Whether Explorer's taskbar window is there (Explorer runs as the shell, its taskbar maybe hidden by the dock).
pub fn explorer_running() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
    use windows::core::w;
    unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.is_ok_and(|h| !h.0.is_null())
}

/// Explorer's own Show Desktop (what Win+D does there): every program goes, including those with no minimize box, whose window the
/// desktop is put above. Done again, it brings them back. Only with Explorer as the shell; call from a thread of its own (COM).
pub fn explorer_toggle_desktop() -> windows::core::Result<()> {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx};
    use windows::Win32::UI::Shell::{IShellDispatch4, Shell};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let shell: IShellDispatch4 = CoCreateInstance(&Shell, None, CLSCTX_INPROC_SERVER)?;
        shell.ToggleDesktop()
    }
}

/// The real system. COMPILED, NEVER RUN: it would minimize and restore the user's windows.
pub struct SystemOps;

impl WindowOps for SystemOps {
    fn z_order(&self) -> Vec<Win> {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
        use windows::Win32::System::Threading::GetCurrentProcessId;
        use windows::Win32::UI::WindowsAndMessaging::{
            GW_OWNER, GWL_EXSTYLE, GWL_STYLE, GetClassNameW, GetWindow, GetWindowLongPtrW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW, WS_MINIMIZEBOX,
        };
        let own_pid = unsafe { GetCurrentProcessId() };
        super::cover::visible_order()
            .into_iter()
            .map(|h| {
                let w = HWND(h as *mut _);
                let (ex, style) = unsafe { (GetWindowLongPtrW(w, GWL_EXSTYLE) as u32, GetWindowLongPtrW(w, GWL_STYLE) as u32) };
                let mut cloaked = 0u32;
                let _ = unsafe { DwmGetWindowAttribute(w, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut _, size_of::<u32>() as u32) };
                let mut pid = 0u32;
                unsafe { GetWindowThreadProcessId(w, Some(&mut pid)) };
                let mut class = [0u16; 128];
                let n = unsafe { GetClassNameW(w, &mut class) };
                let class = String::from_utf16_lossy(&class[..n.max(0) as usize]);
                let owned = unsafe { GetWindow(w, GW_OWNER) }.is_ok_and(|o| !o.0.is_null());
                let app = ex & WS_EX_APPWINDOW.0 != 0;
                Win {
                    hwnd: h,
                    visible: unsafe { IsWindowVisible(w) }.as_bool(),
                    cloaked: cloaked != 0,
                    tool_window: !app && (ex & WS_EX_TOOLWINDOW.0 != 0 || owned),
                    minimizable: style & WS_MINIMIZEBOX.0 != 0,
                    minimized: unsafe { IsIconic(w) }.as_bool(),
                    ours: pid == own_pid || super::cover::is_cover(h),
                    shell: crate::dock::fullscreen::is_shell_class(&class),
                    // (the same measure as the Dock's running apps and Alt+Tab use, see `switcher::rules::is_speck`)
                    speck: crate::window::rect(h).is_some_and(|(r, _)| crate::switcher::rules::is_speck(r[2] - r[0], r[3] - r[1])),
                }
            })
            .collect()
    }

    fn now(&self, windows: &[Hwnd]) -> Vec<Now> {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindow};
        windows
            .iter()
            .map(|&h| {
                let w = HWND(h as *mut _);
                let exists = unsafe { IsWindow(Some(w)) }.as_bool();
                Now { hwnd: h, exists, minimized: exists && unsafe { IsIconic(w) }.as_bool() }
            })
            .collect()
    }

    fn minimize(&self, hwnd: Hwnd) {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{SW_SHOWMINNOACTIVE, ShowWindowAsync};
        // (asynchronous: a window that does not answer must not hold the others up)
        let _ = unsafe { ShowWindowAsync(HWND(hwnd as *mut _), SW_SHOWMINNOACTIVE) };
    }

    fn restore(&self, hwnd: Hwnd) {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{SW_SHOWNOACTIVATE, ShowWindowAsync};
        // (not SW_RESTORE: it activates, and the windows, each restored by its own thread when it gets to it, then came up in the
        // order those threads happened to answer; `order` sets it afterwards)
        let _ = unsafe { ShowWindowAsync(HWND(hwnd as *mut _), SW_SHOWNOACTIVATE) };
    }

    fn order(&self, top_to_bottom: &[Hwnd]) {
        let list = top_to_bottom.to_vec();
        // after the restores have been carried out (they are asynchronous), on a thread of its own so nothing waits
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(120));
            order_now(&list);
        });
    }

    fn raise_desktop(&self, raised: bool) {
        super::cover::set_raised(raised);
        super::cover::reinsert_all();
    }

    fn cursor_screen(&self) -> Option<String> {
        crate::switcher::source::monitor_at_cursor().and_then(|m| device_name(m.handle))
    }

    fn screen_of(&self, hwnd: Hwnd) -> Option<String> {
        crate::dock::monitors::monitor_of_window(hwnd).and_then(device_name)
    }

    fn foreground(&self) -> Option<Hwnd> {
        use windows::Win32::UI::WindowsAndMessaging::{GA_ROOTOWNER, GetAncestor, GetForegroundWindow};
        let w = unsafe { GetAncestor(GetForegroundWindow(), GA_ROOTOWNER) };
        (!w.0.is_null()).then_some(w.0 as isize)
    }

    fn focus_desktop(&self, screen: &str) {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{GetShellWindow, SetForegroundWindow};
        // our cover of this screen where there is one (activating it leaves it directly above the desktop, under every program),
        // else the shell's desktop window
        match super::cover::all().into_iter().find(|&c| self.screen_of(c).as_deref() == Some(screen)) {
            Some(cover) => super::cover::activate(cover),
            None => {
                let shell: HWND = unsafe { GetShellWindow() };
                if !shell.0.is_null() {
                    let _ = unsafe { SetForegroundWindow(shell) };
                }
            }
        }
    }
}

/// The device name (`\\.\DISPLAY1`) of a monitor handle.
fn device_name(monitor: isize) -> Option<String> {
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, HMONITOR, MONITORINFO, MONITORINFOEXW};
    let mut mi = MONITORINFOEXW::default();
    mi.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    let ok = unsafe { GetMonitorInfoW(HMONITOR(monitor as *mut _), &mut mi as *mut MONITORINFOEXW as *mut MONITORINFO) }.as_bool();
    ok.then(|| crate::wide::from_wide(&mi.szDevice))
}

/// Puts `top_to_bottom` in that order, each right under the one before it, and activates the first. Windows that are gone or hung
/// are passed over (`SWP_ASYNCWINDOWPOS`: a window that does not answer holds nothing up).
pub fn order_now(top_to_bottom: &[Hwnd]) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        HWND_TOP, IsWindow, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetForegroundWindow, SetWindowPos,
    };
    let hwnds: Vec<HWND> = top_to_bottom.iter().map(|&h| HWND(h as *mut _)).filter(|&h| unsafe { IsWindow(Some(h)) }.as_bool()).collect();
    let Some(&top) = hwnds.first() else { return };
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
    unsafe {
        let _ = SetWindowPos(top, Some(HWND_TOP), 0, 0, 0, 0, flags);
        for pair in hwnds.windows(2) {
            let _ = SetWindowPos(pair[1], Some(pair[0]), 0, 0, 0, 0, flags);
        }
        let _ = SetForegroundWindow(top);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// A fake desktop: windows with a state, and a log of what was done to them.
    struct Fake {
        z: RefCell<Vec<Win>>,
        log: RefCell<Vec<String>>,
        /// The screen the mouse is on. A window is on the screen of its tens: 10, 11 on screen 1, 20 on screen 2.
        cursor: std::cell::Cell<isize>,
        /// The window with the keyboard.
        focus: std::cell::Cell<Option<Hwnd>>,
    }

    impl Fake {
        fn new(handles: &[Hwnd]) -> Fake {
            let z = handles.iter().map(|&h| Win { hwnd: h, visible: true, cloaked: false, tool_window: false, minimizable: true, minimized: false, ours: false, shell: false, speck: false }).collect();
            Fake { z: RefCell::new(z), log: RefCell::new(Vec::new()), cursor: std::cell::Cell::new(1), focus: Default::default() }
        }
        fn set(&self, h: Hwnd, f: impl FnOnce(&mut Win)) {
            if let Some(w) = self.z.borrow_mut().iter_mut().find(|w| w.hwnd == h) {
                f(w);
            }
        }
        fn log(&self) -> Vec<String> {
            self.log.borrow().clone()
        }
    }

    impl WindowOps for Fake {
        fn z_order(&self) -> Vec<Win> {
            self.z.borrow().clone()
        }
        fn now(&self, windows: &[Hwnd]) -> Vec<Now> {
            let z = self.z.borrow();
            windows.iter().map(|&h| z.iter().find(|w| w.hwnd == h).map_or(Now { hwnd: h, exists: false, minimized: false }, |w| Now { hwnd: h, exists: true, minimized: w.minimized })).collect()
        }
        fn minimize(&self, hwnd: Hwnd) {
            self.log.borrow_mut().push(format!("min {hwnd}"));
            self.set(hwnd, |w| w.minimized = true);
        }
        fn restore(&self, hwnd: Hwnd) {
            self.log.borrow_mut().push(format!("restore {hwnd}"));
            self.set(hwnd, |w| w.minimized = false);
        }
        fn order(&self, top_to_bottom: &[Hwnd]) {
            self.log.borrow_mut().push(format!("order {top_to_bottom:?}"));
        }
        fn raise_desktop(&self, raised: bool) {
            self.log.borrow_mut().push(format!("desktop {}", if raised { "up" } else { "down" }));
        }
        fn cursor_screen(&self) -> Option<String> {
            Some(self.cursor.get().to_string())
        }
        fn screen_of(&self, hwnd: Hwnd) -> Option<String> {
            Some((hwnd / 10).to_string())
        }
        fn foreground(&self) -> Option<Hwnd> {
            self.focus.get()
        }
        fn focus_desktop(&self, screen: &str) {
            self.log.borrow_mut().push(format!("focus desktop {screen}"));
        }
    }

    #[test]
    fn show_desktop_then_show_desktop_again_puts_everything_back_in_reverse_order() {
        let mut d = Driver::new(Fake::new(&[10, 20, 30]));
        d.toggle_show_desktop();
        assert_eq!(d.ops.log(), ["min 10", "min 20", "min 30", "desktop up"]);
        assert!(d.showing());
        d.toggle_show_desktop();
        assert_eq!(d.ops.log()[4..], ["desktop down", "restore 30", "restore 20", "restore 10", "order [10, 20, 30]"]);
        assert!(!d.showing());
        assert!(d.ops.z_order().iter().all(|w| !w.minimized));
    }

    #[test]
    fn on_one_screen_only_the_windows_there_go_and_come_back() {
        let mut d = Driver::new(Fake::new(&[10, 20, 11, 21]));
        d.toggle_on_cursor_screen();
        assert_eq!(d.ops.log(), ["min 10", "min 11"], "screen 2 is left alone and the desktop is not raised over it");
        d.ops.cursor.set(2);
        d.toggle_on_cursor_screen();
        assert_eq!(d.ops.log()[2..], ["min 20", "min 21"]);
        d.ops.cursor.set(1);
        d.toggle_on_cursor_screen();
        assert_eq!(d.ops.log()[4..], ["restore 11", "restore 10", "order [10, 11]"]);
        d.ops.cursor.set(2);
        d.toggle_on_cursor_screen();
        assert_eq!(d.ops.log()[7..], ["restore 21", "restore 20", "order [20, 21]"]);
    }

    #[test]
    fn the_keyboard_leaves_a_window_only_when_it_is_put_away() {
        let mut d = Driver::new(Fake::new(&[10, 20]));
        d.ops.focus.set(Some(20));
        d.toggle_on_cursor_screen();
        assert_eq!(d.ops.log(), ["min 10"], "the focused window is on the other screen");
        d.ops.cursor.set(2);
        d.toggle_on_cursor_screen();
        assert_eq!(d.ops.log()[1..], ["min 20", "focus desktop 2"]);
    }

    #[test]
    fn with_the_setting_off_what_was_put_away_per_screen_comes_back() {
        let mut d = Driver::new(Fake::new(&[10, 20]));
        d.restore_screens();
        assert!(d.ops.log().is_empty());
        d.toggle_on_cursor_screen();
        d.restore_screens();
        assert_eq!(d.ops.log()[1..], ["restore 10", "order [10]"]);
    }

    #[test]
    fn a_desktop_shown_on_every_screen_is_undone_first() {
        let mut d = Driver::new(Fake::new(&[10, 20]));
        d.toggle_show_desktop();
        d.toggle_on_cursor_screen();
        assert_eq!(d.ops.log()[3..], ["desktop down", "restore 20", "restore 10", "order [10, 20]"]);
        d.toggle_on_cursor_screen();
        assert_eq!(d.ops.log()[7..], ["min 10"]);
    }

    #[test]
    fn minimize_all_leaves_the_desktop_alone_and_its_undo_restores() {
        let mut d = Driver::new(Fake::new(&[1, 2]));
        d.minimize_all();
        assert_eq!(d.ops.log(), ["min 1", "min 2"]);
        d.undo_minimize_all();
        assert_eq!(d.ops.log()[2..], ["restore 2", "restore 1", "order [1, 2]"]);
    }

    #[test]
    fn a_window_that_was_restored_by_hand_or_closed_in_between_is_not_touched_again() {
        let mut d = Driver::new(Fake::new(&[1, 2, 3]));
        d.minimize_all();
        d.ops.set(2, |w| w.minimized = false); // the user brought it back
        d.ops.z.borrow_mut().retain(|w| w.hwnd != 3); // the user closed it
        d.undo_minimize_all();
        assert_eq!(d.ops.log()[3..], ["restore 1", "order [1]"]);
    }

    #[test]
    fn windows_that_cannot_or_should_not_be_minimized_are_left_out() {
        let f = Fake::new(&[1, 2, 3, 4]);
        f.set(2, |w| w.minimizable = false);
        f.set(3, |w| w.ours = true);
        f.set(4, |w| w.shell = true);
        let mut d = Driver::new(f);
        d.minimize_all();
        assert_eq!(d.ops.log(), ["min 1"]);
    }

    #[test]
    fn the_real_system_can_be_asked_what_windows_there_are() {
        // read-only: nothing is minimized or restored here
        let z = SystemOps.z_order();
        assert!(!z.is_empty());
        let _ = SystemOps.now(&z.iter().map(|w| w.hwnd).take(3).collect::<Vec<_>>());
    }
}
