    // (explicit names: a glob would bring in the toolkit's `test` attribute)
    use super::{CtrlWheel, SHORTCUT_GROUPS, Settings, shortcut_group};

    /// Every command of the palette is in a group of the shortcut grid (a new one fails here until it is put in one).
    #[test]
    fn every_command_has_a_shortcut_group() {
        let loose: Vec<String> = crate::command_palette::shortcut_entries().into_iter().map(|e| e.2).filter(|a| shortcut_group(a).is_none()).collect();
        assert!(loose.is_empty(), "commands in no group of the shortcut grid: {loose:?}");
        assert!(crate::i18n_en::EN.iter().filter(|(k, _)| SHORTCUT_GROUPS.contains(k)).count() == SHORTCUT_GROUPS.len(), "a group name has no English");
    }

    /// Guard 13 of the design (5.2) for Ctrl+wheel: each of the four states of its two switches reads as the choice the file list
    /// acts on (scrolling wins, as in folder_view.rs), and each choice is a list entry.
    #[test]
    fn ctrl_wheel_reads_its_two_switches_as_the_file_list_does() {
        let of = |layouts: bool, scrolls: bool| CtrlWheel::of(&Settings { ctrl_wheel_layouts: layouts, ctrl_wheel_scrolls: scrolls, ..Settings::default() });
        assert_eq!(of(false, false), CtrlWheel::Zooms);
        assert_eq!(of(true, false), CtrlWheel::Layouts);
        assert_eq!(of(false, true), CtrlWheel::Scrolls);
        assert_eq!(of(true, true), CtrlWheel::Scrolls, "the old both-on state reads as the one that wins");
        assert_eq!(CtrlWheel::of(&Settings::default()), CtrlWheel::Zooms, "nothing changes for anyone by default");
        // (the card writes the choice so that it reads back as itself: one switch on at most)
        let src = include_str!("../../settings_view.rs");
        let card = &src[src.find("fn ctrl_wheel_card(").unwrap()..];
        let card = &card[..card.find("\n}\n").unwrap()];
        assert!(card.contains("s.ctrl_wheel_layouts = v == CtrlWheel::Layouts;") && card.contains("s.ctrl_wheel_scrolls = v == CtrlWheel::Scrolls;"));
    }
