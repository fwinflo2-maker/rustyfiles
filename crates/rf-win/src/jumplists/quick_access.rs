//! Explorer Home shares a file with frequent folders. Only DestList pin slots
//! belong in the preview (discussion #2411). Never load a shell link or resolve its target.
use std::path::{Path, PathBuf};
use super::destlist::DestList;

pub const LIMIT: usize = 2048;

fn extract(list: DestList) -> Option<Vec<PathBuf>> {
    let pins = list.pinned();
    if !matches!(list.version, 3 | 4 | 6) || list.declared_entries as usize != list.entries.len()
        || pins.len() != list.declared_pinned as usize || pins.len() > LIMIT
        || pins.windows(2).any(|w| w[0].pin == w[1].pin)
        || pins.iter().any(|e| e.path.is_empty() || e.path.contains(['\0', '\u{fffd}']) || e.path.len() > 32767)
    {
        return None;
    }
    Some(pins.into_iter().map(|e| PathBuf::from(&e.path)).collect())
}

#[cfg(windows)]
pub fn read() -> Option<Vec<PathBuf>> {
    let file = super::appid::recent_root()?.join("AutomaticDestinations").join("f01b4d95cf55d32a.automaticDestinations-ms");
    local(&file, false)?;
    let bytes = super::read_shared(&file)?;
    extract(super::read_destlist(&bytes)?.0)
}

fn drive(path: &Path) -> Option<u8> {
    let s = path.to_str()?;
    let [letter, b':', b'\\' | b'/', ..] = *s.as_bytes() else { return None };
    if s.len() > 32767 || s[3..].split(['/', '\\']).count() > 128 { return None }
    let reserved = |part: &str| {
        let name = part.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
        matches!(name.as_str(), "CON" | "NUL" | "PRN" | "AUX" | "CONIN$" | "CONOUT$")
            || ["COM", "LPT"].iter().any(|prefix| name.strip_prefix(*prefix).is_some_and(|n|
                n.chars().count() == 1 && "0123456789¹²³".contains(n)))
    };
    if !letter.is_ascii_alphabetic() || s[3..].split(['/', '\\']).any(|part|
        reserved(part) || part.ends_with(['.', ' ']) || part.contains([':', '?', '*', '<', '>', '"', '|']) || part.chars().any(char::is_control))
    {
        return None;
    }
    Some(letter)
}

#[cfg(windows)]
fn local(path: &Path, folder: bool) -> Option<()> {
    use std::os::windows::fs::MetadataExt;
    use windows::{core::PCWSTR, Win32::Storage::FileSystem::GetDriveTypeW};
    let root = [drive(path)? as u16, 58, 92, 0];
    if unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) } != 3 { return None }
    let mut prefix = PathBuf::new();
    for part in path.components() {
        prefix.push(part);
        if matches!(part, std::path::Component::Prefix(_)) { continue }
        let meta = std::fs::symlink_metadata(&prefix).ok()?;
        // Reject junctions, placeholders, offline files and recall-on-access
        // at every step, before looking at anything beneath them.
        if meta.file_attributes() & (0x400 | 0x1000 | 0x40000 | 0x400000) != 0
            || meta.is_dir() != (prefix != path || folder) { return None }
    }
    Some(())
}

#[cfg(windows)]
pub fn identity(path: &Path) -> Option<(u32, u64)> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows::Win32::{Foundation::HANDLE, Storage::FileSystem::*};
    local(path, true)?;
    let f = std::fs::OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES.0)
        .custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).0).open(path).ok()?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    unsafe { GetFileInformationByHandle(HANDLE(f.as_raw_handle()), &mut info) }.ok()?;
    let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
    (index != 0 && info.dwFileAttributes & 0x410 == 0x10).then_some((info.dwVolumeSerialNumber, index))
}

#[cfg(test)]
mod tests {
    use super::{drive, extract};
    use super::super::destlist::{DestEntry, build, parse};
    use std::path::{Path, PathBuf};

    #[test]
    fn recent_is_excluded_and_partial_or_unknown_lists_fail_closed() {
        let entry = |number, pin, path: &str| DestEntry { number, pin, path: path.into(), last_used: 0, uses: 1 };
        let entries = [entry(1, Some(1), r"C:\A"), entry(2, None, r"C:\recent"), entry(3, Some(0), r"C:\Ü")];
        let bytes = build(3, &entries);
        assert_eq!(extract(parse(&bytes).unwrap()).unwrap(), [PathBuf::from(r"C:\Ü"), PathBuf::from(r"C:\A")]);
        assert!(extract(parse(&bytes[..bytes.len()-10]).unwrap()).is_none());
        assert!(extract(parse(&build(9, &entries)).unwrap()).is_none());
    }

    #[cfg(windows)]
    #[test]
    fn extraction_ignores_shortcut_arguments_and_does_not_change_the_file() {
        use super::super::{fixture, read_destlist};
        let row = DestEntry { number: 1, pin: Some(0), path: r"C:\Work".into(), last_used: 0, uses: 0 };
        let link = fixture::L { target: Some(r"C:\Other".into()), args: Some("ignored".into()), ..Default::default() };
        let bytes = fixture::automatic_file(6, &[(row, Some(link))]);
        let before = bytes.clone();
        assert_eq!(extract(read_destlist(&bytes).unwrap().0).unwrap(), [PathBuf::from(r"C:\Work")]);
        assert_eq!(bytes, before);
    }

    #[test]
    fn rejects_remote_device_relative_and_stream_paths_before_io() {
        for bad in [r"\\server\dir", r"\\?\C:\dir", "ftp://a", "C:dir", r"C:\..\A", r"C:\A:stream", r"C:\nul.txt", r"C:\Lpt2"] {
            assert!(drive(Path::new(bad)).is_none());
        }
        assert_eq!(drive(Path::new(r"C:\A\")), Some(b'C'));
    }
}
