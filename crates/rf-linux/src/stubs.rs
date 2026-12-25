//! Clean no-op / data-only Linux stubs for Windows-specific shell, registry, COM, and Explorer modules.
#![allow(dead_code, unused_variables)]

pub mod activate {
    use std::time::Duration;
    pub const ACTIVATION_WAIT: Duration = Duration::from_millis(600);
    pub fn packaged(_aumid: &str, _args: &str) -> anyhow::Result<()> { Ok(()) }
}

pub mod app_icon {
    use std::path::PathBuf;
    pub fn candidates() -> Vec<PathBuf> { Vec::new() }
    pub fn apply(_wanted: Option<&str>) -> usize { 0 }
    pub fn apply_to_windows(_wanted: Option<&str>) -> usize { 0 }
}

pub mod apps_direct {
    use std::path::{Path, PathBuf};
    pub fn start_menu_roots() -> Vec<PathBuf> { Vec::new() }
    /// Whether two paths name the same program (the Linux side compares them as written, ignoring case like Windows).
    pub fn same_target(a: &Path, b: &Path) -> bool {
        !a.as_os_str().is_empty() && a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
    }
    /// `System.Link.Arguments` of an AppsFolder item: none on Linux in stage 1.
    pub fn arguments_of(_parsing: &str) -> Option<String> { None }
}

pub mod appvolume {
    use std::path::{Path, PathBuf};

    pub const STEP: i32 = 5;

    /// An app's level: 0.0 to 1.0, and whether it is muted.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Level {
        pub volume: f32,
        pub muted: bool,
    }

    impl Level {
        pub fn percent(&self) -> i32 {
            (self.volume.clamp(0.0, 1.0) * 100.0).round() as i32
        }
    }

    /// The level after `notches` of the wheel (up is positive), `step` hundredths each.
    pub fn stepped(now: Level, notches: i32, step: i32) -> Level {
        if notches == 0 {
            return now;
        }
        let step = step.clamp(1, 100);
        let cur = now.percent();
        let grid = if notches > 0 { cur.div_euclid(step) } else { (cur + step - 1).div_euclid(step) };
        let next = ((grid + notches) * step).clamp(0, 100);
        Level { volume: next as f32 / 100.0, muted: now.muted && notches < 0 }
    }

    /// One level for an app with several sessions: the loudest of them, and muted only when all are.
    pub fn combined(levels: &[Level]) -> Option<Level> {
        let first = *levels.first()?;
        Some(levels.iter().skip(1).fold(first, |a, l| Level { volume: a.volume.max(l.volume), muted: a.muted && l.muted }))
    }

    pub fn take_notches(rest: &mut f32, turned: f32) -> i32 {
        if !turned.is_finite() {
            return 0;
        }
        *rest += turned;
        let whole = rest.trunc();
        *rest -= whole;
        whole.clamp(-20.0, 20.0) as i32
    }

    pub fn notch_lines_of_pages(pages: f32) -> f32 {
        pages * 3.0
    }

    pub fn notches_of_lines(lines: f32, lines_per_notch: u32) -> f32 {
        let per = if (1..=100).contains(&lines_per_notch) { lines_per_notch } else { 3 };
        lines / per as f32
    }

    pub fn wheel_lines() -> u32 {
        3
    }

    /// A program's sound as the mixer lists it.
    #[derive(Clone, Debug, PartialEq)]
    pub struct MixerApp {
        pub name: String,
        pub exe: Option<PathBuf>,
        pub package: Option<String>,
        pub system: bool,
        pub level: Level,
    }

    /// One output device in the mixer.
    #[derive(Clone, Debug, PartialEq)]
    pub struct MixerDevice {
        pub id: String,
        pub name: String,
        pub default: bool,
        pub level: Level,
        pub apps: Vec<MixerApp>,
    }

    pub fn mixer_name(exe: Option<&Path>, pid: u32) -> String {
        exe.and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().into_owned()).filter(|s| !s.trim().is_empty()).unwrap_or_else(|| format!("#{pid}"))
    }

    pub fn mixer_rows(sessions: Vec<(String, MixerApp)>) -> Vec<(String, MixerApp)> {
        let mut rows: Vec<(String, MixerApp, Vec<Level>)> = Vec::new();
        for (device, app) in sessions {
            match rows.iter_mut().find(|(d, a, _)| *d == device && a.name == app.name && a.system == app.system) {
                Some((_, have, levels)) => {
                    levels.push(app.level);
                    if have.exe.is_none() {
                        have.exe = app.exe;
                    }
                    if have.package.is_none() {
                        have.package = app.package;
                    }
                }
                None => {
                    let level = app.level;
                    rows.push((device, app, vec![level]));
                }
            }
        }
        let mut out: Vec<(String, MixerApp)> = rows
            .into_iter()
            .filter_map(|(device, mut app, levels)| {
                app.level = combined(&levels)?;
                Some((device, app))
            })
            .collect();
        out.sort_by_key(|(_, a)| (!a.system, a.name.to_lowercase()));
        out
    }

    pub fn mixer_devices(mut devices: Vec<MixerDevice>, rows: Vec<(String, MixerApp)>) -> Vec<MixerDevice> {
        for (device, app) in rows {
            if let Some(d) = devices.iter_mut().find(|d| d.id == device) {
                d.apps.push(app);
            }
        }
        devices.retain(|d| d.default || d.apps.iter().any(|a| !a.system));
        devices.sort_by_key(|d| (!d.default, d.name.to_lowercase()));
        devices
    }

    /// Every output device in use. None on Linux in stage 1.
    pub fn mixer() -> Vec<MixerDevice> {
        Vec::new()
    }

    pub fn nudge(_app_windows: &[isize], _all_windows: &[isize], _notches: i32, _step: i32) -> Option<Level> {
        None
    }

    pub fn set_mixer_level(_device: &str, _name: &str, _volume: f32) {}
    pub fn set_device_level(_device: &str, _volume: f32) {}
}

pub mod bench {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::AtomicBool;
    use std::time::Duration;

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
    pub enum AppKind {
        Rustyfiles,
        Explorer,
        Files,
        FilePilot,
        Arke,
        ExplorerPlusPlus,
        DoubleCommander,
        Sigma,
    }
    impl AppKind {
        pub fn name(self) -> &'static str {
            match self {
                AppKind::Rustyfiles => "rustyfiles",
                AppKind::Explorer => "Explorer",
                AppKind::Files => "Files",
                AppKind::FilePilot => "File Pilot",
                AppKind::Arke => "Arke",
                AppKind::ExplorerPlusPlus => "Explorer++",
                AppKind::DoubleCommander => "Double Commander",
                AppKind::Sigma => "Sigma",
            }
        }
        pub fn titles_its_folder(self) -> bool { true }
        pub fn opens_a_folder(self) -> bool { !matches!(self, AppKind::Sigma) }
    }

    #[derive(Debug, Clone)]
    pub struct App {
        pub kind: AppKind,
        pub exe: PathBuf,
        pub env: Vec<(String, String)>,
    }

    #[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
    pub struct OpenResult {
        pub settled_ms: f64,
        pub window_ms: f64,
        pub cpu_ms: f64,
        pub ram: u64,
        pub peak_ram: u64,
        #[serde(default)]
        pub private: u64,
        #[serde(default)]
        pub private_ws: u64,
        pub shared: bool,
        pub timed_out: bool,
        pub changes: Vec<f64>,
        pub process: String,
        #[serde(default, skip_serializing)]
        pub pid: u32,
    }

    #[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
    pub struct Machine {
        pub cpu: String,
        pub cores: u32,
        pub ram_gb: u32,
        pub windows: String,
        pub disk: String,
    }

    #[derive(Debug, Clone)]
    pub struct Picture {
        pub width: u32,
        pub height: u32,
        pub rgba: Vec<u8>,
        pub png: Vec<u8>,
    }

    #[derive(Debug, Clone, Default)]
    pub struct InProcess {
        pub ms: f64,
        pub cpu_ms: f64,
        pub extra_mb: f64,
    }

    pub fn detect() -> Vec<App> { Vec::new() }
    pub fn machine(_test_dir: &Path) -> Machine {
        Machine {
            cpu: String::new(),
            cores: std::thread::available_parallelism().map_or(4, |n| n.get() as u32),
            ram_gb: 0,
            windows: "Linux".into(),
            disk: String::new(),
        }
    }
    pub fn measure_open(_app: &App, _folder: &Path, _timeout: Duration, _cancel: &AtomicBool) -> anyhow::Result<OpenResult> {
        anyhow::bail!("benchmark not supported on Linux")
    }
    pub fn shell_copy_quiet(sources: &[PathBuf], dest_dir: &Path) -> anyhow::Result<()> {
        crate::fileops::shell_copy(sources, dest_dir, 0)
    }
    pub fn shell_delete_quiet(_paths: &[PathBuf], _recycle: bool) -> anyhow::Result<Vec<(PathBuf, PathBuf)>> {
        anyhow::bail!("not supported on Linux")
    }
    pub fn shell_move_quiet(_sources: &[PathBuf], _dest_dir: &Path) -> anyhow::Result<()> {
        anyhow::bail!("not supported on Linux")
    }
    pub fn render_card(_svg: &str, _scale: f32, _fonts: &'static [&'static [u8]]) -> anyhow::Result<Picture> {
        anyhow::bail!("not supported")
    }
    pub fn close_test_windows() -> usize { 0 }
    pub fn end_process(_pid: u32, _exe: &Path) -> bool { false }
    pub fn exe_version(_exe: &Path) -> Option<String> { None }
    pub fn measure_in_process<T>(f: impl FnOnce() -> T) -> (T, InProcess) {
        let t0 = std::time::Instant::now();
        let v = f();
        (v, InProcess { ms: t0.elapsed().as_secs_f64() * 1000.0, cpu_ms: 0.0, extra_mb: 0.0 })
    }
}

pub mod cert {
    use std::path::Path;
    #[derive(Debug, Clone, Default)]
    pub struct CertInfo {
        pub subject: String,
        pub issuer: String,
        pub not_before: i64,
        pub not_after: i64,
    }
    pub fn info(_path: &Path) -> Option<CertInfo> { None }
}

pub mod compat {
    use std::path::Path;
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Mode { Win95, Win98, WinXpSp2, WinXpSp3, Vista, VistaSp1, VistaSp2, Win7, Win8 }
    impl Mode {
        pub const ALL: [Mode; 9] = [Mode::Win95, Mode::Win98, Mode::WinXpSp2, Mode::WinXpSp3, Mode::Vista, Mode::VistaSp1, Mode::VistaSp2, Mode::Win7, Mode::Win8];
        pub fn layer(self) -> &'static str { "" }
        pub fn label(self) -> &'static str { "" }
    }
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Color { C256, C16Bit }
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Dpi { Application, System, SystemEnhanced }
    #[derive(Debug, Clone, Default, PartialEq, Eq)]
    pub struct Compat {
        pub mode: Option<Mode>,
        pub color: Option<Color>,
        pub res_640: bool,
        pub disable_fso: bool,
        pub run_as_admin: bool,
        pub register_restart: bool,
        pub legacy_icc: bool,
        pub dpi: Option<Dpi>,
        pub other: Vec<String>,
    }
    pub fn read(_exe: &Path) -> Compat { Compat::default() }
    pub fn read_all_users(_exe: &Path) -> Compat { Compat::default() }
    pub fn write(_exe: &Path, _c: &Compat) -> anyhow::Result<()> { Ok(()) }
}

pub mod ctxmenu {
    use std::path::{Path, PathBuf};
    pub const MAX_DEFERRED: usize = 4;

    #[derive(Clone)]
    pub struct ShellIcon {
        pub width: u32,
        pub height: u32,
        pub bgra: Vec<u8>,
        pub monochrome: bool,
    }

    #[derive(Clone)]
    pub struct ShellItem {
        pub id: u32,
        pub label: String,
        pub hint: Option<String>,
        pub mnemonic: Option<char>,
        pub verb: String,
        pub icon: Option<ShellIcon>,
        pub enabled: bool,
        pub checked: bool,
        pub separator: bool,
        pub children: Vec<ShellItem>,
        pub deferred: Option<u8>,
    }

    #[derive(Clone)]
    pub struct ExtraItem {
        pub id: u32,
        pub label: String,
        pub enabled: bool,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum MenuOutcome {
        Dismissed,
        Rename,
        Invoked(String),
        Custom(u32),
        OpenLocation(PathBuf),
        NewFolder,
        NewFile(PathBuf),
    }

    #[derive(Clone)]
    pub enum ShellTarget {
        Items(Vec<PathBuf>),
        One(PathBuf),
        Background(PathBuf),
    }

    pub fn parse_label(s: &str) -> (String, Option<String>, Option<char>) {
        (s.replace('&', ""), None, None)
    }
    pub fn readable_label(label: &str) -> &str {
        label
    }
    pub fn build(_owner: isize, _target: &ShellTarget, _extended: bool) -> anyhow::Result<(u64, Vec<ShellItem>)> {
        Ok((0, Vec::new()))
    }
    pub fn build_deferring(_owner: isize, _target: &ShellTarget) -> anyhow::Result<(u64, Vec<ShellItem>)> {
        Ok((0, Vec::new()))
    }
    pub fn fill_deferred(_session: u64) -> anyhow::Result<Vec<(u8, Vec<ShellItem>)>> {
        Ok(Vec::new())
    }
    pub fn invoke(_owner: isize, _session: u64, _id: u32, _screen: (i32, i32)) -> anyhow::Result<MenuOutcome> {
        Ok(MenuOutcome::Dismissed)
    }
    pub fn release(_session: u64) {}
    pub fn invoke_verb(_owner: isize, _target: &ShellTarget, _verb: &str, _screen: (i32, i32)) -> anyhow::Result<()> {
        Ok(())
    }
    pub fn show_for_items(_owner: isize, _paths: &[PathBuf], _pt: (i32, i32), _extended: bool, _extras: &[ExtraItem]) -> anyhow::Result<MenuOutcome> {
        Ok(MenuOutcome::Dismissed)
    }
    pub fn show_for_one(_owner: isize, _path: &Path, _pt: (i32, i32), _extended: bool, _extras: &[ExtraItem]) -> anyhow::Result<MenuOutcome> {
        Ok(MenuOutcome::Dismissed)
    }
    pub fn show_for_background(_owner: isize, _dir: &Path, _pt: (i32, i32), _extended: bool, _extras: &[ExtraItem]) -> anyhow::Result<MenuOutcome> {
        Ok(MenuOutcome::Dismissed)
    }
    pub fn show_simple(_owner: isize, _pt: (i32, i32), _extras: &[ExtraItem]) -> Option<u32> {
        None
    }
}

pub mod default_fm {
    use std::path::PathBuf;

    pub const APP_NAME: &str = "rustyfiles";
    pub const CLASSES: &str = "";

    #[derive(Debug, Clone)]
    pub struct OtherHandler {
        pub command: String,
        pub program: Option<PathBuf>,
        pub program_exists: bool,
    }

    // The default file manager on Linux is the program of `inode/directory` in mimeapps.list, set with `xdg-mime` (issue 2).
    pub const DESKTOP_ID: &str = "com.rustyfiles.linux.desktop";

    fn query() -> Option<String> {
        let out = std::process::Command::new("xdg-mime").args(["query", "default", "inode/directory"]).output().ok()?;
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
    }
    pub fn is_enabled(_classes: &str) -> bool { query().is_some_and(|d| d == DESKTOP_ID) }

    fn installed_entry() -> bool {
        let mut roots = vec![dirs::data_dir().unwrap_or_default()];
        let sys = std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
        roots.extend(sys.split(':').map(PathBuf::from));
        roots.iter().any(|d| d.join("applications").join(DESKTOP_ID).is_file())
    }

    /// The desktop entry, written for this user when no package installed one (a build run from its folder).
    pub fn entry_text(exe: &str) -> String {
        format!(
            "[Desktop Entry]\nType=Application\nName=RustyFiles\nGenericName=File Manager\nExec=\"{exe}\" %U\nIcon=rustyfiles\nTerminal=false\nCategories=System;FileTools;FileManager;Utility;Core;\nMimeType=inode/directory;\nStartupWMClass=com.rustyfiles.linux\n"
        )
    }

    pub fn enable(exe: &str, _classes: &str) -> anyhow::Result<()> {
        let appimage = std::env::var("APPIMAGE").ok().filter(|v| !v.is_empty());
        let launch = appimage.as_deref().unwrap_or(exe);
        if appimage.is_some() || !installed_entry() {
            let dir = dirs::data_dir().ok_or_else(|| anyhow::anyhow!("no data folder"))?.join("applications");
            std::fs::create_dir_all(&dir)?;
            std::fs::write(dir.join(DESKTOP_ID), entry_text(launch))?;
        }
        let ok = std::process::Command::new("xdg-mime")
            .args(["default", DESKTOP_ID, "inode/directory"])
            .status()
            .map_err(|e| anyhow::anyhow!("xdg-mime (xdg-utils) could not be started: {e}"))?
            .success();
        anyhow::ensure!(ok, "xdg-mime could not set the default file manager");
        Ok(())
    }

    /// mimeapps.list without us as the program of `inode/directory`: our name leaves the line, another program's stays, and a
    /// line left empty goes.
    pub fn without_us(text: &str) -> String {
        let mut out = String::new();
        for line in text.lines() {
            if let Some(list) = line.trim().strip_prefix("inode/directory=").filter(|l| l.split(';').any(|d| d == DESKTOP_ID)) {
                let rest: Vec<&str> = list.split(';').filter(|d| !d.is_empty() && *d != DESKTOP_ID).collect();
                if rest.is_empty() {
                    continue;
                }
                out.push_str(&format!("inode/directory={};\n", rest.join(";")));
                continue;
            }
            out.push_str(line);
            out.push('\n');
        }
        out
    }

    pub fn disable(_classes: &str) -> anyhow::Result<()> {
        let Some(path) = dirs::config_dir().map(|d| d.join("mimeapps.list")) else { return Ok(()) };
        let Ok(text) = std::fs::read_to_string(&path) else { return Ok(()) };
        let new = without_us(&text);
        if new != text {
            std::fs::write(&path, new)?;
        }
        Ok(())
    }
    pub fn heal(_exe: &str, _classes: &str) -> bool { false }
    pub fn add_archives(_exe: &str, _classes: &str) -> bool { false }
    pub fn forwarded_recently(_arg: &str) -> bool { false }
    pub fn note_forward(_arg: &str) {}
    pub fn other_folder_handler(_classes: &str) -> Option<OtherHandler> { None }
    pub fn take_over_folders(exe: &str, classes: &str) -> anyhow::Result<()> { enable(exe, classes) }
    pub fn is_shell_place(_arg: &str) -> bool { false }
    pub fn open_place_in_explorer(_arg: &str) -> bool { false }
}

pub mod desktop {
    pub mod cover {
        pub fn is_cover(_hwnd: isize) -> bool { false }
        pub fn activate(_hwnd: isize) {}
        pub fn is_raised(_hwnd: isize) -> bool { false }
        pub fn set_raised(_hwnd: isize, _raised: bool) {}
        pub fn reinsert_all() {}
    }
    pub mod binwatch {
        use std::path::PathBuf;
        pub fn existing_bin_dirs() -> Vec<PathBuf> { Vec::new() }
    }
    pub mod explorer_icons {
        use std::path::Path;
        pub fn show_back_now() -> bool { false }
        pub fn recover(_record: &Path) {}
    }
    pub mod regnotify {
        use std::sync::Arc;
        pub struct RegWatch;
        pub fn watch_keys_with(_keys: &[&'static str], _subtree: bool, _on_change: Arc<dyn Fn(&'static str) + Send + Sync>) -> RegWatch {
            RegWatch
        }
    }
    pub mod shared_delete {
        pub const ARG: &str = "--delete-shared-desktop";
        pub fn helper_main(_args: &[String]) -> i32 { 0 }
    }
    pub mod items {
        use std::path::PathBuf;
        pub fn profile_dir() -> Option<PathBuf> { dirs::home_dir() }
        pub fn user_desktop_dir() -> Option<PathBuf> { dirs::home_dir().map(|h| h.join("Desktop")) }
        pub fn public_desktop_dir() -> Option<PathBuf> { None }
    }
}

pub mod desktop_colour {
    use std::path::Path;
    pub fn give_back(_dir: &Path) -> bool { false }
}

pub mod dialog_reg {
    pub const CLASSES: &str = "";
    pub const DLL_NAME: &str = "rustyfiles_dialog.so";
    pub fn is_enabled(_classes: &str) -> bool { false }
    pub fn any_ours(_classes: &str) -> bool { false }
    pub fn enable(_dll: &str, _classes: &str) -> anyhow::Result<()> { Ok(()) }
    pub fn disable(_classes: &str) -> anyhow::Result<()> { Ok(()) }
    pub fn point_to(_dll: &str, _classes: &str) -> bool { false }
    pub fn drop_dangling(_classes: &str) -> bool { false }
    pub fn registered_paths(_classes: &str) -> Vec<String> { Vec::new() }
}

pub mod dnd {
    use std::path::{Path, PathBuf};
    use crate::fileops::Transfer;
    pub fn default_transfer(sources: &[PathBuf], dest_dir: &Path, ctrl: bool, shift: bool) -> Transfer {
        if ctrl && !shift {
            return Transfer::Copy;
        }
        if shift && !ctrl {
            return Transfer::Move;
        }
        use std::os::unix::fs::MetadataExt;
        let same_dev = sources.first().and_then(|s| std::fs::metadata(s).ok()).zip(std::fs::metadata(dest_dir).ok())
            .is_some_and(|(a, b)| a.dev() == b.dev());
        if same_dev { Transfer::Move } else { Transfer::Copy }
    }
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
    pub struct DropEffect(pub u32);
    pub fn drag_asked() {}
    pub fn our_drag_running() -> bool { false }
    pub fn drag_out(_owner: isize, _ui_thread: u32, _paths: &[PathBuf]) -> anyhow::Result<DropEffect> { Ok(DropEffect(0)) }
    pub fn drag_out_copy_only(_owner: isize, _ui_thread: u32, _paths: &[PathBuf]) -> anyhow::Result<DropEffect> { Ok(DropEffect(0)) }
    pub fn drag_out_deferred(
        _owner: isize,
        _ui_thread: u32,
        _ready: std::thread::JoinHandle<anyhow::Result<Vec<PathBuf>>>,
    ) -> anyhow::Result<DropEffect> {
        Ok(DropEffect(0))
    }
    pub fn is_invalid_drop(sources: &[PathBuf], dest: &Path) -> bool {
        if sources.is_empty() {
            return true;
        }
        sources.iter().any(|s| dest == s || dest.starts_with(s) || s.parent() == Some(dest))
    }
    pub fn is_invalid_drop_as(sources: &[PathBuf], dest: &Path, kind: Transfer) -> bool {
        if sources.is_empty() {
            return true;
        }
        if sources.iter().any(|s| dest == s || dest.starts_with(s)) {
            return true;
        }
        kind == Transfer::Move && sources.iter().all(|s| s.parent() == Some(dest))
    }
    pub fn set_plain_drag(_mode: u8) {}
    pub fn sweep_drag_images() {}
}

pub mod dock {
    pub fn foreground_root() -> isize { 0 }

    pub mod island {
        use super::layout::Rect;
        pub fn make_island(_hwnd: isize) -> anyhow::Result<()> { Ok(()) }
        pub fn make_popup(_hwnd: isize) -> anyhow::Result<()> { Ok(()) }
        pub fn place(_hwnd: isize, _r: Rect) -> bool { false }
        pub fn raise(_hwnd: isize) {}
        pub fn is_above(_above: isize, _below: isize) -> bool { false }
        pub fn set_visible(_hwnd: isize, _visible: bool) {}
        pub fn rect(_hwnd: isize) -> Option<Rect> { None }
    }

    pub mod startlist {
        use std::cmp::Ordering;
        pub fn compare(a: &str, b: &str, _turkish: bool) -> Ordering {
            a.to_lowercase().cmp(&b.to_lowercase())
        }
    }

    pub mod layout {
        pub const LEFT_CENTRE_SPACE: f32 = 34.0;
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
        #[serde(rename_all = "lowercase")]
        pub enum DockEdge { #[default] Bottom, Top, Left, Right }
        #[derive(Debug, Clone, Copy, Default)]
        pub struct Rect { pub left: i32, pub top: i32, pub right: i32, pub bottom: i32 }
        impl Rect {
            pub fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
                Self { left, top, right, bottom }
            }
            pub fn from_xywh(x: i32, y: i32, w: i32, h: i32) -> Self {
                Self { left: x, top: y, right: x + w, bottom: y + h }
            }
            pub fn contains(&self, x: i32, y: i32) -> bool {
                x >= self.left && x < self.right && y >= self.top && y < self.bottom
            }
        }
        pub fn set_radius(_r: f32) {}
        pub fn set_edge_gap(_g: f32) {}
        pub fn margin_bottom() -> f32 { 4.0 }
    }
    pub mod magnify {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
        #[serde(rename_all = "lowercase")]
        pub enum Strength { Off, Subtle, #[default] Full }
    }
    pub mod monitors {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
        #[serde(rename_all = "lowercase")]
        pub enum AppsWhere { #[default] Everywhere, WindowMonitor }
        pub fn monitor_of_window(_hwnd: isize) -> Option<isize> { None }
    }
    pub mod panel {
        use super::layout::Rect;
        pub fn any_button_down() -> bool { false }
        pub fn cursor() -> Option<(i32, i32)> { None }
        pub fn menu_orphaned(_outside: bool, _front_is_ours: bool, _ms: u64) -> bool { false }
        pub fn show_at(_hwnd: isize, _r: Rect) -> bool { false }
        pub fn hide(_hwnd: isize) {}
    }
    pub mod preview {
        pub fn set_size(_scale: f32) {}
    }
    pub mod spring {
        pub fn curve_with(t: f32, _bounce: f32) -> f32 {
            let x = t.clamp(0.0, 1.0);
            1.0 - (1.0 - x).powi(3)
        }
    }
    pub mod startrecent {
        use std::path::PathBuf;
        // (Linux: the folder of the desktop's recently-used.xbel, watched so Home's Recent follows it)
        pub fn recent_dir() -> Option<PathBuf> { crate::recent::dir() }
        /// Whether the system keeps a list of recent items. Home's note for "off" sends the user to Windows Settings, which is
        /// no advice on Linux, where the desktop's programs write `recently-used.xbel` themselves: the note stays away.
        pub fn recent_tracking_on() -> bool { true }
    }
    pub mod startuser {
        pub fn current_sid() -> Option<String> { None }
    }
    pub mod status_order {
        pub const DEFAULT: &[&str] = &[];
    }
    pub mod fullscreen {
        pub fn on_monitor(_monitor: super::layout::Rect) -> bool { false }
        pub fn set_ignored_apps(_list: &str) {}
        pub fn is_capture_overlay(_hwnd: isize) -> bool { false }
        pub fn is_capture_window(_hwnd: isize) -> bool { false }
        pub fn foreground_is_fullscreen() -> bool { false }
    }
    pub mod startapps {
        use std::path::{Path, PathBuf};
        pub fn launch(_app: &crate::apps::App) -> anyhow::Result<()> {
            anyhow::bail!("not supported on Linux")
        }
        pub fn location(_app: &crate::apps::App) -> Option<PathBuf> { None }
        pub fn launch_as_admin(_app: &crate::apps::App) -> anyhow::Result<()> {
            anyhow::bail!("not supported on Linux")
        }
        pub fn launch_file_as_admin(_path: &Path) -> anyhow::Result<()> {
            anyhow::bail!("not supported on Linux")
        }
        pub fn is_cancelled(_e: &anyhow::Error) -> bool { false }
    }
    pub mod dragkeys {
        pub fn escape_down() -> bool { false }
    }
    pub mod thin {
        pub const INTENT_SLACK: f32 = 5.0;
        pub const INTENT_MS: u64 = 50;
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub struct Intent {
            rest: Option<(i32, i32, u64)>,
        }
        impl Intent {
            pub fn inside(&mut self, now: u64, x: i32, y: i32, slack: i32) -> bool {
                match self.rest {
                    Some((rx, ry, since)) if (x - rx).abs() <= slack && (y - ry).abs() <= slack => {
                        now.saturating_sub(since) >= INTENT_MS
                    }
                    _ => {
                        self.rest = Some((x, y, now));
                        false
                    }
                }
            }
            pub fn outside(&mut self) {
                self.rest = None;
            }
        }
    }
}

pub mod engine_guard {
    pub fn shell_present() -> bool { true }
    pub fn not_run_without_shell(_name: &str) -> bool { false }
}

pub mod ethernet {
    /// A wired network card.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Adapter {
        pub name: String,
        pub enabled: bool,
    }

    const IF_TYPE_ETHERNET: u32 = 6;
    const NCF_PHYSICAL: u32 = 0x4;

    pub fn is_wired_card(if_type: Option<u32>, characteristics: Option<u32>) -> bool {
        if_type == Some(IF_TYPE_ETHERNET) && characteristics.is_some_and(|c| c & NCF_PHYSICAL != 0)
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Outcome {
        Done,
        Declined,
        Failed,
    }

    pub fn netsh_args(name: &str, on: bool) -> String {
        let name: String = name.chars().filter(|c| *c != '"').collect();
        format!("interface set interface name=\"{name}\" admin={}", if on { "enabled" } else { "disabled" })
    }

    /// The wired cards of this PC. None on Linux in stage 1.
    pub fn adapters() -> Vec<Adapter> {
        Vec::new()
    }

    /// Turns a card on or off. Not supported on Linux in stage 1.
    pub fn set_enabled(_name: &str, _on: bool) -> Outcome {
        Outcome::Failed
    }
}

pub mod everything {
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    pub fn available() -> bool { false }
    pub fn folder_sizes(_dirs: &[PathBuf]) -> HashMap<PathBuf, u64> { HashMap::new() }
    pub fn forget(_parent: &Path) {}
    pub fn search(_pattern: &str, _dirs_only: bool, _max: usize) -> Vec<(PathBuf, bool)> { Vec::new() }
}

/// "Continue" on a folder that answers "Access denied" goes through icacls and Windows' prompt (issue 2723): never offered here.
pub mod grant_access {
    use std::path::Path;
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Outcome { Done, Declined, Failed }
    pub fn offered_for(_dir: &Path) -> bool { false }
    pub fn grant_read(_dir: &Path) -> Outcome { Outcome::Failed }
}

pub mod explorer_catch {
    use std::path::PathBuf;
    use std::time::Duration;

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Caught {
        pub folder: PathBuf,
        pub selected: Option<PathBuf>,
    }

    pub fn set(_on: bool, _cb: impl Fn(Caught) + Send + 'static) {}
    pub fn quiet_for(_d: Duration) {}
    pub fn args_for(_c: &Caught) -> Vec<String> { Vec::new() }
}

pub mod extpin {}

pub mod folder_custom {
    use std::path::Path;
    #[derive(Debug, Clone, Default)]
    pub struct FolderIcon {
        pub file: String,
        pub index: i32,
    }
    pub fn expand_env(s: &str) -> String { s.to_string() }
    pub fn folder_icon(_dir: &Path) -> Option<(String, i32)> { None }
    pub fn folder_icon_info(_dir: &Path) -> Option<FolderIcon> { None }
    pub fn pick_icon(_owner: isize, _file: &str, _index: i32) -> Option<(String, i32)> { None }
    pub fn set_folder_icon(_dir: &Path, _icon: Option<(&str, i32)>) -> anyhow::Result<()> { Ok(()) }
    pub fn icon_on_another_computer(_icon: &Path, _from: Option<&Path>) -> bool { false }
}

pub mod ftp {
    use std::path::Path;
    pub fn is_ftp(p: &Path) -> bool {
        let s = p.to_string_lossy().to_ascii_lowercase();
        s.starts_with("ftp://") || s.starts_with("ftps://")
    }
    pub fn is_remote(p: &Path) -> bool {
        is_ftp(p) || crate::sftp::is_sftp(p)
    }
    pub fn list(_url: &str) -> anyhow::Result<Vec<rf_core::Entry>> { anyhow::bail!("FTP not enabled yet") }
    pub fn list_or_ask(url: &str) -> anyhow::Result<Vec<rf_core::Entry>> { list(url) }
    #[derive(Debug, Clone)]
    pub struct Question {
        pub url: String,
        pub server: String,
        pub user: Option<String>,
        pub refused: Option<String>,
    }
    impl Question {
        pub fn decode(_error: &str, _url: &str) -> Option<Question> { None }
    }
    pub fn set_login(_url: &str, _user: String, _password: String) {}
    pub fn download(_url: &str, _dest: &Path) -> anyhow::Result<()> { anyhow::bail!("FTP not enabled yet") }
    pub fn download_into(_url: &str, _is_dir: bool, _dest_dir: &Path) -> std::io::Result<std::path::PathBuf> {
        Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "FTP not enabled yet"))
    }
    pub fn upload(_src: &Path, _url: &str) -> anyhow::Result<()> { anyhow::bail!("FTP not enabled yet") }
    pub fn upload_tree(_src: &Path, _url: &str) -> anyhow::Result<()> { anyhow::bail!("FTP not enabled yet") }
    pub fn delete(_url: &str, _is_dir: bool) -> anyhow::Result<()> { anyhow::bail!("FTP not enabled yet") }
    pub fn make_dir(_url: &str, _name: &str) -> anyhow::Result<()> { anyhow::bail!("FTP not enabled yet") }
    pub fn rename(_url: &str, _new_name: &str) -> anyhow::Result<()> { anyhow::bail!("FTP not enabled yet") }
    pub fn wininet_message(e: &anyhow::Error) -> String { e.to_string() }
}

pub mod glass {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    pub enum CaptureMode { #[default] Off, Affinity, Legacy }
    #[derive(Debug, Clone, PartialEq, Eq, Default)]
    pub enum GlassState { #[default] Off, Starting, Running, Failed(String) }
    #[derive(Debug, Clone, Copy, PartialEq)] 
    pub struct LookParams {
        pub frost: f32,
        pub tint: f32,
        pub refraction: f32,
        pub saturation: f32,
    }
    impl LookParams {
        pub const DEFAULT: Self = Self { frost: 0.0, tint: 0.0, refraction: 0.0, saturation: 1.0 };
    }
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Shadow {
        pub opacity: f32,
        pub dy: f32,
        pub blur: f32,
    }
    impl Shadow {
        pub const SOFT: Shadow = Shadow { opacity: 0.26, dy: 4.0, blur: 22.0 };
        pub fn sanitized(self) -> Option<Shadow> {
            let ok = self.opacity.is_finite() && self.dy.is_finite() && self.blur.is_finite();
            (ok && self.opacity > 0.0 && self.blur > 0.0).then_some(Shadow { opacity: self.opacity.min(1.0), ..self })
        }
    }
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct GlassOptions {
        pub dark: bool,
        pub radius_px: Option<f32>,
        pub cut_corners: bool,
        pub shape: Option<[f32; 4]>,
        pub shadow: Option<Shadow>,
        pub notch_ear: Option<[f32; 2]>,
    }
    impl GlassOptions {
        pub const fn window(dark: bool) -> GlassOptions {
            GlassOptions { dark, radius_px: None, cut_corners: false, shape: None, shadow: None, notch_ear: None }
        }
        pub fn sanitized(self) -> GlassOptions {
            let radius_px = match self.radius_px {
                Some(r) if !r.is_finite() => None,
                Some(r) => Some(r.max(0.0)),
                None => None,
            };
            let shape = self.shape.map(|s| if s.iter().all(|v| v.is_finite()) { [s[0], s[1], s[2].max(0.0), s[3].max(0.0)] } else { [0.0; 4] });
            let shadow = self.shadow.and_then(Shadow::sanitized);
            let notch_ear = self.notch_ear.and_then(|e| {
                if e[0].is_finite() && e[1].is_finite() && e[0] > 1.0 { Some([e[0], e[1]]) } else { None }
            });
            GlassOptions { radius_px, shape, shadow, notch_ear, ..self }
        }
    }
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct GlassEffects {
        pub rim_edges: [f32; 4],
        pub clip_rect: Option<[f32; 4]>,
        pub opacity: f32,
        pub acrylic: f32,
        pub blur_under: f32,
        pub blur_under_dark: f32,
    }
    impl Default for GlassEffects {
        fn default() -> Self {
            Self { rim_edges: [1.0; 4], clip_rect: None, opacity: 1.0, acrylic: 0.0, blur_under: 0.0, blur_under_dark: 0.0 }
        }
    }
    pub fn capture_mode() -> CaptureMode { CaptureMode::Off }
    pub fn state(_hwnd: isize) -> GlassState { GlassState::Off }
    pub fn attach(_hwnd: isize, _dark: bool) -> bool { false }
    pub fn attach_with(_hwnd: isize, opts: GlassOptions) -> bool { let _ = opts.sanitized(); false }
    pub fn detach(_hwnd: isize) {}
    pub fn set_opening(_hwnd: isize, _on: bool) {}
    pub fn set_dark(_hwnd: isize, _dark: bool) {}
    pub fn set_options(_hwnd: isize, opts: GlassOptions) { let _ = opts.sanitized(); }
    pub fn set_effects(_hwnd: isize, _effects: GlassEffects) {}
    pub fn set_look(_look: LookParams) {}
    pub fn set_freezable(_hwnd: isize, _on: bool) {}
    pub fn set_freeze_when_behind(_on: bool) {}
    pub fn set_flat_maximized(_on: bool) {}
    pub fn set_tint_opacity_override(_opacity: Option<f32>) {}
    pub fn pointer_over(_hwnd: isize) {}
    pub fn present_seq(_hwnd: isize) -> u64 { 0 }
    pub fn backdrop_luma(_hwnd: isize) -> Option<f32> { None }
    pub fn exclude_from_capture(_hwnd: isize, _on: bool) {}
}
pub mod hotkey {
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum HotkeyError {
        Invalid,
        Taken,
    }
    impl std::fmt::Display for HotkeyError {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            write!(f, "{self:?}")
        }
    }
    impl std::error::Error for HotkeyError {}
    pub fn set_handler(_f: impl Fn() + Send + 'static) {}
    pub fn set(_keys: Option<&str>) -> Result<(), HotkeyError> { Ok(()) }
    pub fn set_second_handler(_f: impl Fn() + Send + 'static) {}
    pub fn set_second(_keys: Option<&str>) -> Result<(), HotkeyError> { Ok(()) }
}

pub mod inputlang {
    use std::path::PathBuf;
    pub const SETTINGS_ARG: &str = "--ime-settings";
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ImeMode {
        Hiragana,
        FullKatakana,
        FullAlpha,
        HalfKatakana,
        HalfAlpha,
        Direct,
    }
    impl ImeMode {
        pub const ALL: [ImeMode; 6] = [ImeMode::Hiragana, ImeMode::FullKatakana, ImeMode::FullAlpha, ImeMode::HalfKatakana, ImeMode::HalfAlpha, ImeMode::Direct];
    }
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct ImeTool {
        pub name: String,
        pub clsid: String,
        pub profile: String,
        pub lang: u16,
        pub icon: Option<(PathBuf, i32)>,
        pub layout: isize,
    }
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct Current {
        pub layouts: usize,
        pub methods: usize,
        pub ime_layout: bool,
        pub no_window: bool,
        pub code: String,
        pub has_ime: bool,
        pub ime: String,
        pub mode: Option<ImeMode>,
        pub tool: Option<ImeTool>,
    }
    impl Current {
        pub fn shown(&self) -> bool {
            self.languages() || self.has_ime
        }
        pub fn languages(&self) -> bool {
            self.methods >= 2
        }
    }
    pub fn lang_id(layout: isize) -> u16 {
        (layout as usize & 0xFFFF) as u16
    }
    pub fn is_ime_language(_layout: isize) -> bool { false }
    pub fn ime_mode(open: bool, _conv: u32) -> ImeMode { if open { ImeMode::Hiragana } else { ImeMode::Direct } }
    pub fn with_mode(conv: u32, _mode: ImeMode) -> Option<u32> { Some(conv) }
    pub fn ime_symbol(_lang: u16, _open: bool, _conv: u32) -> &'static str { "" }
    pub fn short_code(iso3: &str, locale_name: &str) -> String {
        let iso = iso3.trim();
        let text = if iso.is_empty() { locale_name.split(['-', '_']).next().unwrap_or("").trim() } else { iso };
        text.chars().take(3).collect::<String>().to_uppercase()
    }
    pub fn methods_of(layouts: &[isize], _tools: &[ImeTool], name_of: impl Fn(isize) -> String) -> Vec<ImeTool> {
        layouts.iter().map(|&layout| ImeTool { name: name_of(layout), layout, lang: lang_id(layout), ..Default::default() }).collect()
    }
    pub fn active_method(methods: &[ImeTool], layout: isize) -> Option<usize> {
        methods.iter().position(|m| m.layout == layout)
    }
    pub fn language_name(lang: u16) -> String {
        format!("{lang:04X}")
    }
    pub fn layout_name(_layout: isize) -> String { String::new() }
    pub fn ime_tools() -> Vec<ImeTool> { Vec::new() }
    pub fn ime_tools_cached() -> Vec<ImeTool> { Vec::new() }
    pub fn active_tool(_tools: &[ImeTool]) -> Option<usize> { None }
    pub fn tool_of_profile(_tools: &[ImeTool], _clsid: &str, _profile: &str) -> Option<usize> { None }
    pub fn session_profile() -> Option<Option<(String, String)>> { None }
    pub fn japanese_ime_of_foreground() -> Option<(isize, ImeMode)> { None }
    pub fn set_ime_mode(_focus: isize, _mode: ImeMode) -> bool { false }
    pub fn toggled(_lang: u16, _open: bool, conv: u32) -> (bool, u32) { (false, conv) }
    pub fn toggle_foreground_ime() -> bool { false }
    pub fn layouts() -> Vec<isize> { Vec::new() }
    pub fn of_foreground() -> Option<(isize, isize)> { None }
    pub fn code(_layout: isize) -> String { String::new() }
    pub fn current() -> Current { Current::default() }
    pub fn activate_tool(_tool: &ImeTool) -> bool { false }
    pub fn settings_args(tool: &ImeTool) -> Vec<String> {
        vec![SETTINGS_ARG.to_string(), tool.clsid.clone(), format!("{:04x}", tool.lang), tool.profile.clone()]
    }
    pub fn settings_helper_main(_args: &[String]) -> i32 { 0 }
}
pub mod internet_shortcut {
    use std::path::Path;
    #[derive(Debug, Clone, Default)]
    pub struct InternetShortcut {
        pub url: String,
    }
    pub fn read(path: &Path) -> Result<InternetShortcut, String> {
        let txt = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        for line in txt.lines() {
            if let Some(u) = line.trim().strip_prefix("URL=") {
                return Ok(InternetShortcut { url: u.trim().to_string() });
            }
        }
        Ok(InternetShortcut::default())
    }
    pub fn save(path: &Path, _shortcut: &InternetShortcut, url: &str) -> Result<InternetShortcut, String> {
        std::fs::write(path, format!("[InternetShortcut]\nURL={url}\n")).map_err(|e| e.to_string())?;
        Ok(InternetShortcut { url: url.to_string() })
    }
}

pub mod journal {}

pub mod jumplist {
    use std::path::{Path, PathBuf};
    pub const NEW_WINDOW_ARG: &str = "--new-window";
    pub type Category = (String, Vec<(String, PathBuf)>);
    pub fn set(_exe: &Path, _tasks: &[(&str, &str)], _categories: &[Category]) -> anyhow::Result<()> { Ok(()) }
}

pub mod jumplists {
    use std::path::PathBuf;
    #[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
    pub struct AppKey {
        pub aumid: Option<String>,
        pub exe: Option<PathBuf>,
    }
    impl AppKey {
        pub fn from_aumid(aumid: impl Into<String>) -> Self {
            AppKey { aumid: Some(aumid.into()), exe: None }
        }
        pub fn from_exe(exe: impl Into<PathBuf>) -> Self {
            AppKey { aumid: None, exe: Some(exe.into()) }
        }
        pub fn from_pin(p: &crate::dock::model::PinnedApp) -> Self {
            AppKey { aumid: p.aumid.clone(), exe: p.exe.as_ref().map(PathBuf::from) }
        }
        pub fn from_dock_app(a: &crate::dock::model::DockApp) -> Self {
            use crate::dock::model::Launch;
            let mut k = AppKey::default();
            let key = a.key.trim();
            if key.starts_with("pid:") || key.is_empty() {
            } else if key.contains('\\') || key.contains('/') {
                k.exe = Some(PathBuf::from(key));
            } else {
                k.aumid = Some(key.to_string());
            }
            if let Some(Launch::Exe { path, .. }) = &a.launch
                && k.exe.as_ref().is_none_or(|e| e.to_string_lossy().to_lowercase() == path.to_string_lossy().to_lowercase())
            {
                k.exe = Some(path.clone());
            }
            k
        }
        pub fn is_empty(&self) -> bool {
            self.aumid.is_none() && self.exe.is_none()
        }
    }

    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum Which {
        #[default]
        Unknown,
        Neither,
        Recent,
        Frequent,
        Both,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum JumpTarget {
        File(PathBuf),
        Link { program: PathBuf, arguments: String, working_dir: Option<PathBuf>, aumid: Option<String> },
        Separator,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct JumpItem {
        pub title: String,
        pub icon: Option<crate::dock::model::IconSource>,
        pub target: JumpTarget,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct JumpCategory {
        pub name: String,
        pub items: Vec<JumpItem>,
    }

    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct JumpList {
        pub tasks: Vec<JumpItem>,
        pub custom: Vec<JumpCategory>,
        pub pinned: Vec<JumpItem>,
        pub recent: Vec<JumpItem>,
        pub frequent: Vec<JumpItem>,
        pub which: Which,
    }

    impl JumpList {
        pub fn is_empty(&self) -> bool {
            self.tasks.is_empty() && self.custom.iter().all(|c| c.items.is_empty()) && self.pinned.is_empty() && self.recent.is_empty() && self.frequent.is_empty()
        }

        pub fn automatic(&self) -> &[JumpItem] {
            match self.which {
                Which::Frequent => &self.frequent,
                Which::Neither => &[],
                Which::Unknown | Which::Recent | Which::Both => &self.recent,
            }
        }
    }

    /// Reads an app's jump list. None on Linux in stage 1: no jump-list files yet.
    pub fn read(_app: &AppKey, _limit: usize) -> JumpList {
        JumpList::default()
    }

    /// Opens a jump-list entry. Not supported on Linux yet.
    pub fn open(_item: &JumpItem) -> anyhow::Result<()> {
        anyhow::bail!("not supported on Linux yet")
    }
}
pub mod keys {
    pub fn shift_down() -> bool { false }
    pub fn ctrl_down() -> bool { false }
    pub fn alt_down() -> bool { false }
    pub fn left_button_down() -> bool { false }
    pub fn shifted_char(_vk: u16) -> Option<String> { None }
    pub fn unshifted_char(_vk: u16) -> Option<String> { None }
}

pub mod libraries {
    use std::path::PathBuf;
    #[derive(Debug, Clone)]
    pub struct Library {
        pub file: PathBuf,
        pub name: String,
        pub folders: Vec<PathBuf>,
        pub default_save: Option<PathBuf>,
    }
    pub fn list() -> Vec<Library> { Vec::new() }
    pub fn load(_path: &std::path::Path) -> Option<Library> { None }
}

pub mod localized {
    use std::path::{Path, PathBuf};
    pub fn expand_env(s: &str) -> String { s.to_string() }
    pub fn is_network(p: &Path) -> bool { crate::drives::is_network_path(p) }
    pub fn is_known(_p: &Path) -> bool { false }
    // (a network place GVfs connected is "docs on nas" in the breadcrumb and the tab title, not its mount folder's
    // "smb-share:server=nas,share=docs")
    pub fn folder_label(p: &Path, _attrs: Option<u32>) -> Option<std::sync::Arc<str>> { crate::gvfs::mount_label(p).map(Into::into) }
    pub fn label_if_known(p: &Path) -> Option<std::sync::Arc<str>> { crate::gvfs::mount_label(p).map(Into::into) }
    pub fn warm<I: IntoIterator<Item = PathBuf>>(_dirs: I) -> usize { 0 }
}

pub mod menu_theme {
    pub fn set_wanted(_dark: Option<bool>) {}
}

pub mod mft {}

pub mod nameindex {
    use std::path::PathBuf;
    pub fn default_excluded_names() -> &'static [&'static str] {
        &[".git", "node_modules", "target", ".cache", "__pycache__"]
    }
    pub fn set_excluded(dirs: &[PathBuf]) { crate::indexer::set_excluded(dirs); }
}

pub mod neighbours {
    pub const ARG: &str = "--open-with-folder";
    pub fn helper_main() -> i32 { 0 }
    pub fn opens_in_packaged_app(_p: &std::path::Path) -> bool { false }
    pub fn sort_property(_k: rf_core::sort::SortKey) -> &'static str { "" }
    pub fn launch(_file: &std::path::Path, _prop: &str, _all: bool) -> anyhow::Result<()> { Ok(()) }
}

pub mod netprobe {}

pub mod network {
    pub fn restore_remembered_drives() -> Vec<(char, u32)> { Vec::new() }
    use std::path::{Path, PathBuf};
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum LinkType { Wifi, Ethernet, Other }
    #[derive(Debug, Clone)]
    pub struct Share {
        pub name: String,
        pub remark: String,
        pub printer: bool,
    }
    pub fn server_root(_p: &Path) -> Option<String> { None }
    pub fn shares(_server: &str) -> std::io::Result<Vec<Share>> { Ok(Vec::new()) }
    /// The link toward the outside and its rate in Mbit/s, as on Windows: the interface of the default route
    /// (/proc/net/route), Wi-Fi when it has a `wireless` folder in sysfs (its transmit rate from `iw`), else Ethernet's
    /// `speed`. Issue 2: Ferry's speed estimate had no link to start from on Linux.
    pub fn lan_link() -> Option<(LinkType, u32)> {
        let routes = std::fs::read_to_string("/proc/net/route").ok()?;
        let iface = default_route(&routes)?;
        let sys = Path::new("/sys/class/net").join(&iface);
        if sys.join("wireless").exists() {
            let out = std::process::Command::new("iw").args(["dev", &iface, "link"]).output().ok()?;
            return wifi_rate(&String::from_utf8_lossy(&out.stdout)).map(|m| (LinkType::Wifi, m));
        }
        let mbps = std::fs::read_to_string(sys.join("speed")).ok()?.trim().parse::<i64>().ok().filter(|m| *m > 0)?;
        let kind = if sys.join("device").exists() { LinkType::Ethernet } else { LinkType::Other };
        Some((kind, mbps.min(i64::from(u32::MAX)) as u32))
    }
    /// The interface of the first default route (destination 0.0.0.0) in /proc/net/route's text.
    fn default_route(table: &str) -> Option<String> {
        table.lines().skip(1).map(|l| l.split_whitespace().collect::<Vec<_>>()).find(|f| f.len() > 2 && f[1] == "00000000").map(|f| f[0].to_string())
    }
    /// "tx bitrate: 135.0 MBit/s ..." in `iw dev <if> link`'s text, in whole Mbit/s.
    fn wifi_rate(text: &str) -> Option<u32> {
        let rest = text.lines().find_map(|l| l.trim().strip_prefix("tx bitrate:"))?;
        let m = rest.split_whitespace().next()?.parse::<f32>().ok()?;
        (m >= 1.).then_some(m as u32)
    }
    #[cfg(test)]
    #[test]
    fn the_link_is_read_from_the_route_table_and_iw() {
        let table = "Iface\tDestination\tGateway\tFlags\nwlp3s0\t0044A8C0\t00000000\t0001\nwlp3s0\t00000000\t0144A8C0\t0003\n";
        assert_eq!(default_route(table).as_deref(), Some("wlp3s0"));
        assert_eq!(default_route("Iface\tDestination\n"), None);
        assert_eq!(wifi_rate("Connected to x\n\trx bitrate: 150.0 MBit/s\n\ttx bitrate: 135.0 MBit/s MCS 6\n"), Some(135));
        assert_eq!(wifi_rate("Not connected.\n"), None);
    }
    /// Linux: the network places GVfs has connected ("docs on nas"), in the sidebar's Network section.
    pub fn network_shortcuts() -> Vec<(String, PathBuf)> { crate::gvfs::mounts() }
    pub fn map_drive_dialog(_owner: isize) {}
    pub fn disconnect_drive_dialog(_owner: isize) {}
    /// The Windows windows the Network menu starts. Linux has none of them: the menu's items do nothing here.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum NetCmd { SharingCenter, Adapters, Settings, AdvancedSharing, AddLocation }
    pub fn run_net_command(_c: NetCmd) {}
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum SignInPlace {
        Drive(char),
        Share(String),
    }
    pub fn sign_in_place(_path: &std::path::Path) -> Option<SignInPlace> { None }
    pub fn sign_in_error(_text: &str) -> bool { false }
    pub fn sign_in_wanted(_path: &std::path::Path, _text: &str) -> bool { false }
    pub fn sign_in(_place: &SignInPlace) -> bool { false }
}

pub mod overlays {
    use std::path::Path;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    pub fn indexes(_dir: &Path, _names: Vec<String>, _cancel: Arc<AtomicBool>) -> Vec<(String, i32)> { Vec::new() }
    pub fn picture(_index: i32, _size: u32) -> Option<crate::thumbs::Bgra> { None }
}

pub mod pkgverbs {
    use std::path::PathBuf;
    #[derive(Debug, Clone)]
    pub struct IconSpec {
        pub path: PathBuf,
        pub index: Option<i32>,
    }
    #[derive(Debug, Clone)]
    pub struct Shown {
        pub id: usize,
        pub title: String,
        pub icon: Option<IconSpec>,
        pub enabled: bool,
        pub sub: Vec<Shown>,
        pub family: String,
    }
    pub fn is_windows_terminal_family(_family: &str) -> bool { false }
    pub fn for_items(_paths: &[PathBuf], _background: bool) -> Vec<Shown> { Vec::new() }
    pub fn invoke(_id: usize) -> anyhow::Result<()> { Ok(()) }
    pub fn load_icon(_spec: &IconSpec, _size: u32) -> Option<crate::thumbs::Bgra> { None }
}

pub mod press_activate {
    pub fn install(_hwnd: isize) {}
    pub fn press_on_item() {}
}

pub mod preview_host {
    use std::path::Path;
    #[derive(Debug, Clone, Copy, Default)]
    pub struct Colors { pub background: u32, pub text: u32 }
    #[derive(Debug, Clone, Copy, PartialEq, Default)]
    pub struct MediaState {
        pub playing: bool,
        pub position: f64,
        pub duration: f64,
    }
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum MediaEvent { Playing(bool), DoubleClick }
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum HandlerLookup {
        Found(u32),
        None,
        EmptyKey { ext: String },
        Unregistered { ext: String, clsid: String },
    }
    pub fn handler_for(_path: &Path) -> Option<u32> { None }
    pub fn lookup_handler(_path: &Path) -> HandlerLookup { HandlerLookup::None }
    pub fn is_playable(_path: &Path) -> bool { false }
    pub fn mf_decodes(_codec: &str) -> bool { false }
    pub fn begin_show(_hwnd: isize) -> u64 { 0 }
    pub fn show_gen(_epoch: u64, _hwnd: isize, _path: &Path, _rect: [i32; 4], _colors: &Colors) -> bool { false }
    pub fn reposition(_rect: [i32; 4]) {}
    pub fn hide() {}
    pub fn release_paths(_paths: &[std::path::PathBuf], _limit: std::time::Duration) -> bool { true }
    pub fn detach_for_hide() {}
    pub fn hide_for_owner(_hwnd: isize) {}
    pub fn detach_from(_hwnd: isize) {}
    pub fn set_media_events(_cb: impl Fn(MediaEvent) + Send + 'static) {}
    pub fn media_play(_hwnd: isize, _path: &Path, _rect: Option<[i32; 4]>) {}
    pub fn media_play_from(_hwnd: isize, _path: &Path, _rect: Option<[i32; 4]>, _from: Option<f64>) {}
    pub fn media_pause() {}
    pub fn media_toggle() -> Option<bool> { None }
    pub fn media_seek(_fraction: f64) {}
    pub fn media_reposition(_rect: [i32; 4]) {}
    pub fn media_state() -> Option<MediaState> { None }
    pub fn media_set_sound(_volume: f32, _muted: bool) {}
}

pub mod propcols {
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    use std::time::Duration;
    use rf_core::propcols::{PropCell, PropKind};

    pub const COMMENT: &str = "System.Comment";
    pub const LINK_TARGET: &str = "System.Link.TargetParsingPath";

    #[derive(Debug, Clone)]
    pub struct PropInfo {
        pub canonical: String,
        pub display: String,
        pub kind: PropKind,
        pub default_width: u16,
        pub multiple: bool,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Listing { Viewable, Column }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum ReadFail { Timeout, Unavailable, OnlineOnly }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum BatchEnd { Finished, Cancelled, Stalled }

    pub trait PropSource: Send + Sync {
        fn read(&self, path: &Path, names: &[Arc<str>]) -> Result<Vec<PropCell>, ReadFail>;
    }

    pub struct SystemSource;
    impl SystemSource {
        pub fn new(_limit: Duration) -> Self { Self }
        pub fn with_flags(_limit: Duration, _flags: i32) -> Self { Self }
    }
    impl PropSource for SystemSource {
        fn read(&self, _path: &Path, _names: &[Arc<str>]) -> Result<Vec<PropCell>, ReadFail> {
            Err(ReadFail::Unavailable)
        }
    }

    #[derive(Debug, Clone)]
    pub struct QueueJob {
        pub path: PathBuf,
        pub size: u64,
        pub modified_ms: i64,
    }

    pub struct Done {
        pub job: QueueJob,
        pub names: Arc<[Arc<str>]>,
        pub result: Result<Vec<PropCell>, ReadFail>,
    }

    pub struct ReadQueue;
    impl ReadQueue {
        pub fn new(_src: Arc<dyn PropSource>, _sink: impl Fn(Done) + Send + Sync + 'static) -> Self { Self }
        pub fn replace(&self, _names: Arc<[Arc<str>]>, _jobs: Vec<QueueJob>) {}
        pub fn clear(&self) {}
        pub fn waiting(&self) -> usize { 0 }
        pub fn paused(&self) -> bool { false }
    }

    pub fn list_properties(_which: Listing) -> Vec<PropInfo> { Vec::new() }
    pub fn describe(names: &[Arc<str>]) -> Vec<Option<PropInfo>> { vec![None; names.len()] }
    pub fn read_batch<T>(
        _src: &dyn PropSource,
        _jobs: impl IntoIterator<Item = (T, PathBuf)>,
        _names: &[Arc<str>],
        _cancel: &AtomicBool,
        _on_result: impl FnMut(T, Result<Vec<PropCell>, ReadFail>),
    ) -> BatchEnd {
        BatchEnd::Finished
    }
}

pub mod recycle_settings {
    // (Linux's trash asks nothing of its own: rustyfiles' setting decides)
    pub fn windows_asks_before_recycling() -> bool { false }
    pub struct SystemBinSettings;
    impl rf_core::recycle_bin::BinSettingsStore for SystemBinSettings {
        fn read(&self) -> anyhow::Result<rf_core::recycle_bin::BinSettings> {
            Ok(rf_core::recycle_bin::BinSettings {
                volumes: Vec::new(),
                confirm_delete: false,
                confirm_locked: true,
            })
        }
        fn write(&self, _changes: &rf_core::recycle_bin::Changes) -> anyhow::Result<()> {
            Ok(())
        }
    }
}

pub mod removal {
    pub fn start(_on_eject: impl Fn(char, std::sync::mpsc::Sender<()>) + Send + 'static) {}
    pub fn on_stayed(_f: impl Fn(char) + Send + Sync + 'static) {}
}

pub mod scrollbars {
    pub fn always_shown() -> bool { false }
}

pub mod security {
    use std::ffi::CStr;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    use std::path::Path;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Right { Full, Modify, ReadExecute, List, Read, Write, Special }
    pub const RIGHTS: [Right; 7] = [Right::Full, Right::Modify, Right::ReadExecute, Right::List, Right::Read, Right::Write, Right::Special];
    #[derive(Debug, Clone, Default)]
    pub struct Entry {
        pub name: String,
        pub sid: String,
        pub allow: u32,
        pub deny: u32,
    }
    #[derive(Debug, Clone, Default)]
    pub struct Security {
        pub owner: Option<String>,
        pub group: Option<String>,
        pub uid: u32,
        pub gid: u32,
        pub mode: u32,
        pub entries: Vec<Entry>,
        pub null_dacl: bool,
        pub protected: bool,
    }

    fn user_name(uid: u32) -> String {
        unsafe {
            let pw = libc::getpwuid(uid as libc::uid_t);
            if !pw.is_null() && !(*pw).pw_name.is_null() {
                if let Ok(s) = CStr::from_ptr((*pw).pw_name).to_str() {
                    return format!("{s} ({uid})");
                }
            }
        }
        format!("uid:{uid}")
    }

    fn group_name(gid: u32) -> String {
        unsafe {
            let gr = libc::getgrgid(gid as libc::gid_t);
            if !gr.is_null() && !(*gr).gr_name.is_null() {
                if let Ok(s) = CStr::from_ptr((*gr).gr_name).to_str() {
                    return format!("{s} ({gid})");
                }
            }
        }
        format!("gid:{gid}")
    }

    /// Formats a POSIX mode bitmask as e.g. `rwxr-xr-x (0755)`. The setuid, setgid and sticky bits show the way `ls -l` writes
    /// them: an `s` or `t` in the place of the `x` they sit on, a capital letter when that `x` is not set (`rwsr-xr-x`, `rwxrwxrwt`).
    pub fn format_mode(mode: u32) -> String {
        let bits = mode & 0o7777;
        let mut s = String::with_capacity(9);
        // (the shift of the class's three bits, the special bit that takes the place of its `x`, the letter when `x` is set)
        for (shift, special, letter) in [(6, 0o4000, 's'), (3, 0o2000, 's'), (0, 0o1000, 't')] {
            s.push(if bits & (4 << shift) != 0 { 'r' } else { '-' });
            s.push(if bits & (2 << shift) != 0 { 'w' } else { '-' });
            let x = bits & (1 << shift) != 0;
            s.push(match (bits & special != 0, x) {
                (true, true) => letter,
                (true, false) => letter.to_ascii_uppercase(),
                (false, true) => 'x',
                (false, false) => '-',
            });
        }
        format!("{s} ({bits:04o})")
    }

    #[cfg(test)]
    mod tests {
        use super::format_mode;

        #[test]
        fn the_nine_permission_bits_read_like_ls() {
            assert_eq!(format_mode(0o755), "rwxr-xr-x (0755)");
            assert_eq!(format_mode(0o644), "rw-r--r-- (0644)");
            assert_eq!(format_mode(0), "--------- (0000)");
            // the file type bits of st_mode are not part of the permissions
            assert_eq!(format_mode(0o100644), "rw-r--r-- (0644)");
        }

        #[test]
        fn setuid_setgid_and_sticky_take_the_place_of_x() {
            assert_eq!(format_mode(0o4755), "rwsr-xr-x (4755)", "passwd: setuid with x");
            assert_eq!(format_mode(0o4644), "rwSr--r-- (4644)", "setuid without x is a capital S");
            assert_eq!(format_mode(0o2755), "rwxr-sr-x (2755)");
            assert_eq!(format_mode(0o2745), "rwxr-Sr-x (2745)");
            assert_eq!(format_mode(0o1777), "rwxrwxrwt (1777)", "/tmp");
            assert_eq!(format_mode(0o1776), "rwxrwxrwT (1776)");
            assert_eq!(format_mode(0o7777), "rwsrwsrwt (7777)");
        }
    }

    pub fn read(path: &Path) -> anyhow::Result<Security> {
        let m = std::fs::metadata(path)?;
        let uid = m.uid();
        let gid = m.gid();
        let mode = m.mode() & 0o7777;
        Ok(Security {
            owner: Some(user_name(uid)),
            group: Some(group_name(gid)),
            uid,
            gid,
            mode,
            entries: Vec::new(),
            null_dacl: false,
            protected: false,
        })
    }

    pub fn set_mode(path: &Path, mode: u32) -> anyhow::Result<()> {
        let perms = std::fs::Permissions::from_mode(mode & 0o7777);
        std::fs::set_permissions(path, perms)?;
        Ok(())
    }

    pub fn ticks(_mask: u32, _is_dir: bool) -> Vec<Right> { Vec::new() }
}

pub mod sendto {
    use std::path::PathBuf;
    #[derive(Debug, Clone)]
    pub struct Target {
        pub name: String,
        pub path: PathBuf,
    }
    pub fn folder() -> Option<PathBuf> { None }
    pub fn targets() -> Vec<Target> { Vec::new() }
    /// Linux has no SendTo folder ([`targets`] is empty): what the menu's "Send to" offers here are the removable and network
    /// drives, folders, and the items are copied into the one clicked. A name that is taken there keeps both (Windows' drop asks
    /// first; with no one to ask, nothing on the stick is replaced). It did nothing and said nothing before.
    pub fn send(_owner: isize, target: &std::path::Path, paths: &[PathBuf]) -> anyhow::Result<()> {
        use std::sync::Arc;
        use std::sync::atomic::AtomicBool;
        anyhow::ensure!(target.is_dir(), "{} is no folder to copy into", target.display());
        let mut tracker = crate::fileops::Tracker::new(Box::new(|_, _, _| {}), Arc::new(AtomicBool::new(false)));
        tracker.ask = Some(Box::new(|conflicts| Some(vec![crate::fastcopy::Resolve::KeepBoth; conflicts.len()])));
        crate::ops::transfer(crate::fileops::Transfer::Copy, paths, target, &tracker)?;
        Ok(())
    }
    pub fn drop_on(_owner: isize, _target: &std::path::Path, _paths: &[PathBuf]) -> anyhow::Result<()> {
        anyhow::bail!("drop_on not implemented on Linux yet")
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn sending_copies_into_the_drive_and_a_taken_name_keeps_both() {
            let root = std::env::temp_dir().join(format!("rf-sendto-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            let (here, stick) = (root.join("here"), root.join("stick"));
            std::fs::create_dir_all(here.join("folder")).unwrap();
            std::fs::create_dir_all(&stick).unwrap();
            std::fs::write(here.join("a.txt"), b"new").unwrap();
            std::fs::write(here.join("folder/inner.txt"), b"x").unwrap();
            std::fs::write(stick.join("a.txt"), b"old").unwrap();
            super::send(0, &stick, &[here.join("a.txt"), here.join("folder")]).unwrap();
            // the stick's own a.txt is kept, the sent one is beside it; the originals stay
            assert_eq!(std::fs::read(stick.join("a.txt")).unwrap(), b"old");
            let names: Vec<String> = std::fs::read_dir(&stick).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
            assert_eq!(names.len(), 3, "{names:?}");
            assert!(stick.join("folder/inner.txt").exists() && here.join("a.txt").exists());
            assert!(super::send(0, &stick.join("a.txt"), &[here.join("a.txt")]).is_err());
            std::fs::remove_dir_all(&root).unwrap();
        }
    }
}

pub mod settingscat {
    use std::path::Path;
    use std::sync::Arc;
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Launch {
        Page(String),
        Control(String),
        Command(String),
        Shell(String),
    }
    impl Launch {
        pub fn encode(&self) -> String { String::new() }
        pub fn decode(_s: &str) -> Option<Launch> { None }
        pub fn is_classic(&self) -> bool { false }
    }
    #[derive(Debug, Clone)]
    pub struct Entry {
        pub name: String,
        pub place: String,
        pub keywords: String,
        pub launch: Launch,
    }
    pub fn get_or_start(_cache_dir: &Path) -> Option<Arc<Vec<Entry>>> { None }
    pub fn open(_l: &Launch) -> anyhow::Result<()> { Ok(()) }
}

pub mod share {
    use std::path::PathBuf;
    pub struct Prepared;
    pub fn prepare(_paths: &[PathBuf]) -> anyhow::Result<Prepared> {
        anyhow::bail!("Windows share sheet is not available on Linux")
    }
    pub fn show(_hwnd: isize, _items: Prepared, _title: &str) -> anyhow::Result<()> { Ok(()) }
}

pub mod shell_switch {
    use std::path::{Path, PathBuf};
    pub fn is_on(_guard: &Path) -> bool { false }
    pub fn set(_guard: &Path, _on: bool) -> anyhow::Result<()> { Ok(()) }
    pub fn guard_next_to(_exe: &Path) -> Option<PathBuf> { None }
    pub fn has_shell_app_runtime() -> bool { false }
    pub fn explorer_is_shell() -> bool { false }
    pub fn guard_running() -> bool { false }
    pub fn allow_ctrl_c() {}
    pub fn start_guard(_guard: &Path) -> std::io::Result<()> { Ok(()) }
    pub fn undo_for_uninstall() -> bool { false }
}

pub mod shell_window {
    use std::path::{Path, PathBuf};
    use std::time::Duration;
    pub fn wait_for_select(_dir: &Path, _timeout: Duration) -> Option<PathBuf> { None }
}

pub mod shellfolder {
    use std::path::PathBuf;
    pub const THIS_PC: &str = "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}";
    pub const NETWORK: &str = "::{F02C1A0D-BE21-4350-88B0-7367FC96EF3C}";
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Place {
        pub parsing: String,
        pub name: String,
        pub fs_path: Option<PathBuf>,
    }
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct ShellChild {
        pub name: String,
        pub parsing: String,
        pub is_folder: bool,
        pub fs_path: Option<PathBuf>,
        pub size: Option<u64>,
        pub modified_ms: Option<i64>,
        pub created_ms: Option<i64>,
    }
    pub fn is_namespace_name(_s: &str) -> bool { false }
    pub fn browsable(_s: &str) -> Option<Place> { None }
    pub fn display_name(_parsing: &str) -> Option<String> { None }
    pub fn parent(_parsing: &str) -> Option<Place> { None }
    pub fn devices() -> Vec<ShellChild> { Vec::new() }
    pub fn list(_parsing: &str, _cancel: &dyn Fn() -> bool, _on_batch: &mut dyn FnMut(Vec<ShellChild>)) -> anyhow::Result<usize> { Ok(0) }
    pub fn to_lines(_children: &[ShellChild]) -> String { String::new() }
    pub fn from_lines(_s: &str) -> Vec<ShellChild> { Vec::new() }
    pub fn copy_out(_sources: &[String], _dest: &std::path::Path) -> anyhow::Result<bool> { Ok(false) }
    pub fn open(_parsing: &str) -> anyhow::Result<()> { Ok(()) }
    pub fn last_segment(parsing: &str) -> &str { parsing.rsplit('/').next().unwrap_or(parsing) }
}

pub mod shellhost {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum ShellMode {
        Beside,
        Shell,
    }
    pub mod mode {
        pub use super::ShellMode;
        pub fn detect() -> ShellMode { ShellMode::Beside }
    }
    pub mod ready {
        pub const VAR: &str = "RUSTYFILES_SHELL_READY_EVENT";
        pub fn signal_if_asked() -> Result<bool, String> { Ok(false) }
    }
    pub mod appcmd {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Shell {
            Explorer,
            Foreign,
            Nobody,
        }
        /// Who owns the shell window now. On Linux stage 1 nobody does.
        pub fn shell_now() -> Shell { Shell::Nobody }
    }
    pub mod shellhook {
        /// Tells where each minimized window's icon is. No-op on Linux in stage 1.
        pub fn set_min_targets(_island: u32, _targets: Vec<(isize, [i32; 4])>) {}
    }
}

pub mod shortcut {
    use std::path::{Path, PathBuf};
    #[derive(Debug, Clone, Default, PartialEq, Eq)]
    pub struct ShortcutInfo {
        pub target: PathBuf,
        pub args: String,
        pub working_dir: PathBuf,
        pub icon: String,
        pub icon_index: i32,
    }
    #[derive(Debug, Clone, Default, PartialEq, Eq)]
    pub struct Details {
        pub target: String,
        pub args: String,
        pub working_dir: String,
        pub comment: String,
        pub show: i32,
        pub hotkey: u16,
        pub icon: String,
        pub icon_index: i32,
        pub run_as_admin: bool,
    }
    pub fn resolve(path: &Path) -> anyhow::Result<ShortcutInfo> {
        let target = std::fs::read_link(path)?;
        Ok(ShortcutInfo { target, ..Default::default() })
    }
    pub fn create(link_path: &Path, target: &Path) -> anyhow::Result<()> {
        std::os::unix::fs::symlink(target, link_path)?;
        Ok(())
    }
    pub fn create_for_item(_link_path: &Path, _item: &str) -> anyhow::Result<()> {
        anyhow::bail!("not supported on Linux yet")
    }
    pub fn details(_path: &Path) -> anyhow::Result<Details> { Ok(Details::default()) }
    pub fn save(_path: &Path, _d: &Details) -> anyhow::Result<()> { Ok(()) }
    pub fn hotkey_text(_hotkey: u16) -> String { String::new() }
    pub fn is_access_denied(_err: &anyhow::Error) -> bool { false }
}

pub mod signature {
    use std::path::Path;
    #[derive(Debug, Clone, Default)]
    pub struct Signature {
        pub signer: String,
        pub issuer: String,
        pub digest: String,
        pub timestamp_ms: Option<i64>,
    }
    #[derive(Debug, Clone)]
    pub struct Signatures {
        pub list: Vec<Signature>,
        pub verdict: Result<(), String>,
    }
    impl Default for Signatures {
        fn default() -> Self { Self { list: Vec::new(), verdict: Ok(()) } }
    }
    pub fn read(_path: &Path) -> Option<Signatures> { None }
}

pub mod snip {}

/// Windows' Smart App Control (issue 4165); there is none on Linux.
pub mod smart_app_control {
    pub fn is_on() -> bool {
        false
    }
}

pub mod sound {
    pub fn notify() {}
    pub fn error() {}
}

pub mod startup {}

pub mod statepipe {
    use std::time::Duration;
    pub fn pipe_name() -> String { String::new() }
    pub fn serve(_answer: impl Fn() -> String + Send + 'static) -> bool { false }
    pub fn ask(_wait: Duration) -> Option<String> { None }
}

pub mod stayup {
    /// Asks a minimized window to come back. False on Linux in stage 1.
    pub fn bring_back(_hwnd: isize) -> bool { false }
    pub fn forget(_hwnd: isize) {}
}

pub mod switcher {
    pub mod layout {
        pub fn fit_picture(src: (i32, i32), boxr: crate::dock::layout::Rect) -> crate::dock::layout::Rect {
            if src.0 <= 0 || src.1 <= 0 {
                return boxr;
            }
            let k = (boxr.width() as f32 / src.0 as f32).min(boxr.height() as f32 / src.1 as f32).min(1.0);
            let (w, h) = (((src.0 as f32 * k).round() as i32).max(1), ((src.1 as f32 * k).round() as i32).max(1));
            crate::dock::layout::Rect::from_xywh(boxr.left + (boxr.width() - w) / 2, boxr.top + (boxr.height() - h) / 2, w, h)
        }
    }
    pub mod activate {
        pub trait ActivateOps {}
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Outcome { Done, Gone, Flashed }
        pub struct Win32Ops;
        impl ActivateOps for Win32Ops {}
        pub fn activate(_ops: &mut dyn ActivateOps, _hwnd: isize) -> Outcome { Outcome::Gone }
    }
    pub mod source {
        use std::path::PathBuf;
        pub fn exe_of(_pid: u32) -> Option<PathBuf> { None }
        pub fn is_on_current_virtual_desktop(_h: isize) -> bool { true }
    }
    pub mod thumbs {
        use crate::dock::layout::Rect;
        /// What the picture of a card is.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Picture {
            Live(Rect),
            Icon,
        }
        pub trait ThumbApi {
            fn register(&mut self, dest: isize, source: isize) -> anyhow::Result<isize>;
            fn source_size(&mut self, thumb: isize) -> Option<(i32, i32)>;
            fn place(&mut self, thumb: isize, rect: Rect) -> anyhow::Result<()>;
            fn unregister(&mut self, thumb: isize);
        }
        pub struct Dwm;
        impl ThumbApi for Dwm {
            fn register(&mut self, _dest: isize, _source: isize) -> anyhow::Result<isize> { anyhow::bail!("not supported on Linux yet") }
            fn source_size(&mut self, _thumb: isize) -> Option<(i32, i32)> { None }
            fn place(&mut self, _thumb: isize, _rect: Rect) -> anyhow::Result<()> { anyhow::bail!("not supported on Linux yet") }
            fn unregister(&mut self, _thumb: isize) {}
        }
        pub const MIN_SOURCE: i32 = 64;
        pub fn usable_size(size: Option<(i32, i32)>, minimized: bool) -> Option<(i32, i32)> {
            let (w, h) = size?;
            if w <= 0 || h <= 0 || (minimized && (w < MIN_SOURCE || h < MIN_SOURCE)) { None } else { Some((w, h)) }
        }
        pub fn probe_size<A: ThumbApi>(_api: &mut A, _dest: isize, _source: isize, _minimized: bool) -> Option<(i32, i32)> {
            None
        }
        pub struct ThumbSet<A: ThumbApi> {
            api: A,
            _dest: isize,
            origin: (i32, i32),
            registered: Vec<isize>,
        }
        impl<A: ThumbApi> ThumbSet<A> {
            pub fn new(api: A, dest: isize) -> ThumbSet<A> {
                ThumbSet { api, _dest: dest, origin: (0, 0), registered: Vec::new() }
            }
            pub fn with_origin(mut self, origin: (i32, i32)) -> ThumbSet<A> {
                self.origin = origin;
                self
            }
            pub fn show(&mut self, cards: &[(isize, bool, Rect)]) -> Vec<Picture> {
                let _ = &self.api;
                let _ = self.origin;
                cards.iter().map(|_| Picture::Icon).collect()
            }
            pub fn count(&self) -> usize { self.registered.len() }
            pub fn clear(&mut self) { for t in self.registered.drain(..) { self.api.unregister(t); } }
        }
        impl<A: ThumbApi> Drop for ThumbSet<A> {
            fn drop(&mut self) { self.clear(); }
        }
    }
}

pub mod syncroots {
    use std::path::PathBuf;
    #[derive(Debug, Clone)]
    pub struct SyncRoot {
        pub id: String,
        pub name: String,
        pub path: PathBuf,
    }
    impl SyncRoot {
        pub fn shell_item(&self) -> Option<String> { None }
    }
    pub fn list() -> Vec<SyncRoot> { Vec::new() }
    pub fn pinned_folders() -> Vec<SyncRoot> { Vec::new() }
    pub fn without_root_items(pinned: Vec<SyncRoot>, roots: &[SyncRoot]) -> Vec<SyncRoot> {
        pinned.into_iter().filter(|p| !roots.iter().any(|r| r.path == p.path)).collect()
    }
}

pub mod sysparams {
    pub fn client_area_animation() -> bool { true }
    pub fn snap_to_default_button() -> bool { false }
    pub fn put_pointer_in(_hwnd: isize, _x: i32, _y: i32) -> bool { false }
}


pub mod taskbar_autohide {
    pub const NOTE_FILE: &str = "taskbar-autohide-before";
}
pub mod taskbar_hide {
    use std::path::{Path, PathBuf};
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Fault {
        GuardMissing,
        GuardNotConfirmed,
        GuardLost,
        RecordNotSaved,
    }
    pub fn guard_next_to_exe() -> PathBuf { PathBuf::from("rustyfiles-shellguard") }
    pub fn stale_record_present(_state_dir: &Path) -> bool { false }
}

pub mod taskbar_progress {
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub enum State { None, Busy, Normal(f32), Paused(f32), Error(f32) }
    pub fn set(_hwnd: isize, _state: State) {}
}

pub mod tasklist {
    use std::path::PathBuf;

    /// One taskbar button's window, as the dock sees it.
    #[derive(Clone, Debug)]
    pub struct Task {
        pub hwnd: isize,
        pub title: String,
        pub pid: u32,
        pub exe: Option<PathBuf>,
        pub app_id: Option<String>,
        pub minimized: bool,
        pub relaunch: Option<Relaunch>,
    }

    /// What a window asks the taskbar to start for it instead of its own program.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Relaunch {
        pub program: PathBuf,
        pub args: String,
        pub name: Option<String>,
        pub icon: Option<(PathBuf, i32)>,
    }

    impl Task {
        pub fn group(&self) -> String {
            match (&self.app_id, &self.exe) {
                (Some(id), _) => id.to_lowercase(),
                (None, Some(exe)) => exe.to_string_lossy().to_lowercase(),
                (None, None) => format!("pid:{}", self.pid),
            }
        }
    }

    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Changes {
        pub list: bool,
        pub titles: bool,
        pub active: bool,
    }

    pub struct TaskWatch;

    pub fn tasks() -> Vec<Task> { Vec::new() }
    pub fn tasks_on(_all_desktops: bool) -> Vec<Task> { Vec::new() }
    pub fn grouped(tasks: Vec<Task>) -> Vec<(String, Vec<Task>)> {
        let mut out: Vec<(String, Vec<Task>)> = Vec::new();
        for t in tasks {
            let key = t.group();
            match out.iter_mut().find(|(k, _)| *k == key) {
                Some((_, v)) => v.push(t),
                None => out.push((key, vec![t])),
            }
        }
        out
    }
    pub fn process_exe_path(_pid: u32) -> Option<PathBuf> { None }
    pub fn icon_resource(_text: &str) -> Option<(PathBuf, i32)> { None }
    pub fn style_is_task(has_owner: bool, ex_style: u32) -> bool {
        const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
        const WS_EX_APPWINDOW: u32 = 0x0004_0000;
        const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
        let tool = ex_style & WS_EX_TOOLWINDOW != 0;
        let no_activate = ex_style & WS_EX_NOACTIVATE != 0;
        if tool && no_activate {
            return false;
        }
        if ex_style & WS_EX_APPWINDOW != 0 {
            return true;
        }
        !has_owner && !tool && !no_activate
    }
    pub fn relaunch_of(_command: &str, _name: Option<String>) -> Option<Relaunch> { None }
    pub fn watch(_on_change: impl Fn(Changes) + Send + 'static) -> anyhow::Result<TaskWatch> { Ok(TaskWatch) }
}


pub mod tray {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum TrayEvent { Open, NewWindow, Settings, Quit }
    #[derive(Debug, Clone, Default)]
    pub struct Labels {
        pub tooltip: String,
        pub open: String,
        pub new_window: String,
        pub settings: String,
        pub quit: String,
    }
    pub fn set_handler(_f: impl Fn(TrayEvent) + Send + 'static) {}
    pub fn show(_labels: Labels) {}
    pub fn hide() {}
    pub fn set_icon_file(_file: Option<&str>) {}
    pub fn set_icon_resource(_id: u16) {}
    pub fn notify(title: &str, body: &str) {
        let _ = std::process::Command::new("notify-send").args(["--app-name=RustyFiles", title, body]).spawn();
    }
}

pub mod tray_wire {
    use std::fmt;

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
    pub struct Point {
        pub x: i32,
        pub y: i32,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
    pub struct Rect {
        pub left: i32,
        pub top: i32,
        pub right: i32,
        pub bottom: i32,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub struct WireGuid(pub [u8; 16]);

    impl WireGuid {
        pub fn is_zero(&self) -> bool {
            self.0 == [0u8; 16]
        }
        pub fn from_parts(d1: u32, d2: u16, d3: u16, d4: [u8; 8]) -> WireGuid {
            let mut b = [0u8; 16];
            b[0..4].copy_from_slice(&d1.to_le_bytes());
            b[4..6].copy_from_slice(&d2.to_le_bytes());
            b[6..8].copy_from_slice(&d3.to_le_bytes());
            b[8..16].copy_from_slice(&d4);
            WireGuid(b)
        }
    }

    impl Default for WireGuid {
        fn default() -> Self {
            WireGuid([0; 16])
        }
    }

    impl fmt::Display for WireGuid {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            let b = &self.0;
            write!(
                f,
                "{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
                u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                u16::from_le_bytes([b[4], b[5]]),
                u16::from_le_bytes([b[6], b[7]]),
                b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
            )
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
    pub enum IconVersion {
        #[default]
        V0,
        V3,
        V4,
    }

    impl IconVersion {
        pub fn from_raw(v: u32) -> Option<IconVersion> {
            match v {
                0 => Some(IconVersion::V0),
                3 => Some(IconVersion::V3),
                4 => Some(IconVersion::V4),
                _ => None,
            }
        }
        pub fn raw(self) -> u32 {
            match self {
                IconVersion::V0 => 0,
                IconVersion::V3 => 3,
                IconVersion::V4 => 4,
            }
        }
        pub fn at_least_v3(self) -> bool {
            !matches!(self, IconVersion::V0)
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum IconKey {
        Guid(WireGuid),
        Wnd { hwnd: u32, uid: u32 },
    }

    pub fn sign_extend_handle(h: u32) -> isize {
        h as i32 as isize
    }

    pub mod click {
        use super::{IconVersion, Point};

        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum HostEvent {
            LeftClick,
            DoubleClick,
            RightClick,
            MiddleClick,
            HoverIn,
            HoverMove,
            HoverOut,
            KeyboardSelect,
            ContextMenuKey,
            BalloonShown,
            BalloonHidden,
            BalloonTimedOut,
            BalloonClicked,
        }

        #[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
        pub struct ClickOptions {
            pub rich_popups: bool,
        }

        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub struct IconRef {
            pub uid: u32,
            pub version: IconVersion,
        }
    }
}

pub mod trayhost {
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};

    use super::tray_wire::{self, click::HostEvent, IconKey, IconVersion, Rect as WireRect, WireGuid};

    pub const MAX_ICONS: usize = 256;
    pub const MAX_ICON_PX: u32 = 64;

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
    pub struct IconId(pub u64);

    #[derive(Clone, PartialEq, Eq)]
    pub struct IconBitmap {
        pub width: u32,
        pub height: u32,
        pub bgra: Vec<u8>,
    }
    impl IconBitmap {
        pub fn new(width: u32, height: u32, bgra: Vec<u8>) -> Option<IconBitmap> {
            let ok = (1..=MAX_ICON_PX).contains(&width) && (1..=MAX_ICON_PX).contains(&height) && bgra.len() == (width * height * 4) as usize;
            ok.then_some(IconBitmap { width, height, bgra })
        }
    }
    impl std::fmt::Debug for IconBitmap {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            write!(f, "IconBitmap({}x{})", self.width, self.height)
        }
    }

    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Changes(pub u8);
    impl Changes {
        pub const IMAGE: u8 = 1;
        pub const TIP: u8 = 2;
        pub const STATE: u8 = 4;
        pub const VERSION: u8 = 8;
        pub const CALLBACK: u8 = 16;
        pub const OWNER: u8 = 32;
        pub fn has(self, bit: u8) -> bool { self.0 & bit != 0 }
        pub fn is_empty(self) -> bool { self.0 == 0 }
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Balloon {
        pub seq: u64,
        pub title: String,
        pub text: String,
        pub at_ms: u64,
    }

    #[derive(Clone, Debug)]
    pub struct TrayIcon {
        pub id: IconId,
        pub key: IconKey,
        pub hwnd: u32,
        pub uid: u32,
        pub callback: Option<u32>,
        pub version: IconVersion,
        pub version_known: bool,
        pub tip: String,
        pub state: u32,
        pub image: Option<Arc<IconBitmap>>,
        pub owner_pid: u32,
        pub owner_exe: String,
        pub added_seq: u64,
        pub generation: u64,
        pub image_generation: u64,
        pub balloon: Option<Balloon>,
    }

    impl TrayIcon {
        pub fn hidden(&self) -> bool { self.state & 0x80 != 0 }
        pub fn shared_icon(&self) -> bool { self.state & 0x8000 != 0 }
        pub fn hwnd_handle(&self) -> isize { tray_wire::sign_extend_handle(self.hwnd) }
    }

    #[derive(Clone, Debug, Default)]
    pub struct Snapshot {
        pub generation: u64,
        pub icons: Vec<TrayIcon>,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum TrayEvent {
        Added(IconId),
        Changed(IconId, Changes),
        Removed(IconId),
        Balloon(IconId),
    }

    pub type OwnerRef = (isize, u32);

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct ClickRequest {
        pub id: IconId,
        pub event: HostEvent,
        pub cursor: tray_wire::Point,
        pub icon_top_left: tray_wire::Point,
        pub opts: tray_wire::click::ClickOptions,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ClickOutcome {
        Sent(usize),
        UnknownIcon,
        NoCallback,
        OwnerGone,
        OwnerChanged,
        Failed { sent: usize },
    }

    #[derive(Default)]
    pub(crate) struct ViewState {
        pub icons: Vec<TrayIcon>,
        pub next_id: u64,
        pub generation: u64,
        pub owners: HashMap<IconId, OwnerRef>,
        pub rects: HashMap<IconId, WireRect>,
        pub fallback: Option<WireRect>,
        pub log_only: bool,
    }

    #[derive(Clone, Default)]
    pub struct TrayView {
        pub(crate) state: Arc<Mutex<ViewState>>,
    }

    impl TrayView {
        pub fn log_only(&self) -> bool {
            self.state.lock().unwrap_or_else(|p| p.into_inner()).log_only
        }
        pub fn snapshot(&self) -> Snapshot {
            let st = self.state.lock().unwrap_or_else(|p| p.into_inner());
            Snapshot { generation: st.generation, icons: st.icons.clone() }
        }
        pub fn click_expecting(&self, req: &ClickRequest, expect: OwnerRef) -> ClickOutcome {
            let st = self.state.lock().unwrap_or_else(|p| p.into_inner());
            let Some(icon) = st.icons.iter().find(|i| i.id == req.id) else { return ClickOutcome::UnknownIcon };
            let owner = (icon.hwnd_handle(), icon.owner_pid);
            if owner != expect {
                return ClickOutcome::OwnerChanged;
            }
            if icon.callback.is_none() {
                return ClickOutcome::NoCallback;
            }
            ClickOutcome::Sent(1)
        }
        pub fn set_icon_rects(&self, rects: &[(IconId, WireRect)]) {
            let mut st = self.state.lock().unwrap_or_else(|p| p.into_inner());
            st.rects = rects.iter().copied().collect();
        }
        pub fn set_fallback_rect(&self, rect: Option<WireRect>) {
            self.state.lock().unwrap_or_else(|p| p.into_inner()).fallback = rect;
        }
    }

    pub mod own_icons {
        use crate::tray_wire::WireGuid;

        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum SystemIcon {
            Volume,
            Network,
            Power,
        }

        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub struct OwnButtons {
            pub volume: bool,
            pub network: bool,
            pub power: bool,
        }

        pub const SECURITY_PROGRAM: &str = "SecurityHealthSystray.exe";

        pub fn is_security_program(owner: Owner<'_>, windows_dir: &str) -> bool {
            let named = |s: &str| s.replace('/', "\\").rsplit('\\').next().is_some_and(|f| f.trim().eq_ignore_ascii_case(SECURITY_PROGRAM));
            match owner {
                Owner::Path(p) => below_dir(p, windows_dir) && named(p),
                Owner::Name(n) => named(n),
                Owner::Unknown => false,
            }
        }

        impl OwnButtons {
            pub fn shows(self, icon: SystemIcon) -> bool {
                match icon {
                    SystemIcon::Volume => self.volume,
                    SystemIcon::Network => self.network,
                    SystemIcon::Power => self.power,
                }
            }
        }

        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Owner<'a> {
            Path(&'a str),
            Name(&'a str),
            Unknown,
        }

        pub fn system_guid(icon: SystemIcon) -> WireGuid {
            let last = match icon {
                SystemIcon::Volume => 0x73u32,
                SystemIcon::Network => 0x74,
                SystemIcon::Power => 0x75,
            };
            WireGuid::from_parts(0x7820_AE00 | last, 0x23E3, 0x4229, [0x82, 0xC1, 0xE4, 0x1C, 0xB6, 0x7D, 0x5B, 0x9C])
        }

        pub fn system_icon_of(guid: &WireGuid) -> Option<SystemIcon> {
            [SystemIcon::Volume, SystemIcon::Network, SystemIcon::Power].into_iter().find(|&i| system_guid(i) == *guid)
        }

        pub fn below_dir(path: &str, windows_dir: &str) -> bool {
            let norm = |s: &str| s.trim().replace('/', "\\").to_lowercase();
            let (p, d) = (norm(path), norm(windows_dir).trim_end_matches('\\').to_string());
            if d.is_empty() || p.split('\\').any(|part| part == "..") {
                return false;
            }
            p.strip_prefix(&d).is_some_and(|rest| rest.len() > 1 && rest.starts_with('\\'))
        }

        pub fn is_windows_own(owner: Owner<'_>, windows_dir: &str) -> bool {
            match owner {
                Owner::Path(p) => below_dir(p, windows_dir),
                Owner::Name(n) => n.trim().eq_ignore_ascii_case("explorer.exe"),
                Owner::Unknown => false,
            }
        }

        pub fn duplicate_of(owner: Owner<'_>, guid: Option<&WireGuid>, windows_dir: &str, buttons: OwnButtons) -> Option<SystemIcon> {
            let icon = system_icon_of(guid?)?;
            (buttons.shows(icon) && is_windows_own(owner, windows_dir)).then_some(icon)
        }

        pub fn needs_owner_check(guid: Option<&WireGuid>) -> bool {
            guid.is_some_and(|g| system_icon_of(g).is_some())
        }
    }

    pub mod testkit {
        use std::collections::HashMap;
        use std::path::PathBuf;
        use std::sync::{Arc, Mutex};

        use crossbeam_channel::{Receiver, Sender, unbounded};

        use super::{ClickOutcome, ClickRequest, IconBitmap, IconId, OwnerRef, Snapshot, TrayEvent, TrayIcon, TrayView, ViewState};
        use crate::tray_wire::{IconKey, IconVersion, Point, WireGuid, click::HostEvent, sign_extend_handle};

        #[derive(Clone, Copy, Debug)]
        pub struct IconRef {
            pub hwnd: u32,
            pub uid: u32,
            pub guid: Option<WireGuid>,
        }

        #[derive(Clone, Debug)]
        pub struct IconSpec {
            pub hwnd: u32,
            pub uid: u32,
            pub pid: u32,
            pub exe: String,
            pub tip: String,
            pub guid: Option<WireGuid>,
            pub picture: Option<(u32, u32, Vec<u8>)>,
            pub version: IconVersion,
        }

        impl IconSpec {
            pub fn new(hwnd: u32, uid: u32, pid: u32, exe: &str, tip: &str) -> IconSpec {
                IconSpec { hwnd, uid, pid, exe: exe.to_string(), tip: tip.to_string(), guid: None, picture: None, version: IconVersion::V0 }
            }
            pub fn as_ref(&self) -> IconRef {
                IconRef { hwnd: self.hwnd, uid: self.uid, guid: self.guid }
            }
        }

        #[derive(Clone, Default)]
        pub struct FakeOwners {
            state: Arc<Mutex<FakeOwnersState>>,
        }

        #[derive(Default)]
        struct FakeOwnersState {
            windows: HashMap<isize, u32>,
            sent: Vec<(isize, u32, usize, isize)>,
        }

        impl FakeOwners {
            pub fn add_window(&self, hwnd: isize, pid: u32) {
                self.state.lock().unwrap_or_else(|p| p.into_inner()).windows.insert(hwnd, pid);
            }
            pub fn remove_window(&self, hwnd: isize) {
                self.state.lock().unwrap_or_else(|p| p.into_inner()).windows.remove(&hwnd);
            }
            pub fn sent(&self) -> Vec<(isize, u32, usize, isize)> {
                self.state.lock().unwrap_or_else(|p| p.into_inner()).sent.clone()
            }
        }

        pub struct FakeHost {
            pub owners: FakeOwners,
            pub view: TrayView,
            pub events: Receiver<TrayEvent>,
            tx: Sender<TrayEvent>,
            seq: Mutex<u64>,
        }

        impl FakeHost {
            pub fn new(log_only: bool) -> FakeHost {
                let (tx, rx) = unbounded();
                let view = TrayView::default();
                view.state.lock().unwrap_or_else(|p| p.into_inner()).log_only = log_only;
                FakeHost { owners: FakeOwners::default(), view, events: rx, tx, seq: Mutex::new(0) }
            }

            pub fn add(&self, spec: &IconSpec) {
                self.owners.add_window(spec.hwnd as isize, spec.pid);
                let key = match spec.guid {
                    Some(g) => IconKey::Guid(g),
                    None => IconKey::Wnd { hwnd: spec.hwnd, uid: spec.uid },
                };
                let mut st = self.view.state.lock().unwrap_or_else(|p| p.into_inner());
                if let Some(i) = st.icons.iter_mut().find(|i| i.key == key) {
                    i.tip = spec.tip.clone();
                    i.owner_pid = spec.pid;
                    i.owner_exe = spec.exe.clone();
                    i.version = spec.version;
                    i.generation += 1;
                    if let Some((w, h, bgra)) = &spec.picture {
                        if let Some(bmp) = IconBitmap::new(*w, *h, bgra.clone()) {
                            i.image = Some(Arc::new(bmp));
                            i.image_generation += 1;
                        }
                    }
                    let id = i.id;
                    st.generation += 1;
                    drop(st);
                    let _ = self.tx.send(TrayEvent::Changed(id, super::Changes(super::Changes::TIP)));
                    return;
                }
                let id = IconId(st.next_id + 1);
                st.next_id += 1;
                let mut seq = self.seq.lock().unwrap_or_else(|p| p.into_inner());
                *seq += 1;
                let image = spec.picture.as_ref().and_then(|(w, h, bgra)| IconBitmap::new(*w, *h, bgra.clone()).map(Arc::new));
                st.icons.push(TrayIcon {
                    id,
                    key,
                    hwnd: spec.hwnd,
                    uid: spec.uid,
                    callback: Some(0x8005),
                    version: spec.version,
                    version_known: true,
                    tip: spec.tip.clone(),
                    state: 0,
                    image,
                    owner_pid: spec.pid,
                    owner_exe: spec.exe.clone(),
                    added_seq: *seq,
                    generation: *seq,
                    image_generation: *seq,
                    balloon: None,
                });
                st.owners.insert(id, (sign_extend_handle(spec.hwnd), spec.pid));
                st.generation += 1;
                drop(st);
                let _ = self.tx.send(TrayEvent::Added(id));
            }

            fn with_icon(&self, r: IconRef, f: impl FnOnce(&mut TrayIcon)) {
                let key = match r.guid {
                    Some(g) => IconKey::Guid(g),
                    None => IconKey::Wnd { hwnd: r.hwnd, uid: r.uid },
                };
                let mut st = self.view.state.lock().unwrap_or_else(|p| p.into_inner());
                if let Some(i) = st.icons.iter_mut().find(|i| i.key == key) {
                    i.generation += 1;
                    let id = i.id;
                    f(i);
                    st.generation += 1;
                    drop(st);
                    let _ = self.tx.send(TrayEvent::Changed(id, super::Changes(super::Changes::IMAGE)));
                }
            }

            pub fn set_tip(&self, r: IconRef, tip: &str) {
                self.with_icon(r, |i| i.tip = tip.to_string());
            }
            pub fn set_picture(&self, r: IconRef, picture: &(u32, u32, Vec<u8>)) {
                self.with_icon(r, |i| {
                    if let Some(bmp) = IconBitmap::new(picture.0, picture.1, picture.2.clone()) {
                        i.image = Some(Arc::new(bmp));
                        i.image_generation += 1;
                    }
                });
            }
            pub fn balloon(&self, r: IconRef) {
                self.with_icon(r, |i| i.balloon = Some(super::Balloon { seq: 1, title: "y".into(), text: "x".into(), at_ms: 0 }));
            }
            pub fn set_hidden(&self, r: IconRef, hidden: bool) {
                self.with_icon(r, |i| {
                    if hidden { i.state |= 0x80; } else { i.state &= !0x80; }
                });
            }
            pub fn delete(&self, r: IconRef) {
                let key = match r.guid {
                    Some(g) => IconKey::Guid(g),
                    None => IconKey::Wnd { hwnd: r.hwnd, uid: r.uid },
                };
                let mut st = self.view.state.lock().unwrap_or_else(|p| p.into_inner());
                if let Some(pos) = st.icons.iter().position(|i| i.key == key) {
                    let i = st.icons.remove(pos);
                    st.owners.remove(&i.id);
                    st.generation += 1;
                    drop(st);
                    let _ = self.tx.send(TrayEvent::Removed(i.id));
                }
            }
            pub fn rects(&self) -> Vec<(i32, i32, i32, i32)> {
                self.view.state.lock().unwrap_or_else(|p| p.into_inner()).rects.values().map(|r| (r.left, r.top, r.right, r.bottom)).collect()
            }
            pub fn sent(&self) -> Vec<(isize, u32, usize, isize)> {
                self.owners.sent()
            }
        }
    }
}

pub mod ui_watch {
    pub fn start(_what: &'static str) {}
}

pub mod usn {
    #[derive(Debug, Clone, Copy)]
    pub struct Gap;
}

pub mod vfiles {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::AtomicBool;
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Clash { KeepBoth, Skip, Replace }
    #[derive(Debug, Clone, Default)]
    pub struct Progress<'a> {
        pub bytes: (u64, u64),
        pub files: (usize, usize),
        pub current: Option<&'a str>,
    }
    #[derive(Debug, Clone, Default)]
    pub struct Pasted {
        pub arrived: Vec<PathBuf>,
        pub failed: usize,
        pub first_error: Option<String>,
        pub cancelled: bool,
    }
    pub fn clipboard_has() -> bool { false }
    pub fn clipboard_clashes(_dest: &Path) -> anyhow::Result<Vec<String>> { Ok(Vec::new()) }
    pub fn paste_clipboard_with(_dest: &Path, _clash: Clash, _progress: &mut dyn FnMut(Progress), _cancel: &AtomicBool) -> anyhow::Result<Pasted> {
        Ok(Pasted::default())
    }
    pub fn drag_paths(_data: *mut std::ffi::c_void, _fetch: bool) -> Option<Vec<PathBuf>> { None }
    pub fn keep_dropped(paths: Vec<PathBuf>) -> Vec<PathBuf> { paths }
}



pub mod winkey {}
pub mod workfit {}

pub mod wsearch {
    use std::path::{Path, PathBuf};
    #[derive(Debug, Clone)]
    pub struct Hit {
        pub path: PathBuf,
        pub entry: rf_core::Entry,
    }
    pub fn is_indexed(_root: &Path) -> bool { false }
    pub fn search(
        _root: &Path,
        _query: &str,
        _max: usize,
        _cancel: &dyn Fn() -> bool,
        _on_batch: &mut dyn FnMut(Vec<Hit>),
    ) -> anyhow::Result<u64> {
        Ok(0)
    }
}

pub mod package {
    use std::path::{Path, PathBuf};
    pub fn full_name() -> Option<String> { None }
    pub fn store_update_available() -> anyhow::Result<bool> { Ok(false) }
    /// The program that starts this app from outside it (at sign-in, as the default file manager). For an AppImage it is the
    /// AppImage's own file, not the program inside it: that one lies in a mount that goes when the app quits. The AppImage runtime
    /// names the file in `APPIMAGE` and its mount in `APPDIR`; the mount is checked too, since a program started from another
    /// AppImage inherits both.
    pub fn launch_path(exe: &Path) -> PathBuf {
        appimage_of(exe, std::env::var_os("APPIMAGE").map(PathBuf::from), std::env::var_os("APPDIR").map(PathBuf::from))
            .unwrap_or_else(|| exe.to_path_buf())
    }

    fn appimage_of(exe: &Path, appimage: Option<PathBuf>, appdir: Option<PathBuf>) -> Option<PathBuf> {
        let (appimage, appdir) = (appimage?, appdir?);
        (exe.starts_with(&appdir) && appimage.is_absolute()).then_some(appimage)
    }

    #[cfg(test)]
    #[test]
    fn an_appimage_is_started_by_its_own_file() {
        let exe = Path::new("/tmp/.mount_rustyAbc/usr/bin/rustyfiles");
        let (image, dir) = (Some(PathBuf::from("/home/u/rustyfiles.AppImage")), Some(PathBuf::from("/tmp/.mount_rustyAbc")));
        assert_eq!(appimage_of(exe, image.clone(), dir.clone()), image);
        // (a program installed from a package, started from another AppImage: that AppImage is not ours)
        assert_eq!(appimage_of(Path::new("/usr/bin/rustyfiles"), image.clone(), dir), None);
        assert_eq!(appimage_of(exe, None, None), None);
    }
    pub fn is_packaged() -> bool { false }
    pub fn sync_uninstall_check(_needed: bool) {}
}

pub mod folder_procs {
    use std::path::{Path, PathBuf};
    use std::time::Duration;
    pub fn lies_in(exe: &Path, dir: &Path) -> bool { exe.starts_with(dir) }
    pub fn running_in(_dir: &Path) -> Vec<(u32, PathBuf)> { Vec::new() }
    pub fn end_in(_dir: &Path, _wait: Duration) -> usize { 0 }
}

pub mod holders {
    pub fn own_handles_on(_letter: char) -> Vec<String> { Vec::new() }
    pub fn all_handles_on(_letter: char) -> (Vec<String>, Vec<String>) { (Vec::new(), Vec::new()) }
}

/// Pictures on Linux: the source is decoded here (the `image` crate covers the formats this
/// app opens) and `rf-convert` writes it in the asked format next to the original, as the
/// Windows layer does. Part of the Linux port (issue 1362).
pub mod convert {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, Ordering};

    use rf_convert::{Frame, Picture, PictureFormat, PictureOptions};

    pub struct Outcome {
        pub source: PathBuf,
        pub result: anyhow::Result<PathBuf>,
    }

    /// The source's EXIF note as the result is to carry it, when the options ask for it and the format holds one (JPEG, PNG,
    /// WebP): the same rule as the Windows layer's converter.
    fn exif_for(source: &Path, format: PictureFormat, options: &PictureOptions) -> Option<Vec<u8>> {
        if options.metadata == rf_convert::Metadata::Remove || !matches!(format, PictureFormat::Jpeg | PictureFormat::Png | PictureFormat::Webp) {
            return None;
        }
        rf_convert::read_exif(source).and_then(|raw| rf_convert::prepare_exif(&raw, options.metadata))
    }

    /// The frames of an animated source (GIF, APNG, WebP), each a full canvas of the animation's size, or `None` when the source
    /// holds one frame or its decoder is not here. A frame is drawn at its own place on the canvas (`left`, `top`) over the one
    /// before it, which is what a GIF that does not clear its frames expects.
    fn animation(source: &Path) -> Option<Vec<Frame>> {
        use image::AnimationDecoder as _;
        let reader = image::ImageReader::open(source).ok()?.with_guessed_format().ok()?;
        let format = reader.format()?;
        let file = reader.into_inner();
        let frames = match format {
            image::ImageFormat::Gif => image::codecs::gif::GifDecoder::new(file).ok()?.into_frames().collect_frames().ok()?,
            image::ImageFormat::Png => image::codecs::png::PngDecoder::new(file).ok()?.apng().ok()?.into_frames().collect_frames().ok()?,
            image::ImageFormat::WebP => image::codecs::webp::WebPDecoder::new(file).ok()?.into_frames().collect_frames().ok()?,
            _ => return None,
        };
        if frames.len() < 2 {
            return None;
        }
        let (w, h) = frames.iter().fold((0u32, 0u32), |(w, h), f| {
            (w.max(f.left().saturating_add(f.buffer().width())), h.max(f.top().saturating_add(f.buffer().height())))
        });
        if w == 0 || h == 0 {
            return None;
        }
        let mut out = Vec::with_capacity(frames.len());
        let mut canvas = image::RgbaImage::new(w, h);
        for f in frames {
            let (num, den) = f.delay().numer_denom_ms();
            image::imageops::replace(&mut canvas, f.buffer(), i64::from(f.left()), i64::from(f.top()));
            out.push(Frame { width: w, height: h, rgba: canvas.clone().into_raw(), delay_ms: num / den.max(1) });
        }
        Some(out)
    }

    /// One picture: `source` decoded, written as `format` into the folder it is in. Gives the new file, which is never the
    /// original (`rf_convert::write_new` numbers a name that is taken). An animated source keeps its frames for a format that
    /// holds them, unless the options ask for the first frame only.
    pub fn picture(source: &Path, format: PictureFormat, options: &PictureOptions) -> anyhow::Result<PathBuf> {
        let dir = source.parent().ok_or_else(|| anyhow::anyhow!("{} has no folder", source.display()))?;
        let name = rf_convert::target_name(source, format.ext());
        let exif = exif_for(source, format, options);
        if !options.first_frame_only && rf_convert::holds_animation(format)
            && let Some(frames) = animation(source)
        {
            let bytes = rf_convert::encode_animation(&frames, format, options)?;
            return Ok(rf_convert::write_new(dir, &name, &bytes)?);
        }
        let decoded = image::ImageReader::open(source)?.with_guessed_format()?.decode()?;
        let rgba = decoded.to_rgba8();
        let bytes = rf_convert::encode_picture_with(
            Picture { width: rgba.width(), height: rgba.height(), rgba: rgba.as_raw() },
            format,
            options,
            exif.as_deref(),
        )?;
        Ok(rf_convert::write_new(dir, &name, &bytes)?)
    }

    /// Converts a batch, one file after another: `progress(done, total, name)` as each file ends, and `cancel` stops the files not
    /// yet begun (one in work is finished, so no half-written file is left). The outcomes are in the order of `sources`, and a
    /// file that was not begun is not among them.
    pub fn pictures(
        sources: &[PathBuf],
        format: PictureFormat,
        options: &PictureOptions,
        cancel: &AtomicBool,
        progress: &(dyn Fn(u32, u32, &str) + Sync),
    ) -> Vec<Outcome> {
        let total = sources.len() as u32;
        let mut out = Vec::with_capacity(sources.len());
        for (i, source) in sources.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let result = picture(source, format, options);
            let name = source.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            progress(i as u32 + 1, total, &name);
            out.push(Outcome { source: source.clone(), result });
        }
        out
    }

    pub fn pictures_with(
        sources: &[PathBuf],
        cancel: &AtomicBool,
        progress: &(dyn Fn(u32, u32, &str) + Sync),
        convert: &(dyn Fn(&Path) -> anyhow::Result<PathBuf> + Sync + std::panic::RefUnwindSafe),
    ) -> Vec<Outcome> {
        let total = sources.len() as u32;
        let mut out = Vec::with_capacity(sources.len());
        for (i, source) in sources.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let result = convert(source);
            let name = source.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            progress(i as u32 + 1, total, &name);
            out.push(Outcome { source: source.clone(), result });
        }
        out
    }

    #[cfg(test)]
    mod tests {
        use std::path::{Path, PathBuf};
        use std::sync::atomic::AtomicBool;

        use rf_convert::{PictureFormat, PictureOptions};

        use super::{picture, pictures};

        fn scratch(name: &str) -> PathBuf {
            let d = std::env::temp_dir().join(format!("rf-linux-convert-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            d
        }

        fn png(path: &Path, w: u32, h: u32) {
            image::RgbaImage::from_pixel(w, h, image::Rgba([200, 30, 40, 255])).save(path).unwrap();
        }

        /// A two-frame animated GIF, 8x8.
        fn gif(path: &Path) {
            use image::codecs::gif::GifEncoder;
            let mut bytes = Vec::new();
            {
                let mut enc = GifEncoder::new(&mut bytes);
                for color in [[255, 0, 0, 255], [0, 0, 255, 255]] {
                    let img = image::RgbaImage::from_pixel(8, 8, image::Rgba(color));
                    enc.encode_frame(image::Frame::from_parts(img, 0, 0, image::Delay::from_numer_denom_ms(100, 1))).unwrap();
                }
            }
            std::fs::write(path, bytes).unwrap();
        }

        #[test]
        fn a_picture_is_converted_next_to_its_original() {
            let d = scratch("one");
            let src = d.join("photo.png");
            png(&src, 40, 20);
            let out = picture(&src, PictureFormat::Jpeg, &PictureOptions::default()).unwrap();
            assert_eq!(out.parent(), Some(d.as_path()));
            assert_eq!(out.file_name().unwrap(), "photo.jpg");
            let back = image::open(&out).unwrap();
            assert_eq!((back.width(), back.height()), (40, 20));
            assert!(src.exists(), "the original stays");
            let _ = std::fs::remove_dir_all(&d);
        }

        #[test]
        fn the_asked_longest_side_is_kept() {
            let d = scratch("side");
            let src = d.join("big.png");
            png(&src, 400, 200);
            let options = PictureOptions { max_side: Some(40), ..Default::default() };
            let out = picture(&src, PictureFormat::Png, &options).unwrap();
            let back = image::open(&out).unwrap();
            assert_eq!((back.width(), back.height()), (40, 20));
            let _ = std::fs::remove_dir_all(&d);
        }

        #[test]
        fn an_icon_holds_the_usual_sizes() {
            let d = scratch("ico");
            let src = d.join("logo.png");
            png(&src, 300, 150);
            let out = picture(&src, PictureFormat::Ico, &PictureOptions::default()).unwrap();
            let bytes = std::fs::read(&out).unwrap();
            // ICONDIR: reserved 0, type 1, then the number of pictures inside
            assert_eq!(&bytes[..4], [0, 0, 1, 0]);
            let count = u16::from_le_bytes([bytes[4], bytes[5]]);
            assert!(count >= 4, "an icon of a 300 px picture holds several sizes, not {count}");
            let _ = std::fs::remove_dir_all(&d);
        }

        #[test]
        fn an_animated_gif_keeps_its_frames() {
            use image::AnimationDecoder as _;
            let d = scratch("anim");
            let src = d.join("anim.gif");
            gif(&src);
            let out = picture(&src, PictureFormat::Gif, &PictureOptions::default()).unwrap();
            let bytes = std::fs::read(&out).unwrap();
            let frames = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(bytes)).unwrap().into_frames().collect_frames().unwrap();
            assert_eq!(frames.len(), 2);
            // and the first frame only, when asked
            let still = picture(&src, PictureFormat::Gif, &PictureOptions { first_frame_only: true, ..Default::default() }).unwrap();
            let bytes = std::fs::read(&still).unwrap();
            let frames = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(bytes)).unwrap().into_frames().collect_frames().unwrap();
            assert_eq!(frames.len(), 1);
            let _ = std::fs::remove_dir_all(&d);
        }

        #[test]
        fn a_batch_reports_each_file_and_stops_when_cancelled() {
            let d = scratch("batch");
            for n in ["a.png", "b.png", "c.png"] {
                png(&d.join(n), 10, 10);
            }
            let sources = [d.join("a.png"), d.join("b.png"), d.join("c.png")];
            let seen = std::sync::Mutex::new(Vec::new());
            let progress = |done: u32, total: u32, name: &str| seen.lock().unwrap().push((done, total, name.to_string()));
            let out = pictures(&sources, PictureFormat::Jpeg, &PictureOptions::default(), &AtomicBool::new(false), &progress);
            assert_eq!(out.len(), 3);
            assert!(out.iter().all(|o| o.result.is_ok()));
            assert_eq!(seen.lock().unwrap().len(), 3);
            assert_eq!(seen.lock().unwrap().last().unwrap(), &(3, 3, "c.png".to_string()));
            // cancelled before it starts: nothing is begun, nothing is reported
            let seen = std::sync::Mutex::new(Vec::new());
            let progress = |done: u32, total: u32, name: &str| seen.lock().unwrap().push((done, total, name.to_string()));
            let out = pictures(&sources, PictureFormat::Jpeg, &PictureOptions::default(), &AtomicBool::new(true), &progress);
            assert!(out.is_empty());
            assert!(seen.lock().unwrap().is_empty());
            let _ = std::fs::remove_dir_all(&d);
        }
    }
}

pub mod convert_audio {
    use std::path::{Path, PathBuf};
    use rf_convert::{AudioFormat, AudioOptions};

    pub fn convert_file(
        _source: &Path,
        _format: AudioFormat,
        _options: &AudioOptions,
        _on_dest: &dyn Fn(&Path),
        _progress: &mut dyn FnMut(f32),
        _cancel: &dyn Fn() -> bool,
    ) -> anyhow::Result<Option<PathBuf>> {
        anyhow::bail!("audio conversion is not implemented on Linux yet")
    }
}

pub mod convert_video {
    pub fn encoders() -> rf_convert::Encoders { rf_convert::Encoders::default() }
    pub fn encoders_cached() -> rf_convert::Encoders { rf_convert::Encoders::default() }
    pub fn default_options() -> rf_convert::VideoOptions { rf_convert::VideoOptions::default() }
}

pub mod thumb_disk {
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use crate::thumbs::Bgra;

    #[derive(Clone, Debug, PartialEq, Eq, Hash)]
    pub struct Key;
    pub struct Store;

    pub fn configure(_dir: Option<PathBuf>, _enabled: bool, _limit_mb: u64) {}
    pub fn store() -> Option<Arc<Store>> { None }
    pub fn usage() -> Option<(u64, u64)> { None }
    pub fn clear_async(_dir: Option<PathBuf>) {}
    pub fn key_for(_path: &Path, _px: u32, _fit: u32, _kind: u8) -> Option<(Arc<Store>, Key)> { None }
    pub fn get_safe(_store: &Store, _key: &Key) -> Option<Bgra> { None }
    pub fn put_safe(_store: &Store, _key: &Key, _b: &Bgra) {}
}

pub mod wt_profiles {
    use crate::thumbs::Bgra;
    #[derive(Clone)]
    pub struct Profile {
        pub name: String,
        pub id: String,
        pub unique_name: bool,
        pub icon: Option<Bgra>,
    }
    pub fn profiles(_px: u32) -> Vec<Profile> { Vec::new() }
}

pub mod cursor_blur {
    pub const ARG: &str = "--cursor-blur";
    pub const MIN_LENGTH: u8 = 10;
    pub const MAX_LENGTH: u8 = 150;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Params {
        pub opacity: u8,
        pub length: u8,
        pub min_speed: u8,
        pub hide: bool,
        pub hide_speed: u8,
        pub blur: bool,
        pub shake: bool,
    }

    impl Default for Params {
        fn default() -> Self {
            Self {
                opacity: 50,
                length: 25,
                min_speed: 29,
                hide: true,
                hide_speed: 30,
                blur: true,
                shake: false,
            }
        }
    }
}

pub mod fp_guard {
    pub fn install() {}
    pub fn taken_away() -> u32 { 0 }
}

pub mod remote {
    use std::path::{Path, PathBuf};

    use crate::sftp;

    // (a server's items, as rf-win's remote.rs: SFTP is here, FTP is not yet)
    fn is_sftp(url: &str) -> bool { sftp::is_sftp(Path::new(url)) }
    fn unsupported() -> std::io::Error {
        std::io::Error::new(std::io::ErrorKind::Unsupported, "FTP is not implemented on Linux yet")
    }

    pub fn delete(url: &str, is_dir: bool) -> std::io::Result<()> { if is_sftp(url) { sftp::delete(url, is_dir) } else { Err(unsupported()) } }
    pub fn rename(url: &str, new_name: &str) -> std::io::Result<()> { if is_sftp(url) { sftp::rename(url, new_name) } else { Err(unsupported()) } }
    pub fn make_dir(dir_url: &str, name: &str) -> std::io::Result<()> { if is_sftp(dir_url) { sftp::make_dir(dir_url, name) } else { Err(unsupported()) } }
    pub fn new_file(dir_url: &str, name: &str) -> std::io::Result<()> { if is_sftp(dir_url) { sftp::new_file(dir_url, name) } else { Err(unsupported()) } }
    pub fn download(url: &str, dest: &Path) -> std::io::Result<()> { if is_sftp(url) { sftp::download(url, dest) } else { Err(unsupported()) } }
    pub fn download_into(url: &str, is_dir: bool, dest_dir: &Path) -> std::io::Result<PathBuf> {
        if is_sftp(url) { sftp::download_into(url, is_dir, dest_dir) } else { Err(unsupported()) }
    }
    pub fn download_checked(url: &str, is_dir: bool, dest_dir: &Path, stop: &dyn Fn() -> bool) -> std::io::Result<sftp::Fetched> {
        if is_sftp(url) { sftp::download_checked(url, is_dir, dest_dir, stop) } else { Err(unsupported()) }
    }
    pub fn list(url: &str) -> std::io::Result<Vec<rf_core::Entry>> { if is_sftp(url) { sftp::list(url) } else { Err(unsupported()) } }
    pub fn upload_tree_as(local: &Path, dir_url: &str, name: &str) -> std::io::Result<()> {
        if is_sftp(dir_url) { sftp::upload_tree_as(local, dir_url, name) } else { Err(unsupported()) }
    }
    // (as rf-win's remote.rs: an SFTP server tells names apart by case, an FTP server does not)
    pub fn same_name(dir_url: &str, a: &str, b: &str) -> bool {
        if is_sftp(dir_url) { a == b } else { a.to_lowercase() == b.to_lowercase() }
    }
    pub fn kept_name(name: &str, is_dir: bool, taken: &dyn Fn(&str) -> bool) -> String {
        let (stem, ext) = match name.rfind('.') {
            Some(i) if i > 0 && !is_dir => (&name[..i], &name[i..]),
            _ => (name, ""),
        };
        (2..).map(|n| format!("{stem} ({n}){ext}")).find(|c| !taken(c)).expect("a free name")
    }
    pub fn upload(local: &Path, dir_url: &str) -> std::io::Result<()> { if is_sftp(dir_url) { sftp::upload(local, dir_url) } else { Err(unsupported()) } }
    pub fn upload_tree(local: &Path, dir_url: &str) -> std::io::Result<()> { if is_sftp(dir_url) { sftp::upload_tree(local, dir_url) } else { Err(unsupported()) } }
}
