    use super::insert_step;

    #[test]
    fn insert_marks_the_item_under_the_cursor_and_steps_on() {
        assert_eq!(insert_step(Some(2), 5), Some((Some(2), 3)));
        assert_eq!(insert_step(Some(4), 5), Some((Some(4), 4)), "the last item keeps the cursor");
        assert_eq!(insert_step(None, 5), Some((None, 0)), "nothing under the keyboard yet: it comes onto the first item, unmarked");
        // a cursor left past the end by a shorter listing is taken as the last item
        assert_eq!(insert_step(Some(9), 3), Some((Some(2), 2)));
        assert_eq!(insert_step(Some(0), 1), Some((Some(0), 0)));
        assert_eq!(insert_step(None, 0), None, "an empty list has nothing to mark");
    }
