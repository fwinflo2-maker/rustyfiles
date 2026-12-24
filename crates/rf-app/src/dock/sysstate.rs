//! The two things of the system the right island shows ALL the time, so they run for as long as the dock does: the sound (volume
//! level and mute) and the network (Ethernet, Wi-Fi bars, not connected). Both come from `rf_win::sysstatus`, which calls back from
//! its own threads when Windows says something changed; here that is handed to the app's thread through a channel and kept in a
//! global that the island's symbols and the control centre read. Nothing is polled.
//!
//! Everything else the control centre shows (media, Bluetooth, battery, brightness) runs only while the panel is open and lives in
//! its view.

use futures::StreamExt;
use rf_ui::IconName as L;
use gpui::*;
use rf_win::sysstatus::Subscription;
use rf_win::sysstatus::audio::{self, AudioSnapshot};
use rf_win::sysstatus::network::{self, NetworkSnapshot};

use super::cc_model;
use super::right::RightIsland;

pub struct SysState {
    pub audio: Option<AudioSnapshot>,
    pub network: Option<NetworkSnapshot>,
    /// The battery as last read (issue 149: the dock had no battery symbol, and Windows' own is not shown while it runs).
    pub battery: rf_win::sysstatus::power::BatterySnapshot,
    /// The battery's charge limit (an Acer or Lenovo laptop's firmware stops charging early; `read_limit` says how), read at the
    /// start and after each turn: `None` while it is not known (no helper, an old one, no answer), and then nothing of it is shown.
    pub charge_limit: Option<rf_elevate::ChargeLimit>,
    /// What the last turn of the charge limit asked for, while the helper has not answered yet.
    pub charge_ask: Option<bool>,
    /// Where the limit stops charging, in percent; `None` where the firmware does not say (Lenovo's: 60 to 80, by the model).
    pub charge_limit_at: Option<u8>,
    _subs: Vec<Subscription>,
}

impl Global for SysState {}

enum Event {
    Audio(AudioSnapshot),
    Network(NetworkSnapshot),
    Power(rf_win::sysstatus::power::BatterySnapshot),
}

/// Starts following the sound, network, and battery. Called once, when the dock's islands exist.
pub fn start(right: Entity<RightIsland>, cx: &mut App) {
    let (tx, mut rx) = futures::channel::mpsc::unbounded::<Event>();
    let to_audio = tx.clone();
    let a = audio::subscribe(move |s| {
        let _ = to_audio.unbounded_send(Event::Audio(s.clone()));
    });
    let to_net = tx.clone();
    let n = network::subscribe(move |s| {
        let _ = to_net.unbounded_send(Event::Network(s.clone()));
    });
    let battery = rf_win::sysstatus::power::read();
    let laptop = battery.present;
    let mut subs = vec![a, n];
    if laptop {
        let to_power = tx.clone();
        subs.push(rf_win::sysstatus::power::subscribe(move |b| {
            let _ = to_power.unbounded_send(Event::Power(b));
        }));
    }
    cx.set_global(SysState { audio: audio::snapshot(), network: network::snapshot(), battery, charge_limit: None, charge_ask: None, charge_limit_at: None, _subs: subs });
    if laptop {
        read_charge_limit(cx);
    }
    // fallback poll every 30 s in case firmware delays updating BatteryFlag without another power event
    if laptop {
        let right = right.clone();
        cx.spawn(async move |cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_secs(30)).await;
                let now = cx.background_executor().spawn(async { rf_win::sysstatus::power::read() }).await;
                let changed = cx.update(|cx| {
                    let before = cx.try_global::<SysState>().map(|s| s.battery);
                    if before != Some(now) {
                        cx.update_global::<SysState, _>(|s, _| s.battery = now);
                        right.update(cx, |_, cx| cx.notify());
                    }
                    before != Some(now)
                });
                let _ = changed;
            }
        })
        .detach();
    }
    cx.spawn(async move |cx| {
        while let Some(ev) = rx.next().await {
            let _ = cx.update(|cx| {
                if matches!(&ev, Event::Power(b) if cx.try_global::<SysState>().is_some_and(|s| s.battery == *b)) {
                    return;
                }
                // (updating the global tells whoever observes it: the islands and the control centre, while it is open)
                cx.update_global::<SysState, _>(|s, _| match ev {
                    Event::Audio(a) => s.audio = Some(a),
                    Event::Network(n) => s.network = Some(n),
                    Event::Power(b) => s.battery = b,
                });
                right.update(cx, |_, cx| cx.notify());
            });
        }
    })
    .detach();
}

pub fn audio(cx: &App) -> Option<AudioSnapshot> {
    cx.try_global::<SysState>().and_then(|s| s.audio.clone())
}

pub fn network(cx: &App) -> Option<NetworkSnapshot> {
    cx.try_global::<SysState>().and_then(|s| s.network.clone())
}

/// The right island's network symbol: what the machine is connected through (before the first reading, the full Wi-Fi symbol).
pub fn network_icon(cx: &App) -> L {
    network(cx).map_or(L::Wifi, |n| cc_model::network_icon(network::glyph(&n)))
}

/// Whether the machine has a battery (the right island shows the battery button only then).
pub fn has_battery(cx: &App) -> bool {
    cx.try_global::<SysState>().is_some_and(|s| s.battery.present)
}

/// The battery button's symbol: the level in steps, charging, low.
pub fn battery_icon(cx: &App) -> L {
    cx.try_global::<SysState>().map_or(L::Battery, |s| cc_model::battery_icon(&s.battery, limited_of(s)))
}

/// The charge limit as last read (`None`: not known; nothing of it is shown then).
pub fn charge_limit(cx: &App) -> Option<rf_elevate::ChargeLimit> {
    cx.try_global::<SysState>().and_then(|s| s.charge_limit)
}

/// Whether the charge limit is on: what the last turn asked for while the helper has not answered, else what was read.
pub fn charge_limited(cx: &App) -> bool {
    cx.try_global::<SysState>().is_some_and(limited_of)
}

/// The small picture over the battery button's symbol (`cc_model::battery_badge`): protected, battery saver.
pub fn battery_badge(cx: &App) -> Option<L> {
    let s = cx.try_global::<SysState>()?;
    cc_model::battery_badge(&s.battery, limited_of(s))
}

fn limited_of(s: &SysState) -> bool {
    s.charge_ask.unwrap_or(s.charge_limit == Some(rf_elevate::ChargeLimit::On))
}

/// The charge limit and where it stops: from Lenovo's own driver, which answers any program, else through the administrator helper
/// (Acer's). Blocking: not on the interface's thread.
fn read_limit() -> (Option<rf_elevate::ChargeLimit>, Option<u8>) {
    match rf_win::sysstatus::lenovo_charge::read() {
        Some(on) => (Some(limit_of(on)), None),
        None => (crate::admin_helper::charge_limit(), Some(cc_model::CHARGE_LIMIT_PERCENT)),
    }
}

/// Turns the charge limit on or off where [`read_limit`] reads it; the state the firmware has afterwards. Blocking.
fn write_limit(on: bool) -> Option<rf_elevate::ChargeLimit> {
    match rf_win::sysstatus::lenovo_charge::set(on) {
        Some(now) => Some(limit_of(now)),
        None => crate::admin_helper::set_charge_limit(on),
    }
}

fn limit_of(on: bool) -> rf_elevate::ChargeLimit {
    if on { rf_elevate::ChargeLimit::On } else { rf_elevate::ChargeLimit::Off }
}

/// Reads the charge limit (`read_limit`, off this thread: it may start the helper's task) and keeps it. Asked at the
/// dock's start and when the battery's list is opened (the switch in Settings may have been turned meanwhile).
pub fn read_charge_limit(cx: &mut App) {
    cx.spawn(async move |cx| {
        let (c, at) = cx.background_executor().spawn(async { read_limit() }).await;
        let _ = cx.update(|cx| {
            if cx.try_global::<SysState>().is_some_and(|s| s.charge_limit != c) {
                cx.update_global::<SysState, _>(|s, _| {
                    s.charge_limit = c;
                    s.charge_limit_at = at;
                });
                // (the island's symbol and the control centre, which observes the global)
                cx.refresh_windows();
            }
        });
    })
    .detach();
}

/// Turns the charge limit on or off (`write_limit`). The switch shows what was asked at once; once the answer is there, what the
/// firmware has (read back after the write).
pub fn set_charge_limit(on: bool, cx: &mut App) {
    if cx.try_global::<SysState>().is_none_or(|s| s.charge_ask.is_some()) {
        return;
    }
    cx.update_global::<SysState, _>(|s, _| s.charge_ask = Some(on));
    cx.refresh_windows();
    cx.spawn(async move |cx| {
        let c = cx.background_executor().spawn(async move { write_limit(on) }).await;
        // (no answer: read it again rather than keep showing what was asked)
        let c = match c {
            Some(c) => Some(c),
            None => cx.background_executor().spawn(async { read_limit().0 }).await,
        };
        let _ = cx.update(|cx| {
            cx.update_global::<SysState, _>(|s, _| {
                s.charge_limit = c;
                s.charge_ask = None;
            });
            cx.refresh_windows();
        });
    })
    .detach();
}

/// The battery button's tooltip: the level and what it is doing, and the time left when Windows says.
pub fn battery_tip(cx: &App) -> String {
    let Some(b) = cx.try_global::<SysState>().map(|s| s.battery) else { return crate::t!("Pil").to_string() };
    let t = cc_model::battery_text(&b, charge_limited(cx), cc_model::Words::current());
    match b.minutes_left.filter(|_| !b.on_ac && !b.charging) {
        Some(m) => format!("{} · {}", t.subtitle, crate::t!("{h} sa {m} dk kaldı").replace("{h}", &(m / 60).to_string()).replace("{m}", &(m % 60).to_string())),
        None => t.subtitle.to_string(),
    }
}

/// The right island's volume symbol: the level in steps, muted, or no sound device (before the first reading, two waves).
pub fn volume_icon(cx: &App) -> L {
    audio(cx).map_or(L::Volume2, |a| cc_model::volume_icon(audio::glyph(&a)))
}
