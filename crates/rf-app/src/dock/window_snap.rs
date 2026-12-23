//! Dropped windows meet a near edge (the setting "Pencereleri kenarlara yapıştır", off by default; issue 5202). The rule and the watch
//! are `rf_win::dock::windowsnap`; this keeps the watch alive while the switch is on. The dock owns it because the dock is the process
//! that runs all the time in the taskbar's place, as for the language hint (`lang_hint.rs`): with the dock off there is no watch, and the
//! setting is on the Dock page, inert while the dock is off.

use gpui_kit::*;
use rf_win::dock::windowsnap::WindowSnap;

struct SnapHost(Option<WindowSnap>);

impl Global for SnapHost {}

/// The settings were read: start or end the watch to follow the switch.
pub fn on_settings(cx: &mut App) {
    let want = cx.try_global::<crate::settings::Settings>().is_some_and(|s| s.dock_window_snap);
    let on = cx.try_global::<SnapHost>().is_some_and(|h| h.0.is_some());
    if want == on {
        return;
    }
    // (the watch starts its thread and returns: the UI thread does not wait for it. A thread that cannot be made is tried again at the
    // next change of the settings; a hook Windows refuses is logged by the thread, and the switch stays inert until the dock restarts)
    let watch = want.then(|| WindowSnap::start().map_err(|e| log::warn!("dock: cannot watch dropped windows: {e:#}")).ok()).flatten();
    cx.set_global(SnapHost(watch));
}
