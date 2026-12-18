//! Windows Mobile Hotspot: whether this machine can share its connection, whether the hotspot is on, off or transitioning,
//! switching it on or off, and editing its easy options (network name, password, band, and which internet connection to share) via
//! WinRT `NetworkOperatorTetheringManager` (the same API Windows' own Quick Settings and Settings app use).
//!
//! No UI, no window, no polling thread of its own: all calls run on a caller's background worker thread (never the UI thread) and
//! initialise COM as MTA through [`init_mta`]. Windows offers no change event on `NetworkOperatorTetheringManager`, so the control
//! centre reads the lightweight [`HotspotSnapshot`] when the panel opens, on its open-panel refresh, and after a toggle finishes.
//!
//! Privacy: [`HotspotSnapshot`] never reads or holds the passphrase. The editable [`HotspotConfig`] is read only while the user
//! has the Mobile Hotspot detail menu open, and its `Debug` implementation always redacts the passphrase so it cannot leak to logs.

use windows::Networking::Connectivity::{ConnectionProfile, NetworkConnectivityLevel, NetworkInformation};
use windows::Networking::NetworkOperators::{
    NetworkOperatorTetheringAccessPointConfiguration, NetworkOperatorTetheringManager, TetheringCapability, TetheringOperationStatus,
    TetheringOperationalState, TetheringWiFiBand,
};
use windows::core::HSTRING;

use super::init_mta;

/// Whether the hotspot is running right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum HotspotState {
    #[default]
    Off,
    On,
    /// Windows is starting or stopping the hotspot.
    Transitioning,
}

/// Whether this machine can use Mobile Hotspot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum HotspotSupport {
    #[default]
    Unsupported,
    Available,
    /// Turned off by group policy or a mobile operator policy.
    PolicyBlocked,
}

/// Wi-Fi frequency band for Mobile Hotspot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum HotspotBand {
    #[default]
    Auto,
    TwoPointFourGhz,
    FiveGhz,
    SixGhz,
}

/// A connection profile that can be shared as the hotspot's upstream internet source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShareSource {
    /// Connection profile name (`ConnectionProfile::ProfileName`).
    pub name: String,
    /// Adapter GUID string for stable selection across refreshes.
    pub adapter_id: String,
    pub has_internet: bool,
    pub is_wifi: bool,
}

/// Editable Mobile Hotspot settings (read only while the detail menu is open).
#[derive(Clone, PartialEq, Eq, Default)]
pub struct HotspotConfig {
    pub ssid: String,
    pub passphrase: String,
    pub band: HotspotBand,
    pub supported_bands: Vec<HotspotBand>,
    pub source_adapter_id: Option<String>,
    pub source_name: Option<String>,
    pub sources: Vec<ShareSource>,
    pub max_clients: u32,
    /// Windows' "Power saving" setting (auto-off when no devices are connected); `None` when unsupported by this Windows version.
    pub power_saving: Option<bool>,
}

impl std::fmt::Debug for HotspotConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HotspotConfig")
            .field("ssid", &self.ssid)
            .field("passphrase", &"<redacted>")
            .field("band", &self.band)
            .field("supported_bands", &self.supported_bands)
            .field("source_adapter_id", &self.source_adapter_id)
            .field("source_name", &self.source_name)
            .field("sources", &self.sources)
            .field("max_clients", &self.max_clients)
            .field("power_saving", &self.power_saving)
            .finish()
    }
}

/// Why reading or switching Mobile Hotspot did not succeed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HotspotError {
    NoInternet,
    WiFiOff,
    BluetoothOff,
    CellularOff,
    RadioRestriction,
    BandInterference,
    InProgress,
    PolicyBlocked,
    Unsupported,
    InvalidSsid,
    InvalidPassphrase,
    Other(String),
}

impl std::fmt::Display for HotspotError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HotspotError::NoInternet => write!(f, "no active internet connection"),
            HotspotError::WiFiOff => write!(f, "Wi-Fi is turned off"),
            HotspotError::BluetoothOff => write!(f, "Bluetooth is turned off"),
            HotspotError::CellularOff => write!(f, "cellular radio is turned off"),
            HotspotError::RadioRestriction => write!(f, "restricted by radio policy"),
            HotspotError::BandInterference => write!(f, "Wi-Fi band interference"),
            HotspotError::InProgress => write!(f, "hotspot operation already in progress"),
            HotspotError::PolicyBlocked => write!(f, "blocked by policy"),
            HotspotError::Unsupported => write!(f, "not supported on this machine"),
            HotspotError::InvalidSsid => write!(f, "network name must be 1 to 32 bytes"),
            HotspotError::InvalidPassphrase => write!(f, "password must be 8 to 63 characters"),
            HotspotError::Other(msg) => write!(f, "{msg}"),
        }
    }
}

/// Lightweight Mobile Hotspot status for the control centre tile (never contains the passphrase).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct HotspotSnapshot {
    /// True when the tile should be shown (supported, or blocked by policy so the user sees why it is disabled).
    pub available: bool,
    pub support: HotspotSupport,
    pub state: HotspotState,
    /// Whether the connection profile has internet access right now.
    pub has_internet: bool,
    /// Devices connected while the hotspot is on.
    pub clients: u32,
    /// Maximum devices Windows allows on the hotspot, when reported.
    pub max_clients: u32,
    /// Configured network name (SSID), when Windows exposes it.
    pub ssid: Option<String>,
    /// Selected upstream adapter GUID, when known.
    pub source_adapter_id: Option<String>,
}

/// What a press on the Mobile Hotspot button asks for: on when off, off when on, nothing while transitioning or blocked.
pub fn toggled(state: HotspotState, support: HotspotSupport) -> Option<bool> {
    if support != HotspotSupport::Available {
        return None;
    }
    match state {
        HotspotState::Off => Some(true),
        HotspotState::On => Some(false),
        HotspotState::Transitioning => None,
    }
}

/// Whether `ssid` is valid for Windows Mobile Hotspot (1 to 32 UTF-8 bytes).
pub fn valid_ssid(ssid: &str) -> bool {
    !ssid.is_empty() && ssid.len() <= 32
}

/// Whether `passphrase` is valid for WPA2/WPA3 Mobile Hotspot (8 to 63 characters).
pub fn valid_passphrase(passphrase: &str) -> bool {
    let len = passphrase.len();
    (8..=63).contains(&len)
}

/// Maps Windows' Wi-Fi band enum to ours.
pub fn band_of(band: TetheringWiFiBand) -> HotspotBand {
    match band {
        TetheringWiFiBand::TwoPointFourGigahertz => HotspotBand::TwoPointFourGhz,
        TetheringWiFiBand::FiveGigahertz => HotspotBand::FiveGhz,
        TetheringWiFiBand::SixGigahertz => HotspotBand::SixGhz,
        _ => HotspotBand::Auto,
    }
}

/// Maps our Wi-Fi band enum to Windows'.
pub fn winrt_band(band: HotspotBand) -> TetheringWiFiBand {
    match band {
        HotspotBand::Auto => TetheringWiFiBand::Auto,
        HotspotBand::TwoPointFourGhz => TetheringWiFiBand::TwoPointFourGigahertz,
        HotspotBand::FiveGhz => TetheringWiFiBand::FiveGigahertz,
        HotspotBand::SixGhz => TetheringWiFiBand::SixGigahertz,
    }
}

/// Builds the ordered list of supported bands (`Auto` is always offered).
pub fn supported_bands(mut is_supported: impl FnMut(TetheringWiFiBand) -> bool) -> Vec<HotspotBand> {
    let mut out = vec![HotspotBand::Auto];
    for (winrt, ours) in [
        (TetheringWiFiBand::TwoPointFourGigahertz, HotspotBand::TwoPointFourGhz),
        (TetheringWiFiBand::FiveGigahertz, HotspotBand::FiveGhz),
        (TetheringWiFiBand::SixGigahertz, HotspotBand::SixGhz),
    ] {
        if is_supported(winrt) {
            out.push(ours);
        }
    }
    out
}

/// Picks the index of the preferred source adapter, falling back to the first source with internet, then the first source.
pub fn choose_source_index(sources: &[ShareSource], preferred_adapter_id: Option<&str>) -> Option<usize> {
    if let Some(id) = preferred_adapter_id
        && let Some(idx) = sources.iter().position(|s| s.adapter_id.eq_ignore_ascii_case(id))
    {
        return Some(idx);
    }
    sources.iter().position(|s| s.has_internet).or_else(|| (!sources.is_empty()).then_some(0))
}

/// Maps Windows' tethering capability to what the UI distinguishes.
pub fn classify_capability(cap: TetheringCapability) -> HotspotSupport {
    match cap {
        TetheringCapability::Enabled => HotspotSupport::Available,
        TetheringCapability::DisabledByGroupPolicy | TetheringCapability::DisabledByOperator => HotspotSupport::PolicyBlocked,
        _ => HotspotSupport::Unsupported,
    }
}

/// Maps Windows' operational state enum.
pub fn state_of(state: TetheringOperationalState) -> HotspotState {
    match state {
        TetheringOperationalState::On => HotspotState::On,
        TetheringOperationalState::InTransition => HotspotState::Transitioning,
        _ => HotspotState::Off,
    }
}

/// Maps Windows' tethering operation result status (`None` for success / already on).
pub fn error_of_status(status: TetheringOperationStatus, detail: &str) -> Option<HotspotError> {
    let err = match status {
        TetheringOperationStatus::Success | TetheringOperationStatus::AlreadyOn => return None,
        TetheringOperationStatus::WiFiDeviceOff => HotspotError::WiFiOff,
        TetheringOperationStatus::BluetoothDeviceOff => HotspotError::BluetoothOff,
        TetheringOperationStatus::MobileBroadbandDeviceOff => HotspotError::CellularOff,
        TetheringOperationStatus::NetworkLimitedConnectivity => HotspotError::NoInternet,
        TetheringOperationStatus::RadioRestriction => HotspotError::RadioRestriction,
        TetheringOperationStatus::BandInterference => HotspotError::BandInterference,
        TetheringOperationStatus::OperationInProgress => HotspotError::InProgress,
        TetheringOperationStatus::EntitlementCheckFailure | TetheringOperationStatus::EntitlementCheckTimeout => HotspotError::PolicyBlocked,
        _ => {
            let text = detail.trim();
            HotspotError::Other(if text.is_empty() { format!("status {}", status.0) } else { text.to_string() })
        }
    };
    Some(err)
}

fn has_internet_access(profile: &ConnectionProfile) -> bool {
    matches!(
        profile.GetNetworkConnectivityLevel(),
        Ok(NetworkConnectivityLevel::InternetAccess | NetworkConnectivityLevel::ConstrainedInternetAccess)
    )
}

fn is_connected(profile: &ConnectionProfile) -> bool {
    !matches!(profile.GetNetworkConnectivityLevel(), Ok(NetworkConnectivityLevel::None) | Err(_))
}

fn adapter_id_of(profile: &ConnectionProfile) -> Option<String> {
    profile.NetworkAdapter().ok()?.NetworkAdapterId().ok().map(|g| super::network::adapter_name(&g))
}

fn share_source_of(profile: &ConnectionProfile) -> Option<ShareSource> {
    let adapter_id = adapter_id_of(profile)?;
    let name = profile.ProfileName().ok().map(|s| s.to_string()).filter(|s| !s.trim().is_empty())?;
    let has_internet = has_internet_access(profile);
    let is_wifi = profile.IsWlanConnectionProfile().unwrap_or(false);
    Some(ShareSource { name, adapter_id, has_internet, is_wifi })
}

/// Enumerates shareable profiles (deduped by adapter GUID, preferring connected profiles with internet access).
fn collect_profiles() -> Vec<(ConnectionProfile, ShareSource, HotspotSupport)> {
    let Ok(all) = NetworkInformation::GetConnectionProfiles() else {
        return Vec::new();
    };
    let internet_id = NetworkInformation::GetInternetConnectionProfile().ok().and_then(|p| adapter_id_of(&p));
    let mut out: Vec<(ConnectionProfile, ShareSource, HotspotSupport)> = Vec::new();
    for profile in all {
        if !is_connected(&profile) && internet_id.as_deref() != adapter_id_of(&profile).as_deref() {
            continue;
        }
        let Ok(cap) = NetworkOperatorTetheringManager::GetTetheringCapabilityFromConnectionProfile(&profile) else {
            continue;
        };
        let support = classify_capability(cap);
        if support == HotspotSupport::Unsupported {
            continue;
        }
        let Some(src) = share_source_of(&profile) else {
            continue;
        };
        if let Some(pos) = out.iter().position(|(_, existing, _)| existing.adapter_id.eq_ignore_ascii_case(&src.adapter_id)) {
            if src.has_internet && !out[pos].1.has_internet {
                out[pos] = (profile, src, support);
            }
            continue;
        }
        out.push((profile, src, support));
    }
    // Put the active internet profile first so defaults match Windows Settings.
    out.sort_by_key(|(_, s, sup)| {
        let is_active = internet_id.as_deref().is_some_and(|id| id.eq_ignore_ascii_case(&s.adapter_id));
        (!is_active, *sup != HotspotSupport::Available, !s.has_internet)
    });
    out
}

fn resolve_profile(preferred_adapter_id: Option<&str>) -> Option<(ConnectionProfile, HotspotSupport, Option<String>)> {
    if let Some(want_id) = preferred_adapter_id {
        let profiles = collect_profiles();
        if let Some((p, s, sup)) = profiles.into_iter().find(|(_, s, _)| s.adapter_id.eq_ignore_ascii_case(want_id)) {
            return Some((p, sup, Some(s.adapter_id)));
        }
    }
    if let Ok(internet) = NetworkInformation::GetInternetConnectionProfile()
        && let Ok(cap) = NetworkOperatorTetheringManager::GetTetheringCapabilityFromConnectionProfile(&internet)
    {
        let support = classify_capability(cap);
        if support != HotspotSupport::Unsupported {
            return Some((internet.clone(), support, adapter_id_of(&internet)));
        }
    }
    let profiles = collect_profiles();
    profiles.into_iter().next().map(|(p, s, sup)| (p, sup, Some(s.adapter_id)))
}

fn snapshot_of(manager: &NetworkOperatorTetheringManager, profile: &ConnectionProfile, source_adapter_id: Option<String>) -> HotspotSnapshot {
    let state = manager.TetheringOperationalState().map(state_of).unwrap_or(HotspotState::Off);
    let clients = if state == HotspotState::On { manager.ClientCount().unwrap_or(0) } else { 0 };
    let max_clients = manager.MaxClientCount().unwrap_or(0);
    // Never read `Passphrase()` in the snapshot.
    let ssid = manager
        .GetCurrentAccessPointConfiguration()
        .and_then(|cfg| cfg.Ssid())
        .ok()
        .map(|s| s.to_string())
        .filter(|s| !s.trim().is_empty());
    HotspotSnapshot {
        available: true,
        support: HotspotSupport::Available,
        state,
        has_internet: has_internet_access(profile),
        clients,
        max_clients,
        ssid,
        source_adapter_id,
    }
}

fn config_of(manager: &NetworkOperatorTetheringManager, sources: Vec<ShareSource>, source_adapter_id: Option<String>, source_name: Option<String>) -> Result<HotspotConfig, HotspotError> {
    let cfg = manager.GetCurrentAccessPointConfiguration().map_err(|e| HotspotError::Other(e.to_string()))?;
    let ssid = cfg.Ssid().map(|s| s.to_string()).unwrap_or_default();
    let passphrase = cfg.Passphrase().map(|s| s.to_string()).unwrap_or_default();
    let band = cfg.Band().map(band_of).unwrap_or(HotspotBand::Auto);
    let bands = supported_bands(|b| cfg.IsBandSupported(b).unwrap_or(false));
    let max_clients = manager.MaxClientCount().unwrap_or(0);
    let power_saving = NetworkOperatorTetheringManager::IsNoConnectionsTimeoutEnabled().ok();
    Ok(HotspotConfig {
        ssid,
        passphrase,
        band,
        supported_bands: bands,
        source_adapter_id,
        source_name,
        sources,
        max_clients,
        power_saving,
    })
}

fn read(preferred_adapter_id: Option<&str>) -> HotspotSnapshot {
    let Some((profile, support, source_adapter_id)) = resolve_profile(preferred_adapter_id) else {
        // Fallback: if no connected profile is available, check any saved profile so hardware capability isn't lost on brief drops.
        let Ok(all) = NetworkInformation::GetConnectionProfiles() else {
            return HotspotSnapshot::default();
        };
        for p in all {
            let Ok(cap) = NetworkOperatorTetheringManager::GetTetheringCapabilityFromConnectionProfile(&p) else { continue };
            match classify_capability(cap) {
                HotspotSupport::Available => {
                    return match NetworkOperatorTetheringManager::CreateFromConnectionProfile(&p) {
                        Ok(manager) => snapshot_of(&manager, &p, adapter_id_of(&p)),
                        Err(_) => HotspotSnapshot { available: true, support: HotspotSupport::Available, ..Default::default() },
                    };
                }
                HotspotSupport::PolicyBlocked => {
                    return HotspotSnapshot { available: true, support: HotspotSupport::PolicyBlocked, ..Default::default() };
                }
                HotspotSupport::Unsupported => {}
            }
        }
        return HotspotSnapshot::default();
    };
    if support == HotspotSupport::PolicyBlocked {
        return HotspotSnapshot {
            available: true,
            support: HotspotSupport::PolicyBlocked,
            state: HotspotState::Off,
            has_internet: has_internet_access(&profile),
            clients: 0,
            max_clients: 0,
            ssid: None,
            source_adapter_id,
        };
    }
    match NetworkOperatorTetheringManager::CreateFromConnectionProfile(&profile) {
        Ok(manager) => snapshot_of(&manager, &profile, source_adapter_id),
        Err(e) => {
            log::debug!("hotspot: manager could not be created: {e}");
            HotspotSnapshot::default()
        }
    }
}

/// Reads the Mobile Hotspot state once on the calling thread (blocks a moment; worker thread only).
pub fn read_once() -> HotspotSnapshot {
    read_with_source(None)
}

/// Reads the Mobile Hotspot state for a preferred upstream adapter GUID (blocks a moment; worker thread only).
pub fn read_with_source(preferred_adapter_id: Option<&str>) -> HotspotSnapshot {
    init_mta();
    read(preferred_adapter_id)
}

/// Reads editable Mobile Hotspot settings and shareable upstream connections (blocks a moment; worker thread only).
pub fn read_config(preferred_adapter_id: Option<&str>) -> Result<HotspotConfig, HotspotError> {
    init_mta();
    let profiles = collect_profiles();
    let sources: Vec<ShareSource> = profiles.iter().map(|(_, s, _)| s.clone()).collect();
    if let Some(idx) = choose_source_index(&sources, preferred_adapter_id) {
        let (profile, src, support) = &profiles[idx];
        if *support == HotspotSupport::PolicyBlocked {
            return Err(HotspotError::PolicyBlocked);
        }
        let manager = NetworkOperatorTetheringManager::CreateFromConnectionProfile(profile).map_err(|e| HotspotError::Other(e.to_string()))?;
        return config_of(&manager, sources, Some(src.adapter_id.clone()), Some(src.name.clone()));
    }
    let (profile, support, source_adapter_id) = resolve_profile(preferred_adapter_id).ok_or(HotspotError::NoInternet)?;
    if support == HotspotSupport::PolicyBlocked {
        return Err(HotspotError::PolicyBlocked);
    }
    let source_name = profile.ProfileName().ok().map(|s| s.to_string()).filter(|s| !s.trim().is_empty());
    let manager = NetworkOperatorTetheringManager::CreateFromConnectionProfile(&profile).map_err(|e| HotspotError::Other(e.to_string()))?;
    config_of(&manager, sources, source_adapter_id, source_name)
}

fn run_tethering_op(manager: &NetworkOperatorTetheringManager, start: bool) -> Result<(), HotspotError> {
    let op = if start { manager.StartTetheringAsync() } else { manager.StopTetheringAsync() };
    let result = op.and_then(|o| o.join()).map_err(|e| HotspotError::Other(e.to_string()))?;
    let status = result.Status().map_err(|e| HotspotError::Other(e.to_string()))?;
    let detail = result.AdditionalErrorMessage().map(|s| s.to_string()).unwrap_or_default();
    if let Some(err) = error_of_status(status, &detail) {
        return Err(err);
    }
    Ok(())
}

/// Enables or disables Windows' "Power saving" timeout (turn off Mobile Hotspot when no devices are connected).
pub fn set_power_saving(enabled: bool) -> Result<bool, HotspotError> {
    init_mta();
    let op = if enabled {
        NetworkOperatorTetheringManager::EnableNoConnectionsTimeoutAsync()
    } else {
        NetworkOperatorTetheringManager::DisableNoConnectionsTimeoutAsync()
    };
    op.and_then(|o| o.join()).map_err(|e| HotspotError::Other(e.to_string()))?;
    Ok(NetworkOperatorTetheringManager::IsNoConnectionsTimeoutEnabled().unwrap_or(enabled))
}

/// Starts or stops Mobile Hotspot on the calling thread using the default internet profile.
pub fn set_blocking(on: bool) -> Result<HotspotSnapshot, HotspotError> {
    set_blocking_with_source(on, None)
}

/// Starts or stops Mobile Hotspot on the calling thread using `preferred_adapter_id` when available.
pub fn set_blocking_with_source(on: bool, preferred_adapter_id: Option<&str>) -> Result<HotspotSnapshot, HotspotError> {
    init_mta();
    let (profile, support, source_adapter_id) = match resolve_profile(preferred_adapter_id) {
        Some(found) => found,
        None if on => return Err(HotspotError::NoInternet),
        None => return Err(HotspotError::Unsupported),
    };
    if on {
        if !has_internet_access(&profile) {
            return Err(HotspotError::NoInternet);
        }
        match support {
            HotspotSupport::Available => {}
            HotspotSupport::PolicyBlocked => return Err(HotspotError::PolicyBlocked),
            HotspotSupport::Unsupported => return Err(HotspotError::Unsupported),
        }
    }
    let manager = NetworkOperatorTetheringManager::CreateFromConnectionProfile(&profile).map_err(|e| HotspotError::Other(e.to_string()))?;
    let now = manager.TetheringOperationalState().map(state_of).unwrap_or(HotspotState::Off);
    match (on, now) {
        (true, HotspotState::On) | (false, HotspotState::Off) => return Ok(snapshot_of(&manager, &profile, source_adapter_id)),
        (_, HotspotState::Transitioning) => return Err(HotspotError::InProgress),
        _ => {}
    }
    run_tethering_op(&manager, on)?;
    Ok(snapshot_of(&manager, &profile, source_adapter_id))
}

/// Saves SSID, passphrase and band persistently. If the hotspot is currently on, stops it, applies the change, and starts it again.
pub fn apply_config(
    preferred_adapter_id: Option<&str>,
    ssid: &str,
    passphrase: &str,
    band: HotspotBand,
) -> Result<(HotspotSnapshot, HotspotConfig), HotspotError> {
    if !valid_ssid(ssid) {
        return Err(HotspotError::InvalidSsid);
    }
    if !valid_passphrase(passphrase) {
        return Err(HotspotError::InvalidPassphrase);
    }
    init_mta();
    let profiles = collect_profiles();
    let sources: Vec<ShareSource> = profiles.iter().map(|(_, s, _)| s.clone()).collect();
    let (profile, support, source_adapter_id, source_name) = if let Some(idx) = choose_source_index(&sources, preferred_adapter_id) {
        let (p, s, sup) = &profiles[idx];
        (p.clone(), *sup, Some(s.adapter_id.clone()), Some(s.name.clone()))
    } else {
        let (p, sup, id) = resolve_profile(preferred_adapter_id).ok_or(HotspotError::NoInternet)?;
        let name = p.ProfileName().ok().map(|s| s.to_string()).filter(|s| !s.trim().is_empty());
        (p, sup, id, name)
    };
    match support {
        HotspotSupport::Available => {}
        HotspotSupport::PolicyBlocked => return Err(HotspotError::PolicyBlocked),
        HotspotSupport::Unsupported => return Err(HotspotError::Unsupported),
    }
    let manager = NetworkOperatorTetheringManager::CreateFromConnectionProfile(&profile).map_err(|e| HotspotError::Other(e.to_string()))?;
    let was_on = match manager.TetheringOperationalState().map(state_of).unwrap_or(HotspotState::Off) {
        HotspotState::On => true,
        HotspotState::Off => false,
        HotspotState::Transitioning => return Err(HotspotError::InProgress),
    };
    if was_on {
        run_tethering_op(&manager, false)?;
    }
    let cfg = manager
        .GetCurrentAccessPointConfiguration()
        .or_else(|_| NetworkOperatorTetheringAccessPointConfiguration::new())
        .map_err(|e| HotspotError::Other(e.to_string()))?;
    let ssid_h = HSTRING::from(ssid);
    let pass_h = HSTRING::from(passphrase);
    cfg.SetSsid(&ssid_h).map_err(|e| HotspotError::Other(e.to_string()))?;
    cfg.SetPassphrase(&pass_h).map_err(|e| HotspotError::Other(e.to_string()))?;
    let target_band = winrt_band(band);
    if target_band == TetheringWiFiBand::Auto || cfg.IsBandSupported(target_band).unwrap_or(false) {
        cfg.SetBand(target_band).map_err(|e| HotspotError::Other(e.to_string()))?;
    }
    let apply_res = manager.ConfigureAccessPointAsync(&cfg).and_then(|op| op.join()).map_err(|e| HotspotError::Other(e.to_string()));
    if let Err(err) = apply_res {
        if was_on {
            // Try to restore the previously running hotspot even if saving failed.
            let _ = run_tethering_op(&manager, true);
        }
        return Err(err);
    }
    if was_on {
        run_tethering_op(&manager, true)?;
    }
    let snap = snapshot_of(&manager, &profile, source_adapter_id.clone());
    let updated = config_of(&manager, sources, source_adapter_id, source_name)?;
    Ok((snap, updated))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggling_follows_state_and_support() {
        assert_eq!(toggled(HotspotState::Off, HotspotSupport::Available), Some(true));
        assert_eq!(toggled(HotspotState::On, HotspotSupport::Available), Some(false));
        assert_eq!(toggled(HotspotState::Transitioning, HotspotSupport::Available), None);
        assert_eq!(toggled(HotspotState::Off, HotspotSupport::PolicyBlocked), None);
        assert_eq!(toggled(HotspotState::On, HotspotSupport::Unsupported), None);
    }

    #[test]
    fn validates_ssid_and_passphrase() {
        assert!(!valid_ssid(""));
        assert!(valid_ssid("MyPC"));
        assert!(valid_ssid(&"a".repeat(32)));
        assert!(!valid_ssid(&"a".repeat(33)));
        assert!(!valid_ssid(&"é".repeat(17)), "34 UTF-8 bytes exceeds Windows' 32-byte limit");
        assert!(!valid_passphrase("1234567"));
        assert!(valid_passphrase("12345678"));
        assert!(valid_passphrase(&"x".repeat(63)));
        assert!(!valid_passphrase(&"x".repeat(64)));
    }

    #[test]
    fn band_mapping_and_supported_list() {
        for (winrt, ours) in [
            (TetheringWiFiBand::Auto, HotspotBand::Auto),
            (TetheringWiFiBand::TwoPointFourGigahertz, HotspotBand::TwoPointFourGhz),
            (TetheringWiFiBand::FiveGigahertz, HotspotBand::FiveGhz),
            (TetheringWiFiBand::SixGigahertz, HotspotBand::SixGhz),
        ] {
            assert_eq!(band_of(winrt), ours);
            assert_eq!(winrt_band(ours), winrt);
        }
        assert_eq!(band_of(TetheringWiFiBand(99)), HotspotBand::Auto);
        let list = supported_bands(|b| matches!(b, TetheringWiFiBand::TwoPointFourGigahertz | TetheringWiFiBand::FiveGigahertz));
        assert_eq!(list, vec![HotspotBand::Auto, HotspotBand::TwoPointFourGhz, HotspotBand::FiveGhz]);
    }

    #[test]
    fn chooses_preferred_source_then_internet_then_first() {
        let srcs = vec![
            ShareSource { name: "LAN".into(), adapter_id: "{AAA}".into(), has_internet: false, is_wifi: false },
            ShareSource { name: "HomeWiFi".into(), adapter_id: "{BBB}".into(), has_internet: true, is_wifi: true },
        ];
        assert_eq!(choose_source_index(&srcs, Some("{aaa}")), Some(0));
        assert_eq!(choose_source_index(&srcs, Some("{MISSING}")), Some(1));
        assert_eq!(choose_source_index(&srcs, None), Some(1));
        assert_eq!(choose_source_index(&[], None), None);
    }

    #[test]
    fn debug_redacts_passphrase() {
        let cfg = HotspotConfig { ssid: "Desk".into(), passphrase: "super-secret-password".into(), ..Default::default() };
        let dbg = format!("{cfg:?}");
        assert!(!dbg.contains("super-secret-password"));
        assert!(dbg.contains("<redacted>"));
    }

    #[test]
    fn capability_separates_available_policy_and_unsupported() {
        assert_eq!(classify_capability(TetheringCapability::Enabled), HotspotSupport::Available);
        assert_eq!(classify_capability(TetheringCapability::DisabledByGroupPolicy), HotspotSupport::PolicyBlocked);
        assert_eq!(classify_capability(TetheringCapability::DisabledByOperator), HotspotSupport::PolicyBlocked);
        for cap in [
            TetheringCapability::DisabledByHardwareLimitation,
            TetheringCapability::DisabledBySku,
            TetheringCapability::DisabledByRequiredAppNotInstalled,
            TetheringCapability::DisabledDueToUnknownCause,
            TetheringCapability::DisabledBySystemCapability,
        ] {
            assert_eq!(classify_capability(cap), HotspotSupport::Unsupported, "{cap:?}");
        }
    }

    #[test]
    fn operational_state_maps_on_off_and_transitioning() {
        assert_eq!(state_of(TetheringOperationalState::On), HotspotState::On);
        assert_eq!(state_of(TetheringOperationalState::Off), HotspotState::Off);
        assert_eq!(state_of(TetheringOperationalState::InTransition), HotspotState::Transitioning);
        assert_eq!(state_of(TetheringOperationalState::Unknown), HotspotState::Off);
    }

    #[test]
    fn operation_status_maps_known_errors_and_keeps_detail() {
        assert_eq!(error_of_status(TetheringOperationStatus::Success, ""), None);
        assert_eq!(error_of_status(TetheringOperationStatus::AlreadyOn, ""), None);
        assert_eq!(error_of_status(TetheringOperationStatus::WiFiDeviceOff, ""), Some(HotspotError::WiFiOff));
        assert_eq!(error_of_status(TetheringOperationStatus::BluetoothDeviceOff, ""), Some(HotspotError::BluetoothOff));
        assert_eq!(error_of_status(TetheringOperationStatus::MobileBroadbandDeviceOff, ""), Some(HotspotError::CellularOff));
        assert_eq!(error_of_status(TetheringOperationStatus::NetworkLimitedConnectivity, ""), Some(HotspotError::NoInternet));
        assert_eq!(error_of_status(TetheringOperationStatus::RadioRestriction, ""), Some(HotspotError::RadioRestriction));
        assert_eq!(error_of_status(TetheringOperationStatus::BandInterference, ""), Some(HotspotError::BandInterference));
        assert_eq!(error_of_status(TetheringOperationStatus::OperationInProgress, ""), Some(HotspotError::InProgress));
        assert_eq!(error_of_status(TetheringOperationStatus::EntitlementCheckFailure, ""), Some(HotspotError::PolicyBlocked));
        assert_eq!(error_of_status(TetheringOperationStatus::EntitlementCheckTimeout, ""), Some(HotspotError::PolicyBlocked));
        assert_eq!(error_of_status(TetheringOperationStatus::Unknown, " adapter busy "), Some(HotspotError::Other("adapter busy".into())));
        assert_eq!(error_of_status(TetheringOperationStatus::Unknown, "   "), Some(HotspotError::Other("status 1".into())));
    }

    /// On the PC it is run on, by hand: what Windows says about Mobile Hotspot (nothing is changed).
    #[test]
    #[ignore = "reads Mobile Hotspot state of the PC it runs on; run by hand"]
    fn what_this_pcs_hotspot_says() {
        println!("{:?}", read_once());
        println!("{:?}", read_config(None));
    }
}
