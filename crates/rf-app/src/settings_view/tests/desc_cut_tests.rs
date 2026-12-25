    use super::desc_cut;

    /// The visible part of a cut description, in characters.
    fn shown(text: &str) -> Option<usize> {
        desc_cut(text).map(|bytes| {
            assert!(text.is_char_boundary(bytes), "cut inside a character");
            text[..bytes].chars().count()
        })
    }

    #[test]
    fn a_long_description_is_cut_at_a_sentence_and_a_short_one_is_kept() {
        // up to 160 characters: the whole text
        assert_eq!(shown(&"x".repeat(160)), None);
        // longer, but what would be hidden is under 40 characters: the whole text too
        assert_eq!(shown(&"x".repeat(199)), None);
        // a sentence ends at the 130th character: the cut is right after its full stop
        let sentence = format!("{}. {}", "a".repeat(129), "b".repeat(169));
        assert_eq!(sentence.chars().count(), 300);
        assert_eq!(shown(&sentence), Some(130));
        // no sentence end between 120 and 160: at the last space in that range (before it)
        let words = "abcd ".repeat(60);
        assert_eq!(shown(&words), Some(159));
        // Turkish letters are more than one byte: the cut stays on a character boundary, in the range
        let turkish = "ğüşıöç ".repeat(45);
        let n = shown(&turkish).expect("315 characters are cut");
        assert!((120..=160).contains(&n), "{n}");
    }

    #[test]
    fn a_cut_after_a_full_stop_gets_no_ellipsis_and_one_inside_a_sentence_does() {
        assert_eq!(super::desc_short("One sentence. Two", 13), "One sentence.");
        assert_eq!(super::desc_short("one two three", 7), "one two…");
    }
