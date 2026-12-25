use super::{ShellItem, is_shells_send_to};

fn item(label: &str, verb: &str, children: Vec<ShellItem>) -> ShellItem {
    ShellItem { id: 0, label: label.into(), hint: None, mnemonic: None, verb: verb.into(), icon: None, enabled: true, checked: false, separator: false, children, deferred: None }
}

#[test]
fn the_shells_send_to_is_told_by_its_entries_whatever_its_language() {
    let ours = vec!["Mail recipient".to_string(), "Desktop (create shortcut)".to_string(), "Documents".to_string()];
    let kids = |names: &[&str]| names.iter().map(|n| item(n, "", vec![])).collect::<Vec<_>>();
    let send_to = item("Wy&ślij do", "", kids(&["&Mail recipient", "Desktop (create shortcut)", "Documents", "USB (E:)"]));
    assert!(is_shells_send_to(&send_to, &ours));
    let other = item("Bandizip", "", kids(&["Extract here", "Documents"]));
    assert!(!is_shells_send_to(&other, &ours), "one name in common is not enough");
    assert!(!is_shells_send_to(&send_to, &[]), "no menu of our own: the shell's stays");
    let verb = item("Something", "openas", kids(&["Mail recipient", "Documents"]));
    assert!(!is_shells_send_to(&verb, &ours));
}
