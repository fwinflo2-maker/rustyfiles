//! The Linux stand-ins for the Windows system status sources (sound, network, Wi-Fi, Bluetooth, battery, media, brightness and the
//! quick toggles). Stage 1 has no system service bindings yet: the types and the pure calculations are shared shape, the reads
//! report nothing available, and the watchers never call back.

pub use self::bluetooth::{BluetoothSnapshot, Device as BluetoothDevice, Pace as BluetoothPace};
pub use self::media::{MediaSession, Transport};
pub use self::network::{Link, NetworkGlyph, NetworkSnapshot, Reach};
pub use self::power::BatterySnapshot;
pub use self::radio::{Kind as RadioKind, Power as RadioPower};
pub use self::toggles::PowerMode;
pub use self::wifi::{Listing, Network as WifiNetwork, Standard as WifiStandard, Wifi, WifiSnapshot};

/// A stand-in for a subscription to a system source. Dropping it stops the source on Windows; here there is nothing to stop.
pub struct Subscription {
    _private: (),
}

impl Subscription {
    pub(crate) fn none() -> Subscription {
        Subscription { _private: () }
    }
}

pub mod radio {
    /// A radio the machine can switch.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Kind {
        WiFi,
        Bluetooth,
    }

    /// Where a radio is.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
    pub enum Power {
        #[default]
        Off,
        On,
        /// Turned off by a hardware switch or a policy: it cannot be turned on from here.
        Disabled,
    }

    /// What a press on a radio's button asks for: on when it is off, off when it is on, nothing when it cannot be switched.
    pub fn toggled(now: Power) -> Option<bool> {
        match now {
            Power::Off => Some(true),
            Power::On => Some(false),
            Power::Disabled => None,
        }
    }

    /// The radio's state now. None on Linux in stage 1.
    pub fn read_once(_kind: Kind) -> Option<Power> {
        None
    }

    /// Switches a radio. No-op on Linux in stage 1.
    pub fn set(_kind: Kind, _on: bool) {}
}

pub mod audio {
    use super::Subscription;

    /// One output device.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Device {
        pub id: String,
        pub name: String,
        /// The one the system plays to now.
        pub default: bool,
    }

    /// What the interface draws the sound from.
    #[derive(Clone, Debug, PartialEq, Default)]
    pub struct AudioSnapshot {
        pub available: bool,
        pub volume: f32,
        pub muted: bool,
        pub steps: u32,
        pub device: String,
        pub devices: Vec<Device>,
    }

    fn clamp01(v: f32) -> f32 {
        if v.is_nan() { 0.0 } else { v.clamp(0.0, 1.0) }
    }

    /// The slider's position (0.0 to 1.0) for a volume.
    pub fn volume_to_slider(volume: f32) -> f32 {
        clamp01(volume)
    }

    /// The volume to ask the endpoint for when the slider is at `fraction`.
    pub fn slider_to_volume(fraction: f32, steps: u32) -> f32 {
        let parts = if steps >= 2 { (steps - 1).min(100) } else { 100 };
        let f = clamp01(fraction);
        (f * parts as f32).round() / parts as f32
    }

    /// The volume as a whole percent.
    pub fn percent(volume: f32) -> u8 {
        (clamp01(volume) * 100.0).round() as u8
    }

    /// Which symbol the right island and the panel's slider show.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum VolumeGlyph {
        Unavailable,
        Muted,
        Silent,
        Low,
        High,
    }

    pub fn glyph(s: &AudioSnapshot) -> VolumeGlyph {
        if !s.available {
            return VolumeGlyph::Unavailable;
        }
        if s.muted {
            return VolumeGlyph::Muted;
        }
        match percent(s.volume) {
            0 => VolumeGlyph::Silent,
            p if p <= 50 => VolumeGlyph::Low,
            _ => VolumeGlyph::High,
        }
    }

    pub fn subscribe(_callback: impl Fn(&AudioSnapshot) + Send + Sync + 'static) -> Subscription {
        Subscription::none()
    }
    pub fn subscribe_input(_callback: impl Fn(&AudioSnapshot) + Send + Sync + 'static) -> Subscription {
        Subscription::none()
    }
    pub fn snapshot() -> Option<AudioSnapshot> {
        None
    }
    pub fn input_snapshot() -> Option<AudioSnapshot> {
        None
    }
    pub fn read_once() -> AudioSnapshot {
        AudioSnapshot::default()
    }
    pub fn read_input_once() -> AudioSnapshot {
        AudioSnapshot::default()
    }
    pub fn set_volume(_fraction: f32) {}
    pub fn set_muted(_muted: bool) {}
    pub fn set_input_volume(_fraction: f32) {}
    pub fn set_input_muted(_muted: bool) {}
    pub fn play_volume_feedback() {}
    pub fn set_default_output(_id: &str) {}
    pub fn set_default_input(_id: &str) {}
    pub fn can_switch_to(_s: &AudioSnapshot, _id: &str) -> bool {
        true
    }
}

pub mod bluetooth {
    use super::Subscription;

    pub use super::radio::Power;

    /// One paired device.
    #[derive(Clone, Debug, PartialEq, Eq, Default)]
    pub struct Device {
        pub name: String,
        pub connected: bool,
        pub address: Option<String>,
        pub battery: Option<u8>,
        pub audio: bool,
        pub music: bool,
        pub voice: bool,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Default)]
    pub struct BluetoothSnapshot {
        pub available: bool,
        pub power: Power,
        pub connected: Vec<String>,
        pub devices: Vec<Device>,
        pub version: Option<&'static str>,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Pace {
        Panel,
        Background,
    }

    pub fn subscribe(_callback: impl Fn(&BluetoothSnapshot) + Send + Sync + 'static) -> Subscription {
        Subscription::none()
    }
    pub fn subscribe_paced(_pace: Pace, _callback: impl Fn(&BluetoothSnapshot) + Send + Sync + 'static) -> Subscription {
        Subscription::none()
    }
    pub fn read_once() -> BluetoothSnapshot {
        BluetoothSnapshot::default()
    }
    pub fn devices_of(paired: Vec<String>, connected: &[String]) -> Vec<Device> {
        let mut out: Vec<Device> = connected.iter().map(|n| Device { name: n.clone(), connected: true, ..Default::default() }).collect();
        let mut rest: Vec<String> = paired.into_iter().filter(|n| !connected.contains(n)).collect();
        rest.sort_by_key(|n| n.to_lowercase());
        rest.dedup();
        out.extend(rest.into_iter().map(|name| Device { name, ..Default::default() }));
        out
    }
}

pub mod btaudio {
    /// A paired Bluetooth sound device.
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct Sound {
        pub address: String,
        pub name: String,
        pub connected: bool,
    }

    pub fn sounds() -> Vec<Sound> {
        Vec::new()
    }
    pub fn battery_levels() -> Vec<(String, u8)> {
        Vec::new()
    }
    pub fn adapter_present() -> bool {
        false
    }
    /// Connects or lets go a Bluetooth sound device. Not supported on Linux in stage 1.
    pub fn set_connected(_address: &str, _connect: bool) -> Result<usize, String> {
        Err("not supported on Linux yet".into())
    }
    pub fn sound_links(_ends: &[Sound]) -> Vec<(String, bool, bool)> {
        Vec::new()
    }
    pub fn audio_of(_ends: &[Sound]) -> Vec<String> {
        Vec::new()
    }
}

pub mod brightness {
    use super::Subscription;

    /// What the slider draws the brightness from.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
    pub struct BrightnessSnapshot {
        pub available: bool,
        pub min: u32,
        pub value: u32,
        pub max: u32,
    }

    impl BrightnessSnapshot {
        pub fn fraction(&self) -> f32 {
            to_fraction(self.min, self.value, self.max)
        }
        pub fn value_at(&self, fraction: f32) -> u32 {
            from_fraction(self.min, self.max, fraction)
        }
    }

    pub fn to_fraction(min: u32, value: u32, max: u32) -> f32 {
        if max <= min {
            return 0.0;
        }
        (value.clamp(min, max) - min) as f32 / (max - min) as f32
    }

    pub fn from_fraction(min: u32, max: u32, fraction: f32) -> u32 {
        if max <= min {
            return min;
        }
        let f = if fraction.is_nan() { 0.0 } else { fraction.clamp(0.0, 1.0) };
        min + (f * (max - min) as f32).round() as u32
    }

    /// The open monitor. Dropping it ends the watcher on Windows; here it holds nothing.
    pub struct Brightness {
        _private: (),
    }

    impl Brightness {
        pub fn set(&self, _value: u32) {}
    }

    pub fn open(_callback: impl Fn(&BrightnessSnapshot) + Send + 'static) -> Brightness {
        Brightness { _private: () }
    }
    pub fn read_once() -> BrightnessSnapshot {
        BrightnessSnapshot::default()
    }

    /// The open displays' brightness handles.
    pub struct Screens {
        _private: (),
    }

    impl Screens {
        pub fn set(&self, _index: usize, _value: u32) {}
    }

    pub fn open_all(_external: bool, _callback: impl Fn(&[BrightnessSnapshot]) + Send + 'static) -> Screens {
        Screens { _private: () }
    }
    pub fn primary_first<T: PartialEq + Copy>(all: Vec<T>, primary: T) -> Vec<T> {
        let mut out: Vec<T> = all.iter().copied().filter(|m| *m == primary).take(1).collect();
        out.extend(all.into_iter().filter(|m| *m != primary));
        out
    }
}

pub mod hyperwatch {
    use super::Subscription;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Signal {
        UserKey,
        PanelBrightness(u32),
        LockKey(u16),
    }

    pub fn is_user_key(vk: u16) -> bool {
        (0xAD..=0xB3).contains(&vk)
    }

    pub fn is_lock_key(vk: u16) -> bool {
        matches!(vk, 0x14 | 0x90 | 0x91)
    }

    /// Whether a lock key is on. False on Linux in stage 1.
    pub fn lock_on(_vk: u16) -> bool {
        false
    }

    pub fn wants_raw_input(hooks: usize) -> bool {
        matches!(hooks, 0)
    }

    pub fn start(_callback: impl Fn(Signal) + Send + 'static) -> Subscription {
        Subscription::none()
    }
}

pub mod inuse {
    #[derive(Clone, Debug, PartialEq, Eq, Default)]
    pub struct InUse {
        pub microphone: Vec<String>,
        pub camera: Vec<String>,
    }

    impl InUse {
        pub fn any(&self) -> bool {
            !self.microphone.is_empty() || !self.camera.is_empty()
        }
    }

    pub fn read() -> InUse {
        InUse::default()
    }

    pub fn app_name(key: &str, packaged: bool) -> String {
        if packaged {
            let family = key.split('_').next().unwrap_or(key);
            return family.rsplit('.').next().unwrap_or(family).to_string();
        }
        let file = key.rsplit('#').next().unwrap_or(key);
        let stem = if file.len() > 4 && file.to_ascii_lowercase().ends_with(".exe") { &file[..file.len() - 4] } else { file };
        stem.to_string()
    }

    pub fn is_in_use(start: u64, stop: u64) -> bool {
        start != 0 && stop == 0
    }
}

pub mod media {
    use std::sync::Arc;
    use std::time::Instant;

    use super::Subscription;

    /// The side of the square the artwork is cut down to, in px.
    pub const ART_PX: u32 = 128;

    /// A decoded picture: BGRA bytes, straight alpha, `size` x `size`.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Artwork {
        pub size: u32,
        pub bgra: Vec<u8>,
        /// Which picture this is (a new one has a new number).
        pub id: u64,
    }

    #[derive(Clone, Debug)]
    pub struct MediaSession {
        pub app: String,
        pub title: String,
        pub artist: String,
        pub playing: bool,
        pub can_previous: bool,
        pub can_next: bool,
        pub can_toggle: bool,
        pub can_seek: bool,
        pub artwork: Option<Arc<Artwork>>,
    }

    impl PartialEq for MediaSession {
        fn eq(&self, o: &Self) -> bool {
            self.app == o.app
                && self.title == o.title
                && self.artist == o.artist
                && self.playing == o.playing
                && self.can_previous == o.can_previous
                && self.can_next == o.can_next
                && self.can_toggle == o.can_toggle
                && self.can_seek == o.can_seek
                && self.artwork.as_ref().map(|a| a.id) == o.artwork.as_ref().map(|a| a.id)
        }
    }

    #[derive(Clone, Debug, PartialEq, Default)]
    pub struct MediaSnapshot {
        pub available: bool,
        pub session: Option<MediaSession>,
        pub timeline: Option<Timeline>,
        pub sources: usize,
        pub source: usize,
        pub aumid: String,
    }

    /// Where a track is: how long it is, and where it stood at `at`.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Timeline {
        pub duration_ms: u64,
        pub position_ms: u64,
        pub at: Instant,
    }

    impl Timeline {
        pub fn position_at(&self, now: Instant, playing: bool) -> u64 {
            let moved = if playing { now.saturating_duration_since(self.at).as_millis() as u64 } else { 0 };
            (self.position_ms + moved).min(self.duration_ms)
        }
        pub fn fraction_at(&self, now: Instant, playing: bool) -> f32 {
            if self.duration_ms == 0 { 0.0 } else { self.position_at(now, playing) as f32 / self.duration_ms as f32 }
        }
    }

    pub fn timeline_of(start: i64, end: i64, position: i64, age: i64, now: Instant) -> Option<Timeline> {
        let length = end.checked_sub(start).filter(|l| *l > 0)?;
        let at = now.checked_sub(std::time::Duration::from_nanos(age.max(0) as u64 * 100)).unwrap_or(now);
        Some(Timeline { duration_ms: (length / 10_000) as u64, position_ms: ((position - start).clamp(0, length) / 10_000) as u64, at })
    }

    pub fn position_ticks(start: i64, ms: u64) -> i64 {
        start.saturating_add((ms as i64).saturating_mul(10_000))
    }

    /// A time as a player writes it: "0:07", "3:25", "1:02:45".
    pub fn clock(ms: u64) -> String {
        let s = ms / 1000;
        if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Transport {
        Previous,
        PlayPause,
        Next,
    }

    pub type ArtKey = (String, String, String);

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ArtNext {
        Done,
        RetryLater,
    }

    #[derive(Debug, Default)]
    pub struct ArtState {
        key: Option<ArtKey>,
        art: Option<Arc<Artwork>>,
        fresh: bool,
        misses: u8,
    }

    impl ArtState {
        pub fn new() -> Self {
            Self::default()
        }
        pub fn picture(&self) -> Option<Arc<Artwork>> {
            self.fresh.then(|| self.art.clone()).flatten()
        }
        pub fn needs_decode(&self, key: &ArtKey) -> bool {
            self.key.as_ref() != Some(key)
        }
        pub fn clear(&mut self) {
            self.key = None;
            self.art = None;
            self.fresh = false;
            self.misses = 0;
        }
        pub fn offer(&mut self, key: ArtKey, decoded: Option<(Vec<u8>, u32)>) -> ArtNext {
            match decoded {
                Some((bgra, size)) => {
                    self.key = Some(key);
                    self.art = Some(Arc::new(Artwork { size, bgra, id: 1 }));
                    self.fresh = true;
                    self.misses = 0;
                    ArtNext::Done
                }
                None => {
                    self.misses = self.misses.saturating_add(1);
                    if self.misses >= 3 { ArtNext::Done } else { ArtNext::RetryLater }
                }
            }
        }
    }

    /// What the user's transport buttons ask of the media watcher. Dropping it stops the watcher on Windows; here it does nothing.
    pub struct Media {
        _private: (),
    }

    impl Media {
        pub fn transport(&self, _t: Transport) {}
        pub fn seek(&self, _ms: u64) {}
        pub fn next_source(&self) {}
    }

    pub fn subscribe(_callback: impl Fn(&MediaSnapshot) + Send + Sync + 'static) -> Media {
        Media { _private: () }
    }

    pub fn read_once() -> MediaSnapshot {
        MediaSnapshot::default()
    }

    pub fn is_program_of(aumid: &str, exe: &std::path::Path) -> bool {
        let want = aumid.to_lowercase();
        let full = exe.to_string_lossy().to_lowercase();
        let file = full.rsplit(['\\', '/']).next().unwrap_or(&full);
        !want.is_empty() && (want == full || want == file || Some(want.as_str()) == file.strip_suffix(".exe"))
    }

    pub fn open_player(aumid: &str) {
        log::debug!("media: opening the player {aumid} is not supported on Linux yet");
    }

    pub fn next_source(count: usize, shown: Option<usize>) -> Option<usize> {
        (count > 0).then(|| shown.map_or(0, |i| (i + 1) % count))
    }

    pub fn decode_artwork(_bytes: &[u8], _size: u32, _id: u64) -> Option<Artwork> {
        None
    }

    pub fn app_name(aumid: &str) -> String {
        aumid.rsplit(['\\', '/']).next().unwrap_or(aumid).to_string()
    }
}

pub mod network {
    use super::Subscription;

    /// What the machine is connected through.
    #[derive(Clone, Debug, PartialEq, Eq, Default)]
    pub enum Link {
        #[default]
        Disconnected,
        Ethernet,
        WiFi { name: String, bars: u8 },
        Cellular,
        Other,
    }

    /// How far the connection reaches.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
    pub enum Reach {
        #[default]
        None,
        Local,
        SignIn,
        Internet,
    }

    pub const SIGN_IN_PAGE: &str = "http://www.msftconnecttest.com/redirect";

    #[derive(Clone, Debug, PartialEq, Eq, Default)]
    pub struct NetworkSnapshot {
        pub available: bool,
        pub link: Link,
        pub reach: Reach,
        pub address: Option<String>,
        pub gateway: Option<String>,
        pub dns: Vec<String>,
        pub speed_mbps: Option<u64>,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum DnsOwner {
        Router,
        Known(&'static str),
        Local,
        Other,
    }

    pub fn known_resolver(ip: &std::net::IpAddr) -> Option<&'static str> {
        use std::net::IpAddr;
        match ip {
            IpAddr::V4(v4) => match v4.octets() {
                [1, 1, 1, 1..=3] | [1, 0, 0, 1..=3] => Some("Cloudflare"),
                [8, 8, 8, 8] | [8, 8, 4, 4] => Some("Google"),
                [9, 9, 9, 9..=11] | [149, 112, 112, 9..=11] | [149, 112, 112, 112] => Some("Quad9"),
                [208, 67, 222, 222 | 123] | [208, 67, 220, 220 | 123] => Some("OpenDNS"),
                [94, 140, 14, 14 | 15 | 140 | 141] | [94, 140, 15, 15 | 16] => Some("AdGuard"),
                [77, 88, 8, 1 | 8 | 2 | 88 | 3 | 7] => Some("Yandex"),
                [45, 90, 28 | 30, _] => Some("NextDNS"),
                [76, 76, 2 | 10, _] => Some("Control D"),
                [185, 228, 168, 168 | 10 | 9] | [185, 228, 169, 168 | 11 | 9] => Some("CleanBrowsing"),
                [185, 222, 222, 222] | [45, 11, 45, 11] => Some("DNS.SB"),
                [86, 54, 11, 1 | 201 | 12 | 212 | 13 | 213 | 11 | 211 | 100 | 200] => Some("DNS4EU"),
                [101, 101, 101, 101] | [101, 102, 103, 104] => Some("Quad101"),
                [223, 5, 5, 5] | [223, 6, 6, 6] => Some("AliDNS"),
                [119, 29, 29, 29] => Some("DNSPod"),
                [8, 26, 56, 26] | [8, 20, 247, 20] => Some("Comodo"),
                [149, 112, 121 | 122, 10 | 20 | 30] => Some("CIRA Canadian Shield"),
                [195, 175, 39, 39 | 40 | 49 | 50] => Some("Türk Telekom"),
                _ => None,
            },
            IpAddr::V6(v6) => match v6.segments() {
                [0x2606, 0x4700, 0x4700, 0, 0, 0, 0, 0x1111 | 0x1001 | 0x1112 | 0x1002 | 0x1113 | 0x1003] => Some("Cloudflare"),
                [0x2001, 0x4860, 0x4860, 0, 0, 0, 0, 0x8888 | 0x8844] => Some("Google"),
                [0x2620, 0xfe, 0, 0, 0, 0, 0, 0xfe | 0x9 | 0x10 | 0x11] | [0x2620, 0xfe, 0, 0, 0, 0, 0xfe, 0x10 | 0x11] => Some("Quad9"),
                [0x2620, 0x119, 0x35 | 0x53, 0, 0, 0, 0, 0x35 | 0x53] => Some("OpenDNS"),
                [0x2a10, 0x50c0, 0, 0, 0, 0, 0xad1 | 0xad2 | 0x1 | 0x2 | 0xbad1 | 0xbad2, 0xff] => Some("AdGuard"),
                [0x2a02, 0x6b8, 0, 0 | 1, 0, 0, 0xfeed, 0xff | 0xbad | 0xa11] => Some("Yandex"),
                [0x2606, 0x1a40, 0 | 1, 0, 0, 0, 0, 0..=5] => Some("Control D"),
                [0x2a0d, 0x2a00, 1 | 2, 0, 0, 0, 0, 0..=2] => Some("CleanBrowsing"),
                [0x2a09 | 0x2a11, 0, 0, 0, 0, 0, 0, 0] => Some("DNS.SB"),
                [0x2a13, 0x1001, 0, 0, 0x86, 0x54, 0x11, 0x1 | 0x201 | 0x12 | 0x212 | 0x13 | 0x213 | 0x11 | 0x211 | 0x100 | 0x200] => Some("DNS4EU"),
                [0x2001, 0xde4, 0, 0, 0, 0, 0, 0x101 | 0x102] => Some("Quad101"),
                [0x2400, 0x3200, 0 | 0xbaba, 0, 0, 0, 0, 1] => Some("AliDNS"),
                [0x2620, 0x10a, 0x80bb | 0x80bc, 0, 0, 0, 0, 0x10 | 0x20 | 0x30] => Some("CIRA Canadian Shield"),
                _ => None,
            },
        }
    }

    pub fn dns_owner(server: &str, gateway: Option<&str>) -> DnsOwner {
        use std::net::IpAddr;
        let Ok(ip) = server.trim().parse::<IpAddr>() else { return DnsOwner::Other };
        if gateway.and_then(|g| g.trim().parse::<IpAddr>().ok()) == Some(ip) {
            return DnsOwner::Router;
        }
        if let Some(name) = known_resolver(&ip) {
            return DnsOwner::Known(name);
        }
        match ip {
            IpAddr::V6(v6) if (v6.segments()[0] & 0xffc0) == 0xfe80 => DnsOwner::Router,
            IpAddr::V6(v6) if (v6.segments()[0] & 0xfe00) == 0xfc00 => DnsOwner::Local,
            IpAddr::V4(v4) if v4.is_private() || v4.is_link_local() => DnsOwner::Local,
            _ => DnsOwner::Other,
        }
    }

    pub fn router_page(gateway: &str) -> Option<String> {
        gateway.trim().parse::<std::net::Ipv4Addr>().ok().map(|ip| format!("http://{ip}"))
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum NetworkGlyph {
        Off,
        Ethernet,
        WiFi(u8),
        Other,
        NoInternet,
    }

    pub fn glyph(s: &NetworkSnapshot) -> NetworkGlyph {
        if !s.available {
            return NetworkGlyph::Off;
        }
        match &s.link {
            Link::Disconnected => NetworkGlyph::Off,
            _ if matches!(s.reach, Reach::Local | Reach::SignIn) => NetworkGlyph::NoInternet,
            Link::Ethernet => NetworkGlyph::Ethernet,
            Link::WiFi { bars, .. } => NetworkGlyph::WiFi(wifi_steps(*bars)),
            Link::Cellular | Link::Other => NetworkGlyph::Other,
        }
    }

    pub fn wifi_steps(bars: u8) -> u8 {
        match bars {
            0 => 0,
            1 | 2 => 1,
            3 | 4 => 2,
            _ => 3,
        }
    }

    pub fn link_of_iana(iana: u32) -> &'static str {
        match iana {
            6 => "ethernet",
            71 => "wifi",
            243 | 244 => "cellular",
            _ => "other",
        }
    }

    pub fn physical_at(links: &[(Link, bool)]) -> Option<usize> {
        let real = |l: &Link| matches!(l, Link::Ethernet | Link::WiFi { .. });
        links.iter().position(|(l, internet)| *internet && real(l)).or_else(|| links.iter().position(|(l, _)| real(l)))
    }

    pub fn subscribe(_callback: impl Fn(&NetworkSnapshot) + Send + Sync + 'static) -> Subscription {
        Subscription::none()
    }
    pub fn snapshot() -> Option<NetworkSnapshot> {
        None
    }
    pub fn refresh() {}
    pub fn read_once() -> NetworkSnapshot {
        NetworkSnapshot::default()
    }
}

pub mod power {
    use super::Subscription;

    /// What the interface draws the battery from.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
    pub struct BatterySnapshot {
        pub present: bool,
        pub percent: Option<u8>,
        pub charging: bool,
        pub on_ac: bool,
        pub saver: bool,
        pub minutes_left: Option<u32>,
    }

    /// The pure part: a `SYSTEM_POWER_STATUS` as its fields.
    pub fn from_status(ac_line: u8, battery_flag: u8, percent: u8, system_flag: u8, seconds_left: u32) -> BatterySnapshot {
        let present = battery_flag != 255 && battery_flag & 128 == 0;
        if !present {
            return BatterySnapshot::default();
        }
        BatterySnapshot {
            present: true,
            percent: (percent <= 100).then_some(percent),
            charging: battery_flag & 8 != 0,
            on_ac: ac_line == 1,
            saver: system_flag & 1 != 0,
            minutes_left: (seconds_left != u32::MAX).then_some(seconds_left / 60),
        }
    }

    pub fn read() -> BatterySnapshot {
        BatterySnapshot::default()
    }
    pub fn subscribe(_callback: impl Fn(BatterySnapshot) + Send + Sync + 'static) -> Subscription {
        Subscription::none()
    }
}

pub mod toggles {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum PowerMode {
        Efficiency,
        Balanced,
        Performance,
    }

    pub fn is_dark() -> bool {
        false
    }
    pub fn set_dark(_dark: bool) {}
    pub fn is_awake() -> bool {
        false
    }
    pub fn set_awake(_on: bool) {}
    pub fn next_mode(now: PowerMode) -> PowerMode {
        match now {
            PowerMode::Balanced => PowerMode::Performance,
            PowerMode::Performance => PowerMode::Efficiency,
            PowerMode::Efficiency => PowerMode::Balanced,
        }
    }
    pub fn power_mode() -> Option<PowerMode> {
        None
    }
    pub fn set_power_mode(_mode: PowerMode) -> bool {
        false
    }
}

pub mod wifi {
    use super::radio::Power;
    use super::Subscription;

    /// How a secured network lets a device in, as far as connecting from here goes.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
    pub enum Auth {
        Wpa2,
        Wpa3,
        #[default]
        Other,
    }

    /// One network in range.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Network {
        pub ssid: String,
        pub bars: u8,
        pub secured: bool,
        pub profile: Option<String>,
        pub connected: bool,
        pub auth: Auth,
    }

    impl Network {
        pub fn known(&self) -> bool {
            self.profile.is_some()
        }
        pub fn needs_password(&self) -> bool {
            self.secured && self.profile.is_none()
        }
        pub fn takes_typed_password(&self) -> bool {
            self.needs_password() && self.auth != Auth::Other
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
    pub enum Listing {
        #[default]
        Ok,
        Denied,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Standard {
        pub generation: u8,
        pub six_ghz: bool,
    }

    impl Standard {
        pub fn name(self) -> String {
            format!("Wi-Fi {}", self.short())
        }
        pub fn short(self) -> String {
            format!("{}{}", self.generation, if self.generation == 6 && self.six_ghz { "E" } else { "" })
        }
    }

    pub fn generation_of_phy(phy: i32) -> Option<u8> {
        match phy {
            7 => Some(4),
            8 => Some(5),
            10 => Some(6),
            11 => Some(7),
            _ => None,
        }
    }

    pub fn is_six_ghz(khz: u32) -> bool {
        (5_925_000..=7_125_000).contains(&khz)
    }

    #[derive(Clone, Debug, PartialEq, Eq, Default)]
    pub struct WifiSnapshot {
        pub available: bool,
        pub power: Power,
        pub networks: Vec<Network>,
        pub listing: Listing,
        pub standard: Option<Standard>,
        pub card_generation: Option<u8>,
    }

    impl WifiSnapshot {
        pub fn connected(&self) -> Option<&Network> {
            self.networks.iter().find(|n| n.connected)
        }
    }

    pub fn bars_of_quality(quality: u32) -> u8 {
        quality.min(100).div_ceil(20) as u8
    }

    pub fn ssid_text(bytes: &[u8]) -> String {
        String::from_utf8_lossy(bytes).trim_matches('\0').to_string()
    }

    pub fn merged(raw: Vec<Network>) -> Vec<Network> {
        let mut out: Vec<Network> = Vec::new();
        for n in raw {
            if n.ssid.trim().is_empty() {
                continue;
            }
            match out.iter_mut().find(|o| o.ssid == n.ssid) {
                Some(o) => {
                    o.bars = o.bars.max(n.bars);
                    o.secured |= n.secured;
                    o.connected |= n.connected;
                    if o.profile.is_none() {
                        o.profile = n.profile;
                    }
                    if o.auth == Auth::Other {
                        o.auth = n.auth;
                    }
                }
                None => out.push(n),
            }
        }
        out.sort_by(|a, b| (b.connected, b.known(), b.bars).cmp(&(a.connected, a.known(), a.bars)).then_with(|| a.ssid.to_lowercase().cmp(&b.ssid.to_lowercase())));
        out
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum Way {
        Profile(String),
        Open,
    }

    pub fn way_to(n: &Network) -> Option<Way> {
        match (&n.profile, n.secured) {
            (Some(p), _) => Some(Way::Profile(p.clone())),
            (None, false) => Some(Way::Open),
            (None, true) => None,
        }
    }

    pub fn valid_password(password: &str) -> bool {
        (8..=63).contains(&password.chars().count())
    }

    pub fn profile_xml(ssid: &str, auth: Auth, password: &str, auto: bool) -> Option<String> {
        let authentication = match auth {
            Auth::Wpa2 => "WPA2PSK",
            Auth::Wpa3 => "WPA3SAE",
            Auth::Other => return None,
        };
        let xml = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;");
        let hex: String = ssid.bytes().map(|b| format!("{b:02X}")).collect();
        let (name, key) = (xml(ssid), xml(password));
        let mode = if auto { "auto" } else { "manual" };
        Some(format!(
            "<?xml version=\"1.0\"?><WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\"><name>{name}</name><SSIDConfig><SSID><hex>{hex}</hex><name>{name}</name></SSID></SSIDConfig><connectionType>ESS</connectionType><connectionMode>{mode}</connectionMode><MSM><security><authEncryption><authentication>{authentication}</authentication><encryption>AES</encryption><useOneX>false</useOneX></authEncryption><sharedKey><keyType>passPhrase</keyType><protected>false</protected><keyMaterial>{key}</keyMaterial></sharedKey></security></MSM></WLANProfile>"
        ))
    }

    /// The Wi-Fi watcher. Dropping it stops the watcher on Windows; here it holds nothing.
    pub struct Wifi {
        _private: (),
    }

    impl Wifi {
        pub fn scan(&self) {}
    }

    pub fn subscribe(_callback: impl Fn(&WifiSnapshot) + Send + Sync + 'static) -> Wifi {
        Wifi { _private: () }
    }
    pub fn read_once() -> WifiSnapshot {
        WifiSnapshot::default()
    }
    pub fn connect(_ssid: &str) {}
    pub fn disconnect() {}
    pub fn connect_with_password(_ssid: &str, _password: &str, _auto: bool) {}
}
