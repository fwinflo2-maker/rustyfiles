//! The notch: PixelPerch's island (https://github.com/Rover1218/PixelPerch, MIT, see LICENSE and UPSTREAM.md) inside rustyfiles.
//! `rustyfiles.exe --notch` runs it as a process of its own, as `--dock` runs the dock (`rf_app::notch` starts and stops it).
//!
//! What is rustyfiles' own job is switched off here and nowhere else decided: PixelPerch's dock, its setup, its updates and its
//! start with Windows ([`EMBEDDED`]). The files stay as close to PixelPerch's as they can, so that its fixes can be taken over.

// As in PixelPerch; the parts that are switched off are not called.
#![allow(dead_code)]

#[macro_use]
mod i18n;
pub mod bridge;
mod ai;
mod app;
mod autostart;
mod calendar;
mod clipboard;
mod controls;
mod notes;
mod notifications;
mod config;
mod events;
mod kept;
mod layout;
mod log;
mod monitors;
mod music;
mod net;
mod panels;
mod settings;
mod shelf;
mod setup;
mod store;
mod support;
mod taskbar;
mod popups;
mod presence;
mod preview;
mod render;
mod screentime;
mod search;
mod taskmgr;
mod todo;
mod tools;
mod ui;
mod update;
mod wallpaper;
mod widgets;
mod window;

use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::WinRT::{CreateDispatcherQueueController, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, GetMessageW, MSG, PostMessageW, TranslateMessage};
use windows::System::DispatcherQueueController;
use windows::core::Result;

/// This is the notch inside rustyfiles, not PixelPerch.
pub(crate) const EMBEDDED: bool = true;

/// The command-line argument that makes rustyfiles.exe the notch.
pub const ARG: &str = "--notch";
/// After [`ARG`]: the process id of the notch that restarts, to be waited for.
pub const AFTER_ARG: &str = "--after";

/// What a new user's notch is like. Written once; from then on the file is the user's. Left out are the tabs that need a choice
/// first (screen time counts in the background, AI and wallpapers go online), and the preview: DirectLook is rustyfiles' own.
const FIRST_CONFIG: &str = r#"# The notch's settings. Empty = all defaults.
panels = ["music", "calendar", "todo", "notes", "widgets", "shelf", "taskmgr", "clipboard", "notifications", "controls"]
panels_version = 2

[general]
show_tray_icon = false

[preview]
enabled = false
"#;

static DATA: OnceLock<PathBuf> = OnceLock::new();
static WINDOW: AtomicIsize = AtomicIsize::new(0);
static QUIT: AtomicBool = AtomicBool::new(false);
/// Settings asked for before the window was there (rustyfiles' button starting a notch): opened once it is.
static SETTINGS_ASKED: AtomicBool = AtomicBool::new(false);

/// Where the notch keeps its files; None in the tests.
pub(crate) fn data_folder() -> Option<PathBuf> {
    DATA.get().cloned()
}

/// Ends the notch, from any thread, also when its window is still to come.
pub fn quit() {
    QUIT.store(true, Ordering::SeqCst);
    post(events::WM_APP_QUIT, 0);
}

/// The dock's glass sliders, for the notch too: the look, and the opacity where one is set.
pub fn set_glass_look(look: rf_glass::LookParams, opacity: Option<f32>) {
    rf_glass::set_look(look);
    rf_glass::set_tint_opacity_override(opacity);
}

/// Opens the notch's Settings window, from any thread.
pub fn open_settings() {
    if WINDOW.load(Ordering::SeqCst) == 0 {
        SETTINGS_ASKED.store(true, Ordering::SeqCst);
    }
    post(events::WM_APP_SHOW, 1);
}

fn post(msg: u32, wparam: usize) {
    let at = WINDOW.load(Ordering::SeqCst);
    if at != 0 {
        let _ = unsafe { PostMessageW(Some(HWND(at as *mut _)), msg, WPARAM(wparam), LPARAM(0)) };
    }
}

/// What windows with glass need on their thread. Keep it while they are there.
pub fn ui_thread() -> Result<DispatcherQueueController> {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        // Drag-out of clipboard items needs OLE on the UI thread.
        windows::Win32::System::Ole::OleInitialize(None)?;
        // The compositor needs a DispatcherQueue on this (UI) thread.
        CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_STA,
        })
    }
}

/// Runs the notch on this thread until it is told to end. `data`: the folder for its settings and what it keeps.
pub fn run(data: PathBuf) -> std::result::Result<(), String> {
    std::fs::create_dir_all(&data).map_err(|e| e.to_string())?;
    let config = data.join("config.toml");
    if !config.exists() {
        std::fs::write(&config, FIRST_CONFIG).map_err(|e| e.to_string())?;
    }
    let _ = DATA.set(data);
    show().map_err(|e| e.to_string())
}

fn show() -> Result<()> {
    // PixelPerch's manifest says this; fails where rustyfiles' already did.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let (cfg, cfg_err) = app::load_startup_config();
    i18n::apply(&cfg.general.language);
    let _queue = ui_thread()?;
    let hwnd = window::overlay::create()?;
    let (tx, rx) = events::EventSender::new(hwnd);
    if let Some(e) = cfg_err {
        log::debug(&e.to_string());
    }
    // rustyfiles holds the single instance (`rf_app::notch`), so no mutex.
    let app = app::App::new(cfg, tx, rx, HANDLE::default())?;
    window::overlay::attach(hwnd, Box::new(app));
    WINDOW.store(hwnd.0 as isize, Ordering::SeqCst);
    if QUIT.load(Ordering::SeqCst) {
        quit();
    }
    if SETTINGS_ASKED.swap(false, Ordering::SeqCst) {
        open_settings();
    }
    let mut msg = MSG::default();
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    WINDOW.store(0, Ordering::SeqCst);
    // The process ends next. Ended in the middle of the glass's work on the graphics card, one stayed behind, stuck in the kernel.
    std::thread::sleep(render::hyper::LET_GO);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_config_is_read_and_has_music_and_the_calendar() {
        let c = config::parse(FIRST_CONFIG).unwrap();
        let tabs = panels::panel_order(&c.panels);
        assert_eq!(tabs[..2], [panels::PanelId::Music, panels::PanelId::Calendar]);
        assert_eq!(tabs.len(), c.panels.len(), "no unknown tab, none added by itself");
        assert!(!c.preview.enabled && !c.general.show_tray_icon);
    }

    #[test]
    fn the_dock_stays_off_whatever_the_file_says() {
        let mut holder = config::ConfigHolder { current: config::Config::default() };
        holder.reload("[taskbar]\nenabled = true\npreview = true\n").unwrap();
        assert!(!taskbar::takes_over(&holder.current.taskbar) && !holder.current.taskbar.preview);
    }

    #[test]
    fn settings_offer_nothing_that_is_rustyfiles_job() {
        use settings::model::{Control, shown_pages};
        let pages = shown_pages();
        assert!(pages.iter().all(|p| p.title != "Taskbar" && !p.rows.is_empty()));
        assert!(!pages.iter().flat_map(|p| &p.rows).any(|r| matches!(r.control, Control::Updates)));
    }
}
