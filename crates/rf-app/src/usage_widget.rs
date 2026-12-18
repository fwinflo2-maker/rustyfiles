//! The usage widget, rustyfiles' side: starts the helper `rustyfiles.exe --usage-widget` (rf_win::usage_widget, which reads the limits
//! and draws them on the desktop) while the switch is on, tells it the settings, and starts it again if it dies. Also the status line
//! command that Claude Code's limits come from, and the widget's cards in Settings.
//!
//! WHICH PROCESS starts the helper, and the pipe to it, are as for the pointer's motion blur (`cursor_blur.rs`): the Dock's process
//! while the Dock is on, else the file manager's first one; the helper's input is ours and closing it ends the helper.
//!
//! Nothing here runs on the interface thread: `sync` only hands the wish to the supervisor's thread.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::ChildStdin;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName as L;
use gpui_kit::component::h_flex;
use gpui_kit::*;
use rf_core::usage::{Background, Params, Source, Style, Which};

use crate::settings::{self, Settings};
use crate::settings_view::{button, card, dropdown, sw};
use crate::t;
use crate::theme::Palette;

pub fn is_arg(first: Option<&str>) -> bool {
    first == Some(rf_win::usage_widget::ARG)
}

fn data_dir() -> PathBuf {
    settings::local_data_dir().unwrap_or_else(std::env::temp_dir)
}

/// The limits Claude Code gave last, kept by [`run_status`] and read by the widget.
fn claude_file() -> PathBuf {
    data_dir().join("claude-usage.json")
}

/// Runs the helper; the exit code of the process.
pub fn run() -> i32 {
    rf_win::usage_widget::helper_main(data_dir(), claude_file())
}

/// `rustyfiles.exe --claude-usage`: Claude Code's status line command. It gets the session as JSON on its input, keeps the limits in it
/// for the widget and prints them, which is the status line then.
const STATUS_ARG: &str = "--claude-usage";

pub fn is_status_arg(first: Option<&str>) -> bool {
    first == Some(STATUS_ARG)
}

pub fn run_status() -> i32 {
    let mut json = String::new();
    if std::io::stdin().lock().take(1024 * 1024).read_to_string(&mut json).is_err() {
        return 1;
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let line = rf_core::usage::take_status(&claude_file(), &json, now);
    // (not `println!`: it panics when Claude Code has closed the pipe, as it does with a call that a newer one overtakes)
    let _ = writeln!(std::io::stdout(), "{line}");
    0
}

/// What goes into Claude Code's `settings.json`. Forward slashes: there the command is run by Git Bash, to which a backslash is an
/// escape character, or by PowerShell, which takes both.
fn status_line_setting(exe: &Path) -> String {
    let exe = exe.display().to_string().replace('\\', "/");
    let exe = if exe.contains(' ') { format!("\"{exe}\"") } else { exe };
    format!("\"statusLine\": {}", serde_json::json!({ "type": "command", "command": format!("{exe} {STATUS_ARG}") }))
}

/// The settings of the helper, from rustyfiles' settings; `None` while the switch is off.
pub fn wanted(s: &Settings) -> Option<Params> {
    let colour = |text: &str| rf_win::accent::parse_hex(text);
    s.usage_widget.then(|| Params {
        source: s.usage_widget_source,
        which: s.usage_widget_limit,
        style: s.usage_widget_style,
        show_used: s.usage_widget_show_used,
        background: s.usage_widget_background,
        background_color: colour(&s.usage_widget_background_color),
        accent: colour(&s.usage_widget_color).or_else(|| colour(&s.accent_color)),
        size: s.usage_widget_size,
        look: [s.hg_frost, s.hg_tint, s.hg_refraction, s.hg_saturation],
    })
}

/// Settings changed (or were loaded): the helper runs with these settings exactly while the switch is on and this process owns it.
pub fn sync(s: &Settings) {
    let want = wanted(s).filter(|_| crate::cursor_blur::owner(s));
    // (called at every settings change, most of them about something else)
    static LAST: Mutex<Option<Params>> = Mutex::new(None);
    {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if *last == want {
            return;
        }
        *last = want;
    }
    static TX: OnceLock<Sender<Cmd>> = OnceLock::new();
    let tx = TX.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel();
        let back = tx.clone();
        let _ = std::thread::Builder::new().name("rf-usage-widget".into()).spawn(move || supervise(rx, back));
        tx
    });
    let _ = tx.send(Cmd::Want(want));
}

enum Cmd {
    /// The helper should run with these settings, or not at all.
    Want(Option<Params>),
    /// Helper number `.0` ended.
    Ended(u64),
}

struct Running {
    id: u64,
    stdin: ChildStdin,
    glass: bool,
}

/// How long after each crash the helper is started again; after the last one it stays off until the switch is turned off and on (a
/// helper that keeps dying is broken on this PC).
const RETRY: [Duration; 3] = [Duration::from_secs(1), Duration::from_secs(5), Duration::from_secs(30)];

fn uses_glass(p: &Params) -> bool {
    p.background == Background::Glass
}

fn supervise(rx: Receiver<Cmd>, tx: Sender<Cmd>) {
    let mut want: Option<Params> = None;
    let mut running: Option<Running> = None;
    let mut next_id = 0u64;
    let mut crashes = 0usize;
    let mut retry_at: Option<Instant> = None;
    loop {
        let cmd = match retry_at {
            Some(at) => match rx.recv_timeout(at.saturating_duration_since(Instant::now())) {
                Ok(c) => Some(c),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            },
            None => match rx.recv() {
                Ok(c) => Some(c),
                Err(_) => return,
            },
        };
        let mut crashed = false;
        match cmd {
            Some(Cmd::Want(None)) => {
                // closing its input ends the helper (its end is not a crash: it is no longer the running one)
                (want, running, retry_at, crashes) = (None, None, None, 0);
            }
            Some(Cmd::Want(Some(p))) => {
                want = Some(p);
                // The glass is made when the helper starts, and the graphics device it loads is given back only by the end of the process.
                if running.as_ref().is_some_and(|r| r.glass != uses_glass(&p)) {
                    running = None;
                }
                if let Some(r) = running.as_mut() {
                    // (a write that fails means the helper is gone; its end comes as `Ended`)
                    let _ = writeln!(r.stdin, "{}", p.line()).and_then(|_| r.stdin.flush());
                }
            }
            Some(Cmd::Ended(id)) => {
                if running.as_ref().is_none_or(|r| r.id != id) {
                    continue;
                }
                running = None;
                crashed = true;
            }
            // the wait after a crash is over
            None => retry_at = None,
        }
        if let (Some(p), None, None, false) = (want, &running, retry_at, crashed)
            && crashes <= RETRY.len()
        {
            next_id += 1;
            match start(next_id, p, tx.clone()) {
                Ok(r) => running = Some(r),
                Err(e) => {
                    log::warn!("usage widget: the helper could not start: {e}");
                    crashed = true;
                }
            }
        }
        if crashed {
            match RETRY.get(crashes) {
                Some(d) => {
                    log::warn!("usage widget: the helper ended; starting it again in {} s", d.as_secs());
                    retry_at = Some(Instant::now() + *d);
                }
                None => log::warn!("usage widget: the helper keeps ending; it stays off until it is switched on again"),
            }
            crashes += 1;
        }
    }
}

/// Starts the helper with the settings as its first line; a thread of its own waits for its end.
fn start(id: u64, p: Params, tx: Sender<Cmd>) -> std::io::Result<Running> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut child = Command::new(std::env::current_exe()?)
        .arg(rf_win::usage_widget::ARG)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()?;
    let Some(mut stdin) = child.stdin.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(std::io::Error::other("no pipe"));
    };
    let _ = writeln!(stdin, "{}", p.line()).and_then(|_| stdin.flush());
    std::thread::Builder::new().name("rf-usage-widget-wait".into()).stack_size(64 * 1024).spawn(move || {
        let _ = child.wait();
        let _ = tx.send(Cmd::Ended(id));
    })?;
    Ok(Running { id, stdin, glass: uses_glass(&p) })
}

// ---------------------------------------------------------------- Settings

/// The sizes offered, percent.
const SIZES: [u8; 5] = [75, 100, 125, 150, 200];

/// The cards of Settings › Dock and shell › Widgets.
pub fn cards(p: &Palette, s: &Settings) -> Vec<AnyElement> {
    vec![
        card(
            p,
            L::Gauge,
            t!("Kullanım widget'ı"),
            Some(t!("Claude ve Codex limitlerinizden ne kadar kaldığını masaüstünde gösterir. Sürükleyerek taşıyın; çift tıklayınca bu sayfa açılır. rustyfiles çalıştığı sürece görünür.")),
            sw("usage-widget", p, s.usage_widget, |s, v| s.usage_widget = v),
        ),
        card(
            p,
            L::Layers,
            t!("Gösterilen hizmet"),
            None,
            dropdown(
                "usage-widget-source",
                p,
                s.usage_widget_source,
                vec![(Source::Both, t!("İkisi de").into()), (Source::Claude, "Claude".into()), (Source::Codex, "Codex".into())],
                |s, v| s.usage_widget_source = v,
            ),
        ),
        card(
            p,
            L::Clock,
            t!("Gösterilen limit"),
            Some(t!("İki hizmetin de takvim gününe bağlı bir limiti yok; kısa limit birkaç saatlik bir penceredir (bugün 5 saat).")),
            dropdown(
                "usage-widget-limit",
                p,
                s.usage_widget_limit,
                vec![(Which::Both, t!("İkisi de").into()), (Which::Short, t!("Kısa limit").into()), (Which::Weekly, t!("Haftalık limit").into())],
                |s, v| s.usage_widget_limit = v,
            ),
        ),
        card(
            p,
            L::Eye,
            t!("Widget gösterimi"),
            Some(t!("Halkanın çizgisi, limit tükendikçe saat yönünde incelir.")),
            dropdown(
                "usage-widget-style",
                p,
                s.usage_widget_style,
                vec![
                    (Style::RingPercent, t!("Halka ve yüzde").into()),
                    (Style::Ring, t!("Yalnızca halka").into()),
                    (Style::BarPercent, t!("Çubuk ve yüzde").into()),
                    (Style::Bar, t!("Yalnızca çubuk").into()),
                    (Style::Percent, t!("Yalnızca yüzde").into()),
                ],
                |s, v| s.usage_widget_style = v,
            ),
        ),
        card(p, L::Gauge, t!("Kalan yerine kullanılanı göster"), None, sw("usage-widget-used", p, s.usage_widget_show_used, |s, v| s.usage_widget_show_used = v)),
        card(p, L::Palette, t!("Widget rengi"), None, colour_row("usage-widget-color", p, t!("Widget rengi"), t!("Vurgu rengi"), &s.usage_widget_color, |s, v| s.usage_widget_color = v)),
        card(
            p,
            L::Square,
            t!("Widget arka planı"),
            Some(t!("HyperGlass ekran kartını kullanır ve ötekilerden çok daha fazla bellek ister.")),
            dropdown(
                "usage-widget-background",
                p,
                s.usage_widget_background,
                vec![
                    (Background::Tint, t!("Yarı saydam renk").into()),
                    (Background::Glass, "HyperGlass".into()),
                    (Background::Solid, t!("Düz renk").into()),
                    (Background::None, t!("Yok").into()),
                ],
                |s, v| s.usage_widget_background = v,
            ),
        ),
        card(
            p,
            L::Palette,
            t!("Widget arka plan rengi"),
            None,
            colour_row("usage-widget-background-color", p, t!("Widget arka plan rengi"), t!("Temanın rengi"), &s.usage_widget_background_color, |s, v| s.usage_widget_background_color = v),
        ),
        card(
            p,
            L::Monitor,
            t!("Widget boyutu"),
            None,
            dropdown("usage-widget-size", p, s.usage_widget_size, SIZES.iter().map(|&v| (v, crate::i18n::pct(f32::from(v)))).collect(), |s, v| s.usage_widget_size = v),
        ),
        card(
            p,
            L::Code,
            t!("Claude Code'u bağla"),
            Some(t!("Claude'un limitleri Claude Code'un durum satırından gelir. Kopyalanan satırı ~/.claude/settings.json dosyasına ekleyin. Kendi durum satırı betiğiniz varsa onun yerine betiğin girdisini bu komuta da gönderin. Codex için bir şey yapmak gerekmez.")),
            button("usage-widget-claude", p, t!("Kopyala"), |_, cx| {
                if let Ok(exe) = std::env::current_exe() {
                    cx.write_to_clipboard(ClipboardItem::new_string(status_line_setting(&exe)));
                }
            }),
        ),
    ]
}

/// A colour: the default, white, black or one of the accent colours, or any written as #RRGGBB.
fn colour_row(id: &'static str, p: &Palette, title: &'static str, default: &'static str, current: &str, set: fn(&mut Settings, String)) -> AnyElement {
    let chosen = rf_win::accent::parse_hex(current);
    let mut swatches = h_flex().flex_shrink_0().gap_2().items_center();
    for (i, c) in [0xFFFFFF, 0x000000].into_iter().chain(crate::settings_view::ACCENT_CHOICES).enumerate() {
        swatches = swatches.child(
            div()
                .id((id, i))
                .size(px(24.))
                .rounded_full()
                .bg(gpui_kit::rgb(c))
                .border_2()
                .border_color(if chosen == Some(c) { p.accent } else { p.border })
                .cursor_pointer()
                .on_click(move |_, _, cx| settings::update(cx, move |s| set(s, rf_win::accent::to_hex(c)))),
        );
    }
    let shown = current.trim().to_string();
    h_flex()
        .flex_wrap()
        .gap_2()
        .items_center()
        .justify_end()
        .children(chosen.is_some().then(|| button((id, 100usize), p, default, move |_, cx| settings::update(cx, move |s| set(s, String::new())))))
        .child(swatches)
        .child(button((id, 101usize), p, t!("Kendi rengim…"), move |window, cx| {
            crate::prompt::show(
                title,
                Some(t!("Rengi #RRGGBB biçiminde yazın, örneğin #F7630C.").to_string()),
                Some((shown.clone(), "#F7630C".to_string())),
                vec![
                    crate::prompt::Button::new(t!("Kaydet"), crate::prompt::Kind::Primary, move |text, _, cx| {
                        let color = crate::settings_view::accent_answer(&text.unwrap_or_default())?;
                        settings::update(cx, move |s| set(s, color));
                        Ok(())
                    }),
                    crate::prompt::Button::cancel(),
                ],
                window,
                cx,
            );
        }))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_off_until_switched_on_and_then_carries_the_choices() {
        let mut s = Settings::default();
        assert_eq!(wanted(&s), None);
        s.usage_widget = true;
        assert_eq!(wanted(&s), Some(Params { look: [s.hg_frost, s.hg_tint, s.hg_refraction, s.hg_saturation], ..Params::default() }));
        s.accent_color = "#107C10".into();
        assert_eq!(wanted(&s).unwrap().accent, Some(0x107C10), "the app's own accent");
        s.usage_widget_color = "#F7630C".into();
        s.usage_widget_background = Background::Solid;
        s.usage_widget_background_color = "no colour".into();
        let p = wanted(&s).unwrap();
        assert_eq!((p.accent, p.background, p.background_color), (Some(0xF7630C), Background::Solid, None));
    }

    #[test]
    fn the_choices_survive_a_save() {
        let s = Settings { usage_widget: true, usage_widget_style: Style::BarPercent, usage_widget_source: Source::Codex, ..Default::default() };
        let text = toml::to_string_pretty(&s).unwrap();
        assert!(text.contains("usage_widget_style = \"bar_percent\"") && text.contains("usage_widget_source = \"codex\""), "{text}");
        let back = Settings::parse_lenient_pub(&text).unwrap();
        assert_eq!(wanted(&back), wanted(&s));
    }

    #[test]
    fn the_status_line_command_survives_git_bash() {
        let command = |exe: &str| {
            let v: serde_json::Value = serde_json::from_str(&format!("{{{}}}", status_line_setting(Path::new(exe)))).unwrap();
            assert_eq!(v["statusLine"]["type"], "command");
            v["statusLine"]["command"].as_str().unwrap().to_string()
        };
        assert_eq!(command(r"C:\Apps\rustyfiles.exe"), "C:/Apps/rustyfiles.exe --claude-usage");
        assert_eq!(command(r"C:\My Apps\rustyfiles.exe"), r#""C:/My Apps/rustyfiles.exe" --claude-usage"#);
    }
}
