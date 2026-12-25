    use super::sidebar_row_height;

    #[test]
    fn all_four_densities_keep_their_spacing_in_each_look() {
        for base in [32., 36.] {
            assert_eq!(sidebar_row_height(base, false, false, false), base);
            assert_eq!(sidebar_row_height(base, false, true, false), base - 4.);
            assert_eq!(sidebar_row_height(base, true, false, false), base - 8.);
            assert_eq!(sidebar_row_height(base, false, false, true), base - 12.);
            assert_eq!(sidebar_row_height(base, true, true, true), base - 12.);
        }
    }
