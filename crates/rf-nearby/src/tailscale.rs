//! Finding rustyfiles peers on a Tailscale network (tailnet). Tailscale is a Layer 3 WireGuard mesh and does not forward mDNS
//! multicast, so devices on different networks cannot find each other via DNS-SD. Instead, when Tailscale support is enabled,
//! Ferry binds a well-known UDP port ([`DEFAULT_PORT`]), asks the local `tailscale` CLI for online peers in the tailnet, and probes
//! each peer over QUIC (`Purpose::Probe`).
//!
//! No extra dependency is needed: `tailscale status --json` is queried on a background thread with a strict timeout, and every
//! discovered peer still proves its Ferry device id via its mutual-TLS certificate.

use std::collections::{HashMap, HashSet};
use std::io::Read as _;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use serde::Deserialize;

use crate::{Inner, TailscaleStatus, Visibility, discovery, transfer, usable_addrs};

/// The default UDP port Ferry listens on and probes when Tailscale discovery is enabled (unassigned IANA UDP range).
pub const DEFAULT_PORT: u16 = 45873;
/// Cap the number of online tailnet peers probed per cycle so a large shared tailnet never floods UDP/QUIC handshakes.
const MAX_PEERS: usize = 64;
/// How many tailnet peers are probed at once.
const PROBE_CONCURRENCY: usize = 8;
/// Maximum time allowed for `tailscale status --json` before killing the child process.
const CLI_TIMEOUT: Duration = Duration::from_secs(5);
/// Background poll cadence while idle (`Trusted`) vs. actively pairing/visible (`Everyone`).
const POLL_INTERVAL: Duration = Duration::from_secs(30);
const POLL_INTERVAL_EVERYONE: Duration = Duration::from_secs(15);
/// Keep a previously found Tailscale peer across one missed probe so a single dropped UDP packet does not flicker the list.
const MAX_MISSED_POLLS: u8 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TsPeer {
    pub host_name: String,
    pub dns_name: String,
    pub os: String,
    pub ips: Vec<IpAddr>,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Status {
    Running { self_ips: Vec<IpAddr>, peers: Vec<TsPeer> },
    NotInstalled,
    NotRunning { state: String },
}

/// Whether `ip` belongs to Tailscale's address ranges: `100.64.0.0/10` (RFC 6598 CGNAT) or `fd7a:115c:a1e0::/48` (Tailscale ULA).
pub(crate) fn is_tailscale_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, _, _] = v4.octets();
            a == 100 && (b & 0b1100_0000) == 64
        }
        IpAddr::V6(v6) => {
            let [a, b, c, ..] = v6.segments();
            a == 0xfd7a && b == 0x115c && c == 0xa1e0
        }
    }
}

/// Starts the background Tailscale discovery task inside the `rf-nearby` runtime. Stops when `inner` is dropped.
pub(crate) fn start_loop(rt: &tokio::runtime::Runtime, inner: Weak<Inner>, wake: Arc<tokio::sync::Notify>, port: u16) {
    rt.spawn(async move {
        let mut misses: HashMap<String, u8> = HashMap::new();
        loop {
            let status = tokio::task::spawn_blocking(query_status).await.unwrap_or(Status::NotInstalled);
            let Some(strong) = inner.upgrade() else { break };
            match status {
                Status::NotInstalled => {
                    misses.clear();
                    strong.set_tailscale_status(TailscaleStatus::NotInstalled);
                    strong.clear_tailscale_peers();
                }
                Status::NotRunning { state } => {
                    misses.clear();
                    strong.set_tailscale_status(TailscaleStatus::NotRunning { state });
                    strong.clear_tailscale_peers();
                }
                Status::Running { peers, .. } => {
                    strong.set_tailscale_status(TailscaleStatus::Running { online_peers: peers.len() });
                    let online_ips: HashSet<IpAddr> = peers.iter().flat_map(|p| p.ips.iter().copied()).collect();
                    let found = probe_peers(&strong, &peers, port).await;
                    strong.reconcile_tailscale_peers(found, &online_ips, &mut misses, MAX_MISSED_POLLS);
                }
            }
            let wait = if strong.visibility() == Visibility::Everyone { POLL_INTERVAL_EVERYONE } else { POLL_INTERVAL };
            drop(strong);
            tokio::select! {
                _ = wake.notified() => {}
                _ = tokio::time::sleep(wait) => {}
            }
            if inner.strong_count() == 0 {
                break;
            }
        }
    });
}

async fn probe_peers(inner: &Arc<Inner>, peers: &[TsPeer], port: u16) -> HashMap<String, discovery::Seen> {
    let v6 = inner.endpoint.local_addr().is_ok_and(|a| a.is_ipv6());
    let sem = Arc::new(tokio::sync::Semaphore::new(PROBE_CONCURRENCY));
    let mut tasks = Vec::new();
    for peer in peers {
        let addrs: Vec<SocketAddr> = usable_addrs(&peer.ips, port, v6);
        if addrs.is_empty() {
            continue;
        }
        let inner = inner.clone();
        let sem = sem.clone();
        tasks.push(tokio::spawn(async move {
            let Ok(_permit) = sem.acquire_owned().await else { return None };
            transfer::probe(&inner, &addrs).await.ok()
        }));
    }
    let mut found = HashMap::new();
    for t in tasks {
        if let Ok(Some(seen)) = t.await {
            found.insert(seen.id.clone(), seen);
        }
    }
    found
}

/// Runs `tailscale status --json` using the first available binary, with a strict timeout and no console window on Windows.
pub(crate) fn query_status() -> Status {
    for bin in candidate_bins() {
        match run_status_cmd(&bin) {
            RunOutcome::NotFound => continue,
            RunOutcome::Output(bytes, success) => {
                // `tailscale status --json` often prints valid JSON (e.g. BackendState="Stopped") even on a non-zero exit code.
                if let Ok(status) = parse_status_json(&bytes) {
                    return status;
                }
                if !success {
                    return Status::NotRunning { state: "Stopped".into() };
                }
                return Status::NotRunning { state: "Unknown".into() };
            }
            RunOutcome::TimedOut => return Status::NotRunning { state: "TimedOut".into() },
            RunOutcome::Failed => return Status::NotRunning { state: "Unavailable".into() },
        }
    }
    Status::NotInstalled
}

enum RunOutcome {
    NotFound,
    Output(Vec<u8>, bool),
    TimedOut,
    Failed,
}

fn run_status_cmd(bin: &PathBuf) -> RunOutcome {
    let mut cmd = Command::new(bin);
    cmd.args(["status", "--json"]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return RunOutcome::NotFound,
        Err(e) => {
            log::info!("nearby: tailscale spawn ({}): {e}", bin.display());
            return RunOutcome::Failed;
        }
    };
    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return RunOutcome::Failed;
    };
    // Drain stdout on a thread of its own so a large tailnet JSON cannot fill the OS pipe buffer and deadlock `try_wait`.
    let reader = std::thread::Builder::new().name("rf-nearby-ts-read".into()).spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.read_to_end(&mut buf);
        buf
    });
    let deadline = Instant::now() + CLI_TIMEOUT;
    let exit = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let bytes = reader.ok().and_then(|h| h.join().ok()).unwrap_or_default();
    match exit {
        Some(status) => RunOutcome::Output(bytes, status.success()),
        None => RunOutcome::TimedOut,
    }
}

fn candidate_bins() -> Vec<PathBuf> {
    let mut bins = vec![PathBuf::from("tailscale")];
    #[cfg(windows)]
    {
        for var in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Ok(dir) = std::env::var(var) {
                let p = PathBuf::from(dir).join("Tailscale").join("tailscale.exe");
                if p.is_file() {
                    bins.push(p);
                }
            }
        }
        if let Ok(dir) = std::env::var("LOCALAPPDATA") {
            let p = PathBuf::from(dir).join("Tailscale").join("tailscale.exe");
            if p.is_file() {
                bins.push(p);
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        for p in ["/Applications/Tailscale.app/Contents/MacOS/Tailscale", "/opt/homebrew/bin/tailscale", "/usr/local/bin/tailscale"] {
            let p = PathBuf::from(p);
            if p.is_file() {
                bins.push(p);
            }
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        for p in ["/usr/bin/tailscale", "/usr/local/bin/tailscale"] {
            let p = PathBuf::from(p);
            if p.is_file() {
                bins.push(p);
            }
        }
    }
    bins
}

#[derive(Deserialize)]
struct RawStatus {
    #[serde(rename = "BackendState", default)]
    backend_state: String,
    #[serde(rename = "Self", default)]
    self_node: Option<RawPeer>,
    #[serde(rename = "Peer", default)]
    peer: Option<HashMap<String, RawPeer>>,
}

#[derive(Deserialize)]
struct RawPeer {
    #[serde(rename = "HostName", default)]
    host_name: String,
    #[serde(rename = "DNSName", default)]
    dns_name: String,
    #[serde(rename = "OS", default)]
    os: String,
    #[serde(rename = "TailscaleIPs", default)]
    tailscale_ips: Option<Vec<String>>,
    #[serde(rename = "Online", default)]
    online: Option<bool>,
    #[serde(rename = "Active", default)]
    active: Option<bool>,
    #[serde(rename = "Expired", default)]
    expired: Option<bool>,
}

/// Parses `tailscale status --json` into the online peers worth probing.
pub(crate) fn parse_status_json(bytes: &[u8]) -> anyhow::Result<Status> {
    let raw: RawStatus = serde_json::from_slice(bytes)?;
    if raw.backend_state != "Running" {
        let state = if raw.backend_state.is_empty() { "Stopped".to_string() } else { raw.backend_state };
        return Ok(Status::NotRunning { state });
    }
    let self_ips: Vec<IpAddr> = raw
        .self_node
        .and_then(|s| s.tailscale_ips)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|s| s.parse().ok())
        .collect();
    let self_set: HashSet<IpAddr> = self_ips.iter().copied().collect();
    let mut peers: Vec<TsPeer> = raw
        .peer
        .unwrap_or_default()
        .into_values()
        .filter(|p| p.online == Some(true) && p.expired != Some(true))
        // Mullvad VPN exit nodes live under `.mullvad.ts.net.` and never run rustyfiles.
        .filter(|p| {
            let d = p.dns_name.trim_end_matches('.').to_ascii_lowercase();
            !d.ends_with(".mullvad.ts.net")
        })
        .filter_map(|p| {
            let ips: Vec<IpAddr> = p
                .tailscale_ips
                .unwrap_or_default()
                .into_iter()
                .filter_map(|s| s.parse().ok())
                .filter(|ip| !self_set.contains(ip))
                .collect();
            if ips.is_empty() {
                return None;
            }
            Some(TsPeer { host_name: p.host_name, dns_name: p.dns_name, os: p.os, ips, active: p.active == Some(true) })
        })
        .collect();
    // Active peers first so recently-used devices are never dropped when a tailnet has more than `MAX_PEERS` online machines.
    peers.sort_by(|a, b| {
        b.active
            .cmp(&a.active)
            .then_with(|| a.host_name.to_lowercase().cmp(&b.host_name.to_lowercase()))
            .then_with(|| a.dns_name.to_lowercase().cmp(&b.dns_name.to_lowercase()))
    });
    peers.truncate(MAX_PEERS);
    Ok(Status::Running { self_ips, peers })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tailscale_ip_ranges_are_recognized() {
        for yes in ["100.64.0.1", "100.100.100.100", "100.127.255.254", "fd7a:115c:a1e0::1", "fd7a:115c:a1e0:ab12::42"] {
            assert!(is_tailscale_ip(yes.parse().unwrap()), "{yes}");
        }
        for no in ["100.63.255.255", "100.128.0.1", "192.168.1.20", "10.0.0.5", "127.0.0.1", "fe80::1", "2a02:ff0::1"] {
            assert!(!is_tailscale_ip(no.parse().unwrap()), "{no}");
        }
    }

    #[test]
    fn status_json_keeps_only_online_non_expired_non_mullvad_peers() {
        let json = br#"{
            "BackendState": "Running",
            "Self": { "HostName": "my-pc", "TailscaleIPs": ["100.64.0.1", "fd7a:115c:a1e0::1"], "Online": true },
            "Peer": {
                "k1": { "HostName": "macbook", "DNSName": "macbook.tail.ts.net.", "OS": "macOS", "TailscaleIPs": ["100.64.0.2", "fd7a:115c:a1e0::2"], "Online": true, "Active": false },
                "k2": { "HostName": "workstation", "DNSName": "workstation.tail.ts.net.", "OS": "windows", "TailscaleIPs": ["100.64.0.3"], "Online": true, "Active": true },
                "k3": { "HostName": "offline-box", "DNSName": "offline.tail.ts.net.", "OS": "linux", "TailscaleIPs": ["100.64.0.4"], "Online": false, "Active": false },
                "k4": { "HostName": "expired-box", "DNSName": "expired.tail.ts.net.", "OS": "linux", "TailscaleIPs": ["100.64.0.5"], "Online": true, "Expired": true },
                "k5": { "HostName": "us-nyc-wg-001", "DNSName": "us-nyc-wg-001.mullvad.ts.net.", "OS": "linux", "TailscaleIPs": ["100.64.0.6"], "Online": true },
                "k6": { "HostName": "self-echo", "DNSName": "self.tail.ts.net.", "OS": "windows", "TailscaleIPs": ["100.64.0.1"], "Online": true }
            }
        }"#;
        let Status::Running { self_ips, peers } = parse_status_json(json).unwrap() else { panic!("expected Running") };
        assert_eq!(self_ips.len(), 2);
        let names: Vec<&str> = peers.iter().map(|p| p.host_name.as_str()).collect();
        // active peer comes first, offline / expired / Mullvad / self-IP peers are left out
        assert_eq!(names, vec!["workstation", "macbook"]);
        assert!(peers[0].active && !peers[1].active);
    }

    #[test]
    fn status_json_handles_null_peers_and_stopped_states() {
        let solo = br#"{"BackendState": "Running", "Self": {"TailscaleIPs": ["100.64.0.1"]}, "Peer": null}"#;
        let Status::Running { peers, .. } = parse_status_json(solo).unwrap() else { panic!("expected Running") };
        assert!(peers.is_empty());

        let stopped = br#"{"BackendState": "Stopped"}"#;
        assert_eq!(parse_status_json(stopped).unwrap(), Status::NotRunning { state: "Stopped".into() });

        let login = br#"{"BackendState": "NeedsLogin"}"#;
        assert_eq!(parse_status_json(login).unwrap(), Status::NotRunning { state: "NeedsLogin".into() });
    }
}
