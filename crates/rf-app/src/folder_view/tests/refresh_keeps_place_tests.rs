    // (no `use super::*`: it brings gpui's own `test` attribute in and `#[test]` then recurses)
    use super::{refresh_keeps_place, reread_is_hard};
    use rf_core::Location;
    use std::path::PathBuf;

    /// Issue 3908: F5 in a plain folder keeps the selection, the cursor and the scroll place. The other
    /// pages, a listing under way and a place showing an error keep the hard load.
    #[test]
    fn only_a_plain_folder_keeps_its_place_on_refresh() {
        let folder = Location::Path(PathBuf::from(r"C:\Users\x\Documents"));
        assert!(refresh_keeps_place(&folder, false, false));
        assert!(!refresh_keeps_place(&folder, true, false));
        assert!(!refresh_keeps_place(&folder, false, true));
        assert!(!refresh_keeps_place(&Location::Home, false, false));
        assert!(!refresh_keeps_place(&Location::RecycleBin, false, false));
    }

    /// Issue 3412: a server's folder is read again softly after an upload, so the selection stays, unless it shows an error, which
    /// only the hard load takes away. Folders on this PC are read again as before.
    #[test]
    fn only_a_servers_error_makes_the_reread_after_a_transfer_a_hard_one() {
        for server in ["ftp://h:2121/in", r"sftp://me@h\srv"] {
            let server = Location::Path(PathBuf::from(server));
            assert!(!reread_is_hard(&server, false));
            assert!(reread_is_hard(&server, true));
        }
        assert!(!reread_is_hard(&Location::Path(PathBuf::from(r"\\nas\share")), true));
        assert!(!reread_is_hard(&Location::Home, true));
    }
