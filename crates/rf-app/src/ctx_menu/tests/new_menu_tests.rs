/// The New menu's kinds of file go by their names, ours among the shell's (issue 369).
#[test]
fn the_new_menu_lists_kinds_of_file_by_name() {
    use super::new_menu_order;
    // as the shell gives them: by extension
    let shell = ["Bit eşlem resmi", "CorelDRAW 2026 Graphic", "Google Docs", "Sıkıştırılmış Klasör", "akıllı not"];
    let order = new_menu_order(&shell, "Metin belgesi");
    let names: Vec<&str> = order.iter().map(|o| o.map_or("Metin belgesi", |i| shell[i])).collect();
    assert_eq!(names, ["akıllı not", "Bit eşlem resmi", "CorelDRAW 2026 Graphic", "Google Docs", "Metin belgesi", "Sıkıştırılmış Klasör"]);
    assert_eq!(new_menu_order(&[], "Text document"), [None], "no templates: ours alone");
}
