/// Issue 1145: two halves of one row only while both names are short enough.
#[test]
fn rotate_left_and_right_share_a_row_only_when_their_names_are_short() {
    assert!(super::pair_fits("Sola döndür", "Sağa döndür"), "Turkish fits");
    assert!(super::pair_fits("向左旋转", "向右旋转"), "Chinese fits");
    assert!(!super::pair_fits("Obróć w lewo", "Obróć w prawo"), "Polish goes on two rows");
    assert!(!super::pair_fits("Rotate left", "Rotate right"), "a 12-character name too");
    assert!(!super::pair_fits("左に回転させる操作です", "右"), "wide characters count double");
}
