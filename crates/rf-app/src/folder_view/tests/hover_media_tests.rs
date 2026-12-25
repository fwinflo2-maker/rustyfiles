    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    /// Issue 3413: details read for a file are not shown for another file written under its name.
    #[test]
    fn details_of_a_replaced_file_are_not_kept() {
        let mut map = super::HoverMediaMap::new();
        let path = PathBuf::from(r"C:\x\icon.png");
        map.insert(path.clone(), ((1000, 300), Arc::new(vec![("Boyutlar", "16 x 16".to_string())])));
        assert_eq!(super::hover_media_kept(&map, &path, (1000, 300)).unwrap()[0].1, "16 x 16");
        assert!(super::hover_media_kept(&map, &path, (2000, 300)).is_none(), "written again: another date");
        assert!(super::hover_media_kept(&map, &path, (1000, 9000)).is_none(), "the same date and another size");
        assert!(super::hover_media_kept(&map, Path::new(r"C:\x\other.png"), (1000, 300)).is_none());
    }

    /// Issue 5490: a program's hover card has its file version, and a file that only has a program's name has no such line.
    #[cfg(windows)]
    #[test]
    fn a_program_shows_its_file_version() {
        let rows = super::read_hover_media(Path::new(r"C:\Windows\System32\cmd.exe"));
        assert_eq!(rows.len(), 1, "{rows:?}");
        assert_eq!(rows[0].0, "Dosya sürümü");
        assert_eq!(rows[0].1.split('.').filter(|n| n.parse::<u16>().is_ok()).count(), 4, "{rows:?}");

        let fake = std::env::temp_dir().join(format!("rf-hover-version-{}.exe", std::process::id()));
        std::fs::write(&fake, b"not a program").unwrap();
        let rows = super::read_hover_media(&fake);
        let _ = std::fs::remove_file(&fake);
        assert!(rows.is_empty(), "{rows:?}");
    }
