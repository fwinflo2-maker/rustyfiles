use super::{Packaged, command_key, hides, item_title, plain_title, with_packaged, without_hidden_commands};
use crate::fluent_menu::{Item, MenuIcon, Pending};
use crate::settings::{MenuPrefs, ProgramCommands};
use std::rc::Rc;

fn titles(p: &Pending) -> Vec<String> {
    match p {
        Pending::Ready(v) => v.iter().map(|it| item_title(it).unwrap_or_else(|| "-".into())).collect(),
        _ => vec!["(not ready)".into()],
    }
}

#[test]
fn a_command_hidden_under_its_damaged_name_stays_hidden() {
    // issue 5498: the menu listed "�� EmEditor... ��" and Settings saved that; the row now reads "EmEditor..."
    let saved = command_key("\u{FFFD}\u{FFFD} EmEditor... \u{FFFD}\u{FFFD}", &[]).0;
    let prefs = MenuPrefs { hidden_commands: vec![saved.clone()], ..Default::default() };
    let rows = vec![Item::action("EmEditor...", MenuIcon::None, |_, _| {}), Item::action("Hashes", MenuIcon::None, |_, _| {})];
    assert_eq!(titles(&Pending::Ready(Rc::new(without_hidden_commands(rows, &prefs, &[])))), ["Hashes"]);
    // Settings tells it is the same command, so a click on it shows it again
    assert!(hides(&saved, "emeditor"));
    assert!(!hides(&saved, "hashes"));
    // damage inside a name is part of it, as before
    assert!(!hides("em\u{FFFD}editor", "emeditor"));
}

#[test]
fn the_menu_lists_the_programs_commands_settings_asks_for() {
    let new = || vec![Packaged { id: 0, title: "Bandizip".into(), mnemonic: None, icon: None, enabled: true, sub: Vec::new(), family: String::new() }];
    let classic = || Pending::Ready(Rc::new(vec![Item::action("&Hashes", MenuIcon::None, |_, _| {}), Item::action("Extract here...", MenuIcon::None, |_, _| {})]));
    let mut prefs = MenuPrefs::default();
    assert_eq!(titles(&with_packaged(new(), classic(), &prefs, &[])), ["Bandizip", "-", "&Hashes", "Extract here..."]);
    prefs.program_commands = ProgramCommands::NewMenu;
    assert_eq!(titles(&with_packaged(new(), classic(), &prefs, &[])), ["Bandizip"]);
    prefs.program_commands = ProgramCommands::Classic;
    assert_eq!(titles(&with_packaged(new(), classic(), &prefs, &[])), ["&Hashes", "Extract here..."]);
    // hidden one by one, whatever their access keys and ellipsis
    prefs.program_commands = ProgramCommands::Both;
    prefs.hidden_commands = vec![plain_title("Hashes"), plain_title("bandizip")];
    assert_eq!(titles(&with_packaged(new(), classic(), &prefs, &[])), ["Extract here..."]);
    assert_eq!(plain_title("E&xtract here…"), "extract here");
    // the sidebar's menu leaves them out too, and no separator is left hanging where one was
    let rows = vec![Item::action("&Hashes", MenuIcon::None, |_, _| {}), Item::Separator, Item::action("Extract here...", MenuIcon::None, |_, _| {})];
    assert_eq!(titles(&Pending::Ready(Rc::new(without_hidden_commands(rows, &prefs, &[])))), ["Extract here..."]);
}

#[test]
fn a_command_is_the_same_whatever_file_it_names() {
    use super::{command_key, variable_names};
    use std::path::{Path, PathBuf};
    let song = variable_names(&[PathBuf::from(r"E:\Music\03. Dragon Valley.flac")], Path::new(r"E:\Music"));
    let other = variable_names(&[PathBuf::from(r"C:\x\notes.txt")], Path::new(r"C:\x"));
    assert_eq!(command_key("Comprimir a \"03. Dragon Valley.zip\"", &song), command_key("Comprimir a \"notes.zip\"", &other));
    assert_eq!(command_key("Comprimir a \"03. Dragon Valley.zip\"", &song).1, "Comprimir a \"….zip\"");
    // .zip and .7z stay two commands
    assert_ne!(command_key("Comprimir a \"notes.zip\"", &other).0, command_key("Comprimir a \"notes.7z\"", &other).0);
    // a name the program cut short
    let long = variable_names(&[PathBuf::from(r"E:\strata-engine-0.1.58-windows-x86_64.tar.gz")], Path::new(r"E:\"));
    assert_eq!(command_key("Extraer en strata-engine-0.1.58-win...\\", &long).1, "Extraer en …\\");
    // a command without the item's name is left as it is
    assert_eq!(command_key("&Hashes", &song), ("hashes".to_string(), "Hashes".to_string()));
}
