use super::delete_asks;
use crate::settings::DeletePref;

#[test]
fn a_delete_asks_per_the_settings_and_always_with_total_commanders_question() {
    let no = || false;
    assert!(delete_asks(true, false, false, DeletePref::Never, no), "Total Commander's question");
    assert!(delete_asks(false, true, false, DeletePref::Never, no), "a device name goes for good: asked");
    assert!(!delete_asks(false, false, false, DeletePref::PermanentOnly, no), "to the Recycle Bin, asked only for good");
    assert!(delete_asks(false, false, false, DeletePref::PermanentOnly, || true), "... or when the bin's own question is on");
    assert!(delete_asks(false, false, true, DeletePref::PermanentOnly, no));
    assert!(delete_asks(false, false, false, DeletePref::Always, no));
    assert!(!delete_asks(false, false, true, DeletePref::Never, || true));
}
