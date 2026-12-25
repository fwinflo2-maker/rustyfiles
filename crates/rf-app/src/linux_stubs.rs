//! Clean Linux shims for Windows-only UI subsystems (Dock, Shell replacement, WinRT Glass,
//! Snipping Tool, Velopack installer, COM File Picker, and gpui-pre-windows helpers).
#![allow(dead_code, unused_variables, unused_imports)]

pub mod gpui_platform_windows {
    use std::sync::atomic::AtomicBool;
    pub static KEEP_ACTIVE_LOOK: AtomicBool = AtomicBool::new(false);
    pub static SMOOTH_SCROLL: AtomicBool = AtomicBool::new(true);
    pub fn set_frame_dark(_dark: Option<bool>) {}

    pub mod dnd_hint {
        pub const NONE: u32 = 0;
        pub const COPY: u32 = 1;
        pub const MOVE: u32 = 2;
        pub const LINK: u32 = 4;
        pub fn allowed() -> u32 { COPY | MOVE }
        pub fn set(_hint: u32) {}
        pub fn clear() {}
        pub fn set_virtual_reader(_f: fn(*mut std::ffi::c_void, bool) -> Option<Vec<std::path::PathBuf>>) {}
        pub fn set_drop_keeper(_f: fn(Vec<std::path::PathBuf>) -> Vec<std::path::PathBuf>) {}
    }

    pub mod hybrid {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
        pub enum RendererMode {
            #[default]
            Auto,
            Gpu,
            Cpu,
        }
        #[derive(Debug, Clone, Copy, Default)]
        pub struct LoadSnapshot {
            pub gpu_percent: Option<f32>,
            pub cpu_percent: Option<f32>,
            pub last_frame_ms: f32,
        }
        pub fn mode() -> RendererMode { RendererMode::Gpu }
        pub fn set_mode(_m: RendererMode) {}
        pub fn set_auto_policy(_on: bool) {}
        pub fn switch_count() -> u64 { 0 }
        pub fn using_cpu() -> bool { false }
        pub fn gpu_name() -> Option<String> { None }
        pub fn current_backend_label() -> &'static str { "GPU" }
        pub fn load_snapshot() -> LoadSnapshot { LoadSnapshot::default() }
        pub fn watch_load(_on: bool) {}
    }
}

pub mod shell {
    pub mod desktop {
        pub mod args {
            use std::path::PathBuf;
            pub const ARG: &str = "--desktop-preview";
            pub const ENV_DIR: &str = "RUSTYFILES_DESKTOP_DIR";
            #[derive(Debug, Clone, Default)]
            pub struct PreviewArgs {
                pub folder: Option<PathBuf>,
                pub writable: bool,
                pub monitor: Option<usize>,
                pub ignored: Vec<String>,
            }
            pub fn parse(_args: &[String], _dir: Option<&str>) -> PreviewArgs { PreviewArgs::default() }
        }
        pub mod open {
            pub fn mark(_msg: &str) {}
        }
        pub use crate::desktop_typeahead as typeahead;
        pub fn open_preview(_args: args::PreviewArgs, cx: &mut gpui::App) { cx.quit(); }
        pub fn window_open(_cx: &gpui::App) -> bool { false }
    }
    pub mod switcher {
        pub const ARG: &str = "--switcher-preview";
        pub fn open_preview(_cx: &mut gpui::App) -> bool { false }
    }
    pub mod probe {
        pub const ARG: &str = "--shell-probe";
        pub fn run() -> i32 { 0 }
    }
    pub mod keylayer {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Role {
            Dock,
            Main,
        }
        pub fn watch_main(_cx: &mut gpui::App) {}
        pub fn on_settings(_cx: &mut gpui::App) {}
        pub fn stop(_cx: &mut gpui::App) {}
        pub fn watch(_cx: &mut gpui::App, _role: Role) {}
        pub fn toggle_show_desktop() {}
        pub(crate) fn history_enabled(_cx: &gpui::App) -> bool { false }
        pub(crate) fn history_changed(_cx: &gpui::App) {}
        pub fn wanted(_s: &crate::settings::Settings) -> (bool, bool) { (false, false) }
    }
    pub mod exits {
        #[derive(Debug, Clone, Copy)]
        pub enum Exit {
            AnotherHost,
            StopMessage,
            RestartMessage,
            SwitchOff,
            SessionEnding,
            NoMonitor,
            NoIsland,
            IslandsClosed,
            Panic,
            RunReturned,
        }
        pub fn log_exit(_why: Exit, _detail: &str) {}
        pub fn on_panic(_info: &std::panic::PanicHookInfo<'_>) {}
        pub fn after_run() {}
    }
    pub mod cover {
        pub fn window_ids(_cx: &gpui::App) -> Vec<gpui::WindowId> { Vec::new() }
        pub fn recover_explorer_icons() {}
        pub fn refresh_dock_windows(cx: &mut gpui::App) { cx.refresh_windows(); }
        pub fn layout_changed(_cx: &mut gpui::App) {}
        pub fn on_settings(_cx: &mut gpui::App) {}
        pub fn stop(_cx: &mut gpui::App) {}
        pub fn only_these_left<T: PartialEq>(open: &[T], panels: &[T], covers: &[T]) -> bool {
            open.iter().all(|w| panels.contains(w) || covers.contains(w))
        }
    }
    pub mod timing {
        pub fn mark(_label: &str) {}
    }
    pub mod lost_guard {
        pub fn restart_if_lost() {}
        // (no shell guard on Linux: no start looks for one)
        pub fn looks_at_start(_first_arg: Option<&str>) -> bool { false }
    }
    pub mod live {
        use rf_win::shellhost::mode::ShellMode;
        pub fn holds_edges() -> bool { false }
        pub fn start(_cx: &mut gpui::App) {}
        pub fn stop(_cx: &mut gpui::App) {}
        pub fn layout_changed(_cx: &mut gpui::App) {}
        pub fn on_shell_changed(_mode: ShellMode, _cx: &mut gpui::App) {}
        pub fn current() -> Option<ShellMode> { None }
    }
    pub mod trayhost {
        pub fn on_settings(_cx: &mut gpui::App) {}
        pub fn stop(_cx: &mut gpui::App) {}
    }
    pub mod startup {
        pub fn run_once_per_sign_in(_ready: Option<std::sync::mpsc::Receiver<()>>) {}
    }
    pub mod theme {
        pub fn watch() {}
    }
    pub mod autoplay {
        pub fn arrived(_letter: char) {}
    }
    pub mod taskbar_hide {
        pub fn on_settings(_cx: &mut gpui::App) {}
        pub fn stop(_cx: &mut gpui::App) {}
        pub fn in_force(_cx: &gpui::App) -> bool { false }
        pub fn goes_first(_cx: &gpui::App) -> bool { false }
        pub fn band_changed(_band: Option<i32>, _cx: &gpui::App) {}
        pub fn other_bands_changed(_bands: Vec<(String, i32)>, _cx: &gpui::App) {}
        pub fn release_autohide_now() {}
        pub fn fault(_cx: &gpui::App) -> Option<rf_win::taskbar_hide::Fault> { None }
    }
    /// The shell host's command-line argument (the same process as the dock).
    pub const ARG: &str = "--shell";
    pub fn is_host_arg(arg: Option<&str>) -> bool {
        matches!(arg, Some(crate::dock::ARG) | Some(ARG))
    }
    pub fn note_host_start(_args: &[String]) {}
}

pub mod snip {
    use gpui::*;
    pub fn active(_cx: &App) -> bool { false }
    pub fn start_after(wait: std::time::Duration, cx: &mut App) {
        cx.spawn(async move |cx| {
            cx.background_executor().timer(wait).await;
            cx.update(|_| {});
        })
        .detach();
    }
    pub fn is_arg(_arg: Option<&str>) -> bool { false }
    pub fn run_standalone(cx: &mut App) { cx.quit(); }
    pub fn settings_cards(_p: &crate::theme::Palette, _s: &crate::settings::Settings) -> Vec<AnyElement> { Vec::new() }
}

// (the Settings window reads the desktop's and the Dock's rows through these: on Linux there are none)
pub mod desktop_page {
    use gpui::*;
    #[allow(dead_code)]
    pub(crate) enum Control {
        Switch(()),
    }
    #[allow(dead_code)]
    pub(crate) struct Entry {
        pub field: &'static str,
        pub title: &'static str,
        pub desc: &'static str,
        pub control: Control,
    }
    pub(crate) fn entries() -> Vec<Entry> { Vec::new() }
    pub(crate) fn switch_of(_s: &crate::settings::Settings, _field: &str) -> Option<(bool, fn(&mut crate::settings::Settings, bool))> { None }
    pub fn page(_p: &crate::theme::Palette, _s: &crate::settings::Settings) -> Vec<AnyElement> { Vec::new() }
}

pub mod dock_page {
    use gpui::*;
    use crate::settings::Settings;
    #[allow(dead_code)]
    pub(crate) enum Section {
        Dock,
    }
    impl Section {
        pub(crate) fn sub(&self) -> crate::settings_nav::Sub { crate::settings_nav::Sub::DockGeneral }
    }
    #[allow(dead_code)]
    pub(crate) enum Control {
        Switch(()),
        Magnify(()),
    }
    #[allow(dead_code)]
    pub(crate) struct Entry {
        pub field: &'static str,
        pub section: Section,
        pub title: &'static str,
        pub desc: Option<&'static str>,
        pub control: Control,
    }
    pub(crate) fn entries() -> Vec<Entry> { Vec::new() }
    pub(crate) fn set_taskbar_layout(s: &mut Settings, v: u8) {
        s.dock_apps_left = v == 2;
        s.dock_left_centre = v == 1;
    }
    pub(crate) fn taskbar_layout_of(s: &Settings) -> u8 {
        if s.dock_apps_left {
            2
        } else if s.dock_left_centre {
            1
        } else {
            0
        }
    }
    pub(crate) fn set_scroll_volume(s: &mut Settings, v: u8) {
        s.dock_scroll_volume = v == 1;
        s.dock_scroll_volume_overall = v == 2;
    }
    pub(crate) fn scroll_volume_of(s: &Settings) -> u8 {
        if s.dock_scroll_volume_overall {
            2
        } else if s.dock_scroll_volume {
            1
        } else {
            0
        }
    }
    pub(crate) fn changed_rows(_s: &Settings) -> Vec<(&'static str, Option<String>, Option<String>, Vec<&'static str>)> { Vec::new() }
    pub(crate) fn reset_field(_s: &Settings, _field: &str) -> Option<Settings> { None }
    pub(crate) fn words_of(_field: &str, _s: &Settings) -> Option<Option<String>> { None }
    pub(crate) fn merged_row_of(_field: &str) -> Option<(&'static str, Vec<&'static str>)> { None }
    pub(crate) fn mirror(_p: &crate::theme::Palette, _s: &Settings, _field: &str) -> Option<(AnyElement, Option<String>)> { None }
    pub(crate) fn switch_of(_s: &Settings, _field: &str) -> Option<(bool, bool, fn(&mut Settings, bool))> { None }
    pub fn while_turkish(_body: impl Fn()) {}
    pub fn switch_on_for_shell(_cx: &mut App) {}
    pub(crate) fn draws_glass(_s: &crate::settings::Settings) -> bool { false }
    pub(crate) fn opacity_slider(_p: &crate::theme::Palette, _s: &crate::settings::Settings, _cx: &mut App) -> AnyElement {
        div().into_any_element()
    }
    pub fn page(
        _p: &crate::theme::Palette,
        _s: &crate::settings::Settings,
        _size_slider: Option<AnyElement>,
        _side_card: Option<AnyElement>,
        _opacity_slider: Option<AnyElement>,
    ) -> Vec<AnyElement> {
        Vec::new()
    }
}

pub mod taskbar_preview {
    pub fn open(cx: &mut gpui::App) { cx.quit(); }
}

pub mod glass {
    use std::hash::Hash;
    use gpui::*;
    pub use rf_win::glass::{CaptureMode, GlassState, LookParams};

    pub const SLOT_SIDEBAR: u8 = 0;
    pub const SLOT_SETTINGS: u8 = 1;
    pub const SLOT_TAB: u8 = 2;
    pub const SLOT_NEW_TAB: u8 = 3;

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    pub enum LensPhase { #[default] Rest, Moving, Settling }

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub enum LensShape { Row, Tab { radius: f32 }, Circle }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    pub struct StripFrame {
        pub on_screen: bool,
        pub tab_claimed: bool,
        pub plus_claimed: bool,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    pub struct LensPlan {
        pub clear_sidebar: Option<bool>,
        pub settings_owner: bool,
        pub clear_tab: Option<bool>,
        pub clear_new_tab: Option<bool>,
    }

    pub fn forced() -> bool { false }
    pub fn failure() -> Option<String> { None }
    pub fn set_failure(_msg: Option<String>) {}
    pub fn note_failure(_why: &str) {}
    pub fn set_shown(_hwnd: isize, _on: bool) {}
    pub fn shown(_hwnd: isize) -> bool { false }
    pub fn set_liquid_popup(_hwnd: isize, _on: bool) {}
    pub fn liquid(_hwnd: isize) -> bool { false }
    pub fn keep_out_of_capture(_hwnd: isize) {}
    pub fn key_of<T: Hash + ?Sized>(_what: &T) -> u64 { 0 }
    pub fn lens_phase(_hwnd: isize, _slot: u8) -> LensPhase { LensPhase::Rest }
    pub fn lens_stand_in(_dark: bool, _height: f32) -> AnyElement { div().into_any_element() }
    pub fn lens_probe(_slot: u8, _key: u64) -> AnyElement { div().into_any_element() }
    pub fn lens_probe_shaped(_slot: u8, _key: u64, _shape: LensShape) -> AnyElement { div().into_any_element() }
    pub fn clear_lens(_hwnd: isize, _slot: u8, _fade: bool) {}
    pub fn lens_plan(_glass_on: bool, _sidebar_on_screen: bool, _sidebar_claimed: bool, _settings_focused: bool, _strip: StripFrame) -> LensPlan {
        LensPlan::default()
    }
    pub fn forget_window(_hwnd: isize) {}
    pub fn row_radius(height: f32) -> Pixels { px(height * 0.25) }
}

pub mod glass_watch {
    use gpui::*;
    use rf_win::glass::GlassState;

    /// How long to wait before trying again after the 1st, 2nd and 3rd failure.
    pub const RETRY_AFTER_MS: [u64; 3] = [5_000, 30_000, 120_000];

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Phase {
        Starting,
        Running,
        Failed { at_ms: u64 },
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum Act {
        Nothing,
        GiveUp(String),
        Retry,
    }

    #[derive(Clone, Debug)]
    pub struct Machine {
        pub phase: Phase,
        pub retries: usize,
    }

    impl Default for Machine {
        fn default() -> Self {
            Machine { phase: Phase::Starting, retries: 0 }
        }
    }

    impl Machine {
        pub fn fallback(&self) -> bool {
            self.phase != Phase::Running
        }
        pub fn settled(&self) -> bool {
            matches!(self.phase, Phase::Running)
        }
        pub fn attach_failed(&mut self, now_ms: u64) {
            self.phase = Phase::Failed { at_ms: now_ms };
        }
        pub fn recover_after_wake(&mut self) -> bool {
            if matches!(self.phase, Phase::Failed { .. }) {
                self.retries = 0;
                self.phase = Phase::Starting;
                true
            } else {
                false
            }
        }
        pub fn observe(&mut self, engine: &GlassState, now_ms: u64) -> Act {
            match self.phase {
                Phase::Failed { at_ms } => match RETRY_AFTER_MS.get(self.retries) {
                    Some(&wait) if now_ms.saturating_sub(at_ms) >= wait => {
                        self.retries += 1;
                        self.phase = Phase::Starting;
                        Act::Retry
                    }
                    _ => Act::Nothing,
                },
                Phase::Starting | Phase::Running => match engine {
                    GlassState::Running => {
                        self.phase = Phase::Running;
                        Act::Nothing
                    }
                    GlassState::Starting => Act::Nothing,
                    GlassState::Failed(why) => {
                        self.phase = Phase::Failed { at_ms: now_ms };
                        Act::GiveUp(why.clone())
                    }
                    GlassState::Off => {
                        self.phase = Phase::Failed { at_ms: now_ms };
                        Act::GiveUp("the engine no longer holds this window".into())
                    }
                },
            }
        }
    }

    pub struct PopupGlass {
        _private: (),
    }

    impl PopupGlass {
        pub fn start(_hwnd: isize, _dark: bool) -> Self { Self { _private: () } }
        pub fn start_panel(_hwnd: isize, _dark: bool) -> Self { Self { _private: () } }
        pub fn start_panel_thin_rim(_hwnd: isize, _dark: bool, _rim_cap: f32) -> Self { Self { _private: () } }
        pub fn start_panel_shaped(_hwnd: isize, _dark: bool, _shape: [f32; 4], _radius_px: f32) -> Self { Self { _private: () } }
        pub fn start_dock_panel(_hwnd: isize, _dark: bool) -> Self { Self { _private: () } }
        pub fn start_dock_panel_thin_rim(_hwnd: isize, _dark: bool, _rim_cap: f32) -> Self { Self { _private: () } }
        pub fn start_dock_panel_shaped(_hwnd: isize, _dark: bool, _shape: [f32; 4], _radius_px: f32) -> Self { Self { _private: () } }
        pub fn fallback(&self) -> bool { true }
        pub fn done(&self) -> bool { true }
        pub fn settled(&self) -> bool { false }
        pub fn tick(&mut self) -> bool { false }
        pub fn release(&mut self) {}
    }

    #[derive(Default)]
    pub struct WindowGlass;
    impl WindowGlass {
        pub fn notify_shown(&self) {}
        pub fn sync<T: 'static>(&mut self, _want: bool, _dark: bool, _base: WindowBackgroundAppearance, _window: &mut Window, _cx: &mut Context<T>, _field: fn(&mut T) -> &mut WindowGlass) {}
    }

    pub fn watch<T: 'static>(_cx: &mut Context<T>, _glass: fn(&mut T) -> Option<&mut PopupGlass>) -> Task<()> {
        Task::ready(())
    }

    pub fn panel_fill(dark: bool, fallback: bool) -> Hsla {
        rf_ui::glass::panel_fill(dark, fallback, false, None)
    }

    pub fn dock_panel_fill(dark: bool, fallback: bool) -> Hsla {
        rf_ui::glass::panel_fill(dark, fallback, false, None)
    }
}
pub mod picker {
    use std::cell::Cell;
    use std::path::PathBuf;
    use std::rc::Rc;
    use rf_ui::input::InputState;
    use gpui::*;
    use rustyfiles_dialog::proto::{Mode, Request};
    use crate::folder_view::FolderView;
    use crate::theme::Palette;
    use crate::workspace::Workspace;

    pub const PICK_PREFIX: &str = "\u{1}pick:";

    pub struct PickSession {
        pub req: Request,
        pub name: Entity<InputState>,
        pub filter_ix: Cell<u32>,
        pub touched: Cell<bool>,
        pub ok_at: Rc<Cell<Option<Bounds<Pixels>>>>,
    }
    impl PickSession {
        pub fn patterns(&self) -> String { String::new() }
        pub fn folders_only(&self) -> bool { self.req.mode == Mode::Folder }
    }

    // The picker does not run on Linux yet, so the request is only logged: a forwarded `--pick` must
    // never quit the instance that is already running (issue 5411). A lone `--pick` process ends at
    // its start-up site instead, where there is no window to keep.
    pub fn begin(pipe: String, _cx: &mut App) {
        log::warn!("picker request: the picker does not run on Linux yet, ignored: {pipe:?}");
    }
    pub(crate) fn mirror_windows_apps(_apps: Vec<String>) {}
    pub(crate) fn renamed_for_type(_name: &str, _old: &str, _new: &str) -> Option<String> { None }
    pub(crate) fn cancel(_ws: &mut Workspace, _window: &mut Window) {}
    pub(crate) fn answer_cancel(_ws: &mut Workspace) {}
    pub(crate) fn pasted_text(_ws: &mut Workspace, _text: &str, _window: &mut Window, _cx: &mut Context<Workspace>) {}
    pub(crate) fn picked(_ws: &mut Workspace, _paths: Vec<PathBuf>, _window: &mut Window, _cx: &mut Context<Workspace>) {}
    pub(crate) fn accept(_ws: &mut Workspace, _window: &mut Window, _cx: &mut Context<Workspace>) {}
    pub(crate) fn pick_address_file(_ws: &mut Workspace, _tab: Entity<FolderView>, _path: PathBuf, _window: &mut Window, _cx: &mut Context<Workspace>) {}
    pub(crate) fn suggest_tab(_s: &PickSession, _window: &mut Window, _cx: &mut App) -> bool { false }
    pub(crate) fn suggest_key(_s: &PickSession, _ev: &KeyDownEvent, _window: &mut Window, _cx: &mut Context<Workspace>) -> bool { false }
    pub(crate) fn footer(_ws: &mut Workspace, _s: &Rc<PickSession>, _p: &Palette, _window: &mut Window, _cx: &mut Context<Workspace>) -> AnyElement {
        div().into_any_element()
    }
}

pub mod update_splash {
    pub const ARG: &str = "--update-splash";
    pub fn run() {}
}

pub mod installer {
    use gpui::*;
    pub const APP_ID: &str = "com.rustyfiles.linux";
    pub const REPO: &str = "https://github.com/gelenmedya/rustyfiles";
    pub const DONATE: &str = "https://www.buymeacoffee.com/ozerguzel";
    pub const IMPORTANT_MARK: &str = "<!-- rustyfiles: important -->";
    pub fn window_app_id() -> &'static str { APP_ID }

    #[derive(Debug, Clone, PartialEq, Eq, Default)]
    pub enum State {
        #[default]
        NotInstalled,
        Store,
        StoreUpdate,
        Idle,
        Checking,
        UpToDate,
        Available(String),
        Downloading(String, u8),
        Preparing(String),
        Ready(String),
        Failed(String),
    }

    pub fn startup() {}
    pub fn version() -> String { env!("CARGO_PKG_VERSION").to_string() }
    pub fn version_full() -> String { format!("{}-linux", env!("CARGO_PKG_VERSION")) }
    pub fn state() -> State { State::NotInstalled }
    pub fn set_update_channel(_channel: crate::settings::UpdateChannel) {}
    pub fn is_beta(_version: &str) -> bool { false }
    pub fn is_important(_version: &str) -> bool { false }
    pub fn ready_since() -> Option<std::time::Instant> { None }
    pub fn busy() -> bool { false }
    pub async fn redraw_while_busy(_cx: &mut AsyncApp) {}
    pub fn spawn_checks(_cx: &mut App, _on_change: impl Fn(&mut App) + 'static) {}
    pub fn check(_download: bool) {}
    pub fn download_available() {}
    pub fn restart_to_update() {}
    pub fn restart_to_update_saving(_cx: &mut App) {}
    pub fn count_start(_cx: &mut App) {}
    pub fn count_window_from_none(_cx: &mut App) {}
    pub fn ask_first_start(_cx: &mut App) {}
    pub fn donate_due(_s: &crate::settings::Settings) -> bool { false }
    pub fn star_due(_s: &crate::settings::Settings) -> bool { false }
    pub fn donate_answered(_s: &mut crate::settings::Settings, _donated: bool) {}
}

pub mod fast_start {
    pub fn before_app(_main_window: bool) {}
    pub fn remember(_cx: &gpui::App) {}
}

pub mod shell_view {
    use std::path::PathBuf;
    pub fn copy_ftp(_cx: &mut gpui::App, _items: Vec<(String, bool)>, _cut: bool) {}
    pub fn copy_items(_cx: &mut gpui::App, _items: Vec<rf_win::shellfolder::ShellChild>, _cut: bool) {}
    pub fn device_copy_pending() -> bool { false }
    // (cutting from a server and pasting there moves on the server; Linux keeps no pending server cut)
    pub fn take_pending_server_cut(_dir_url: &str) -> Option<Vec<String>> { None }
    pub fn read_only_notice(_cx: &mut gpui::App) {}
    pub fn sftp_read_only_notice(_cx: &mut gpui::App) {}
    pub fn take_server_cut(_pasted: &[PathBuf], _dir_url: &str) -> Option<Vec<String>> { None }

    impl crate::folder_view::FolderView {
        pub fn show_shell_folder_menu(&mut self, _background: bool, _cx: &mut gpui::Context<Self>) {}
    }
}

pub mod shellless {
    pub fn op_failure_text(e: &anyhow::Error) -> String { e.to_string() }
    pub fn start_failure_text(e: &anyhow::Error) -> String { format!("{} {e}", crate::t!("Ba?lat?lamad?:")) }
}

pub mod admin_helper {
    use std::path::Path;
    use std::sync::atomic::AtomicBool;
    use gpui::{App, SharedString};

    pub const OFFERED: bool = false;
    pub static ON: AtomicBool = AtomicBool::new(false);
    pub static WOULD_HELP: AtomicBool = AtomicBool::new(false);
    pub static OUTDATED: AtomicBool = AtomicBool::new(false);

    pub fn refresh_state() {}
    pub fn check_version() {}
    pub fn note() -> Option<SharedString> { None }
    pub fn busy() -> bool { false }
    pub fn fast_tree(_root: &Path, _cancel: &AtomicBool, _progress: &rf_win::diskusage::Progress) -> Option<rf_win::diskusage::DiskTree> {
        None
    }
    pub fn save_shortcut(_path: &Path, _d: &rf_win::shortcut::Details) -> Result<(), String> {
        Err("elevated shortcut saving is Windows-only".into())
    }
    pub fn toggle(_on: bool, _cx: &mut App) {}
    pub(crate) fn eject_fake() -> bool { false }
    pub fn usb_stop(_letter: char) -> Result<String, String> { Err("not supported on Linux".into()) }
    pub fn usb_resume(_device_id: &str) -> Result<(), String> { Err("not supported on Linux".into()) }
}

pub mod video_thumb {
    use std::path::Path;
    pub fn register() {}
    pub fn is_video_file(_path: &Path) -> bool { false }
    pub fn handles(_path: &Path) -> bool { false }
    pub fn frame(_path: &Path, _size: u32, _place: f32) -> Option<rf_win::thumbs::Bgra> { None }
}

pub mod video_thumb_helper {
    pub const ARG: &str = "--thumb-helper";
    pub fn is_arg(_first: Option<&str>) -> bool { false }
    pub fn run() -> i32 { 0 }
}

pub mod convert_video_helper {
    pub const ARG: &str = "--convert-video-helper";
    pub fn is_arg(_first: Option<&str>) -> bool { false }
    pub fn run(_args: &[String]) -> i32 { 0 }
}

pub mod cursor_blur {
    use std::sync::atomic::AtomicBool;
    pub use rf_win::cursor_blur::ARG;
    pub static MAIN_OWNER: AtomicBool = AtomicBool::new(false);
    pub fn is_arg(_first: Option<&str>) -> bool { false }
    pub fn run() -> i32 { 0 }
    pub fn params(_s: &crate::settings::Settings) -> rf_win::cursor_blur::Params {
        rf_win::cursor_blur::Params::default()
    }
    pub fn sync(_s: &crate::settings::Settings) {}
}

pub mod seer {
    use std::path::{Path, PathBuf};
    pub fn toggle(_path: &Path) -> bool { false }
    pub fn space(_path: PathBuf) {}
    pub fn selection_is(_path: &Path) {}
}
