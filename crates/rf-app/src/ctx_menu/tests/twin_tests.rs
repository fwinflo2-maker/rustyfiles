use super::twins;

fn t(names: &[&str]) -> Vec<Option<String>> {
    names.iter().map(|n| (!n.is_empty()).then(|| n.to_string())).collect()
}

#[test]
fn a_command_in_both_menus_is_listed_once() {
    let new = t(&["NanaZip", "Edit with Notepad++"]);
    let classic = t(&["&NanaZip", "", "Git Sync...", "TortoiseGit"]);
    // by default the new menu's entry stays, as in Windows' own first menu
    assert_eq!(twins(&new, &classic, false), (vec![true, true], vec![false, true, true, true]));
    // the setting keeps the classic one
    assert_eq!(twins(&new, &classic, true), (vec![false, true], vec![true, true, true, true]));
    // names that only look alike are two commands
    assert_eq!(twins(&t(&["Open"]), &t(&["Open with Code"]), false), (vec![true], vec![true]));
    // an ellipsis and the case are not a difference; separators never count as twins
    assert_eq!(twins(&t(&["Share…", ""]), &t(&["share...", ""]), false), (vec![true, true], vec![false, true]));
    // issue 902: an East Asian menu writes the access key after the title
    assert_eq!(twins(&t(&["Bandizip"]), &t(&["Bandizip(&B)"]), false), (vec![true], vec![false]));
    assert_eq!(twins(&t(&["Bandizip"]), &t(&["Bandizip (&B)"]), false), (vec![true], vec![false]));
    // (a real word in brackets is no access key)
    assert_eq!(twins(&t(&["Open"]), &t(&["Open (new)"]), false), (vec![true], vec![true]));
}

/// Issue 902 again (Bandizip 7.47): the new menu groups its commands under one "Bandizip" submenu while the classic menu lists the
/// same commands one by one; they were both shown. The submenu stays and its commands leave the classic part, or with the setting
/// the classic rows stay and the submenu goes (only when every one of its commands is there).
#[test]
fn a_submenu_whose_commands_the_classic_menu_lists_is_shown_once() {
    use super::group_twins;
    let classic = t(&["Extract Here(&E)", "Extract to \"a\\\"(&X)", "Open with Bandizip(&O)", "", "TortoiseGit"]);
    let children = vec![Vec::new(), t(&["Extract Here", "Extract to \"a\\\"", "Open with Bandizip"])];
    let (mut keep_new, mut keep_classic) = (vec![true, true], vec![true; 5]);
    group_twins(&children, &classic, false, &mut keep_new, &mut keep_classic);
    assert_eq!((keep_new, keep_classic), (vec![true, true], vec![false, false, false, true, true]));
    let (mut keep_new, mut keep_classic) = (vec![true, true], vec![true; 5]);
    group_twins(&children, &classic, true, &mut keep_new, &mut keep_classic);
    assert_eq!((keep_new, keep_classic), (vec![true, false], vec![true; 5]));
    // a submenu with a command the classic menu lacks stays with the setting too; only its twins leave the classic part
    let children = vec![t(&["Extract Here", "Compress"])];
    let (mut keep_new, mut keep_classic) = (vec![true], vec![true; 5]);
    group_twins(&children, &classic, true, &mut keep_new, &mut keep_classic);
    assert_eq!((keep_new, keep_classic), (vec![true], vec![false, true, true, true, true]));
}
