//! Önizleme bölmesinde Markdown ve düz metin düzenleme (issue 2205): çok satırlı bir metin
//! kutusu, tek adımda kaydetme (`rf_core::textedit`) ve dosya bu sırada diskte değiştiyse uyarı.
//!
//! Editing a Markdown or plain text file in the preview pane: a multi-line text box over the
//! file, the atomic save of `rf_core::textedit`, and a warning when the file changed on disk
//! while it was being edited.

use std::path::{Path, PathBuf};

use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_core::textedit::{EditBuffer, LeaveEdit, SaveError, leave_edit};

use crate::t;
use crate::theme::Palette;

/// One file being edited: the text box, the file it came from, and how the last save went.
/// The viewer that made it keeps it while it is open and drops it once [`TextEdit::is_done`]
/// says the user is finished.
pub struct TextEdit {
    path: PathBuf,
    buffer: EditBuffer,
    input: Entity<TextareaState>,
    /// The last save's error, shown under the bar.
    error: Option<SharedString>,
    /// The file changed on disk: the next save asks before it overwrites the other program's text.
    changed: bool,
    /// "Done" was pressed with unsaved text: ask before throwing it away.
    confirming: bool,
    /// The user is finished; the viewer reads this and goes back to the preview.
    done: bool,
    /// Text was written to the file: the preview under the editor has to read it again.
    saved: bool,
    _sub: Subscription,
    /// Takes Escape before the text box does (see [`TextEdit::new`]).
    _keys: Subscription,
}

impl TextEdit {
    /// Opens the file for editing; `None` when it cannot be edited (the viewer only offers the
    /// Edit item for a file `rf_core::textedit::editable_path` accepts, but the encoding can
    /// still say no).
    pub fn new(path: &Path, window: &mut Window, cx: &mut App) -> Option<Entity<Self>> {
        let buffer = match EditBuffer::open(path) {
            Ok(b) => b,
            Err(e) => {
                log::warn!("look: {} cannot be edited: {e}", path.display());
                return None;
            }
        };
        Some(cx.new(|cx| {
            let input = cx.new(|cx| TextareaState::new(window, cx).default_value(buffer.text()));
            let _sub = cx.subscribe_in(&input, window, |this: &mut TextEdit, _, ev: &InputEvent, _window, cx| {
                // (a new edit clears the error the bar shows for the last save)
                if matches!(ev, InputEvent::Change) && this.error.take().is_some() {
                    cx.notify();
                }
            });
            // typing starts right away
            input.update(cx, |s, cx| s.focus(window, cx));
            // The text box has Escape of its own (its `Escape` action): taken here, before any
            // action is dispatched, Escape means "leave the edit", with the same question when
            // there is unsaved text. Otherwise the box would take the key and the window would
            // close under the editor.
            let this = cx.weak_entity();
            let focus = input.read(cx).focus_handle(cx);
            let _keys = cx.intercept_keystrokes(move |ev, window, cx| {
                let m = &ev.keystroke.modifiers;
                if ev.keystroke.key != "escape" || m.control || m.alt || m.shift || m.platform {
                    return;
                }
                if !focus.is_focused(window) {
                    return;
                }
                let Some(this) = this.upgrade() else { return };
                cx.stop_propagation();
                let _ = this.update(cx, |edit, cx| edit.cancel(cx));
            });
            TextEdit {
                path: path.to_path_buf(),
                buffer,
                input,
                error: None,
                changed: false,
                confirming: false,
                done: false,
                saved: false,
                _sub,
                _keys,
            }
        }))
    }

    pub fn is_done(&self) -> bool {
        self.done
    }

    /// Whether text was written to the file (the preview under the editor is then out of date).
    pub fn was_saved(&self) -> bool {
        self.saved
    }

    fn text(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    fn dirty(&self, cx: &App) -> bool {
        self.text(cx) != self.buffer.text()
    }

    /// Saves the text box's text. `overwrite` replaces a file that changed on disk meanwhile.
    pub fn save(&mut self, overwrite: bool, cx: &mut Context<Self>) {
        self.buffer.set_text(self.text(cx));
        let wrote = self.buffer.dirty();
        match self.buffer.save(overwrite) {
            Ok(()) => {
                self.error = None;
                self.changed = false;
                self.confirming = false;
                self.saved |= wrote;
            }
            Err(SaveError::ChangedOnDisk) => {
                self.changed = true;
                self.error = Some(t!("Dosya diskte değişti: üzerine yazmadan önce onaylayın").into());
            }
            Err(e) => self.error = Some(e.to_string().into()),
        }
        cx.notify();
    }

    /// "Done": back to the preview, but not over unsaved text.
    pub fn request_done(&mut self, cx: &mut Context<Self>) {
        match leave_edit(self.dirty(cx), false) {
            LeaveEdit::Ask => self.confirming = true,
            _ => self.done = true,
        }
        cx.notify();
    }

    /// Escape: puts the discard question away, or leaves the edit (asking first when the text
    /// box has unsaved text).
    fn cancel(&mut self, cx: &mut Context<Self>) {
        match leave_edit(self.dirty(cx), self.confirming) {
            LeaveEdit::Dismiss => self.confirming = false,
            LeaveEdit::Ask => self.confirming = true,
            LeaveEdit::Close => self.done = true,
        }
        cx.notify();
    }
}


/// The editor of one viewer, in an entity of its own: a viewer is a plain struct (not an
/// entity), so the menu's action needs somewhere it can open and close the editor.
#[derive(Default)]
pub struct EditHost {
    path: PathBuf,
    edit: Option<Entity<TextEdit>>,
    /// The editor saved before it closed: the preview has to read the file again.
    saved: bool,
}

impl EditHost {
    pub fn new(path: PathBuf, cx: &mut App) -> Entity<Self> {
        cx.new(|_| EditHost { path, edit: None, saved: false })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Opens the editor, or closes it when it is already open (asking first over unsaved text).
    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(edit) = self.edit.clone() {
            edit.update(cx, |e, cx| e.request_done(cx));
            cx.notify();
            return;
        }
        self.edit = TextEdit::new(&self.path, window, cx);
        cx.notify();
    }

    pub fn is_open(&self) -> bool {
        self.edit.is_some()
    }

    /// Unsaved text in the editor: closing or switching the preview has to ask first.
    pub fn unsaved(&self, cx: &App) -> bool {
        self.edit.as_ref().is_some_and(|e| e.read(cx).dirty(cx))
    }

    /// The editor on show, unless it is finished (then it is dropped here and the preview
    /// comes back).
    pub fn current(&mut self, cx: &mut Context<Self>) -> Option<Entity<TextEdit>> {
        let edit = self.edit.clone()?;
        if edit.read(cx).is_done() {
            self.saved |= edit.read(cx).was_saved();
            self.edit = None;
            None
        } else {
            Some(edit)
        }
    }

    /// Whether the editor saved text before it closed: the preview under it is out of date and
    /// reads the file again (once).
    pub fn take_saved(&mut self) -> bool {
        std::mem::take(&mut self.saved)
    }

    /// Throws the editor's text away: the question was answered and the preview comes back (a
    /// save it made meanwhile still reloads it).
    pub fn discard(&mut self, cx: &mut Context<Self>) {
        if let Some(edit) = self.edit.take() {
            self.saved |= edit.read(cx).was_saved();
        }
        cx.notify();
    }

    /// The keys the editor takes while it is open: Ctrl+S saves. True when the key was taken.
    pub fn key(&mut self, key: &str, mods: &Modifiers, cx: &mut Context<Self>) -> bool {
        if !(mods.control && !mods.alt && !mods.shift && !mods.platform && key == "s") {
            return false;
        }
        let Some(edit) = self.edit.clone() else { return false };
        edit.update(cx, |e, cx| e.save(false, cx));
        true
    }
}

impl Render for TextEdit {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window);
        let dirty = self.dirty(cx);
        let name = self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let button = |id: &'static str, label: SharedString, primary: bool| {
            div()
                .id(id)
                .px_3()
                .py_1()
                .rounded(crate::theme::RADIUS_SM)
                .text_sm()
                .cursor_pointer()
                .bg(if primary { p.accent } else { p.hover })
                .text_color(if primary { p.content_bg } else { p.text })
                .child(label)
        };
        v_flex()
            .size_full()
            .bg(p.content_bg)
            .text_color(p.text)
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .px_3()
                    .py_1p5()
                    .border_b_1()
                    .border_color(p.border)
                    .bg(p.card_bg)
                    .text_sm()
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    // unsaved changes
                    .when(dirty, |d| d.child(div().w(px(8.)).h(px(8.)).rounded_full().bg(p.accent)))
                    .child(button("edit-save", t!("Kaydet").into(), true).on_click(cx.listener(|this, _, _, cx| this.save(false, cx))))
                    .when(self.changed, |d| {
                        d.child(button("edit-overwrite", t!("Üzerine yaz").into(), false).on_click(cx.listener(|this, _, _, cx| this.save(true, cx))))
                    })
                    .child(button("edit-done", t!("Bitti").into(), false).on_click(cx.listener(|this, _, _, cx| this.request_done(cx)))),
            )
            .when_some(self.error.clone(), |d, e| d.child(div().px_3().py_1().text_sm().text_color(p.danger).child(e)))
            .when(self.confirming, |d| {
                d.child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .px_3()
                        .py_1p5()
                        .bg(p.card_bg)
                        .border_b_1()
                        .border_color(p.border)
                        .text_sm()
                        .child(div().flex_1().child(t!("Kaydedilmemiş değişiklikler atılsın mı?")))
                        .child(button("edit-discard", t!("At").into(), false).on_click(cx.listener(|this, _, _, cx| {
                            this.done = true;
                            this.confirming = false;
                            cx.notify();
                        })))
                        .child(button("edit-cancel", t!("İptal").into(), true).on_click(cx.listener(|this, _, _, cx| {
                            this.confirming = false;
                            cx.notify();
                        }))),
                )
            })
            .child(div().flex_1().min_h_0().p_2().child(Textarea::new(&self.input).bordered(false).appearance(false).h_full()))
    }
}
