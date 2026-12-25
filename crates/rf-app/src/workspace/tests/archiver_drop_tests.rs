    use super::hold_archiver_drop;

    #[test]
    fn an_archivers_extracted_files_are_kept_after_it_deletes_them_and_other_files_are_left_alone() {
        let temp = std::env::temp_dir().join(format!("rf-archdrop-{}", std::process::id()));
        let seven = temp.join("7zE5A1B2C3D");
        std::fs::create_dir_all(seven.join("folder")).unwrap();
        std::fs::write(seven.join("doc.txt"), b"inside the archive").unwrap();
        std::fs::write(seven.join("folder").join("deep.txt"), b"deeper").unwrap();
        let (held, here) = hold_archiver_drop(vec![seven.join("doc.txt"), seven.join("folder")], &temp);
        assert!(held.iter().all(|p| p.starts_with(temp.join("rustyfiles-drops"))), "{held:?}");
        let here = here.expect("kept in a folder of its own");
        assert!(held.iter().all(|p| p.starts_with(&here)), "the folder to clean up holds them all");
        // the archiver deletes its folder when the drop returns: what the transfer will read is still there
        std::fs::remove_dir_all(&seven).unwrap();
        assert_eq!(std::fs::read(&held[0]).unwrap(), b"inside the archive");
        assert_eq!(std::fs::read(held[1].join("deep.txt")).unwrap(), b"deeper");
        // a user's own files (even under TEMP) go to the transfer as they are
        let own = temp.join("mine").join("notes.txt");
        std::fs::create_dir_all(own.parent().unwrap()).unwrap();
        std::fs::write(&own, b"x").unwrap();
        assert_eq!(hold_archiver_drop(vec![own.clone()], &temp), (vec![own.clone()], None));
        // and so does a drop that mixes the two
        assert_eq!(hold_archiver_drop(vec![own.clone(), temp.join("7zEother").join("a")], &temp).0.len(), 2);
        let _ = std::fs::remove_dir_all(&temp);
    }

    /// Issue 2705: virtual files staged for one drop are recognised for cleanup after the transfer. Mixed sources are not.
    #[test]
    fn one_staging_folder_is_recognised_and_mixed_sources_are_left_alone() {
        let temp = std::env::temp_dir().join(format!("rfstaged{}", std::process::id()));
        let here = temp.join("rustyfiles-drop").join("123-456-0");
        let sources = vec![here.join("a.txt"), here.join("folder").join("b.txt")];
        assert_eq!(super::staged_drop_dir(&sources, &temp), Some(here.clone()));
        assert_eq!(super::staged_drop_dir(&[here.join("a.txt"), temp.join("mine.txt")], &temp), None);
        assert_eq!(super::staged_drop_dir(&[here.clone()], &temp), None);
        assert_eq!(super::staged_drop_dir(&[temp.join("rustyfiles-drop").join("..").join("mine.txt")], &temp), None);
    }

    /// A drop kept more than a day ago goes at the next sweep (every start); today's stays.
    #[test]
    fn drops_older_than_a_day_are_swept() {
        let temp = std::env::temp_dir().join(format!("rf-archsweep-{}", std::process::id()));
        let (old, new) = (super::drops_dir(&temp).join("1"), super::drops_dir(&temp).join("2"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(old.join("big.bin"), b"x").unwrap();
        let two_days = std::time::SystemTime::now() - std::time::Duration::from_secs(48 * 3600);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // (a folder opens only with FILE_FLAG_BACKUP_SEMANTICS; FILE_WRITE_ATTRIBUTES is what setting its time needs)
            std::fs::OpenOptions::new().access_mode(0x100).custom_flags(0x0200_0000).open(&old).unwrap().set_modified(two_days).unwrap();
        }
        #[cfg(not(windows))]
        {
            let _ = two_days;
            return;
        }
        super::sweep_old_drops(&temp);
        assert!(!old.exists(), "the old drop is gone");
        assert!(new.exists(), "today's stays");
        let _ = std::fs::remove_dir_all(&temp);
    }
