//! Settings' card and window for bringing the pins of Windows' Start into the Start panel's own list, with their folders. What is
//! read and what an import does is `rf_win::dock::startimport` (tested there); this file shows it and asks.
//!
//! Nothing is written before the user has seen what would happen: the window lists what would be added, what is pinned already,
//! what would go if the list were replaced, and what is left out and why. "Add" leaves every pin of now where it is. "Replace"
//! asks a second time. Either way the pin file is copied beside itself first, and the Dock's own pins are never touched.
//!
//! A card of its own and not an entry of the Dock page: an entry is one control on one settings field, and this is an action.
//!
//! It runs in the main rustyfiles (Settings is there) while the Start panel lives in the dock's process, which holds the pins in
//! memory once it has read them. So after the file is written the dock is told (`start-pins` on its pipe) and reads it again.

use std::path::PathBuf;

use gpui::*;
use rf_ui::{FluentBuilder as _, h_flex, v_flex};
use rf_ui::{Icon, IconName as L, tokens::icon};
use rf_win::dock::startimport::{self, Mode, Skipped, Source, Why};
use rf_win::dock::startpins::{self, Loaded, Pin, PinFile};

use crate::t;
use crate::theme::{self, Palette};

/// The card. It stands in two places: on the Dock page under the Start panel's own rows, because it fills that panel, and on
/// "Windows ile bütünleşme" (`settings_view::advanced`), because what it reads is Windows' own.
pub(crate) fn card(p: &Palette) -> AnyElement {
    crate::settings_view::card(
        p,
        L::Download,
        t!("Windows'un Başlat menüsünden içe aktar"),
        Some(t!("Windows'un Başlat menüsüne sabitlenmiş uygulamaları, içinde durdukları klasörlerle birlikte rustyfiles'ın Başlat paneline getirir. Önce nelerin ekleneceğini ve nelerin atlanacağını gösterir; Windows'un kendi Başlat menüsü ve Dock'a sabitlenenler değişmez.")),
        crate::settings_view::button("dock-start-import", p, t!("İçe aktar…"), |_, cx| open_window(cx)),
    )
}

fn pins_path() -> Option<PathBuf> {
    crate::settings::app_dir().map(|d| d.join(startpins::FILE))
}

fn source_name(source: Source) -> &'static str {
    match source {
        Source::Windows11 => t!("Windows 11 Başlat menüsü"),
    }
}

fn why_text(why: Why) -> &'static str {
    match why {
        Why::NotAnApp => t!("Tüm uygulamalar'da yok"),
        Why::Twice => t!("Windows'ta iki kez sabitlenmiş"),
    }
}

/// What was read: our own pins as they are, and what the source gives.
struct Read {
    present: PinFile,
    pins: Vec<Pin>,
    skipped: Vec<Skipped>,
    folders: bool,
}

enum State {
    Reading,
    /// Nothing can be shown (the line says why).
    Failed(String),
    Ready(Read),
    Writing,
    /// The import is done: the lines that say what happened.
    Done(Vec<String>),
}

struct ImportWindow {
    sources: Vec<Source>,
    source: Option<Source>,
    state: State,
    focus: FocusHandle,
    glass: crate::glass_watch::WindowGlass,
    _task: Option<Task<()>>,
}

impl ImportWindow {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let sources = startimport::sources();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut me = Self { source: sources.first().copied(), sources, state: State::Reading, focus, glass: Default::default(), _task: None };
        me.read(cx);
        me
    }

    /// Reads the chosen source and our own pin file, off the interface thread.
    fn read(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.source else {
            self.state = State::Failed(t!("Bu bilgisayarda içe aktarılabilecek bir Başlat menüsü bulunamadı.").to_string());
            return;
        };
        self.state = State::Reading;
        let folder_word = t!("Klasör");
        let work = cx.background_spawn(async move {
            // (the shell's own list, read now: the list of the last run that `apps()` may give first would leave out an app
            // installed since, and a replacing would remove its pin)
            let Some(apps) = crate::quick_search::apps_from_shell() else {
                return Err(t!("Uygulama listesi okunamadı; daha sonra yeniden deneyin."));
            };
            let present = match pins_path().map(|p| startpins::load_checked(&p)) {
                Some(Loaded::Found(f)) => f,
                Some(Loaded::Absent) => PinFile::default(),
                // (a file that is there and cannot be read may hold the user's pins: nothing is offered that would write over it)
                Some(Loaded::Unreadable) | None => return Err(t!("rustyfiles'ın sabitlenenler dosyası okunamıyor; hiçbir şey değiştirilmedi.")),
            };
            let layout = startimport::read(source, &apps).ok_or(t!("Başlat menüsü okunamadı."))?;
            let (pins, skipped) = startimport::incoming(&layout, &apps, folder_word);
            Ok(Read { present, pins, skipped, folders: layout.folders })
        });
        self._task = Some(cx.spawn(async move |this, cx| {
            let read = work.await;
            let _ = this.update(cx, |me, cx| {
                me.state = match read {
                    Ok(read) => State::Ready(read),
                    Err(why) => State::Failed(why.to_string()),
                };
                cx.notify();
            });
        }));
    }

    fn choose(&mut self, source: Source, cx: &mut Context<Self>) {
        if self.source != Some(source) && !matches!(self.state, State::Writing) {
            self.source = Some(source);
            self.read(cx);
            cx.notify();
        }
    }

    /// Writes the pin file (a copy of it first) and tells the dock, off the interface thread.
    fn apply(&mut self, mode: Mode, cx: &mut Context<Self>) {
        let State::Ready(read) = &self.state else { return };
        let Some(path) = pins_path() else { return };
        let pins = read.pins.clone();
        self.state = State::Writing;
        cx.notify();
        let work = cx.background_spawn(async move {
            let stamp = chrono::Local::now().format("%Y-%m-%d-%H%M%S").to_string();
            let done = startimport::apply(&path, &pins, mode, &stamp);
            // (a test copy's word reaches the user's own dock, which then only reads its own file again)
            let told = match &done {
                Ok(_) => super::control::tell_start_pins(),
                Err(e) => {
                    log::warn!("start import: {} was not written: {e}", path.display());
                    true
                }
            };
            done.map(|d| (d, told))
        });
        self._task = Some(cx.spawn(async move |this, cx| {
            let done = work.await;
            let _ = this.update(cx, |me, cx| {
                me.state = match done {
                    Ok((done, told)) => {
                        let mut lines = vec![match mode {
                            Mode::Add => t!("{n} sabitlenen eklendi.").replace("{n}", &done.plan.added.len().to_string()),
                            Mode::Replace => t!("Sabitlenenler Windows'un Başlat menüsündekilerle değiştirildi: {n} sabitlenen.").replace("{n}", &done.plan.file.pins.len().to_string()),
                        }];
                        if let Some(copy) = done.backup {
                            lines.push(t!("Önceki liste şurada duruyor: {path}").replace("{path}", &copy.display().to_string()));
                        }
                        if !told {
                            lines.push(t!("Dock'a haber verilemedi: Başlat'ta bir şey sabitlemeden ya da kaldırmadan önce Dock'u yeniden başlatın, yoksa önceki liste geri yazılır.").to_string());
                        }
                        State::Done(lines)
                    }
                    Err(e) => State::Failed(t!("İçe aktarılamadı: {why}").replace("{why}", &e.to_string())),
                };
                cx.notify();
            });
        }));
    }

    /// The second question before the present pins are replaced: how many go, and which.
    fn ask_replace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let State::Ready(read) = &self.state else { return };
        let removed = startimport::plan(&read.present, &read.pins, Mode::Replace).removed;
        let kept = t!("Şimdiki liste önce yedeklenir.");
        let message = if removed.is_empty() {
            format!("{} {kept}", t!("Şimdi sabitli olanların hepsi Windows'ta da sabitli; sıraları ve klasörleri Windows'taki gibi olur."))
        } else {
            // (every one of them is in the window's list; the question names the first ones again)
            let mut names = removed.iter().take(12).map(|p| p.name.clone()).collect::<Vec<_>>().join(", ");
            if removed.len() > 12 {
                names.push_str(&format!(" +{}", removed.len() - 12));
            }
            format!("{} {kept}", t!("{n} sabitlenen kaldırılacak: {names}.").replace("{n}", &removed.len().to_string()).replace("{names}", &names))
        };
        let me = cx.entity();
        crate::prompt::show(
            t!("Sabitlenenlerin yerine koy"),
            Some(message),
            None,
            vec![
                crate::prompt::Button::new(t!("Yerine koy"), crate::prompt::Kind::Danger, move |_, _, cx| {
                    me.update(cx, |w, cx| w.apply(Mode::Replace, cx));
                    Ok(())
                }),
                crate::prompt::Button::cancel(),
            ],
            window,
            cx,
        );
    }
}

fn action(id: &'static str, label: &'static str, primary: bool, enabled: bool, p: &Palette) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(32.))
        .px_4()
        .flex()
        .items_center()
        .justify_center()
        .rounded(theme::RADIUS_SM)
        .text_sm()
        .when(enabled, |d| d.tab_index(0))
        .when(primary, |d| d.bg(p.accent).text_color(p.accent_text).border_2().border_color(transparent_black()))
        .when(!primary, |d| d.bg(p.hover).border_1().border_color(p.border))
        .when(enabled && primary, |d| d.cursor_pointer().hover(|s| p.dialog_primary_hover(s)).active(|s| s.bg(p.dialog_colored_button(p.accent, true))))
        .when(enabled && !primary, |d| d.cursor_pointer().hover(|s| s.bg(p.dialog_button_hover())).active(|s| s.bg(p.dialog_button_pressed())))
        .when(!enabled, |d| d.opacity(0.45))
        .child(label)
}

/// A heading of the list with how many rows follow, and a quieter line under it.
fn heading(p: &Palette, text: &'static str, n: usize, note: Option<&'static str>) -> AnyElement {
    v_flex()
        .px_4()
        .pt_3()
        .pb_1()
        .gap_0p5()
        .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(text.replace("{n}", &n.to_string())))
        .children(note.map(|n| div().text_xs().text_color(p.text_secondary).child(n)))
        .into_any_element()
}

/// One pin: its name, and at the right what is said of it (its folder, or why it is left out).
fn line(p: &Palette, name: String, note: String, danger: bool) -> AnyElement {
    h_flex()
        .h(px(26.))
        .px_4()
        .gap_3()
        .items_center()
        .child(div().flex_1().min_w_0().text_sm().when(danger, |d| d.text_color(p.danger)).overflow_hidden().text_ellipsis().whitespace_nowrap().child(name))
        .child(div().flex_shrink_0().max_w(relative(0.5)).text_xs().text_color(p.text_secondary).overflow_hidden().text_ellipsis().whitespace_nowrap().child(note))
        .into_any_element()
}

fn folder_of(pin: &Pin) -> String {
    pin.folder.clone().unwrap_or_default()
}

/// The rows of the preview: what would be added, what is pinned already, what a replacing would remove, what is left out.
fn preview(p: &Palette, read: &Read) -> Vec<AnyElement> {
    let add = startimport::plan(&read.present, &read.pins, Mode::Add);
    let removed = startimport::plan(&read.present, &read.pins, Mode::Replace).removed;
    let mut out = Vec::new();
    if !read.folders {
        out.push(
            h_flex()
                .mx_4()
                .mt_3()
                .px_3()
                .py_2()
                .gap_2()
                .items_start()
                .rounded(theme::RADIUS_SM)
                .bg(p.danger.opacity(0.10))
                .text_xs()
                .text_color(p.danger)
                .child(Icon::new(L::TriangleAlert).size(icon::XS))
                .child(div().child(t!("Windows'un Başlat klasörleri okunamadı: sabitlenenler klasörsüz içe aktarılır.")))
                .into_any_element(),
        );
    }
    if read.pins.is_empty() {
        out.push(div().px_4().pt_3().text_sm().text_color(p.text_secondary).child(t!("Windows'ta sabitlenmiş bir uygulama bulunamadı.")).into_any_element());
    }
    if !add.added.is_empty() {
        out.push(heading(p, t!("Eklenecek ({n})"), add.added.len(), None));
        out.extend(add.added.iter().map(|pin| line(p, pin.name.clone(), folder_of(pin), false)));
    }
    if !add.kept.is_empty() {
        out.push(heading(p, t!("Zaten sabitli ({n})"), add.kept.len(), Some(t!("Eklerken olduğu yerde ve olduğu klasörde kalır; yerine koyarken Windows'taki yerine ve klasörüne geçer."))));
        out.extend(add.kept.iter().map(|pin| line(p, pin.name.clone(), folder_of(pin), false)));
    }
    if !removed.is_empty() {
        out.push(heading(p, t!("Yerine koyulursa kaldırılacak ({n})"), removed.len(), None));
        out.extend(removed.iter().map(|pin| line(p, pin.name.clone(), folder_of(pin), true)));
    }
    if !read.skipped.is_empty() {
        out.push(heading(p, t!("Atlanan ({n})"), read.skipped.len(), None));
        out.extend(read.skipped.iter().map(|s| line(p, s.what.clone(), why_text(s.why).to_string(), false)));
    }
    out
}

impl Render for ImportWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window);
        self.glass.sync(crate::theme::window_glass(), p.dark, crate::theme::cleartype_material(WindowBackgroundAppearance::MicaBackdrop), window, cx, |w: &mut ImportWindow| &mut w.glass);

        let chosen = self.source;
        let sources = h_flex().px_4().py_3().gap_2().items_center().border_b_1().border_color(p.divider).child(div().text_sm().text_color(p.text_secondary).child(t!("Kaynak"))).children(
            self.sources.iter().enumerate().map(|(i, &source)| {
                let on = chosen == Some(source);
                h_flex()
                    .id(("start-import-source", i))
                    .h(px(28.))
                    .px_2p5()
                    .gap_1p5()
                    .items_center()
                    .rounded(theme::RADIUS_SM)
                    .border_1()
                    .border_color(if on { p.accent } else { p.border })
                    .bg(p.hover)
                    .text_sm()
                    .tab_index(0)
                    .when(on, |d| d.child(Icon::new(L::Check).size(icon::SM)))
                    .child(source_name(source))
                    .when(!on, |d| d.cursor_pointer().on_click(cx.listener(move |this, _, _, cx| this.choose(source, cx))))
            }),
        );

        let message = |text: String, danger: bool| div().flex_1().flex().items_center().justify_center().px_6().text_sm().text_color(if danger { p.danger } else { p.text_secondary }).child(text).into_any_element();
        let body: AnyElement = match &self.state {
            State::Reading => message(t!("Başlat menüsü okunuyor…").to_string(), false),
            State::Writing => message(t!("Yazılıyor…").to_string(), false),
            State::Failed(why) => message(why.clone(), true),
            State::Done(lines) => v_flex().flex_1().items_center().justify_center().gap_1().px_6().text_sm().children(lines.iter().map(|l| div().child(l.clone()))).into_any_element(),
            State::Ready(read) => v_flex().id("start-import-list").flex_1().min_h_0().overflow_y_scroll().pb_3().children(preview(&p, read)).into_any_element(),
        };

        let (can_add, can_replace) = match &self.state {
            State::Ready(read) => (read.pins.iter().any(|pin| !read.present.is_pinned(&pin.id)), !read.pins.is_empty()),
            _ => (false, false),
        };
        let over = matches!(self.state, State::Done(_) | State::Failed(_));
        let footer = h_flex()
            .px_4()
            .py_3()
            .gap_2()
            .items_center()
            .border_t_1()
            .border_color(p.divider)
            .child(div().flex_1())
            .child(action("start-import-cancel", if over { t!("Kapat") } else { t!("İptal") }, false, true, &p).on_click(|_, window, _| window.remove_window()))
            .when(!over, |d| {
                d.child(action("start-import-replace", t!("Sabitlenenlerin yerine koy…"), false, can_replace, &p).when(can_replace, |b| b.on_click(cx.listener(|this, _, window, cx| this.ask_replace(window, cx)))))
                    .child(action("start-import-add", t!("Sabitlenenlere ekle"), true, can_add, &p).when(can_add, |b| b.on_click(cx.listener(|this, _, _, cx| this.apply(Mode::Add, cx)))))
            });

        v_flex()
            .relative()
            .size_full()
            .bg(p.content_bg)
            .text_color(p.text)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|_, ev: &KeyDownEvent, window, cx| {
                if ev.keystroke.key == "escape" {
                    window.remove_window();
                    cx.stop_propagation();
                }
            }))
            .child(
                p.title_bar(theme::TITLEBAR_H, rf_ui::tokens::typography::CAPTION.apply(
                    div().text_color(p.text_secondary).child(t!("Başlat'a sabitlenenleri içe aktar")),
                )),
            )
            .child(sources)
            .child(body)
            .child(footer)
            // (the second question before replacing is the prompt dialog: this window must paint it)
            .children(crate::prompt::current(window, cx))
    }
}

struct OpenWindow(Option<WindowHandle<ImportWindow>>);
impl Global for OpenWindow {}

/// The import window (the card's button); one at a time: a second ask brings the first forward.
fn open_window(cx: &mut App) {
    if let Some(h) = cx.try_global::<OpenWindow>().and_then(|w| w.0)
        && h.update(cx, |w, window, _| {
            window.activate_window();
            w.glass.notify_shown();
        })
        .is_ok()
    {
        return;
    }
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::centered(None, size(px(620.), px(640.)), cx)),
        window_min_size: Some(size(px(460.), px(360.))),
        window_background: crate::theme::cleartype_material(WindowBackgroundAppearance::MicaBackdrop),
        ..rf_ui::title_bar::window_options()
    };
    // (the window opens through a task, a tick later: a second ask in between must not make a second window)
    static OPENING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if OPENING.swap(true, std::sync::atomic::Ordering::AcqRel) {
        return;
    }
    let opened = cx.open_window(options, |window, cx| {
        window.set_window_title(t!("Başlat'a sabitlenenleri içe aktar"));
        // it lies over the Settings window: with glass behind it, the glass must not bend its picture
        crate::glass::keep_out_of_capture(crate::look::window::hwnd_of(window));
        cx.new(|cx| ImportWindow::new(window, cx))
    });
    cx.spawn(async move |cx| {
        let result = opened.await;
        OPENING.store(false, std::sync::atomic::Ordering::Release);
        match result {
            Ok(h) => {
                let _ = cx.update(|cx| cx.set_global(OpenWindow(Some(h))));
            }
            Err(e) => log::warn!("start import window: {e:#}"),
        }
    })
    .detach();
}
