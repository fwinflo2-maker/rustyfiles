//! The apps pinned to Windows' own Start, in its order, for the first filling of the dock's Start panel (`startpins`). Read-only.
//!
//! Windows 11 keeps the pins in `start2.bin`, whose format is not documented. Its PowerShell command `Export-StartLayout` is: it
//! writes them as JSON (`{"pinnedList": [{"packagedAppId": ..}, {"desktopAppId": ..}, {"desktopAppLink": ..}]}`), so that command is
//! run, hidden, into a temporary file. On Windows 10 it writes XML instead, which is not read here: the caller then takes the
//! taskbar's pins, as it did before. Folders of Start are not in the export, so their apps do not come over as a folder.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::model::{IconSource, Launch, PinnedApp};

/// How long PowerShell may take (about a second on a warm PC, several right after sign-in).
const EXPORT_WAIT: Duration = Duration::from_secs(15);

/// One entry of the export.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    /// An AppUserModelID, of a packaged app or of a desktop program.
    Id(String),
    /// A Start menu shortcut, with environment variables in its path.
    Link(String),
}

/// The entries of an export. `None`: not the JSON of Windows 11. An entry of another kind (a web tile) costs only itself.
pub fn parse(text: &str) -> Option<Vec<Entry>> {
    let v: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    let list = v.get("pinnedList")?.as_array()?;
    Some(
        list.iter()
            .filter_map(|e| {
                let text = |key: &str| e.get(key).and_then(|x| x.as_str()).filter(|s| !s.trim().is_empty()).map(str::to_string);
                text("packagedAppId").or_else(|| text("desktopAppId")).map(Entry::Id).or_else(|| text("desktopAppLink").map(Entry::Link))
            })
            .collect(),
    )
}

/// The apps pinned to Windows' Start. `None`: they could not be read. Blocks for a second or more: a worker thread.
pub fn read() -> Option<Vec<PinnedApp>> {
    let entries = parse(&export()?)?;
    // (the shortcuts are read on the shell thread, like the taskbar's)
    crate::sta::call(Duration::from_secs(15), move || entries.into_iter().map(pinned).collect())
}

fn pinned(entry: Entry) -> PinnedApp {
    match entry {
        Entry::Id(id) => PinnedApp { name: String::new(), aumid: Some(id.to_lowercase()), exe: None, launch: Launch::Packaged(id.clone()), icon: IconSource::Packaged(id) },
        Entry::Link(link) => {
            let path = PathBuf::from(crate::localized::expand_env(&link));
            let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            // (a shortcut that cannot be read is still found by its name, which is the app's name in "All apps")
            super::pins::pinned_from_shortcut(&path, &name)
                .unwrap_or_else(|| PinnedApp { name, aumid: None, exe: None, launch: Launch::Link(path.clone()), icon: IconSource::File(path) })
        }
    }
}

fn export() -> Option<String> {
    let dir = std::env::temp_dir().join(format!("rustyfiles-start-{}", std::process::id()));
    std::fs::create_dir_all(&dir).ok()?;
    let file = dir.join("layout.json");
    let done = run_export(&file);
    let text = if done { std::fs::read_to_string(&file).ok() } else { None };
    let _ = std::fs::remove_dir_all(&dir);
    text
}

fn run_export(file: &Path) -> bool {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let powershell = Path::new(&crate::startup::system::windows_dir()).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    // (the path goes in a variable, so nothing in a user's folder name is read as a command)
    let child = Command::new(powershell)
        .args(["-NoProfile", "-NonInteractive", "-Command", "Export-StartLayout -Path $env:RUSTYFILES_START_EXPORT -ErrorAction Stop"])
        .env("RUSTYFILES_START_EXPORT", file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(e) => {
            log::warn!("start pins: PowerShell did not start: {e}");
            return false;
        }
    };
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    log::warn!("start pins: Windows' Start could not be exported ({status})");
                }
                return status.success();
            }
            Ok(None) if started.elapsed() < EXPORT_WAIT => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                log::warn!("start pins: exporting Windows' Start took too long");
                return false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_export_of_windows_11_is_read_in_its_order() {
        let text = "\u{feff}{\"pinnedList\":[{\"packagedAppId\":\"Microsoft.WindowsStore_8wekyb3d8bbwe!App\"},{\"desktopAppLink\":\"%APPDATA%\\\\X\\\\Discord.lnk\"},{\"secondaryTile\":{\"tileId\":\"1\"}},{\"desktopAppId\":\"Chrome\"}]}";
        assert_eq!(
            parse(text),
            Some(vec![Entry::Id("Microsoft.WindowsStore_8wekyb3d8bbwe!App".into()), Entry::Link(r"%APPDATA%\X\Discord.lnk".into()), Entry::Id("Chrome".into())])
        );
        assert_eq!(parse(r#"{"pinnedList":[]}"#), Some(vec![]));
    }

    #[test]
    fn the_xml_of_windows_10_and_other_text_are_not_a_list() {
        assert_eq!(parse("<LayoutModificationTemplate />"), None);
        assert_eq!(parse("{}"), None);
        assert_eq!(parse(""), None);
    }

    #[test]
    fn a_shortcut_that_is_gone_keeps_its_name() {
        let p = pinned(Entry::Link(r"C:\no-such-folder-rustyfiles\Some App.lnk".into()));
        assert_eq!((p.name.as_str(), p.aumid), ("Some App", None));
    }
}
