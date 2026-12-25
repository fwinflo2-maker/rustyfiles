    use super::selected_picture_row;
    use rf_core::{Entry, EntryKind};

    #[test]
    fn directlook_steps_from_the_displayed_row_even_in_reverse_order() {
        let entries = ["a.jpg", "b.jpg", "c.jpg", "d.jpg", "e.jpg"]
            .map(|name| Entry::new(name, EntryKind::File, 1, 1, 1, 0));
        let visible = [4, 3, 2, 1, 0];
        let row = selected_picture_row(&visible, &[0, 3].into_iter().collect(), &entries).unwrap();
        assert_eq!(visible[row], 3);
        assert_eq!((visible[row - 1], visible[row + 1]), (4, 2));
    }

    #[test]
    fn a_selection_without_a_cursor_previews_the_first_visible_picture() {
        let entries = ["first.jpg", "note.txt", "last.JPG", "hidden.jpg"].map(|name| {
            Entry::new(name, EntryKind::File, 1, 1, 1, 0)
        });
        let selected = [0, 1, 2, 3].into_iter().collect();
        assert_eq!(selected_picture_row(&[1, 2, 0], &selected, &entries), Some(1));
        assert_eq!(selected_picture_row(&[0, 2], &selected, &entries), Some(0));
        assert_eq!(selected_picture_row(&[1], &selected, &entries), None);
        assert_eq!(selected_picture_row(&[0, 2], &[0, 3].into_iter().collect(), &entries), Some(0));
        assert_eq!(selected_picture_row(&[0, 2], &Default::default(), &entries), None);
    }
