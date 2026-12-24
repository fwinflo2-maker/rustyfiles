//! Documents shown without the program that made them: Word, Excel, PowerPoint and
//! OpenDocument files, RTF and HTML as formatted text; SQLite databases, crash dumps and
//! prefetch files as a summary (`rf_win::docs` turns them into Markdown or HTML). Text and
//! structure only: no fonts, pictures or page layout.
//!
//! The file is read on a background thread; "Opening…" shows until it is ready.

use gpui::*;
use rf_ui::text::Markdown;

use crate::look::viewer::{Prepared, Probe, Viewer};
use crate::t;
use rf_win::docs::{Doc, Kind};

#[derive(Default)]
pub struct DocumentViewer {
    view: Option<Entity<DocView>>,
}

pub(super) struct DocView {
    doc: Option<Result<Shown, String>>,
    /// An Office file's view, once drawn: the window asks it whether its find box has the keyboard.
    office_ui: Option<Entity<crate::office_view::OfficeView>>,
}

pub(super) enum Shown {
    Page(Markdown),
    /// The Markdown of a Word, Excel or PowerPoint file: drawn as the preview pane draws it (`office_view`), with its tables as
    /// grids, a workbook's sheets as tabs, a find box and the zoom. As a page here it was light text on black with the tables as
    /// text, unlike the pane (the user: "the old black unstructured version").
    /// (`path`: the file, for the pictures of a Word text)
    Office { path: std::path::PathBuf, md: SharedString, sheet: bool },
}

impl From<Markdown> for Shown {
    fn from(doc: Markdown) -> Self {
        Self::Page(doc)
    }
}

impl DocView {
    /// Loading and parsing belong to the same job. Keep only the rendered
    /// document after conversion, including for large notebooks and sheets.
    pub(super) fn load<T: Into<Shown> + Send + 'static>(cx: &mut App, read: impl FnOnce() -> Result<T, String> + Send + 'static) -> Entity<Self> {
        cx.new(|cx| {
            let task = cx.background_spawn(async move { read() });
            cx.spawn(async move |this, cx| {
                let doc = task.await;
                let _ = this.update(cx, |v: &mut DocView, cx| {
                    v.doc = Some(doc.map(Into::into));
                    cx.notify();
                });
            }).detach();
            Self { doc: None, office_ui: None }
        })
    }
}

impl Render for DocView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = crate::theme::Palette::for_window(window);
        let page = div().id("dl-doc-scroll").size_full().overflow_y_scroll().bg(p.content_bg).text_color(p.text).px_8().py_6();
        match &self.doc {
            Some(Err(e)) => div().size_full().p_4().text_color(p.danger).child(crate::i18n::td(e)).into_any_element(),
            Some(Ok(Shown::Page(text))) => text.in_pane(page, window).into_any_element(),
            Some(Ok(Shown::Office { path, md, sheet })) => {
                // the white page of the preview's setting too (`preview_office_light`)
                let paper = crate::preview::Preview::office_palette(&p, cx).unwrap_or(p);
                let ui = crate::office_view::office_view_entity("dl-office", path, md, *sheet, &paper, 14.0, window, cx);
                self.office_ui = Some(ui.clone());
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .bg(paper.content_bg)
                    .text_color(paper.text)
                    .px_6()
                    .py_4()
                    .child(ui)
                    .into_any_element()
            }
            _ => div().size_full().p_6().text_sm().text_color(p.text_secondary).child(t!("Açılıyor…")).into_any_element(),
        }
    }
}

fn kind(f: &Probe) -> Option<Kind> {
    if !f.is_file() {
        return None;
    }
    rf_win::docs::kind_of(&f.ext, &f.head)
}

impl Viewer for DocumentViewer {
    fn name(&self) -> &'static str {
        "document"
    }
    fn priority(&self) -> i32 {
        // ahead of the archive viewer (a docx is a zip) and the text viewer (HTML, RTF)
        -4
    }
    fn can_handle(&self, f: &Probe) -> bool {
        kind(f).is_some()
    }
    fn prepare(&mut self, f: &Probe, cx: &mut App) -> Prepared {
        let path = f.path.clone();
        let office = match &*f.ext.to_ascii_lowercase() {
            "xlsx" | "xlsm" | "xltx" => Some(true),
            "docx" | "docm" | "dotx" | "pptx" | "pptm" | "ppsx" | "potx" => Some(false),
            _ => None,
        };
        self.view = kind(f).map(|kind| DocView::load(cx, move || {
            let doc = rf_win::docs::read(&path, kind, &|s| crate::i18n::t(s).to_string()).map_err(|e| format!("{e:#}"))?;
            let source = match doc {
                Doc::Markdown(md) => md,
                Doc::Html(html) => super::markdown::html_page_as_text(&html),
            };
            Ok(match office {
                Some(sheet) => Shown::Office { path, md: source.into(), sheet },
                None => Shown::Page(Markdown::parse(&source, super::markdown::open_link)),
            })
        }));
        Prepared::new((900.0, 760.0), super::file_name(&f.path))
    }
    fn render(&mut self, _window: &mut Window, _cx: &mut App) -> AnyElement {
        match &self.view {
            Some(v) => v.clone().into_any_element(),
            None => div().into_any_element(),
        }
    }
    fn has_keys(&self, window: &Window, cx: &App) -> bool {
        let ui = self.view.as_ref().and_then(|v| v.read(cx).office_ui.clone());
        ui.is_some_and(|ui| ui.read(cx).has_keys(window, cx))
    }
    fn cleanup(&mut self) {
        self.view = None;
    }
}
