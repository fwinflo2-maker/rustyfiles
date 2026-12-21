//! Linux: a drag of files started by rustyfiles itself.
//!
//! `rf_win::dnd::drag_out` is a stub on Linux (there is no OLE), so a press that became a drag did nothing: no folder, tab, sidebar
//! place or bookmark could take the items. The drag is GPUI's own instead, carrying the files as `ExternalPaths`, the value every
//! drop target of the window takes (it is what the platform reports for files dragged in from another program).

use std::path::PathBuf;

use gpui::*;

/// Starts a drag of `items` from a press the caller has found to be a drag (its own threshold, see `on_drag_motion`). Called from
/// a mouse listener while the button is held.
pub(crate) fn start(items: Vec<PathBuf>, window: &mut Window, cx: &mut App) {
    if items.is_empty() || cx.has_active_drag() {
        return;
    }
    let view = cx.new(|_| Empty);
    cx.start_drag(
        window,
        ExternalPaths(items.into_iter().collect()),
        view,
        Point::default(),
        None,
    );
}
