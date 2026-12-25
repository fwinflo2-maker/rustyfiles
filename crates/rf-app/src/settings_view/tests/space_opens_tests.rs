    use super::SpaceOpens;
    use crate::settings::Settings;

    /// Guard 13 of the design (5.2) for Space opens: each choice writes the two switches as the file list reads them, reading
    /// them back gives the choice, and the old both-on state reads as QuickLook, which the file list asks first (`workspace.rs`).
    #[test]
    fn space_opens_reads_and_writes_its_two_switches() {
        for o in SpaceOpens::ALL {
            let mut s = Settings { space_quicklook: true, space_seer: true, ..Default::default() };
            o.write(&mut s);
            assert_eq!(SpaceOpens::of(&s), o);
            assert!(!(s.space_quicklook && s.space_seer));
        }
        assert_eq!(SpaceOpens::of(&Settings::default()), SpaceOpens::DirectLook);
        assert_eq!(SpaceOpens::of(&Settings { space_quicklook: true, space_seer: true, ..Default::default() }), SpaceOpens::QuickLook);
    }
