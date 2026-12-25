    use super::{MoveSelection, insert_step, move_selection};

    #[test]
    fn a_plain_move_takes_the_marks_off_only_with_the_setting() {
        assert_eq!(move_selection(false, false, false), MoveSelection::Follow, "upstream keys: the selection follows the cursor");
        assert_eq!(move_selection(false, false, true), MoveSelection::Follow, "the setting alone changes nothing without the keys");
        assert_eq!(move_selection(false, true, false), MoveSelection::Keep, "Total Commander: the marks stay");
        assert_eq!(move_selection(false, true, true), MoveSelection::Clear, "Total Commander with the setting: the marks go");
    }

    #[test]
    fn ctrl_moves_the_cursor_and_keeps_the_marks() {
        for (tc, unmark) in [(false, false), (true, false), (true, true), (false, true)] {
            assert_eq!(move_selection(true, tc, unmark), MoveSelection::Keep);
        }
        // Insert's own step is no move of this kind: it marks and steps, the other marks stay
        assert_eq!(insert_step(Some(1), 4), Some((Some(1), 2)));
    }
