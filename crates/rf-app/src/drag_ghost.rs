//! Linux: a drag of files started by rustyfiles itself, and its picture under the pointer.
//!
//! `rf_win::dnd::drag_out` is a stub on Linux (there is no OLE), so a press that became a drag did nothing (issue 3920). The drag
//! is GPUI's own instead, carrying the files as `ExternalPaths`, the value every drop target of the window takes (folders, tabs,
//! the sidebar, bookmarks…). It also carries the files for the platform: on Wayland GPUI hands them to the compositor as soon as
//! the drag starts (a `wl_data_source` offering `text/uri-list`), so they can be dropped into another program, on another
//! workspace too; over our own window the drag comes back to us.
//!
//! On Windows the system draws the drag image (the items, "Move to …" / "Copy to …"); here the drag's view is a small card beside
//! the pointer: the item's icon and name (and how many more), and what a drop where the pointer is would do (move or copy), as the
//! drop targets tell it through `dnd_hint`.

use std::path::PathBuf;

use gpui::*;
use rf_ui::{FluentBuilder as _, Icon, IconName as L, h_flex};

use crate::gpui_platform_windows::dnd_hint;
use crate::theme::{self, Palette};

/// Starts a drag of `items` from a press the caller has found to be a drag (its own threshold, see `on_drag_motion`). Called from
/// a mouse listener while the button is held. `is_dir`: whether the first item is a folder, for the card's icon.
pub(crate) fn start(items: Vec<PathBuf>, is_dir: bool, window: &mut Window, cx: &mut App) {
    if items.is_empty() || cx.has_active_drag() {
        return;
    }
    let first = &items[0];
    let ghost = DragGhost {
        name: first.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| first.to_string_lossy().into_owned()),
        is_dir,
        more: items.len() - 1,
    };
    dnd_hint::clear();
    dnd_hint::set_drop_keys(false, false);
    let for_platform = items.clone();
    let view = cx.new(|_| ghost);
    cx.start_drag(
        window,
        ExternalPaths(items.into_iter().collect()),
        view,
        // (the card hangs below and to the right of the pointer, where it hides little of what is under it)
        point(px(-14.), px(-18.)),
        // (asked when the platform takes the drag: on Wayland at every drag's start. So the disk is not asked which items are
        // folders, which could hold the window up on a slow network folder: neither Wayland nor X11 uses it)
        Some(Box::new(move |_, _| {
            Some(ExternalDragPayload::Files(FileDragPaths::new(for_platform.into_iter().map(|p| (p, false)))))
        })),
    );
    // (the closed hand: the press has become a drag)
    cx.set_active_drag_cursor_style(CursorStyle::ClosedHand, window);
}

/// Ctrl and Shift, for the card and for the drop alike. A window without the keyboard is not told when a key is let go, so what it
/// last heard does not count.
fn held_keys(window: &Window) -> (bool, bool) {
    let m = window.modifiers();
    if window.is_window_active() { (m.control, m.shift) } else { (false, false) }
}

/// The card under the pointer.
struct DragGhost {
    name: String,
    is_dir: bool,
    more: usize,
}

impl Render for DragGhost {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window);
        // (Ctrl copies and Shift moves, as the drop does: `rf_win::dnd::default_transfer`)
        let (ctrl, shift) = held_keys(window);
        let effect = match dnd_hint::shown(dnd_hint::current(), ctrl, shift) {
            dnd_hint::MOVE => Some(L::ArrowRight),
            dnd_hint::COPY => Some(L::Plus),
            _ => None,
        };
        h_flex()
            .gap_1p5()
            .px_2()
            .py_1()
            .max_w(px(280.))
            .rounded(theme::RADIUS)
            .bg(p.card_bg)
            .border_1()
            .border_color(p.border)
            .shadow_lg()
            .opacity(0.94)
            .text_sm()
            .text_color(p.text)
            .child(Icon::new(if self.is_dir { L::Folder } else { L::File }).size(px(16.)).text_color(p.text_secondary))
            .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(self.name.clone()))
            .when(self.more > 0, |d| {
                d.child(div().flex_shrink_0().px_1p5().rounded_full().bg(p.accent).text_color(p.accent_text).text_xs().child(format!("+{}", self.more)))
            })
            .when_some(effect, |d, icon| {
                d.child(
                    div()
                        .flex_shrink_0()
                        .size(px(18.))
                        .rounded_full()
                        .bg(p.accent)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(Icon::new(icon).size(px(12.)).text_color(p.accent_text)),
                )
            })
    }
}

/// What the window's root always holds: a listener that forgets the last drop effect at each move, before the drop targets (whose
/// drag-move listeners run in the capture phase too, after this one, which is painted before them) say it again, so a pointer that
/// left a target shows no effect. Another keeps the keys held at the release for the drop, which comes after it (in the bubble
/// phase): from the window, as the release of a platform's drag carries none. Not only while a drag is on: a quick drag is let go
/// before the window is drawn again.
pub(crate) fn layer() -> AnyElement {
    canvas(
        |_, _, _| {},
        |_, _, window, _| {
            window.on_mouse_event(|_: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && cx.has_active_drag() {
                    dnd_hint::clear();
                }
            });
            window.on_mouse_event(|_: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && cx.has_active_drag() {
                    let (ctrl, shift) = held_keys(window);
                    dnd_hint::set_drop_keys(ctrl, shift);
                }
            })
        },
    )
    .absolute()
    .size_0()
    .into_any_element()
}
