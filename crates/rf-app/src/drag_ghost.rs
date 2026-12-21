//! Linux: a drag of files started by rustyfiles itself.
//!
//! `rf_win::dnd::drag_out` is a stub on Linux (there is no OLE), so a press that became a drag did nothing: no folder, tab, sidebar
//! place or bookmark could take the items. The drag is GPUI's own instead, carrying the files as `ExternalPaths`, the value every
//! drop target of the window takes (it is what the platform reports for files dragged in from another program). It also carries
//! the files for the platform: when the held button leaves the window, GPUI hands them to the compositor (on Wayland a
//! `wl_data_source` offering `text/uri-list`), so they can be dropped into another program (issue 3920).

use std::path::PathBuf;

use gpui::*;

/// Starts a drag of `items` from a press the caller has found to be a drag (its own threshold, see `on_drag_motion`). Called from
/// a mouse listener while the button is held.
pub(crate) fn start(items: Vec<PathBuf>, window: &mut Window, cx: &mut App) {
    if items.is_empty() || cx.has_active_drag() {
        return;
    }
    let for_platform = items.clone();
    let view = cx.new(|_| Empty);
    cx.start_drag(
        window,
        ExternalPaths(items.into_iter().collect()),
        view,
        Point::default(),
        // (asked only when the pointer leaves the window, so the folders are looked up then and not at every drag)
        Some(Box::new(move |_, _| {
            let entries = for_platform.into_iter().map(|p| {
                let dir = p.is_dir();
                (p, dir)
            });
            Some(ExternalDragPayload::Files(FileDragPaths::new(entries)))
        })),
    );
}
