    use super::{DirSize, hover_wants_size, tip_size_text};
    use rf_core::format;

    fn done(bytes: u64, allocated: u64) -> DirSize {
        DirSize::Done(rf_win::foldersize::FolderSize { bytes, allocated: Some(allocated), ..Default::default() })
    }

    #[test]
    fn hover_card_without_hover_sizes_shows_finished_sizes_only() {
        assert_eq!(tip_size_text(None, false, false), None);
        assert_eq!(tip_size_text(Some(DirSize::Partial(0)), false, false), None);
        assert_eq!(tip_size_text(Some(DirSize::Partial(5000)), false, false), None);
        assert_eq!(tip_size_text(Some(DirSize::Unknown), false, false), None);
        assert_eq!(tip_size_text(Some(done(1000, 4096)), false, false), Some(format::size(1000)));
        assert_eq!(tip_size_text(Some(done(1000, 4096)), true, false), Some(format::size(4096)));
    }

    #[test]
    fn hover_card_with_hover_sizes_always_has_a_size_line() {
        let calculating = Some(crate::i18n::t("Boyut hesaplanıyor…").to_string());
        // the card just opened, the walk just started, or Everything did not know it: "Calculating size…"
        assert_eq!(tip_size_text(None, false, true), calculating);
        assert_eq!(tip_size_text(Some(DirSize::Partial(0)), false, true), calculating);
        assert_eq!(tip_size_text(Some(DirSize::Unknown), false, true), calculating);
        // the running total, as the Size column shows it
        assert_eq!(tip_size_text(Some(DirSize::Partial(5000)), false, true), Some(format!("{}…", format::size(5000))));
        assert_eq!(tip_size_text(Some(done(1000, 4096)), false, true), Some(format::size(1000)));
        assert_eq!(tip_size_text(Some(done(1000, 4096)), true, true), Some(format::size(4096)));
    }

    #[test]
    fn hover_measures_folders_the_link_would() {
        assert!(hover_wants_size(None));
        assert!(hover_wants_size(Some(DirSize::Unknown)));
        assert!(!hover_wants_size(Some(DirSize::Partial(0))));
        assert!(!hover_wants_size(Some(DirSize::Partial(5000))));
        assert!(!hover_wants_size(Some(done(1000, 4096))));
    }

    #[test]
    fn hover_measuring_is_off_until_asked_for() {
        assert!(!crate::settings::Settings::default().folder_size_on_hover);
    }

    #[test]
    fn folder_tooltip_uses_completed_sizes_only() {
        assert_eq!(DirSize::Partial(1024).measured_text(false), None);
        let known = DirSize::Done(rf_win::foldersize::FolderSize { bytes: 1000, allocated: Some(4096), ..Default::default() });
        assert_eq!(known.measured_text(false), Some(format::size(1000)));
        assert_eq!(known.measured_text(true), Some(format::size(4096)));
    }
