    use super::{HoverSelect, hover_select_action};

    #[test]
    fn hovering_an_already_selected_item_preserves_selection() {
        assert_eq!(hover_select_action(true, false, false, false), HoverSelect::None);
        assert_eq!(hover_select_action(true, false, true, false), HoverSelect::None);
    }

    #[test]
    fn hovering_an_unselected_item_selects_or_extends_according_to_modifiers() {
        assert_eq!(hover_select_action(false, false, false, false), HoverSelect::SelectOnly);
        assert_eq!(hover_select_action(false, false, true, false), HoverSelect::Add);
        assert_eq!(hover_select_action(false, false, false, true), HoverSelect::Range);
        // Shift+hover over an already-selected item still adjusts the range from the anchor.
        assert_eq!(hover_select_action(true, false, false, true), HoverSelect::Range);
    }

    #[test]
    fn busy_states_suppress_hover_selection() {
        assert_eq!(hover_select_action(false, true, false, false), HoverSelect::None);
        assert_eq!(hover_select_action(false, true, true, false), HoverSelect::None);
        assert_eq!(hover_select_action(false, true, false, true), HoverSelect::None);
    }
