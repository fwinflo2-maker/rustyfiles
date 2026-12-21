//! "Convert to …" file types in a Save dialog: a picture saved from an app as one format, written as another.
//!
//! A browser's "Save image as" offers the picture's own type only ("WEBP File", "All Files"), and the app writes the bytes it has, so
//! choosing a .jpg name still gave a WebP file inside. The Save dialog now lists the converter's targets under the app's own types.
//! Choosing one, the app is handed the name chosen ("photo.jpg") and writes its own format there; a windowless rustyfiles waits for
//! it to finish, then puts the chosen format under that same name (the right-click menu's Convert, `convert_cli::menu_picture`).
//! The app keeps a name that exists: a browser's download list opens the converted file, not one that was removed. A process of its
//! own: a rustyfiles started only for the dialog quits with the dialog's window, and the app writes after it.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::Context;
use rf_convert::{PictureFormat, PictureOptions};
use rustyfiles_dialog::proto::{Filter, Mode, Request, first_ext};

use crate::t;

/// `rustyfiles --convert-saved <file wanted> <extension of what the app writes> <the file there before the app writes: size:nanoseconds, or ->`.
pub const ARG: &str = "--convert-saved";

/// How long the app may take to write its file (a big picture over a slow line). After that the job gives up and leaves nothing.
const WAIT_FOR_APP: Duration = Duration::from_secs(30 * 60);

/// The extension (lower case, no dot) of the type the app chose for its file: what it will write, whatever the name says.
pub(crate) fn app_ext(req: &Request) -> Option<String> {
    req.filters.get(req.filter_index.saturating_sub(1) as usize).and_then(|f| first_ext(&f.spec)).map(|e| e.to_ascii_lowercase())
}

/// The "Convert to …" types to list after the app's own, for a Save dialog whose chosen type is a picture the converter reads. A
/// format the app already offers is left out: the app writes that one itself. Pure but for the interface text.
pub(crate) fn convert_types(req: &Request) -> Vec<Filter> {
    if req.mode != Mode::Save {
        return Vec::new();
    }
    let Some(from) = app_ext(req) else { return Vec::new() };
    let offered = |f: PictureFormat| {
        req.filters.iter().flat_map(|flt| flt.spec.split(';')).filter_map(|p| p.trim().strip_prefix("*.")).any(|e| PictureFormat::of_ext(&e.to_ascii_lowercase()) == Some(f))
    };
    rf_convert::picture_targets([from.as_str()])
        .into_iter()
        .filter(|f| !offered(*f))
        .map(|f| Filter { name: t!("{} biçimine dönüştür").replace("{}", f.label()), spec: format!("*.{}", f.ext()) })
        .collect()
}

/// Whether saving as `wanted` asks for a conversion from the app's `from_ext`: its name is of another picture format the converter
/// writes. A name of the app's own format, or of no picture, goes to the app as it is.
pub(crate) fn converts(wanted: &Path, from_ext: &str) -> bool {
    PictureFormat::of_ext(&rf_convert::ext_of(wanted)).is_some_and(|to| PictureFormat::of_ext(from_ext) != Some(to))
}

/// A free name for `wanted` with the app's extension, in the same folder: `photo.webp`, or `photo (2).webp` when that is taken. The
/// app's file goes back to it when it cannot be converted, so it is not left under a name that says another format.
pub(crate) fn app_file(wanted: &Path, from_ext: &str) -> PathBuf {
    let dir = wanted.parent().unwrap_or(Path::new(""));
    let stem = wanted.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
    (1u32..)
        .map(|n| dir.join(if n == 1 { format!("{stem}.{from_ext}") } else { format!("{stem} ({n}).{from_ext}") }))
        .find(|p| !p.exists())
        .expect("some numbered name is free")
}

/// Starts the windowless job that turns what the app writes to `wanted` (its own format, `from_ext`) into the format `wanted` names.
pub(crate) fn start(wanted: &Path, from_ext: &str) {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    use windows::Win32::System::Threading::CREATE_NO_WINDOW;

    let started = std::env::current_exe().and_then(|exe| {
        Command::new(exe)
            .arg(ARG)
            .arg(wanted)
            .arg(from_ext)
            .arg(state_arg(written_state(wanted)))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW.0)
            .spawn()
    });
    if let Err(e) = started {
        log::warn!("save and convert: could not start the job for {}: {e}", wanted.display());
    }
}

/// The job: 0 when `wanted` was made, 1 when not (the app's file then gets its own extension back, or was never written).
pub fn run(args: &[std::ffi::OsString]) -> i32 {
    match job(args) {
        Ok(()) => 0,
        Err(e) => {
            log::warn!("save and convert: {e:#}");
            1
        }
    }
}

fn job(args: &[std::ffi::OsString]) -> anyhow::Result<()> {
    let [wanted, from_ext, before] = args else { anyhow::bail!("started wrongly") };
    let wanted = PathBuf::from(wanted);
    let from_ext = from_ext.to_str().context("the app's extension is not text")?.to_ascii_lowercase();
    let format = PictureFormat::of_ext(&rf_convert::ext_of(&wanted)).context("the wanted name is no picture format")?;
    // A file the user said yes to replacing is there before the app writes: it is not what is to be converted. Taken by the dialog
    // before it answered the app, which can write a picture it already holds before this process has started.
    let before = before.to_str().and_then(state_of_arg);
    wait_until_written(&wanted, before)?;
    // Under a name of its own format while it is converted: the converter reads a picture by its extension.
    let dir = wanted.parent().context("the wanted file has no folder")?;
    let name = wanted.file_name().context("the wanted file has no name")?.to_string_lossy().into_owned();
    let work = (1u32..).map(|n| dir.join(format!("{name}.{n}.{from_ext}"))).find(|p| !p.exists()).expect("some numbered name is free");
    std::fs::rename(&wanted, &work).with_context(|| format!("renaming {}", wanted.display()))?;
    let made = match crate::convert_cli::menu_picture(&work, format, &PictureOptions::default()) {
        Ok(made) => made,
        Err(e) => {
            let _ = std::fs::rename(&work, app_file(&wanted, &from_ext));
            return Err(e);
        }
    };
    if let Err(e) = std::fs::rename(&made, &wanted) {
        let _ = std::fs::remove_file(&made);
        let _ = std::fs::rename(&work, app_file(&wanted, &from_ext));
        return Err(e).with_context(|| format!("naming {} {}", made.display(), wanted.display()));
    }
    std::fs::remove_file(&work).with_context(|| format!("removing {}", work.display()))?;
    Ok(())
}

/// What tells one version of a file from another: its size and when it was last written.
fn written_state(path: &Path) -> Option<(u64, std::time::SystemTime)> {
    std::fs::metadata(path).ok().and_then(|m| Some((m.len(), m.modified().ok()?)))
}

/// `state` as an argument of the job, and back.
fn state_arg(state: Option<(u64, std::time::SystemTime)>) -> String {
    state.and_then(|(len, at)| Some(format!("{len}:{}", at.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos()))).unwrap_or_else(|| "-".into())
}

fn state_of_arg(arg: &str) -> Option<(u64, std::time::SystemTime)> {
    let (len, nanos) = arg.split_once(':')?;
    let nanos: u128 = nanos.parse().ok()?;
    let at = std::time::UNIX_EPOCH + Duration::new((nanos / 1_000_000_000) as u64, (nanos % 1_000_000_000) as u32);
    Some((len.parse().ok()?, at))
}

/// Waits for the app to be done with `path`: it is there, not the file that was there `before`, not empty, the same size twice in a
/// row, and nobody else has it open (a browser renames its finished download to the name, other apps write it in place).
fn wait_until_written(path: &Path, before: Option<(u64, std::time::SystemTime)>) -> anyhow::Result<()> {
    use std::os::windows::fs::OpenOptionsExt;

    let begun = Instant::now();
    let mut last = None;
    while begun.elapsed() < WAIT_FOR_APP {
        std::thread::sleep(Duration::from_millis(500));
        let len = written_state(path).filter(|st| st.0 > 0 && Some(*st) != before).map(|st| st.0);
        if len.is_some() && len == last && std::fs::OpenOptions::new().read(true).share_mode(0).open(path).is_ok() {
            return Ok(());
        }
        last = len;
    }
    anyhow::bail!("{} was not written in time", path.display())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn save(filters: &[(&str, &str)]) -> Request {
        Request {
            mode: Mode::Save,
            file_name: "photo.webp".into(),
            filters: filters.iter().map(|(n, s)| Filter { name: (*n).into(), spec: (*s).into() }).collect(),
            filter_index: 1,
            ..Default::default()
        }
    }

    #[test]
    fn a_browsers_webp_gets_the_other_picture_formats() {
        let types = convert_types(&save(&[("WEBP File", "*.webp"), ("All Files", "*.*")]));
        let specs: Vec<&str> = types.iter().map(|f| f.spec.as_str()).collect();
        assert_eq!(specs.first(), Some(&"*.jpg"));
        assert!(specs.contains(&"*.png") && specs.contains(&"*.avif"));
        assert!(!specs.contains(&"*.webp"), "WebP to WebP is no conversion");
    }

    #[test]
    fn a_format_the_app_offers_is_not_offered_again() {
        let types = convert_types(&save(&[("PNG", "*.png"), ("JPEG", "*.jpeg;*.jpg"), ("All files", "*.*")]));
        assert!(types.iter().all(|f| f.spec != "*.png" && f.spec != "*.jpg"));
        assert!(types.iter().any(|f| f.spec == "*.webp"));
    }

    #[test]
    fn nothing_for_open_or_for_no_picture() {
        assert!(convert_types(&Request { mode: Mode::Open, ..save(&[("WEBP File", "*.webp")]) }).is_empty());
        assert!(convert_types(&save(&[("Text", "*.txt")])).is_empty());
        assert!(convert_types(&save(&[("All Files", "*.*")])).is_empty());
    }

    #[test]
    fn only_another_picture_format_is_converted() {
        assert!(converts(Path::new(r"C:\x\photo.jpg"), "webp"));
        assert!(converts(Path::new(r"C:\x\photo.PNG"), "avif"));
        assert!(!converts(Path::new(r"C:\x\photo.webp"), "webp"));
        assert!(!converts(Path::new(r"C:\x\notes.txt"), "webp"));
    }

    #[test]
    fn the_file_there_before_goes_to_the_job_and_back() {
        let at = std::time::UNIX_EPOCH + Duration::new(1_766_000_000, 123_456_700);
        assert_eq!(state_of_arg(&state_arg(Some((4096, at)))), Some((4096, at)));
        assert_eq!(state_of_arg(&state_arg(None)), None);
    }

    #[test]
    fn the_apps_file_never_takes_a_name_that_is_there() {
        let dir = std::env::temp_dir().join(format!("rf-save-convert-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let wanted = dir.join("photo.jpg");
        assert_eq!(app_file(&wanted, "webp"), dir.join("photo.webp"));
        std::fs::write(dir.join("photo.webp"), b"x").unwrap();
        assert_eq!(app_file(&wanted, "webp"), dir.join("photo (2).webp"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
