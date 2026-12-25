    use super::{Settings, WT_ARGUMENTS_EXAMPLE, WtChoice, wt_arguments_answer};
    use rf_win::wt_profiles::Profile;

    #[test]
    fn custom_starts_from_what_is_chosen() {
        let profile = |name: &str, id: &str, unique_name| Profile { name: name.into(), id: id.into(), unique_name, icon: None };
        let list = [profile("Git Bash", "{aa}", true), profile("Same", "{bb}", false)];
        let text = |id: &str| WtChoice::Profile(id.into()).text(&list);
        assert_eq!(text(""), "-d {folder}");
        assert_eq!(text("{AA}"), r#"-p "Git Bash" -d {folder}"#);
        assert_eq!(text("{bb}"), "-p {bb} -d {folder}", "a name two profiles have does not name one");
        assert_eq!(text("{gone}"), "-p {gone} -d {folder}");
        assert_eq!(WtChoice::Custom("-M".into()).text(&list), "-M");
    }

    #[test]
    fn choosing_a_terminal_discards_the_arguments_and_the_profile() {
        let mut s = Settings::default();
        s.terminal_arguments = "-M".into();
        assert_eq!(WtChoice::of(&s), WtChoice::Custom("-M".into()));
        s.terminal_profile = "{aa}".into();
        s.choose_terminal("wt.exe".into());
        assert_eq!(WtChoice::of(&s), WtChoice::Profile(String::new()));
    }

    #[test]
    fn what_custom_saves() {
        assert_eq!(wt_arguments_answer("   "), Ok(String::new()));
        assert_eq!(wt_arguments_answer(" -d {folder} "), Ok("-d {folder}".to_string()));
        assert!(wt_arguments_answer(WT_ARGUMENTS_EXAMPLE).is_ok(), "the example can be saved as it is");
        assert!(wt_arguments_answer("tool --open {folder}").is_err());
    }
