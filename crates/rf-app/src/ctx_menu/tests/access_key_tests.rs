use super::own_access_keys;
use crate::fluent_menu::{Item, MenuIcon};

#[test]
fn our_rows_get_explorers_letters_and_windows_ones_stay() {
    let mut items = vec![
        Item::action(crate::t!("Aç"), MenuIcon::None, |_, _| {}),
        Item::sub(crate::t!("Yeni"), MenuIcon::None, vec![]),
        Item::action(format!("{}: Silme", crate::t!("Geri al")), MenuIcon::None, |_, _| {}),
        Item::action(crate::t!("Özellikler"), MenuIcon::None, |_, _| {}).mnemonic(Some('x')),
        Item::action("Edit with Notepad++", MenuIcon::None, |_, _| {}),
    ];
    own_access_keys(&mut items);
    let keys: Vec<Option<char>> = items.iter().map(|i| i.mnemonic_char()).collect();
    assert_eq!(keys, [Some('o'), Some('w'), Some('u'), Some('x'), None]);
}
