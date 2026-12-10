//! A server's items, FTP or SFTP alike: what the app does to them asks here, and the address says which one does it (issue 1379).
//! ADB (`adb://`) is read-only in this first version, so every operation here refuses it with `Unsupported` (issue 1677).

use std::path::{Path, PathBuf};

use crate::{adb, ftp, sftp};

fn is_sftp(url: &str) -> bool {
    sftp::is_sftp(Path::new(url))
}

fn is_adb(url: &str) -> bool {
    adb::is_adb_str(url)
}

fn read_only_adb() -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        crate::tr::tr("Copying and changing files over ADB come in a later version."),
    )
}

/// Deletes `url`: a file, or a folder with all it holds.
pub fn delete(url: &str, is_dir: bool) -> std::io::Result<()> {
    if is_adb(url) { return Err(read_only_adb()); }
    if is_sftp(url) { sftp::delete(url, is_dir) } else { ftp::delete(url, is_dir) }
}

/// Renames `url` to `new_name` in the same folder.
pub fn rename(url: &str, new_name: &str) -> std::io::Result<()> {
    if is_adb(url) { return Err(read_only_adb()); }
    if is_sftp(url) { sftp::rename(url, new_name) } else { ftp::rename(url, new_name) }
}

/// Makes the folder `name` inside `dir_url`.
pub fn make_dir(dir_url: &str, name: &str) -> std::io::Result<()> {
    if is_adb(dir_url) { return Err(read_only_adb()); }
    if is_sftp(dir_url) { sftp::make_dir(dir_url, name) } else { ftp::make_dir(dir_url, name) }
}

/// Makes an empty file `name` in `dir_url`. On SFTP only if the name is free (`AlreadyExists` otherwise); on FTP, which has no such
/// create, an empty file is uploaded over whatever is there, as before.
pub fn new_file(dir_url: &str, name: &str) -> std::io::Result<()> {
    if is_adb(dir_url) {
        return Err(read_only_adb());
    }
    if is_sftp(dir_url) {
        return sftp::new_file(dir_url, name);
    }
    let tmp = std::env::temp_dir().join(format!("rustyfiles-new-{}", std::process::id()));
    std::fs::create_dir_all(&tmp)?;
    let file = tmp.join(name);
    std::fs::write(&file, b"")?;
    let r = ftp::upload(&file, dir_url);
    let _ = std::fs::remove_file(&file);
    r
}

/// Downloads the file `url` to `dest`.
pub fn download(url: &str, dest: &Path) -> std::io::Result<()> {
    if is_adb(url) { return Err(read_only_adb()); }
    if is_sftp(url) { sftp::download(url, dest) } else { ftp::download(url, dest) }
}

/// Downloads `url` into `dest_dir` under its own name: a file, or a folder with all it holds. Returns what was made.
pub fn download_into(url: &str, is_dir: bool, dest_dir: &Path) -> std::io::Result<PathBuf> {
    if is_adb(url) { return Err(read_only_adb()); }
    if is_sftp(url) { sftp::download_into(url, is_dir, dest_dir) } else { ftp::download_into(url, is_dir, dest_dir) }
}

/// [`download_into`], saying which server paths inside the item did not come down. Only SFTP knows: on FTP the list is empty.
pub fn download_checked(url: &str, is_dir: bool, dest_dir: &Path) -> std::io::Result<sftp::Fetched> {
    if is_adb(url) {
        return Err(read_only_adb());
    }
    if is_sftp(url) {
        sftp::download_checked(url, is_dir, dest_dir)
    } else {
        ftp::download_into(url, is_dir, dest_dir).map(|path| sftp::Fetched { path, left_out: Vec::new() })
    }
}

/// Uploads a local file into the remote folder `dir_url`.
pub fn upload(local: &Path, dir_url: &str) -> std::io::Result<()> {
    if is_adb(dir_url) { return Err(read_only_adb()); }
    if is_sftp(dir_url) { sftp::upload(local, dir_url) } else { ftp::upload(local, dir_url) }
}

/// Uploads a local file or folder, with all it holds, into the remote folder `dir_url`.
pub fn upload_tree(local: &Path, dir_url: &str) -> std::io::Result<()> {
    if is_adb(dir_url) { return Err(read_only_adb()); }
    if is_sftp(dir_url) { sftp::upload_tree(local, dir_url) } else { ftp::upload_tree(local, dir_url) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_remote_op_refuses_adb_as_unsupported() {
        let tmp = std::env::temp_dir().join(format!("rf-remote-adb-{}", std::process::id()));
        let file = tmp.join("a.txt");
        let url_file = "adb://SER123/sdcard/a.txt";
        let url_dir = "adb://SER123/sdcard";

        let cases: Vec<(&str, std::io::Result<()>)> = vec![
            ("delete(file)", delete(url_file, false)),
            ("delete(dir)", delete(url_dir, true)),
            ("rename", rename(url_file, "b.txt")),
            ("make_dir", make_dir(url_dir, "new")),
            ("new_file", new_file(url_dir, "new.txt")),
            ("download", download(url_file, &file)),
            ("download_into", download_into(url_file, false, &tmp).map(|_| ())),
            ("download_checked", download_checked(url_file, false, &tmp).map(|_| ())),
            ("upload", upload(&file, url_dir)),
            ("upload_tree", upload_tree(&file, url_dir)),
            ("delete(uppercase ADB://)", delete("ADB://SER123/sdcard/a.txt", false)),
        ];

        for (name, res) in cases {
            let err = res.expect_err(&format!("{name} must refuse adb://"));
            assert_eq!(err.kind(), std::io::ErrorKind::Unsupported, "{name}: expected Unsupported, got {err:?}");
        }
        assert!(!tmp.exists(), "refused ADB operations must not create local temp paths");
    }
}
