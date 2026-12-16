//! The preview pane laid out for a wide and low box: the pane under the file list (setting `preview_position` = bottom).
//!
//! The pane at the right is a tall column (picture, name, text, properties, hash). Here the same things stand side by side:
//! the picture or icon at the left, the name and the properties in columns beside it, a text / archive / shortcut block
//! after them when the file has one, and the hash action in a column at the right (or under the properties when the pane
//! is not wide enough for a column). A video's player bar stands under its picture. What goes where, and how many columns the
//! properties get, is decided by the pure rules in `rf_core::previewpane`; this file only draws them.
//!
//! This is a child module of `preview` (see the `#[path]` line there): it uses the pane's own state, so a video, a Windows
//! preview handler, the text and the properties behave exactly as at the right.

use super::*;
use rf_core::previewpane::{self as pp, VisualKind};

impl Preview {
    /// The editor session for `path` while it is being edited (issue 2205): once open it stays
    /// until closed, even if the setting is switched off meanwhile (the setting gates opening, not
    /// the box that already holds someone's edits).
    pub(super) fn edit_session(&self, path: &Path) -> Option<&EditSession> {
        let s = self.editing.as_ref()?;
        (s.path == path).then_some(s)
    }

    /// Opens the editor on the shown file (issue 2205): the whole file is read on a background thread
    /// (the preview's own head would cut it), its shape is kept, and the disk mark is stamped from
    /// the fresh `Entry` the workspace hands the pane.
    fn edit_open(&mut self, path: PathBuf, e: Entry, _window: &mut Window, cx: &mut Context<Self>) {
        let mark = (e.size, e.modified_ms);
        let work_path = path.clone();
        let work = cx.background_spawn(async move { read_editable(&work_path) });
        cx.spawn(async move |this, cx| {
            let loaded = work.await;
            let Some((text, bom, crlf)) = loaded else { return };
            let _ = this.update_in(cx, |pv, window, cx| {
                if pv.target.as_ref().is_some_and(|(tp, _)| *tp == path) && pv.editing.is_none() {
                    // (not focused yet: the pane should not steal the list's keys until the user clicks the box)
                    let input = cx.new(|cx| TextareaState::new(window, cx));
                    let sub = cx.subscribe_in(&input, window, |_this: &mut Preview, _, ev: &InputEvent, _, cx| {
                        if matches!(ev, InputEvent::Change) {
                            cx.notify();
                        }
                    });
                    input.update(cx, |st, cx| st.set_value(text.clone(), window, cx));
                    pv.editing = Some(EditSession { path: path.clone(), loaded: text, bom, crlf, mark, input, asking: None, _sub: sub });
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Whether the box holds changes (issue 2205): the value against what was loaded, nothing stored.
    fn edit_dirty(&self, cx: &App) -> bool {
        self.editing.as_ref().is_some_and(|s| s.input.read(cx).value().as_ref() != s.loaded)
    }

    /// Saves the box to its file (issue 2205): the write runs on a background thread, and the disk
    /// mark is checked on it (`confirm` is taken from the UI thread before the write starts, so a
    /// prompt is shown from the UI, never from the worker).
    fn edit_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.editing.as_ref() else { return };
        let path = s.path.clone();
        let text = s.input.read(cx).value().to_string();
        let (mark, bom, crlf) = (s.mark, s.bom, s.crlf);
        let confirm = std::fs::metadata(&path).map(|m| (m.len(), m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64))).is_ok_and(|now| now != mark);
        if confirm {
            let rx = crate::prompt::ask(t!("Dosya değişti"), t!("Bu dosya siz düzenlerken diskte değişti. Kaydederseniz diskteki hâliyle üzerine yazılmış olur. Yine de kaydedilsin mi?").to_string(), window, cx);
            cx.spawn(async move |this, cx| {
                let yes = rx.await.unwrap_or(false);
                if yes {
                    let _ = this.update_in(cx, |pv, _window, cx| pv.edit_write(path, text, bom, crlf, cx));
                }
            })
            .detach();
            return;
        }
        self.edit_write(path, text, bom, crlf, cx);
    }

    /// Writes `text` back (issue 2205), then takes the editor down and re-reads the file for the
    /// rendered preview. The disk work is backgrounded; the bookkeeping is the pane's.
    fn edit_write(&mut self, path: PathBuf, text: String, bom: bool, crlf: bool, cx: &mut Context<Self>) {
        let bytes = encode_editable(&text, bom, crlf);
        let write_path = path.clone();
        let work = cx.background_spawn(async move {
            let ok = std::fs::write(&write_path, &bytes).is_ok();
            let mark = std::fs::metadata(&write_path).map(|m| (m.len(), m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64))).ok();
            (ok, mark, read_text_head(&write_path))
        });
        cx.spawn(async move |this, cx| {
            let (ok, mark, head) = work.await;
            if !ok {
                return;
            }
            let _ = this.update(cx, |pv, cx| {
                if pv.editing.as_ref().is_some_and(|s| s.path == path) {
                    pv.editing = None;
                }
                if pv.target.as_ref().is_some_and(|(tp, _)| *tp == path) {
                    if let Some(head) = head {
                        pv.text = Some((path.clone(), head.into()));
                    }
                    if let Some(mark) = mark {
                        if let Some((_, e)) = pv.target.as_mut() {
                            e.size = mark.0;
                            e.modified_ms = mark.1;
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Leaves the editor (issue 2205): clean, it just closes; dirty, it asks first (Esc and the
    /// target change in `set_target` both come here in spirit).
    fn edit_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.edit_dirty(cx) {
            let rx = crate::prompt::ask(t!("Kaydedilmemiş değişiklikler"), t!("Kaydedilmemiş değişiklikler kaybolacak. Yine de çıkılsın mı?").to_string(), window, cx);
            cx.spawn(async move |this, cx| {
                if rx.await.unwrap_or(false) {
                    let _ = this.update(cx, |pv, cx| {
                        pv.editing = None;
                        cx.notify();
                    });
                }
            })
            .detach();
            return;
        }
        self.editing = None;
        cx.notify();
    }

    /// The editor box and its one-line bar (issue 2205): the dirty dot by the file's name, Save and
    /// Done in the bar. Ctrl+S saves and Esc leaves, caught on the box's own key-down (the pane's
    /// capture handlers never see keys meant for an input).
    pub(super) fn render_edit(&mut self, path: &Path, tall: bool, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let (input, dirty) = match self.editing.as_ref() {
            Some(s) if s.path == path => (s.input.clone(), self.edit_dirty(cx)),
            _ => return div().into_any_element(),
        };
        let box_el = div()
            .id("preview-edit-box")
            .flex_1()
            .min_h_0()
            .w_full()
            .when(tall, |d| d.h_full())
            .when(!tall, |d| d.h(px(360.)))
            .child(Textarea::new(&input).h_full())
            .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
                if ev.keystroke.modifiers.control && ev.keystroke.key == "s" {
                    this.edit_save(window, cx);
                } else if ev.keystroke.key == "escape" {
                    this.edit_close(window, cx);
                }
            }));
        let bar = h_flex()
            .w_full()
            .gap_2()
            .items_center()
            .text_xs()
            .child(
                div()
                    .when(dirty, |d| d.child(div().size(px(8.)).rounded_full().bg(p.danger).id("preview-edit-dot")))
                    .when(!dirty, |d| d.child(div().size(px(8.)).rounded_full().bg(p.border).id("preview-edit-dot"))),
            )
            .child(div().flex_1().text_color(p.text_secondary).child(if dirty { t!("Kaydedilmemiş değişiklikler") } else { t!("Düzenleniyor") }))
            .child(
                div()
                    .id("preview-edit-save")
                    .px_2()
                    .py_1()
                    .rounded(theme::RADIUS_SM)
                    .bg(p.pressed)
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.85))
                    .child(t!("Kaydet"))
                    .on_click(cx.listener(move |this, _, window, cx| this.edit_save(window, cx))),
            )
            .child(
                div()
                    .id("preview-edit-done")
                    .px_2()
                    .py_1()
                    .rounded(theme::RADIUS_SM)
                    .bg(p.hover)
                    .cursor_pointer()
                    .hover(|s| s.bg(p.pressed))
                    .child(t!("Bitti"))
                    .on_click(cx.listener(move |this, _, window, cx| this.edit_close(window, cx))),
            );
        v_flex().w_full().gap_1p5().children(if tall { vec![box_el.into_any_element(), bar.into_any_element()] } else { vec![bar.into_any_element(), box_el.into_any_element()] }).into_any_element()
    }

    /// The pane's small-button style for the editor's bar (issue 2205), as the hash button draws it.
    pub(super) fn render_edit_button(&self, p: &Palette, path: PathBuf, e: Entry, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.editing.is_some() || !editable_file(&path, &e, cx.global::<crate::settings::Settings>().preview_edit_text) || !self.text.as_ref().is_some_and(|(tp, _)| *tp == path) {
            return None;
        }
        Some(
            div()
                .id("preview-edit-btn")
                .px_3()
                .py_1p5()
                .rounded(theme::RADIUS_SM)
                .bg(p.hover)
                .hover(|s| s.bg(p.pressed))
                .cursor_pointer()
                .text_sm()
                .child(h_flex().gap_1().items_center().child(Icon::new(L::Pencil).size(px(14.)).text_color(p.text_secondary)).child(t!("Düzenle")))
                .on_click(cx.listener(move |this, _, window, cx| this.edit_open(path.clone(), e.clone(), window, cx)))
                .into_any_element(),
        )
    }

    /// A target change while editing (issue 2205): the pane asks before the edit is thrown away, and
    /// until it answers the current file stays put. `true` = the change may go ahead. The question
    /// is asked once: further switches meanwhile just wait, and a "yes" applies the last target
    /// asked about (the workspace asks again each frame until then, so nothing is lost). A "no" is
    /// remembered by path: the same selection keeps the old file without asking again, and the
    /// question comes back once the pane is back on the edited file or another file is picked.
    pub(super) fn edit_allows_switch(&mut self, target: &Option<(PathBuf, Entry)>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(s) = self.editing.as_ref() else { return true };
        let same = target.as_ref().is_some_and(|(p, _)| *p == s.path);
        if same {
            return true;
        }
        if self.edit_dirty(cx) {
            let pending = self.editing.as_mut().expect("checked above");
            let pending_path = target.as_ref().map(|(p, _)| p);
            let declined_here = matches!(&pending.asking, Some(EditAsk::Declined(d)) if d.as_ref().map(|(p, _)| p) == pending_path);
            if declined_here {
                return false;
            }
            if pending.asking.is_some() {
                pending.asking = Some(EditAsk::Switch(target.clone()));
                return false;
            }
            pending.asking = Some(EditAsk::Switch(target.clone()));
            let rx = crate::prompt::ask(t!("Kaydedilmemiş değişiklikler"), t!("Kaydedilmemiş değişiklikler kaybolacak. Başka dosyaya geçilsin mi?").to_string(), window, cx);
            cx.spawn(async move |this, cx| {
                let yes = rx.await.unwrap_or(false);
                let _ = this.update(cx, |pv, cx| {
                    let pending = pv.editing.as_mut().and_then(|s| s.asking.take());
                    let t = match pending { Some(EditAsk::Switch(t)) => t, _ => return };
                    if yes {
                        pv.editing = None;
                        pv.apply_target(t, cx);
                    } else if let Some(s) = pv.editing.as_mut() {
                        s.asking = Some(EditAsk::Declined(t));
                    }
                    cx.notify();
                });
            })
            .detach();
            return false;
        }
        self.editing = None;
        true
    }

    pub(super) fn render_wide(&mut self, path: PathBuf, e: Entry, size: (f32, f32), window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = Palette::for_window(window);
        let cat = icons::category(&e);
        let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
        // (the same decisions as the pane at the right: a Windows handler, our player, else the thumbnail or the icon)
        let real = self.real_of(&path);
        let handler = !self.occluded && real.is_some() && self.wants_handler(&path, &e, cx);
        let playable = !handler && self.playable(&path, &e);
        let video = matches!(cat, Category::Video);
        let video_on = playable && video && !self.occluded && self.player.as_ref().is_some_and(|pl| pl.path == path && pl.started);

        let text = self.text.as_ref().filter(|(tp, _)| *tp == path).map(|(_, t)| t.clone());
        let has_extra = self.extra.as_ref().is_some_and(|(xp, _)| *xp == path);
        let has_block = text.is_some() || has_extra;
        let kind = if has_block {
            VisualKind::Compact
        } else if handler || (playable && video) {
            VisualKind::Wide
        } else if playable {
            // audio: the player bar stands under the picture and needs a box wide enough for it
            VisualKind::Audio
        } else {
            VisualKind::Picture
        };
        let hash_el = self.wide_hash(&path, &e, &p, cx);
        let mut inner = pp::inner(size.0, size.1, kind);
        if hash_el.is_none() {
            // nothing for the actions column: its room goes to the properties
            if let Some(a) = inner.actions_w.take() {
                inner.props_w += a + pp::WIDE_GAP;
            }
        }

        // the hash action stands in the right column when there is one, else under the properties
        let (hash_under, hash_side) = if inner.actions_w.is_some() { (None, hash_el) } else { (hash_el, None) };

        // ---- the picture, and under it the player bar
        let bar_h = if playable { 36. + 8. } else { 0. };
        let (vw, vh) = (inner.visual_w, (inner.visual_h - bar_h).max(40.));
        let visual: AnyElement = if video_on {
            let me = cx.entity().downgrade();
            let hp = path.clone();
            div()
                .w(px(vw))
                .h(px(vh))
                .flex_shrink_0()
                .rounded(theme::RADIUS)
                .bg(gpui_kit::black())
                .child(
                    canvas(
                        move |bounds, window, cx| {
                            let _ = me.update(cx, |pv, _| pv.place_video(hp.clone(), bounds, window));
                        },
                        |_, _, _, _| {},
                    )
                    .size_full(),
                )
                .into_any_element()
        } else if handler {
            let me = cx.entity().downgrade();
            let hp = real.unwrap_or_else(|| path.clone());
            div()
                .w(px(vw))
                .h(px(vh))
                .flex_shrink_0()
                .rounded(theme::RADIUS)
                .bg(p.hover)
                .child(
                    canvas(
                        move |bounds, window, cx| {
                            let _ = me.update(cx, |pv, _| pv.place_host(hp.clone(), bounds, window));
                        },
                        |_, _, _, _| {},
                    )
                    .size_full(),
                )
                .into_any_element()
        } else {
            self.hide_host();
            let thumb = self.thumb_or_hold(&dir, &e, PREVIEW_PX, cx);
            let inside: AnyElement = match thumb {
                Some(im) => img(im).w_full().h_full().object_fit(ObjectFit::Contain).into_any_element(),
                None => Icon::new(icons::icon_for(cat)).size(px((vh * 0.5).clamp(32., 72.))).text_color(theme::kind_color(cat, p.dark)).into_any_element(),
            };
            div()
                .w(px(vw))
                .h(px(vh))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .overflow_hidden()
                .rounded(theme::RADIUS)
                .bg(p.hover)
                .child(inside)
                .into_any_element()
        };
        let visual_col = v_flex()
            .w(px(vw))
            .flex_shrink_0()
            .h_full()
            .gap_2()
            .child(visual)
            .when(playable, |c| c.child(self.render_player_bar(&p, video, cx)));

        // ---- the name and the properties in columns
        let rows = self.property_rows(&path, &e, cx);
        // with a block of its own after them the properties keep to about half of the room, one or two columns
        let info_w = pp::info_width(inner.props_w, has_block);
        // (a few pixels of safety in the width: the box is measured by arithmetic, not by the layout. The height counts the name, the
        // gaps of the stack and the button under the properties; a value that wraps still makes its column taller, and the box scrolls)
        let plan = pp::property_plan((info_w - 4.).max(0.), pp::props_avail_h(inner.props_h, hash_under.is_some()), rows.len());
        let columns = plan.columns.iter().map(|r| {
            v_flex()
                .w(px(plan.col_w))
                .flex_shrink_0()
                .gap(px(pp::PROP_GAP))
                .children(rows[r.clone()].iter().map(|(k, v)| prop_row(&p, k, v.clone())))
        });
        // a name too long for its line is cut with an ellipsis; its whole is in a tooltip
        let full_name = SharedString::from(crate::rtl::display_text(&e.name));
        let cut = pp::name_may_be_cut(e.name.chars().count(), if has_block { info_w } else { inner.props_w });
        let info = v_flex()
            .id("pv-wide-info")
            .min_w_0()
            .h_full()
            .gap_1p5()
            .overflow_y_scroll()
            .when(has_block, |d| d.w(px(info_w)).flex_shrink_0())
            .when(!has_block, |d| d.flex_1())
            .child(
                div()
                    .id("pv-wide-name")
                    .h(px(pp::TITLE_H))
                    .flex_shrink_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(full_name.clone())
                    .when(cut, |d| d.tooltip(move |w, cx| gpui_kit::component::tooltip::Tooltip::new(full_name.clone()).build(w, cx))),
            )
            .child(h_flex().gap(px(pp::PROP_COL_GAP)).items_start().children(columns))
            .children(hash_under)
            .children(self.render_edit_button(&p, path.clone(), e.clone(), cx));

        // ---- a text / archive / shortcut block after the properties
        let editing_this = self.edit_session(&path).is_some();
        let block: Option<AnyElement> = if editing_this {
            Some(self.render_edit(&path, true, &p, cx))
        } else if let Some(text) = text {
            let md = is_markdown(&e);
            Some(
                div()
                    .id("preview-text")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_y_scroll()
                    .p_2()
                    .rounded(theme::RADIUS_SM)
                    .bg(p.tile_bg)
                    .border_1()
                    .border_color(p.border)
                    .text_xs()
                    // (right-to-left lines and Markdown blocks are drawn by `rtl_markdown`: the toolkit lays them out left to right)
                    .when(!md, |d| d.font_family("Cascadia Mono").text_color(p.text_secondary).child(crate::look::viewers::rtl_markdown::plain_text(&text, window, cx)))
                    .when(md, |d| d.child(gpui_kit::component::text::TextView::markdown("pv-md", text.clone()).markdown_extensions(crate::look::viewers::rtl_markdown::extensions())))
                    .into_any_element(),
            )
        } else {
            self.extra
                .as_ref()
                .filter(|(xp, _)| *xp == path)
                .map(|(_, x)| div().flex_1().min_w_0().h_full().overflow_hidden().child(render_extra_sized(&p, x, true)).into_any_element())
        };

        // ---- the actions column at the right (wide panes only)
        let actions = inner.actions_w.zip(hash_side).map(|(w, el)| v_flex().id("pv-wide-actions").w(px(w)).flex_shrink_0().h_full().overflow_y_scroll().child(el));

        h_flex()
            .id("preview-wide")
            .size_full()
            .p_3()
            .gap_4()
            .items_start()
            .overflow_hidden()
            .child(visual_col)
            .child(info)
            .children(block)
            .children(actions)
            .into_any_element()
    }

    /// The hash action of the pane: a button that opens the file's hashes in Properties. Folders have none.
    fn wide_hash(&mut self, path: &Path, e: &Entry, p: &Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        // (none for a file on an SFTP server: hashing reads the file, which is on the server, issue 1379)
        if e.is_dir() || rf_win::sftp::is_sftp(path) {
            return None;
        }
        let path2 = path.to_path_buf();
        Some(
            div()
                .id("hash-btn")
                .px_3()
                .py_1p5()
                .rounded(theme::RADIUS_SM)
                .bg(p.hover)
                .hover(|s| s.bg(p.pressed))
                .cursor_pointer()
                .text_sm()
                .child(t!("Hash hesapla (MD5, SHA…)"))
                .on_click(cx.listener(move |this, _, _, cx| crate::properties_view::open_hashes(path2.clone(), this.images.clone(), cx)))
                .into_any_element(),
        )
    }
}
