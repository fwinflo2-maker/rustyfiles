//! Show Desktop and Minimize All, carried out. The decisions (which windows, what to remember, in which order to restore) are
//! `rf_core::desktop::cover::showdesktop`; this file asks the system what windows there are, minimizes and restores them, and raises
//! or lowers the cover windows. The system is behind the [`WindowOps`] trait, so that the whole sequence is tested over a fake.
//!
//! NOT BOUND TO A KEY in this increment: nothing calls [`Driver`] yet but the tests. The real [`SystemOps`] is compiled and never run
//! against the user's windows.

use rf_core::desktop::cover::Hwnd;
use rf_core::desktop::cover::showdesktop::{Action, Now, State, Win};

/// What the driver needs of the system.
pub trait WindowOps {
    /// The top-level windows from the top of the z-order to the bottom.
    fn z_order(&self) -> Vec<Win>;
    /// What is true of these windows now.
    fn now(&self, windows: &[Hwnd]) -> Vec<Now>;
    /// Waits for the asynchronous window requests to settle before the next desktop toggle.
    fn wait_for(&self, windows: &[Hwnd], minimized: bool);
    /// Minimizes without activating anything.
    fn minimize(&self, hwnd: Hwnd);
    /// Brings a minimized window back, without activating it.
    fn restore(&self, hwnd: Hwnd);
    /// Puts windows that were brought back in this order, the first on top and active (issue 461: restored one by one and each
    /// in its own time, they came back in a random order).
    fn order(&self, top_to_bottom: &[Hwnd]);
    /// The cover windows go above the windows that stayed (`true`) or back to their place (`false`).
    fn raise_desktop(&self, raised: bool);
}

/// Show Desktop / Minimize All over some [`WindowOps`].
pub struct Driver<O: WindowOps> {
    pub ops: O,
    state: State,
    /// The remembered batch was minimized by Explorer's Minimize All, so its undo is the restore. A batch we minimized
    /// ourselves is restored by us: Explorer's undo would undo someone else's minimize instead.
    explorer_batch: bool,
}

impl<O: WindowOps> Driver<O> {
    pub fn new(ops: O) -> Driver<O> {
        Driver { ops, state: State::default(), explorer_batch: false }
    }

    /// Something we minimized has not been brought back.
    pub fn showing(&self) -> bool {
        self.state.showing()
    }

    fn run(&self, action: Action) {
        match action {
            Action::Minimize { windows, raise_desktop } => {
                for &h in &windows {
                    self.ops.minimize(h);
                }
                self.ops.wait_for(&windows, true);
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
                self.ops.wait_for(&windows, false);
                // (restored from the bottom up: the order they had is that list read backwards)
                let top_to_bottom: Vec<Hwnd> = windows.iter().rev().copied().collect();
                if !top_to_bottom.is_empty() {
                    self.ops.order(&top_to_bottom);
                }
            }
            Action::Nothing => {}
        }
    }

    /// Win+D and the dock's Show desktop strip over our own cover.
    pub fn toggle_show_desktop(&mut self) {
        let z = self.ops.z_order();
        let now = self.ops.now(self.state.remembered());
        let action = self.state.toggle_show_desktop(&z, &now);
        self.explorer_batch = false;
        self.run(action);
    }

    /// The same toggle decided from the screen, for Explorer's desktop: the caller carries the action out with Explorer's
    /// Minimize All / Undo Minimize All, which are not toggles, so a stale flag inside Explorer cannot invert the click.
    /// The state here remembers the batch, so the restore happens only when nothing changed since our minimize.
    pub fn decide_toggle_show_desktop(&mut self) -> Action {
        let had_batch = !self.state.remembered().is_empty();
        let z = self.ops.z_order();
        let now = self.ops.now(self.state.remembered());
        let action = self.state.toggle_show_desktop_minimizable_only(&z, &now);
        if matches!(&action, Action::Minimize { windows, .. } if !windows.is_empty()) && !had_batch {
            self.explorer_batch = true;
        }
        action
    }

    /// Whether the remembered batch is Explorer's to undo. Peeked, not taken: the minimize click must leave it standing
    /// for the restore click, which clears it with [`Driver::clear_explorer_batch`] once the undo is asked for.
    pub fn explorer_batch(&self) -> bool {
        self.explorer_batch
    }

    /// The batch is no longer Explorer's to undo: it was restored, or we carried the action out ourselves.
    pub fn clear_explorer_batch(&mut self) {
        self.explorer_batch = false;
    }

    /// Carries an action out ourselves, when Explorer did not answer.
    pub fn apply(&mut self, action: Action) {
        self.run(action);
    }

    /// Win+M.
    pub fn minimize_all(&mut self) {
        self.explorer_batch = false;
        let z = self.ops.z_order();
        let action = self.state.minimize_all(&z);
        self.run(action);
    }

    /// Shift+Win+M.
    pub fn undo_minimize_all(&mut self) {
        self.explorer_batch = false;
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

/// Explorer's own Minimize All: every program with a minimize box goes, and it is not a toggle, so it can never bring
/// windows back instead. Over Explorer's desktop the toggle is decided from the screen (see
/// [`Driver::decide_toggle_show_desktop`]) and carried out with this and its undo, instead of Explorer's ToggleDesktop,
/// whose remembered state goes stale. Only with Explorer as the shell; call from a thread of its own (COM).
pub fn explorer_minimize_all() -> windows::core::Result<()> {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx};
    use windows::Win32::UI::Shell::{IShellDispatch, Shell};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let shell: IShellDispatch = CoCreateInstance(&Shell, None, CLSCTX_INPROC_SERVER)?;
        shell.MinimizeAll()
    }
}

/// The undo of Explorer's Minimize All, for the toggle's restore click. Only ever called when our own last click did the
/// minimizing and nothing changed since, so it cannot undo a minimize of someone else's.
pub fn explorer_undo_minimize_all() -> windows::core::Result<()> {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx};
    use windows::Win32::UI::Shell::{IShellDispatch, Shell};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let shell: IShellDispatch = CoCreateInstance(&Shell, None, CLSCTX_INPROC_SERVER)?;
        shell.UndoMinimizeALL()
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

    fn wait_for(&self, windows: &[Hwnd], minimized: bool) {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindow};
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(750);
        loop {
            let settled = windows.iter().all(|&h| {
                let w = HWND(h as *mut _);
                !unsafe { IsWindow(Some(w)) }.as_bool() || unsafe { IsIconic(w) }.as_bool() == minimized
            });
            if settled || std::time::Instant::now() >= deadline {
                if !settled {
                    log::warn!("show desktop: some windows did not settle after the state change");
                }
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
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
        order_now(top_to_bottom);
    }

    fn raise_desktop(&self, raised: bool) {
        super::cover::set_raised(raised);
        super::cover::reinsert_all();
    }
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
        settles: RefCell<Vec<(Vec<Hwnd>, bool)>>,
    }

    impl Fake {
        fn new(handles: &[Hwnd]) -> Fake {
            let z = handles.iter().map(|&h| Win { hwnd: h, visible: true, cloaked: false, tool_window: false, minimizable: true, minimized: false, ours: false, shell: false, speck: false }).collect();
            Fake { z: RefCell::new(z), log: RefCell::new(Vec::new()), settles: RefCell::new(Vec::new()) }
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
        fn wait_for(&self, windows: &[Hwnd], minimized: bool) {
            self.settles.borrow_mut().push((windows.to_vec(), minimized));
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
    }

    #[test]
    fn asynchronous_window_changes_settle_before_the_next_toggle() {
        let mut d = Driver::new(Fake::new(&[10, 20]));
        d.toggle_show_desktop();
        d.toggle_show_desktop();
        assert_eq!(*d.ops.settles.borrow(), [(vec![10, 20], true), (vec![20, 10], false)]);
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
    fn a_new_window_up_means_minimize_not_restore() {
        let mut d = Driver::new(Fake::new(&[10, 20]));
        d.toggle_show_desktop();
        assert_eq!(d.ops.log(), ["min 10", "min 20", "desktop up"]);
        // a new window appeared while the desktop was showing: the click puts it away, it does not restore the others
        d.ops.z.borrow_mut().insert(0, Win { hwnd: 30, visible: true, cloaked: false, tool_window: false, minimizable: true, minimized: false, ours: false, shell: false, speck: false });
        d.toggle_show_desktop();
        assert_eq!(d.ops.log()[3..], ["min 30", "desktop up"]);
        assert!(d.ops.z_order().iter().all(|w| w.minimized));
        // nothing up now and the batch unchanged: the next click brings them all back
        d.toggle_show_desktop();
        assert!(d.ops.z_order().iter().all(|w| !w.minimized));
        assert!(!d.showing());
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
    fn an_explorer_batch_stays_explorers_until_the_restore_click() {
        let mut d = Driver::new(Fake::new(&[10, 20]));
        // the minimize click over Explorer's desktop: decided here, carried out by Explorer, so the flag stands
        let action = d.decide_toggle_show_desktop();
        assert!(matches!(action, Action::Minimize { ref windows, .. } if windows == &[10, 20]));
        assert!(d.explorer_batch(), "peeking on the minimize click must not clear the flag");
        d.ops.set(10, |w| w.minimized = true);
        d.ops.set(20, |w| w.minimized = true);
        // the restore click still sees whose batch it is, and clears it once the undo is asked for
        let action = d.decide_toggle_show_desktop();
        assert!(matches!(action, Action::Restore { ref windows, .. } if windows == &[20, 10]));
        assert!(d.explorer_batch());
        d.clear_explorer_batch();
        assert!(!d.explorer_batch());
    }

    #[test]
    fn the_real_system_can_be_asked_what_windows_there_are() {
        // read-only: nothing is minimized or restored here
        let z = SystemOps.z_order();
        assert!(!z.is_empty());
        let _ = SystemOps.now(&z.iter().map(|w| w.hwnd).take(3).collect::<Vec<_>>());
    }
}
