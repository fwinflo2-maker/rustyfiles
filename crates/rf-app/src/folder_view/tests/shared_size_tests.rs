    use super::shared_sizes_after;

    #[test]
    fn the_default_size_that_changed_becomes_the_shared_layouts_and_the_other_stays() {
        // (issue 878, with the same layout in all folders) the row default goes from 1 to 4: the shared grid size, chosen in a tab, stays
        assert_eq!(shared_sizes_after((1, 3), (1, 2), (4, 2)), (4, 3));
        assert_eq!(shared_sizes_after((2, 3), (1, 2), (1, 0)), (2, 0));
        assert_eq!(shared_sizes_after((2, 3), (1, 2), (4, 0)), (4, 0));
        assert_eq!(shared_sizes_after((2, 3), (1, 2), (1, 2)), (2, 3));
    }
