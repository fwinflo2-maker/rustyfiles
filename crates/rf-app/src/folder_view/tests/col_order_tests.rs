    use super::{ColKey, ColPlace, col_moved, col_order, col_places};

    #[test]
    fn the_saved_order_comes_first_and_the_rest_keep_their_places() {
        assert_eq!(col_order(&[]), ColKey::DEFAULT.to_vec());
        let saved: Vec<String> = ["size", "type", "nonsense", "size"].iter().map(|s| s.to_string()).collect();
        let o = col_order(&saved);
        assert_eq!(&o[..2], &[ColKey::Size, ColKey::Kind]);
        assert_eq!(o.len(), ColKey::DEFAULT.len(), "every column once");
        assert_eq!(o[2], ColKey::Tags, "then the default order");
    }

    #[test]
    fn a_saved_layout_without_age_puts_it_before_the_modified_date() {
        let saved = ["type".to_string(), "modified".to_string(), "size".to_string()];
        let order = col_order(&saved);
        assert_eq!(&order[..4], &[ColKey::Kind, ColKey::ModifiedAge, ColKey::Modified, ColKey::Size]);
    }

    #[test]
    fn the_duration_column_has_its_name_and_takes_part_in_order_and_drag() {
        assert!(ColKey::DEFAULT.contains(&ColKey::Duration));
        assert_eq!(ColKey::Duration.name(), "duration");
        assert_eq!(ColKey::of_name("duration"), Some(ColKey::Duration));
        let saved = vec!["duration".to_string(), "size".to_string()];
        let o = col_order(&saved);
        assert_eq!(&o[..2], &[ColKey::Duration, ColKey::Size]);
        assert_eq!(o.len(), ColKey::DEFAULT.len(), "every column once");
        let moved = col_moved(&ColKey::DEFAULT, ColKey::Duration, ColKey::Modified);
        assert_eq!(moved.iter().position(|k| *k == ColKey::Duration), ColKey::DEFAULT.iter().position(|k| *k == ColKey::Modified));
        assert_eq!(moved.len(), ColKey::DEFAULT.len());
    }

    #[test]
    fn a_dropped_header_takes_the_place_of_the_one_it_was_dropped_on() {
        let o = [ColKey::Modified, ColKey::Created, ColKey::Kind, ColKey::Size];
        // Name, Size, Type, Date modified (the Discord wish)
        assert_eq!(col_moved(&o, ColKey::Size, ColKey::Modified), vec![ColKey::Size, ColKey::Modified, ColKey::Created, ColKey::Kind]);
        assert_eq!(col_moved(&o, ColKey::Modified, ColKey::Size), vec![ColKey::Created, ColKey::Kind, ColKey::Size, ColKey::Modified]);
        assert_eq!(col_moved(&o, ColKey::Kind, ColKey::Kind), o.to_vec(), "on itself: nothing");
    }

    /// Issue 3781: an added column (File extension) could only stand after the built-in ones.
    #[test]
    fn an_added_column_can_stand_among_the_built_in_ones() {
        let props = ["System.FileExtension", "System.Author"];
        let fixed = |o: &[ColPlace]| o.iter().filter_map(|p| if let ColPlace::Fixed(k) = p { Some(*k) } else { None }).collect::<Vec<_>>();
        let names = |o: &[ColPlace]| -> Vec<String> {
            o.iter().map(|p| match *p { ColPlace::Fixed(k) => k.name().to_string(), ColPlace::Prop(i) => props[i].to_string() }).collect()
        };
        let at = |o: &[ColPlace], p: ColPlace| o.iter().position(|x| *x == p).unwrap();
        // a layout saved before: the added columns at the end, in their own order
        let old = col_places(&["size".to_string(), "type".to_string()], &props);
        assert_eq!(fixed(&old), col_order(&["size".to_string(), "type".to_string()]));
        assert_eq!(&old[old.len() - 2..], &[ColPlace::Prop(0), ColPlace::Prop(1)]);
        // dropped on Size, saved and read again
        let moved = col_moved(&col_places(&[], &props), ColPlace::Prop(0), ColPlace::Fixed(ColKey::Size));
        assert_eq!(at(&moved, ColPlace::Prop(0)) + 1, at(&moved, ColPlace::Fixed(ColKey::Size)));
        assert_eq!(col_places(&names(&moved), &props), moved);
        // side by side in front of a built-in one, and a built-in one dropped behind the added ones
        let both = col_moved(&moved, ColPlace::Prop(1), ColPlace::Prop(0));
        assert_eq!(col_places(&names(&both), &props), both);
        let behind = col_moved(&col_places(&[], &props), ColPlace::Fixed(ColKey::Modified), ColPlace::Prop(1));
        assert_eq!(behind.last(), Some(&ColPlace::Fixed(ColKey::Modified)));
        assert_eq!(col_places(&names(&behind), &props), behind);
        // an added column taken away leaves the others as they were
        assert_eq!(col_places(&names(&both), &[]), fixed(&both).into_iter().map(ColPlace::Fixed).collect::<Vec<_>>());
    }

    #[test]
    fn a_column_the_edge_cuts_through_is_drawn_as_wide_as_what_shows_of_it() {
        // Date modified 150, Type 120, Size 100; the pane shows 200 px of them: Type is cut 50 px in, Size not reached
        assert_eq!(super::cut_at(&[150., 120., 100.], 200.), vec![150., 50., 100.]);
        // scrolled 60 px to the right: the edge is 260 px in
        assert_eq!(super::cut_at(&[150., 120., 100.], 260.), vec![150., 110., 100.]);
        // on a column's end, or past them all: nothing is cut
        assert_eq!(super::cut_at(&[150., 120., 100.], 270.), vec![150., 120., 100.]);
        assert_eq!(super::cut_at(&[150., 120., 100.], 500.), vec![150., 120., 100.]);
        assert_eq!(super::cut_at(&[], 100.), Vec::<f32>::new());
    }
