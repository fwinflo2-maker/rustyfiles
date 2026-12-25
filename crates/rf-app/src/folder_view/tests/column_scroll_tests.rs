    // (no `use super::*`: it brings gpui's own `test` attribute in and `#[test]` then recurses)
    use super::restrict_column_scroll;
    use gpui::{Styled, div, uniform_list};

    /// Issue 4914: a column list inside the horizontal Columns strip must stay on its vertical
    /// axis so sideways wheel / touchpad scrolling moves only the strip.
    #[test]
    fn column_lists_restrict_scrolling_to_their_vertical_axis() {
        let mut list = restrict_column_scroll(uniform_list("col-test", 10, |range, _, _| {
            range.map(|_| div()).collect::<Vec<_>>()
        }));
        assert_eq!(list.style().restrict_scroll_to_axis, Some(true));
    }
