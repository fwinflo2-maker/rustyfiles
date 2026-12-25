    use super::drag_edge;

    #[test]
    fn a_drag_near_an_edge_of_the_list_scrolls_it_and_one_elsewhere_does_not() {
        assert_eq!(drag_edge(true, 100.0, 700.0, 110.0), -1);
        assert_eq!(drag_edge(true, 100.0, 700.0, 690.0), 1);
        assert_eq!(drag_edge(true, 100.0, 700.0, 400.0), 0);
        assert_eq!(drag_edge(false, 100.0, 700.0, 110.0), 0, "over the file list, not the sidebar");
    }
