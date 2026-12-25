//! The Linux platform layer of the dock (`rf-app`'s dock UI calls `rf_win::dock`, which is this crate on Linux).
//!
//! Modules that hold no Windows calls are shared with `rf-win` through `#[path]`; the rest are Linux implementations or safe
//! stubs mirroring the Windows API.

pub mod clock;
pub mod dragkeys;
pub mod fullscreen;
pub mod grow;
pub mod island;
pub mod model;
pub mod monitors;
pub mod panel;
pub mod startapps;
pub mod startrecent;
pub mod startuser;
pub mod system;
pub mod thin;
pub mod tray_strip;

pub mod attention;
pub mod badges;
pub mod band_backdrop;
pub mod calendar;
pub mod corners;
pub mod covered;
pub mod gaps;
pub mod ghost;
pub mod iconwatch;
pub mod lang_hint;
pub mod launch;
pub mod power;
pub mod searchmark;
pub mod startdrag;
pub mod startpins;
pub mod taskmgr;
pub mod toastpos;
pub mod triggers;
pub mod winmove;
pub mod winops;
pub mod zoomwatch;

#[path = "../../../rf-win/src/dock/appmenu.rs"]
pub mod appmenu;
#[path = "../../../rf-win/src/dock/band.rs"]
pub mod band;
#[path = "../../../rf-win/src/dock/empty_spot.rs"]
pub mod empty_spot;
#[path = "../../../rf-win/src/dock/grow_panels.rs"]
pub mod grow_panels;
#[path = "../../../rf-win/src/dock/hover.rs"]
pub mod hover;
pub mod hit;
pub mod hyperisland;
pub mod iconload;
pub mod icons;
pub mod identity;
#[path = "../../../rf-win/src/dock/icon_shadow.rs"]
pub mod icon_shadow;
#[path = "../../../rf-win/src/dock/iconpick.rs"]
pub mod iconpick;
pub mod layout;
pub mod linkicon;
#[path = "../../../rf-win/src/dock/magnify.rs"]
pub mod magnify;
pub mod ownpins;
pub mod pinorder;
#[path = "../../../rf-win/src/dock/preview.rs"]
pub mod preview;
pub mod pins;
#[path = "../../../rf-win/src/dock/recents.rs"]
pub mod recents;
#[path = "../../../rf-win/src/dock/resample.rs"]
pub mod resample;
#[path = "../../../rf-win/src/dock/size.rs"]
pub mod size;
#[path = "../../../rf-win/src/dock/size_live.rs"]
pub mod size_live;
#[path = "../../../rf-win/src/dock/spring.rs"]
pub mod spring;
#[path = "../../../rf-win/src/dock/startkeys.rs"]
pub mod startkeys;
pub mod startlist;
#[path = "../../../rf-win/src/dock/startpage.rs"]
pub mod startpage;
#[path = "../../../rf-win/src/dock/startpane.rs"]
pub mod startpane;
#[path = "../../../rf-win/src/dock/status_order.rs"]
pub mod status_order;
#[path = "../../../rf-win/src/dock/tray_order.rs"]
pub mod tray_order;
#[path = "../../../rf-win/src/dock/tray_tip.rs"]
pub mod tray_tip;

pub use layout::{Islands, Rect, Widths};
pub use model::{ClickAction, DockApp, DockItem, HiddenPlaces, IconMiddleClick, IconSource, Launch, PinnedApp, Place};
pub use system::{DockSystem, MonitorInfo, SystemEvent, primary_monitor};

/// The foreground window; none on Linux until window tracking arrives.
pub fn foreground_root() -> isize {
    0
}
