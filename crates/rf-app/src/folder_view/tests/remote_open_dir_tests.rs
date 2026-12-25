    use super::remote_open_dir;
    use std::path::Path;

    #[test]
    fn two_folders_of_a_server_keep_their_opened_files_apart() {
        let a = remote_open_dir(Path::new("sftp://me@h/srv/a/notes.txt"));
        assert_eq!(a, remote_open_dir(Path::new("sftp://me@h/srv/a/other.txt")), "one folder, one place");
        assert_ne!(a, remote_open_dir(Path::new("sftp://me@h/srv/b/notes.txt")), "another folder");
        assert_ne!(a, remote_open_dir(Path::new("sftp://me@other/srv/a/notes.txt")), "another server");
        assert_ne!(remote_open_dir(Path::new("sftp://me@h/x.txt")), remote_open_dir(Path::new("sftp://me@g/x.txt")), "two servers' roots");
        assert!(a.starts_with(std::env::temp_dir().join("rustyfiles-ftp")));
        let ftp = remote_open_dir(Path::new("ftp://user:secret@h/a/notes.txt"));
        assert!(!ftp.to_string_lossy().contains("secret"), "a password in the address is not written out");
    }
