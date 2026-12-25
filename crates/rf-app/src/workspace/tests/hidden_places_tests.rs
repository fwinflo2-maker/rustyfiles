    use super::visible_places;
    use crate::places::Pinned;
    use rf_ui::IconName as L;

    #[test]
    fn a_place_hidden_on_its_own_leaves_the_others() {
        let place = |p: &str| Pinned { title: p.into(), path: p.into(), icon: L::Cloud, shell_icon: None };
        let all = vec![place(r"C:\Users\u\OneDrive"), place(r"C:\Users\u\Proton Drive"), place(r"\wsl.localhost\Ubuntu")];
        let shown = visible_places(all.clone(), &[r"c:\users\u\onedrive".into()]);
        let paths: Vec<_> = shown.iter().map(|p| p.path.to_string_lossy().into_owned()).collect();
        assert_eq!(paths, [r"C:\Users\u\Proton Drive", r"\wsl.localhost\Ubuntu"], "the case of a path does not matter");
        assert_eq!(visible_places(all, &[]).len(), 3);
    }
