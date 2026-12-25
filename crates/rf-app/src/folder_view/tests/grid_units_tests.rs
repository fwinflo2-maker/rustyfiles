    use super::{GridUnit, Row, grid_units};

    fn rows(groups: &[(&str, usize)]) -> Vec<Row> {
        let mut out = Vec::new();
        let mut vi = 0;
        for (label, n) in groups {
            out.push(Row::Header((*label).to_string().into(), *n));
            for _ in 0..*n {
                out.push(Row::Item(vi));
                vi += 1;
            }
        }
        out
    }

    #[test]
    fn a_group_heading_selects_only_its_visible_files() {
        let mut r = rows(&[("Today", 2)]);
        r.push(Row::Header("Folded".to_string().into(), 5));
        r.extend([Row::Header("Yesterday".to_string().into(), 2), Row::Item(2), Row::Item(3)]);
        r.extend([Row::Header("Earlier".to_string().into(), 1), Row::Item(4)]);
        assert_eq!(super::group_span(&r, "Today"), Some((0, 1)));
        assert_eq!(super::group_span(&r, "Folded"), None);
        assert_eq!(super::group_span(&r, "Yesterday"), Some((2, 3)));
        assert_eq!(super::group_span(&r, "Earlier"), Some((4, 4)));
        assert_eq!(super::group_span(&r, "Missing"), None);
    }

    #[test]
    fn each_group_starts_a_row_and_a_row_spans_its_slices() {
        // 5 items then 2, three tiles a row, two slices a row
        let (units, first) = grid_units(&rows(&[("Today", 5), ("Earlier", 2)]), 3, 2);
        let tiles = |start, len, part| GridUnit::Tiles { start, len, part };
        assert_eq!(
            units,
            vec![
                GridUnit::Header("Today".into(), 5),
                tiles(0, 3, 0),
                tiles(0, 3, 1),
                tiles(3, 2, 0),
                tiles(3, 2, 1),
                GridUnit::Header("Earlier".into(), 2),
                tiles(5, 2, 0),
                tiles(5, 2, 1),
            ]
        );
        assert_eq!(first, [1, 1, 1, 3, 3, 6, 6], "each item's row starts at its first slice");
    }

    #[test]
    fn a_folded_group_keeps_its_header_alone() {
        let mut r = rows(&[("A", 2)]);
        r.push(Row::Header("Folded".to_string().into(), 4));
        let (units, first) = grid_units(&r, 4, 3);
        assert_eq!(units.len(), 1 + 3 + 1);
        assert_eq!(units[4], GridUnit::Header("Folded".into(), 4));
        assert_eq!(first, [1, 1]);
    }
