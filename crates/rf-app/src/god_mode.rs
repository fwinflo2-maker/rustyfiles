//! The God Mode entry of the sidebar: Windows' "All Tasks" folder, every setting and tool of Windows in one list. Off by default
//! (Settings > Appearance > Sidebar).

/// Windows' "All Tasks" folder (the one called God Mode).
pub const GOD_MODE: &str = "::{ED7BA470-8E54-465E-825C-99712043E01C}";

/// The warning that goes with God Mode, under its switch in Settings and as the tooltip of its sidebar entry.
pub fn god_mode_note() -> &'static str {
    crate::t!("Buradaki ayarlara dikkat edin. Kendi düşen ağlamaz.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn god_mode_is_the_all_tasks_folder() {
        assert_eq!(GOD_MODE, "::{ED7BA470-8E54-465E-825C-99712043E01C}");
        assert!(!god_mode_note().is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn explorer_is_left_to_show_it() {
        // a namespace without a list a file manager can show: the sidebar entry hands it to Explorer
        assert!(rf_win::shellfolder::is_applet(GOD_MODE));
    }
}
