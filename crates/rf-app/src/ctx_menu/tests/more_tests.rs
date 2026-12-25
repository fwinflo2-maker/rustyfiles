use super::{MORE_EXIT, MORE_KEYS, more_left_out};

fn more_is_empty(st: &crate::settings::Settings) -> bool {
    MORE_KEYS.iter().all(|k| more_left_out(st, k))
}

#[test]
fn the_more_button_goes_when_all_it_holds_is_unavailable() {
    let mut s = crate::settings::Settings::default();
    assert!(!super::more_all_disabled(&s, false, false, false), "Settings and the rest are always there");
    // everything but Undo, Redo and Select none elsewhere
    // (Properties stands on the bar by default; Exit is turned off; the others are put on the bar)
    for k in ["selectall", "invertsel", "settings"] {
        s.toolbar_extra.push(k.into());
    }
    s.toolbar_hidden.push(MORE_EXIT.into());
    assert!(super::more_all_disabled(&s, false, false, false), "nothing to undo or redo, nothing selected");
    assert!(!super::more_all_disabled(&s, true, false, false), "something to undo");
    assert!(!super::more_all_disabled(&s, false, false, true), "something to deselect");
}

#[test]
fn the_more_menu_is_empty_only_when_everything_is_elsewhere() {
    let mut s = crate::settings::Settings::default();
    assert!(!more_is_empty(&s));
    assert!(!more_left_out(&s, MORE_EXIT), "Exit is there unless turned off");
    s.toolbar_hidden.push(MORE_EXIT.into());
    assert!(more_left_out(&s, MORE_EXIT));
    for k in ["undo", "redo", "selectall", "selectnone", "invertsel", "selectsame", "settings"] {
        s.toolbar_extra.push(k.into());
    }
    s.toolbar_hidden.retain(|h| h != "props");
    assert!(more_is_empty(&s), "every command on the bar and Exit off");
    s.show_toolbar = false;
    assert!(!more_is_empty(&s), "with the bar hidden the menu has them all");
}

/// A command hidden from the More menu by name stays out of it whether or not it is on the bar (issue 406).
#[test]
fn a_command_hidden_from_more_is_left_out_even_off_the_bar() {
    let mut s = crate::settings::Settings::default();
    assert!(!more_left_out(&s, "selectnone"), "off the bar: in More, as before");
    s.toolbar_hidden.push(format!("{}selectnone", super::MORE_HIDE_PREFIX));
    assert!(more_left_out(&s, "selectnone"));
    assert!(!more_left_out(&s, "selectall"), "only the one named");
    s.show_toolbar = false;
    assert!(more_left_out(&s, "selectnone"), "with the bar hidden too");
}

#[test]
fn packaged_twins_inherit_classic_mnemonic_when_missing() {
    use super::{Item, MenuIcon, inherit_twin_mnemonics};
    let mut packaged = vec![
        Item::action("Edit with Notepad++", MenuIcon::None, |_, _| {}),
        Item::sub("NanaZip", MenuIcon::None, vec![]).mnemonic(Some('n')),
    ];
    let classic = vec![
        Item::action("Edit with Notepad++", MenuIcon::None, |_, _| {}).mnemonic(Some('e')),
        Item::sub("NanaZip", MenuIcon::None, vec![]).mnemonic(Some('z')),
    ];
    inherit_twin_mnemonics(&mut packaged, &classic);
    assert_eq!(packaged[0].mnemonic_char(), Some('e'));
    assert_eq!(packaged[1].mnemonic_char(), Some('n'), "existing mnemonic is kept");
}
