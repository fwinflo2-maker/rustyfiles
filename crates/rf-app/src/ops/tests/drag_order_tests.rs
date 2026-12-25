use super::from_grabbed;

#[test]
fn a_drag_starts_with_the_grabbed_item_and_wraps_around() {
    // (the orders File Explorer's own data object gave for the same selections)
    assert_eq!(from_grabbed(vec![1, 2, 3, 4, 5, 6, 7, 8], Some(&4)), vec![4, 5, 6, 7, 8, 1, 2, 3]);
    assert_eq!(from_grabbed(vec![1, 2, 3], Some(&1)), vec![1, 2, 3]);
    assert_eq!(from_grabbed(vec![1, 2, 3], Some(&3)), vec![3, 1, 2]);
    assert_eq!(from_grabbed(vec![2, 5, 7], Some(&5)), vec![5, 7, 2]);
    // not among them, or not known: the order stays
    assert_eq!(from_grabbed(vec![2, 5, 7], Some(&9)), vec![2, 5, 7]);
    assert_eq!(from_grabbed(vec![2, 5, 7], None), vec![2, 5, 7]);
}
