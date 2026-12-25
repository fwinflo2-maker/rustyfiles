#[test]
fn the_search_stays_only_when_the_foreground_came_back_to_it() {
    assert!(super::stays_open(42, 42));
    assert!(!super::stays_open(42, 7), "another window took it");
    assert!(!super::stays_open(42, 0), "nobody has it after the wait");
    assert!(!super::stays_open(0, 0));
}

use super::still_installed;

#[test]
fn an_app_that_is_gone_is_not_offered_again() {
    let app = |id: &str| rf_win::apps::App { id: id.into(), name: String::new() };
    let list = vec![app(r"{6D809377-6AF0-444B-8957-A3773F02200E}\Image-Line\FL Studio 2026\FL64.exe")];
    assert!(!still_installed(r"{6D809377-6AF0-444B-8957-A3773F02200E}\Image-Line\FL Studio 2025\FL64.exe", &list));
    assert!(still_installed(r"{6d809377-6af0-444b-8957-a3773f02200e}\Image-Line\FL Studio 2026\FL64.exe", &list), "letters' case does not matter");
    assert!(still_installed("anything", &[]), "no list yet: nothing is taken away");
}
