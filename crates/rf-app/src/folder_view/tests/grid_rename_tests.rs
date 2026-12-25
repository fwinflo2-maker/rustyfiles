    use super::{archive_destination, grid_rename_max_rows_for, grid_rename_rows_at, strip_rename_newlines};

    #[test]
    fn grid_rename_grows_to_at_least_three_lines_or_tile_setting() {
        // a view too low for more (or not laid out yet) still gives the box its old rows
        assert_eq!(grid_rename_max_rows_for(0, 0., 17.), 3);
        assert_eq!(grid_rename_max_rows_for(1, 40., 17.), 3);
        assert_eq!(grid_rename_max_rows_for(2, 40., 17.), 4);
    }

    #[test]
    fn grid_rename_box_grows_to_the_room_under_the_name() {
        // issue 4857: a long name stopped at three lines and had to be scrolled inside the box; the box now takes as many lines
        // as the room under the name holds, less one for its border and padding
        assert_eq!(grid_rename_max_rows_for(0, 600., 17.), 34);
        assert_eq!(grid_rename_max_rows_for(2, 340., 20.), 16);
        assert_eq!(grid_rename_max_rows_for(0, 600., 0.), 3, "no line height: the old rows");
        assert_eq!(grid_rename_max_rows_for(0, -30., 17.), 3, "no room: the old rows");
    }

    #[test]
    fn grid_rename_box_stops_at_the_bottom_of_the_list() {
        // the box grows down from the tile's name: only the room under the name to the list's bottom edge counts, or the end of a
        // long name was cut off below the list (a list from y 100 to 700, lines of 17 px)
        assert_eq!(grid_rename_rows_at(0, 120., 700., 17.), 33, "a tile at the top has the whole list");
        assert_eq!(grid_rename_rows_at(0, 400., 700., 17.), 16, "a tile in the middle has the half below it");
        assert_eq!(grid_rename_rows_at(0, 640., 700., 17.), 3, "a tile at the bottom keeps the old three rows and scrolls");
        assert_eq!(grid_rename_rows_at(1, 720., 700., 17.), 3, "a name under the edge: the old rows");
    }

    #[test]
    fn strip_rename_newlines_removes_cr_and_lf() {
        assert_eq!(strip_rename_newlines("hello\nworld"), "helloworld");
        assert_eq!(strip_rename_newlines("a\r\nb\nc\r"), "abc");
        assert_eq!(strip_rename_newlines("plain.txt"), "plain.txt");
    }

    #[test]
    fn archives_follow_the_setting_and_folders_stay_here() {
        use crate::settings::ArchiveOpen as A;
        for choice in [A::Here, A::NewTab, A::NewWindow, A::OtherPane] {
            assert_eq!(archive_destination(choice, false), choice);
            assert_eq!(archive_destination(choice, true), A::Here);
        }
    }
