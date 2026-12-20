#![cfg(target_os = "linux")]
use rf_linux::{clipboard, fileops::{self, Transfer}, recycle, shell};
use std::{fs, path::PathBuf, process::Command, os::unix::fs::PermissionsExt};

#[test]
fn desktop_flow() {
    if let Some(dir) = std::env::var_os("RF_TEST_PRIVATE_CHILD") {
        let dir = PathBuf::from(dir);
        assert!(dir.join("mock").is_file());
        let src = dir.join("foto á & teste.txt");
        let dst = dir.join("destino");
        fs::create_dir(&dst).unwrap();
        fs::write(&src, b"test").unwrap();
        shell::open(&src).unwrap();
        assert_eq!(fs::read(dir.join("opened")).unwrap(), src.as_os_str().as_encoded_bytes());
        for kind in [Transfer::Copy, Transfer::Move] {
            clipboard::set_files(0, std::slice::from_ref(&src), kind).unwrap();
            let (paths, action) = clipboard::get_files(0).unwrap().unwrap();
            assert_eq!(action, kind);
            assert_eq!(paths, vec![src.clone()]);
            assert!(fileops::transfer(action, &paths, &dst).unwrap());
            let arrival = dst.join(src.file_name().unwrap());
            assert_eq!(fs::read(&arrival).unwrap(), b"test");
            assert_eq!(src.exists(), kind == Transfer::Copy);
            if kind == Transfer::Copy {
                fileops::delete(&[arrival], true).unwrap();
            } else {
                fileops::rename(&arrival, "novo").unwrap();
                fileops::delete(&[dst.join("novo")], false).unwrap();
                let items = recycle::list().unwrap();
                assert_eq!(items.len(), 1);
                recycle::restore(&items).unwrap();
                assert_eq!(fs::read(dst.join("novo")).unwrap(), b"test");
                fileops::delete(&[dst.join("novo")], false).unwrap();
                recycle::cut(&recycle::list().unwrap()).unwrap();
                let (paths, action) = clipboard::get_files(0).unwrap().unwrap();
                assert_eq!(action, Transfer::Move);
                recycle::drop_into(0, &dir, &paths).unwrap();
                assert_eq!(fs::read(dir.join("novo")).unwrap(), b"test");
                assert!(recycle::list().unwrap().is_empty());
            }
        }
        return;
    }
    for wayland in [true, false] {
        let tmp = Command::new("mktemp").arg("-d").output().unwrap();
        assert!(tmp.status.success());
        let root = PathBuf::from(String::from_utf8(tmp.stdout).unwrap().trim());
        let mock = root.join("mock");
        fs::write(&mock, r#"#!/bin/sh
set -eu
case "${0##*/}" in
gio) test "$1" = open; printf %s "$2" > "$RF_TEST_PRIVATE_CHILD/opened";;
wl-copy) cat > "$RF_TEST_PRIVATE_CHILD/selection";;
wl-paste) cat "$RF_TEST_PRIVATE_CHILD/selection";;
xclip) case "$*" in *-out) cat "$RF_TEST_PRIVATE_CHILD/selection";; *) cat > "$RF_TEST_PRIVATE_CHILD/selection";; esac;;
esac
"#).unwrap();
        fs::set_permissions(&mock,fs::Permissions::from_mode(0o700)).unwrap();
        for name in ["gio","wl-copy","wl-paste","xclip"] { std::os::unix::fs::symlink(&mock,root.join(name)).unwrap(); }
        let mut cmd = Command::new(std::env::current_exe().unwrap());
        cmd.args(["--exact","desktop_flow"]).env_clear().env("RF_TEST_PRIVATE_CHILD",&root)
           .env("HOME",&root).env("XDG_DATA_HOME",&root).env("PATH",format!("{}:/usr/bin:/bin",root.display()))
           .env(if wayland {"WAYLAND_DISPLAY"} else {"DISPLAY"},"mock");
        let status = cmd.status().unwrap();
        fs::remove_dir_all(root).unwrap();
        assert!(status.success());
    }
}
