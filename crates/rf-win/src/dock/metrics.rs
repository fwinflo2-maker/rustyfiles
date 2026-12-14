//! Clean-room Windows system performance telemetry and clock template expansion for the Dock's right island.
//!
//! ZERO IDLE OVERHEAD: nothing runs unless the user enables clock customization / system meters. Even when enabled, only the
//! specific sensors referenced by the active templates or toggles are opened and sampled (on a background thread, never the UI thread).
//!
//! Sensors (all standard Win32 APIs, zero external crates):
//! - CPU: PDH `\Processor Information(_Total)\% Processor Utility` (Task Manager style) or `GetSystemTimes` delta.
//! - RAM: `GlobalMemoryStatusEx` (physical load %, used/available/total bytes).
//! - Disk: PDH `\PhysicalDisk(_Total)\% Idle Time` (active time = `100 - idle`), `Disk Read Bytes/sec`, `Disk Write Bytes/sec`.
//! - GPU: PDH `\GPU Engine(*)\Utilization Percentage` (max summed engine-type utilization, clamped `0..=100`).
//! - Network: `GetIfTable2` delta over active non-loopback, non-tunnel, non-filter adapters.
//! - Battery: `crate::sysstatus::power::read()`.

use std::collections::HashMap;
use std::time::Instant;

use super::clock::{ClockTime, LocaleNames, iso_week_number, weekday_mon0};

/// How CPU utilization is measured.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CpuMode {
    /// Modern Task Manager metric (`\Processor Information(_Total)\% Processor Utility`), falls back to `GetSystemTimes`.
    #[default]
    Utility,
    /// Lightweight `GetSystemTimes` idle vs busy ratio (zero PDH counters needed).
    Time,
}

/// Unit style for network transfer rates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NetUnit {
    /// Automatic bytes per second (`B/s`, `KB/s`, `MB/s`, `GB/s`).
    #[default]
    AutoBytes,
    /// Automatic bits per second (`bps`, `Kbps`, `Mbps`, `Gbps`).
    AutoBits,
    /// Always `KB/s`.
    FixedKBs,
    /// Always `MB/s`.
    FixedMBs,
    /// Always `Mbps`.
    FixedMbps,
}

/// Which hardware sensors need sampling right now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MetricNeeds {
    pub cpu: bool,
    pub ram: bool,
    pub disk: bool,
    pub gpu: bool,
    pub net: bool,
    pub battery: bool,
}

impl MetricNeeds {
    pub fn any(self) -> bool {
        self.cpu || self.ram || self.disk || self.gpu || self.net || self.battery
    }

    pub fn union(self, other: Self) -> Self {
        Self {
            cpu: self.cpu || other.cpu,
            ram: self.ram || other.ram,
            disk: self.disk || other.disk,
            gpu: self.gpu || other.gpu,
            net: self.net || other.net,
            battery: self.battery || other.battery,
        }
    }

    /// Scans custom format lines for `%...%` metric tokens and merges them with explicit toggle requirements.
    pub fn from_templates(lines: &[&str], explicit: Self) -> Self {
        let mut n = explicit;
        for line in lines {
            for tok in scan_tokens(line) {
                match tok.to_ascii_lowercase().as_str() {
                    "cpu" => n.cpu = true,
                    "ram" | "ram_used" | "ram_free" | "ram_total" => n.ram = true,
                    "disk" | "disk_read" | "disk_write" | "disk_io" => n.disk = true,
                    "gpu" => n.gpu = true,
                    "net" | "net_down" | "net_up" => n.net = true,
                    "bat" | "battery" => n.battery = true,
                    _ => {}
                }
            }
        }
        n
    }
}

/// Whether any of `lines` already contains a `%...%` resource metric token.
pub fn templates_use_metrics(lines: &[&str]) -> bool {
    MetricNeeds::from_templates(lines, MetricNeeds::default()).any()
}

/// Whether any of `lines` references seconds (`%sec%` or custom time pattern with `s`).
pub fn templates_need_seconds(lines: &[&str], time_format: &str, clock_seconds: bool) -> bool {
    if clock_seconds {
        return true;
    }
    if time_format.contains('s') {
        return true;
    }
    lines.iter().any(|l| scan_tokens(l).any(|t| t.eq_ignore_ascii_case("sec")))
}

/// Which system performance meter an entry represents.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MeterKind {
    Cpu,
    Ram,
    Disk,
    Gpu,
    Net,
}

impl MeterKind {
    pub const DEFAULT_ORDER: [Self; 5] = [Self::Cpu, Self::Ram, Self::Disk, Self::Gpu, Self::Net];
}

/// What the Disk meter displays when enabled.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DiskDisplay {
    /// Active time percentage (`12%`).
    #[default]
    Percent,
    /// Combined read + write throughput (`27.5 MB/s`).
    Speed,
    /// Both percentage and throughput (`12% 27.5 MB/s`).
    Both,
}

/// Row layout for standalone meters placed beside the clock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MeterRows {
    /// Automatic compact balancing (1 row for 1 item, 2 compact rows for 2+ items or standalone network).
    #[default]
    Auto,
    /// All meters on a single horizontal row.
    OneRow,
    /// Split evenly across two compact rows (half the horizontal footprint).
    TwoRows,
}

/// Customizable display labels for each system meter (supports text, punctuation, emoji, or empty string).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeterLabels {
    pub cpu: String,
    pub ram: String,
    pub disk: String,
    pub gpu: String,
    pub net_down: String,
    pub net_up: String,
}

impl Default for MeterLabels {
    fn default() -> Self {
        Self {
            cpu: "CPU:".into(),
            ram: "RAM:".into(),
            disk: "DISK:".into(),
            gpu: "GPU:".into(),
            net_down: "↓".into(),
            net_up: "↑".into(),
        }
    }
}

/// Joins a user-customized meter label with its formatted reading without forcing awkward spaces.
/// - Empty label -> value only (`"83%"`)
/// - Label ending in `:`, whitespace, `-`, `=`, `↓`, `↑` -> glued directly (`"CPU:83%"`, `"↓1.5 MB/s"`)
/// - Any other label (e.g. `"DISK"`, `":DISK"`, `"DSK 💽"`) -> single space (`"DSK 💽 12%"`)
pub fn join_label(label: &str, value: &str) -> String {
    if label.is_empty() {
        return value.to_string();
    }
    if label.ends_with([':', ' ', '-', '=', '↓', '↑']) {
        format!("{label}{value}")
    } else {
        format!("{label} {value}")
    }
}

/// Formatting options for telemetry values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FormatOpts {
    pub net_unit: NetUnit,
    pub decimals: u8,
    pub pad_percent: bool,
}

/// How system meter prefixes are rendered in the Dock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MeterDisplayStyle {
    /// Compact native vector icons (CPU chip, RAM stick, Disk drive, GPU card, Net arrows) + reading.
    /// Sensors whose label was customized away from the default render their custom label instead.
    #[default]
    Icons,
    /// Compact single-letter text prefixes (`C:27%`, `R:70%`, `D:0%`, `G:13%`).
    Short,
    /// Full text labels (`CPU:27%`, `RAM:70%`, `DISK:0%`, `GPU:13%`, or custom text / emoji).
    Text,
}

/// One formatted meter entry ready for either native vector-icon or plain text rendering.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeterChip {
    pub kind: MeterKind,
    /// When `true`, render the native vector icon for `kind` before `text`.
    pub use_icon: bool,
    /// Primary text (e.g. `"27%"` when `use_icon == true`, or `"CPU:27%"` in text mode).
    pub text: String,
    /// Optional upload speed string for `MeterKind::Net` when `use_icon == true` (rendered with an upload arrow icon).
    pub net_up: Option<String>,
}

/// Full configuration for formatting ordered, custom-labeled system meters.
pub struct MeterRenderCfg<'a> {
    pub order: &'a [MeterKind],
    pub show: MetricNeeds,
    pub labels: &'a MeterLabels,
    pub style: MeterDisplayStyle,
    pub item_sep: &'a str,
    pub disk_display: DiskDisplay,
    pub rows: MeterRows,
    pub opts: FormatOpts,
}

impl Default for FormatOpts {
    fn default() -> Self {
        Self { net_unit: NetUnit::AutoBytes, decimals: 1, pad_percent: true }
    }
}

/// One point-in-time snapshot of system resource telemetry.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MetricsSnapshot {
    pub cpu_pct: Option<f32>,
    pub ram_pct: Option<f32>,
    pub ram_used_bytes: u64,
    pub ram_total_bytes: u64,
    pub ram_avail_bytes: u64,
    pub disk_pct: Option<f32>,
    pub disk_read_bps: f64,
    pub disk_write_bps: f64,
    pub gpu_pct: Option<f32>,
    pub net_down_bps: f64,
    pub net_up_bps: f64,
    pub battery_pct: Option<u8>,
}

fn is_known_token(tok: &str) -> bool {
    matches!(
        tok.to_ascii_lowercase().as_str(),
        "time"
            | "date"
            | "weekday"
            | "weekday_short"
            | "month"
            | "month_short"
            | "week"
            | "day"
            | "month_num"
            | "year"
            | "hour"
            | "min"
            | "sec"
            | "cpu"
            | "ram"
            | "ram_used"
            | "ram_free"
            | "ram_total"
            | "disk"
            | "disk_read"
            | "disk_write"
            | "disk_io"
            | "gpu"
            | "net_down"
            | "net_up"
            | "net"
            | "bat"
            | "battery"
    )
}

/// Yields recognized `%token%` inner names (without the `%` delimiters) from `s`, matching `expand_template` even after a literal `%`.
fn scan_tokens(s: &str) -> impl Iterator<Item = &str> {
    let mut rest = s;
    std::iter::from_fn(move || {
        loop {
            let start = rest.find('%')?;
            let after = &rest[start + 1..];
            let end = after.find('%')?;
            let tok = &after[..end];
            if !tok.is_empty() && tok.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && is_known_token(tok) {
                rest = &after[end + 1..];
                return Some(tok);
            }
            rest = after;
        }
    })
}

/// Formats a percentage (`0..=100`), optionally right-padded to 2 digits (e.g. `" 4%"` vs `"4%"`) to steady layout width.
pub fn format_pct(pct: Option<f32>, pad: bool) -> String {
    let Some(v) = pct else {
        return if pad { "--%".into() } else { "-%".into() };
    };
    let n = v.clamp(0.0, 100.0).round() as u32;
    if pad { format!("{n:>2}%") } else { format!("{n}%") }
}

/// Formats a byte count in gigabytes (e.g. `"16.4 GB"`).
pub fn format_bytes_gb(bytes: u64) -> String {
    let gb = bytes as f64 / (1024.0 * 1024.0 * 1024.0);
    format!("{gb:.1} GB")
}

/// Formats a bytes/sec rate according to `unit` and `decimals` (`0..=2`).
pub fn format_rate(bps: f64, unit: NetUnit, decimals: u8) -> String {
    let bps = if bps.is_finite() && bps > 0.0 { bps } else { 0.0 };
    let d = usize::from(decimals.min(2));
    match unit {
        NetUnit::FixedKBs => format!("{:.*} KB/s", d, bps / 1024.0),
        NetUnit::FixedMBs => format!("{:.*} MB/s", d, bps / (1024.0 * 1024.0)),
        NetUnit::FixedMbps => format!("{:.*} Mbps", d, (bps * 8.0) / 1_000_000.0),
        NetUnit::AutoBytes => {
            if bps >= 1024.0 * 1024.0 * 1024.0 {
                format!("{:.*} GB/s", d, bps / (1024.0 * 1024.0 * 1024.0))
            } else if bps >= 1024.0 * 1024.0 {
                format!("{:.*} MB/s", d, bps / (1024.0 * 1024.0))
            } else if bps >= 1024.0 {
                format!("{:.*} KB/s", d, bps / 1024.0)
            } else {
                format!("{:.0} B/s", bps)
            }
        }
        NetUnit::AutoBits => {
            let bits = bps * 8.0;
            if bits >= 1_000_000_000.0 {
                format!("{:.*} Gbps", d, bits / 1_000_000_000.0)
            } else if bits >= 1_000_000.0 {
                format!("{:.*} Mbps", d, bits / 1_000_000.0)
            } else if bits >= 1_000.0 {
                format!("{:.*} Kbps", d, bits / 1_000.0)
            } else {
                format!("{:.0} bps", bits)
            }
        }
    }
}

/// Formats disk throughput in bytes/sec (`KB/s` / `MB/s` / `GB/s`).
pub fn format_disk_rate(bps: f64, decimals: u8) -> String {
    format_rate(bps, NetUnit::AutoBytes, decimals)
}

/// Expands one template line using time/date values, locale names, and the latest telemetry snapshot.
/// Unknown `%foo%` placeholders are preserved verbatim so literal text is never silently lost.
pub fn expand_template(
    template: &str,
    t: &ClockTime,
    time_str: &str,
    date_str: &str,
    names: &LocaleNames,
    snap: &MetricsSnapshot,
    opts: FormatOpts,
) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let mut rest = template;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('%') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let tok = &after[..end];
        if !tok.is_empty() && tok.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            let replaced = match tok.to_ascii_lowercase().as_str() {
                "time" => Some(time_str.to_string()),
                "date" => Some(date_str.to_string()),
                "weekday" => Some(names.days_full[weekday_mon0(t.year, t.month, t.day)].clone()),
                "weekday_short" => Some(names.days_short[weekday_mon0(t.year, t.month, t.day)].clone()),
                "month" => Some(names.months_full[(t.month as usize).clamp(1, 12) - 1].clone()),
                "month_short" => Some(names.months_short[(t.month as usize).clamp(1, 12) - 1].clone()),
                "week" => Some(format!("{:02}", iso_week_number(t.year, t.month, t.day))),
                "day" => Some(format!("{:02}", t.day)),
                "month_num" => Some(format!("{:02}", t.month)),
                "year" => Some(format!("{:04}", t.year)),
                "hour" => Some(format!("{:02}", t.hour)),
                "min" => Some(format!("{:02}", t.minute)),
                "sec" => Some(format!("{:02}", t.second)),
                "cpu" => Some(format_pct(snap.cpu_pct, opts.pad_percent)),
                "ram" => Some(format_pct(snap.ram_pct, opts.pad_percent)),
                "ram_used" => Some(format_bytes_gb(snap.ram_used_bytes)),
                "ram_free" => Some(format_bytes_gb(snap.ram_avail_bytes)),
                "ram_total" => Some(format_bytes_gb(snap.ram_total_bytes)),
                "disk" => Some(format_pct(snap.disk_pct, opts.pad_percent)),
                "disk_read" => Some(format_disk_rate(snap.disk_read_bps, opts.decimals)),
                "disk_write" => Some(format_disk_rate(snap.disk_write_bps, opts.decimals)),
                "disk_io" => Some(format_disk_rate(snap.disk_read_bps + snap.disk_write_bps, opts.decimals)),
                "gpu" => Some(format_pct(snap.gpu_pct, opts.pad_percent)),
                "net_down" => Some(format_rate(snap.net_down_bps, opts.net_unit, opts.decimals)),
                "net_up" => Some(format_rate(snap.net_up_bps, opts.net_unit, opts.decimals)),
                "net" => Some(format!(
                    "↓{} ↑{}",
                    format_rate(snap.net_down_bps, opts.net_unit, opts.decimals),
                    format_rate(snap.net_up_bps, opts.net_unit, opts.decimals),
                )),
                "bat" | "battery" => Some(snap.battery_pct.map_or_else(String::new, |p| format!("{p}%"))),
                _ => None,
            };
            if let Some(val) = replaced {
                out.push_str(&val);
                rest = &after[end + 1..];
                continue;
            }
        }
        // Keep unrecognized `%...` literal and keep scanning after the opening `%`.
        out.push('%');
        rest = after;
    }
    out.push_str(rest);
    out
}

/// Returns enabled meters in the user's preferred order, appending any enabled sensor not listed in `order`.
pub fn ordered_enabled_meters(order: &[MeterKind], show: MetricNeeds) -> Vec<MeterKind> {
    let is_on = |k: MeterKind| match k {
        MeterKind::Cpu => show.cpu,
        MeterKind::Ram => show.ram,
        MeterKind::Disk => show.disk,
        MeterKind::Gpu => show.gpu,
        MeterKind::Net => show.net,
    };
    let mut out = Vec::with_capacity(5);
    for &k in order {
        if is_on(k) && !out.contains(&k) {
            out.push(k);
        }
    }
    for k in MeterKind::DEFAULT_ORDER {
        if is_on(k) && !out.contains(&k) {
            out.push(k);
        }
    }
    out
}

fn disk_value(snap: &MetricsSnapshot, disk_display: DiskDisplay, opts: FormatOpts) -> String {
    match disk_display {
        DiskDisplay::Percent => format_pct(snap.disk_pct, opts.pad_percent),
        DiskDisplay::Speed => format_disk_rate(snap.disk_read_bps + snap.disk_write_bps, opts.decimals),
        DiskDisplay::Both => format!(
            "{} {}",
            format_pct(snap.disk_pct, opts.pad_percent),
            format_disk_rate(snap.disk_read_bps + snap.disk_write_bps, opts.decimals),
        ),
    }
}

/// Formats one meter into a [`MeterChip`] honoring [`MeterDisplayStyle`] (`Icons`, `Short`, or `Text`) and custom labels.
pub fn format_meter_chip(
    kind: MeterKind,
    snap: &MetricsSnapshot,
    labels: &MeterLabels,
    style: MeterDisplayStyle,
    disk_display: DiskDisplay,
    opts: FormatOpts,
) -> MeterChip {
    let def = MeterLabels::default();
    fn pick_label<'a>(style: MeterDisplayStyle, cur: &'a str, default_lbl: &str, short_lbl: &'a str) -> (bool, Option<&'a str>) {
        let is_default = cur == default_lbl;
        match style {
            MeterDisplayStyle::Icons if is_default => (true, None),
            MeterDisplayStyle::Short if is_default => (false, Some(short_lbl)),
            _ => (false, Some(cur)),
        }
    }
    match kind {
        MeterKind::Cpu => {
            let val = format_pct(snap.cpu_pct, opts.pad_percent);
            let (use_icon, lbl) = pick_label(style, &labels.cpu, &def.cpu, "C:");
            let text = lbl.map_or(val.clone(), |l| join_label(l, &val));
            MeterChip { kind, use_icon, text, net_up: None }
        }
        MeterKind::Ram => {
            let val = format_pct(snap.ram_pct, opts.pad_percent);
            let (use_icon, lbl) = pick_label(style, &labels.ram, &def.ram, "R:");
            let text = lbl.map_or(val.clone(), |l| join_label(l, &val));
            MeterChip { kind, use_icon, text, net_up: None }
        }
        MeterKind::Disk => {
            let val = disk_value(snap, disk_display, opts);
            let (use_icon, lbl) = pick_label(style, &labels.disk, &def.disk, "D:");
            let text = lbl.map_or(val.clone(), |l| join_label(l, &val));
            MeterChip { kind, use_icon, text, net_up: None }
        }
        MeterKind::Gpu => {
            let val = format_pct(snap.gpu_pct, opts.pad_percent);
            let (use_icon, lbl) = pick_label(style, &labels.gpu, &def.gpu, "G:");
            let text = lbl.map_or(val.clone(), |l| join_label(l, &val));
            MeterChip { kind, use_icon, text, net_up: None }
        }
        MeterKind::Net => {
            let dn = format_rate(snap.net_down_bps, opts.net_unit, opts.decimals);
            let up = format_rate(snap.net_up_bps, opts.net_unit, opts.decimals);
            if style == MeterDisplayStyle::Icons && labels.net_down == def.net_down && labels.net_up == def.net_up {
                MeterChip { kind, use_icon: true, text: dn, net_up: Some(up) }
            } else {
                MeterChip {
                    kind,
                    use_icon: false,
                    text: format!("{} {}", join_label(&labels.net_down, &dn), join_label(&labels.net_up, &up)),
                    net_up: None,
                }
            }
        }
    }
}

/// Builds a single inline row of [`MeterChip`]s (for under-the-clock display) in the user's custom order, style, and labels.
pub fn build_inline_meter_chips(cfg: &MeterRenderCfg<'_>, snap: &MetricsSnapshot) -> Vec<MeterChip> {
    ordered_enabled_meters(cfg.order, cfg.show)
        .into_iter()
        .map(|k| format_meter_chip(k, snap, cfg.labels, cfg.style, cfg.disk_display, cfg.opts))
        .collect()
}

/// Builds 1 or 2 rows of [`MeterChip`]s for standalone meters beside the clock.
pub fn build_meter_chip_rows(cfg: &MeterRenderCfg<'_>, snap: &MetricsSnapshot) -> Vec<Vec<MeterChip>> {
    let kinds = ordered_enabled_meters(cfg.order, cfg.show);
    if kinds.is_empty() {
        return Vec::new();
    }
    let split_net = || -> Vec<Vec<MeterChip>> {
        let def = MeterLabels::default();
        let dn = format_rate(snap.net_down_bps, cfg.opts.net_unit, cfg.opts.decimals);
        let up = format_rate(snap.net_up_bps, cfg.opts.net_unit, cfg.opts.decimals);
        if cfg.style == MeterDisplayStyle::Icons && cfg.labels.net_down == def.net_down && cfg.labels.net_up == def.net_up {
            vec![
                vec![MeterChip { kind: MeterKind::Net, use_icon: true, text: dn, net_up: None }],
                vec![MeterChip { kind: MeterKind::Net, use_icon: true, text: String::new(), net_up: Some(up) }],
            ]
        } else {
            vec![
                vec![MeterChip { kind: MeterKind::Net, use_icon: false, text: join_label(&cfg.labels.net_down, &dn), net_up: None }],
                vec![MeterChip { kind: MeterKind::Net, use_icon: false, text: join_label(&cfg.labels.net_up, &up), net_up: None }],
            ]
        }
    };
    let chips: Vec<MeterChip> = kinds
        .iter()
        .copied()
        .map(|k| format_meter_chip(k, snap, cfg.labels, cfg.style, cfg.disk_display, cfg.opts))
        .collect();

    match cfg.rows {
        MeterRows::OneRow => vec![chips],
        MeterRows::TwoRows => {
            if kinds.len() == 1 {
                if kinds[0] == MeterKind::Net { split_net() } else { vec![chips] }
            } else {
                let mid = chips.len().div_ceil(2);
                vec![chips[..mid].to_vec(), chips[mid..].to_vec()]
            }
        }
        MeterRows::Auto => {
            if kinds.len() == 1 {
                if kinds[0] == MeterKind::Net { split_net() } else { vec![chips] }
            } else if kinds.len() == 2 {
                vec![vec![chips[0].clone()], vec![chips[1].clone()]]
            } else if kinds.contains(&MeterKind::Net) {
                let mut top = Vec::new();
                let mut net = Vec::new();
                for (k, chip) in kinds.iter().copied().zip(chips) {
                    if k == MeterKind::Net { net.push(chip); } else { top.push(chip); }
                }
                vec![top, net]
            } else {
                let mid = chips.len().div_ceil(2);
                vec![chips[..mid].to_vec(), chips[mid..].to_vec()]
            }
        }
    }
}

/// Synthetic typical-high readings used to compute a jitter-free minimum width floor that matches the user's exact style,
/// custom labels, order, separator, disk display mode, network unit, and row arrangement.
pub fn stable_floor_snapshot(unit: NetUnit) -> MetricsSnapshot {
    let net_bps = match unit {
        NetUnit::FixedKBs => 999.9 * 1024.0,
        _ => 99.9 * 1024.0 * 1024.0,
    };
    MetricsSnapshot {
        cpu_pct: Some(99.0),
        ram_pct: Some(99.0),
        ram_used_bytes: 32 * 1024 * 1024 * 1024,
        ram_total_bytes: 64 * 1024 * 1024 * 1024,
        ram_avail_bytes: 32 * 1024 * 1024 * 1024,
        disk_pct: Some(99.0),
        disk_read_bps: 99.9 * 1024.0 * 1024.0,
        disk_write_bps: 0.0,
        gpu_pct: Some(99.0),
        net_down_bps: net_bps,
        net_up_bps: net_bps,
        battery_pct: Some(100),
    }
}

/// Computes worst-case typical chip rows for standalone meters so the island width never jitters on digit changes.
pub fn stable_meter_floor_chips(cfg: &MeterRenderCfg<'_>) -> Vec<Vec<MeterChip>> {
    build_meter_chip_rows(cfg, &stable_floor_snapshot(cfg.opts.net_unit))
}

/// Computes worst-case typical inline chips for width stability when meters sit underneath the clock.
pub fn stable_inline_meter_floor_chips(cfg: &MeterRenderCfg<'_>) -> Vec<MeterChip> {
    build_inline_meter_chips(cfg, &stable_floor_snapshot(cfg.opts.net_unit))
}

/// Detailed multi-line hover tooltip for the standalone meters block.
pub fn tooltip_summary(show: MetricNeeds, snap: &MetricsSnapshot, opts: FormatOpts) -> String {
    let mut parts: Vec<String> = Vec::new();
    if show.cpu {
        parts.push(format!("CPU: {}", format_pct(snap.cpu_pct, false)));
    }
    if show.ram {
        if snap.ram_total_bytes > 0 {
            parts.push(format!(
                "RAM: {} ({} / {})",
                format_pct(snap.ram_pct, false),
                format_bytes_gb(snap.ram_used_bytes),
                format_bytes_gb(snap.ram_total_bytes),
            ));
        } else {
            parts.push(format!("RAM: {}", format_pct(snap.ram_pct, false)));
        }
    }
    if show.disk {
        parts.push(format!(
            "Disk: {} (R {} · W {})",
            format_pct(snap.disk_pct, false),
            format_disk_rate(snap.disk_read_bps, opts.decimals),
            format_disk_rate(snap.disk_write_bps, opts.decimals),
        ));
    }
    if show.gpu {
        parts.push(format!("GPU: {}", format_pct(snap.gpu_pct, false)));
    }
    if show.net {
        parts.push(format!(
            "Net: ↓ {} · ↑ {}",
            format_rate(snap.net_down_bps, opts.net_unit, opts.decimals),
            format_rate(snap.net_up_bps, opts.net_unit, opts.decimals),
        ));
    }
    parts.join("  |  ")
}

/// Pure Task-Manager-style GPU utilization aggregator: sums per `(luid, engtype)` key and returns the highest engine group's
/// percentage clamped to `0..=100`.
pub fn aggregate_gpu_engines<'a>(samples: impl IntoIterator<Item = (&'a str, f64)>) -> Option<f32> {
    let mut by_engine: HashMap<String, f64> = HashMap::new();
    let mut saw_any = false;
    for (name, val) in samples {
        if !val.is_finite() || val < 0.0 {
            continue;
        }
        saw_any = true;
        // Instance names look like "pid_1234_luid_0x00000000_0x00012345_phys_0_eng_0_engtype_3D".
        // Strip the leading "pid_..._" so all processes sharing the same adapter+engine are summed together.
        let key = match name.find("luid_") {
            Some(at) => &name[at..],
            None => name,
        };
        *by_engine.entry(key.to_string()).or_insert(0.0) += val;
    }
    if !saw_any {
        return None;
    }
    let max_val = by_engine.values().copied().fold(0.0_f64, f64::max);
    Some(max_val.clamp(0.0, 100.0) as f32)
}

// ---------------------------------------------------------------- Win32 live sampler

#[derive(Clone, Copy)]
struct CpuTimes {
    idle: u64,
    kernel: u64,
    user: u64,
}

#[derive(Clone, Copy)]
struct NetTotals {
    rx: u64,
    tx: u64,
    at: Instant,
}

/// Stateful Win32 telemetry sampler. Keeps a single PDH query only for the counters currently needed, and closes it immediately
/// when dropped or when needs change. Intended to live on a background worker task, never on the UI thread.
pub struct MetricsSampler {
    active_needs: MetricNeeds,
    active_cpu_mode: CpuMode,
    pdh_attempted: bool,
    pdh_query: isize,
    cpu_counter: isize,
    disk_idle_counter: isize,
    disk_read_counter: isize,
    disk_write_counter: isize,
    gpu_counter: isize,
    gpu_buf: Vec<u64>,
    prev_cpu: Option<CpuTimes>,
    prev_net: Option<NetTotals>,
}

impl Default for MetricsSampler {
    fn default() -> Self {
        Self::new()
    }
}

impl MetricsSampler {
    pub fn new() -> Self {
        Self {
            active_needs: MetricNeeds::default(),
            active_cpu_mode: CpuMode::Utility,
            pdh_attempted: false,
            pdh_query: 0,
            cpu_counter: 0,
            disk_idle_counter: 0,
            disk_read_counter: 0,
            disk_write_counter: 0,
            gpu_counter: 0,
            gpu_buf: Vec::new(),
            prev_cpu: None,
            prev_net: None,
        }
    }

    /// Closes any open PDH query handles and resets delta baselines.
    pub fn close(&mut self) {
        if self.pdh_query != 0 {
            use windows::Win32::System::Performance::{PDH_HQUERY, PdhCloseQuery};
            unsafe {
                let _ = PdhCloseQuery(PDH_HQUERY(self.pdh_query as *mut _));
            }
            self.pdh_query = 0;
        }
        self.cpu_counter = 0;
        self.disk_idle_counter = 0;
        self.disk_read_counter = 0;
        self.disk_write_counter = 0;
        self.gpu_counter = 0;
        self.pdh_attempted = false;
        self.active_needs = MetricNeeds::default();
        self.prev_cpu = None;
        self.prev_net = None;
    }

    fn ensure_pdh(&mut self, needs: MetricNeeds, cpu_mode: CpuMode) {
        let want_pdh_cpu = needs.cpu && cpu_mode == CpuMode::Utility;
        let want_pdh = want_pdh_cpu || needs.disk || needs.gpu;
        let same_shape = self.active_needs.cpu == needs.cpu
            && self.active_needs.disk == needs.disk
            && self.active_needs.gpu == needs.gpu
            && self.active_cpu_mode == cpu_mode;
        if same_shape && (!want_pdh || self.pdh_query != 0 || self.pdh_attempted) {
            return;
        }

        // Rebuild PDH query with the exact minimal counter set requested.
        if self.pdh_query != 0 {
            use windows::Win32::System::Performance::{PDH_HQUERY, PdhCloseQuery};
            unsafe {
                let _ = PdhCloseQuery(PDH_HQUERY(self.pdh_query as *mut _));
            }
            self.pdh_query = 0;
        }
        self.cpu_counter = 0;
        self.disk_idle_counter = 0;
        self.disk_read_counter = 0;
        self.disk_write_counter = 0;
        self.gpu_counter = 0;
        self.active_needs = needs;
        self.active_cpu_mode = cpu_mode;
        self.pdh_attempted = want_pdh;

        if !want_pdh {
            return;
        }

        use windows::Win32::System::Performance::{PDH_HCOUNTER, PDH_HQUERY, PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhOpenQueryW};
        use windows::core::{PCWSTR, w};

        unsafe {
            let mut q = PDH_HQUERY::default();
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut q) != 0 {
                return;
            }
            let mut added = false;
            if want_pdh_cpu {
                let mut c = PDH_HCOUNTER::default();
                if PdhAddEnglishCounterW(q, w!(r"\Processor Information(_Total)\% Processor Utility"), 0, &mut c) == 0 {
                    self.cpu_counter = c.0 as isize;
                    added = true;
                }
            }
            if needs.disk {
                let mut idle = PDH_HCOUNTER::default();
                if PdhAddEnglishCounterW(q, w!(r"\PhysicalDisk(_Total)\% Idle Time"), 0, &mut idle) == 0 {
                    self.disk_idle_counter = idle.0 as isize;
                    added = true;
                }
                let mut rd = PDH_HCOUNTER::default();
                if PdhAddEnglishCounterW(q, w!(r"\PhysicalDisk(_Total)\Disk Read Bytes/sec"), 0, &mut rd) == 0 {
                    self.disk_read_counter = rd.0 as isize;
                    added = true;
                }
                let mut wr = PDH_HCOUNTER::default();
                if PdhAddEnglishCounterW(q, w!(r"\PhysicalDisk(_Total)\Disk Write Bytes/sec"), 0, &mut wr) == 0 {
                    self.disk_write_counter = wr.0 as isize;
                    added = true;
                }
            }
            if needs.gpu {
                let mut c = PDH_HCOUNTER::default();
                if PdhAddEnglishCounterW(q, w!(r"\GPU Engine(*)\Utilization Percentage"), 0, &mut c) == 0 {
                    self.gpu_counter = c.0 as isize;
                    added = true;
                }
            }
            if !added {
                let _ = PdhCloseQuery(q);
                return;
            }
            // First baseline collect (rate/utility counters need two samples to report values).
            if PdhCollectQueryData(q) == 0 {
                self.pdh_query = q.0 as isize;
            } else {
                let _ = PdhCloseQuery(q);
            }
        }
    }

    /// Samples only the sensors enabled in `needs`. Safe to call repeatedly on a background worker.
    pub fn sample(&mut self, needs: MetricNeeds, cpu_mode: CpuMode) -> MetricsSnapshot {
        if !needs.any() {
            if self.pdh_query != 0 || self.prev_cpu.is_some() || self.prev_net.is_some() {
                self.close();
            }
            return MetricsSnapshot::default();
        }

        self.ensure_pdh(needs, cpu_mode);
        let mut snap = MetricsSnapshot::default();

        // Collect PDH query if open.
        let pdh_ok = if self.pdh_query != 0 {
            use windows::Win32::System::Performance::{PDH_HQUERY, PdhCollectQueryData};
            unsafe { PdhCollectQueryData(PDH_HQUERY(self.pdh_query as *mut _)) == 0 }
        } else {
            false
        };

        // 1. CPU
        if needs.cpu {
            let sys_pct = read_system_times().and_then(|now| {
                let prev = self.prev_cpu.replace(now)?;
                cpu_delta_pct(prev, now)
            });
            let pdh_pct = if pdh_ok && self.cpu_counter != 0 {
                read_pdh_double(self.cpu_counter).map(|v| v.clamp(0.0, 100.0) as f32)
            } else {
                None
            };
            snap.cpu_pct = if cpu_mode == CpuMode::Utility { pdh_pct.or(sys_pct) } else { sys_pct };
        } else {
            self.prev_cpu = None;
        }

        // 2. RAM
        if needs.ram {
            if let Some((pct, used, avail, total)) = read_memory() {
                snap.ram_pct = Some(pct);
                snap.ram_used_bytes = used;
                snap.ram_avail_bytes = avail;
                snap.ram_total_bytes = total;
            }
        }

        // 3. Disk (active time % = 100 - % Idle Time, plus read/write bytes/sec)
        if needs.disk && pdh_ok {
            if self.disk_idle_counter != 0 {
                if let Some(idle) = read_pdh_double(self.disk_idle_counter) {
                    snap.disk_pct = Some((100.0 - idle).clamp(0.0, 100.0) as f32);
                }
            }
            if self.disk_read_counter != 0 {
                snap.disk_read_bps = read_pdh_double(self.disk_read_counter).unwrap_or(0.0).max(0.0);
            }
            if self.disk_write_counter != 0 {
                snap.disk_write_bps = read_pdh_double(self.disk_write_counter).unwrap_or(0.0).max(0.0);
            }
        }

        // 4. GPU
        if needs.gpu && pdh_ok && self.gpu_counter != 0 {
            snap.gpu_pct = read_pdh_gpu(self.gpu_counter, &mut self.gpu_buf);
        }

        // 5. Network
        if needs.net {
            if let Some((rx, tx)) = read_net_octets() {
                let now = Instant::now();
                if let Some(prev) = self.prev_net {
                    let dt = now.duration_since(prev.at).as_secs_f64();
                    if dt > 0.05 {
                        snap.net_down_bps = rx.saturating_sub(prev.rx) as f64 / dt;
                        snap.net_up_bps = tx.saturating_sub(prev.tx) as f64 / dt;
                    }
                }
                self.prev_net = Some(NetTotals { rx, tx, at: now });
            }
        } else {
            self.prev_net = None;
        }

        // 6. Battery
        if needs.battery {
            let p = crate::sysstatus::power::read();
            if p.present {
                snap.battery_pct = p.percent;
            }
        }

        snap
    }
}

impl Drop for MetricsSampler {
    fn drop(&mut self) {
        self.close();
    }
}

fn read_pdh_double(counter: isize) -> Option<f64> {
    use windows::Win32::System::Performance::{PDH_FMT_COUNTERVALUE, PDH_FMT_DOUBLE, PDH_HCOUNTER, PdhGetFormattedCounterValue};
    let mut val = PDH_FMT_COUNTERVALUE::default();
    let status = unsafe { PdhGetFormattedCounterValue(PDH_HCOUNTER(counter as *mut _), PDH_FMT_DOUBLE, None, &mut val) };
    if status == 0 && val.CStatus <= 1 {
        let d = unsafe { val.Anonymous.doubleValue };
        d.is_finite().then_some(d)
    } else {
        None
    }
}

fn read_pdh_gpu(counter: isize, buf: &mut Vec<u64>) -> Option<f32> {
    use std::mem::{align_of, size_of};
    use windows::Win32::System::Performance::{
        PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_MORE_DATA, PdhGetFormattedCounterArrayW,
    };
    const { assert!(align_of::<u64>() >= align_of::<PDH_FMT_COUNTERVALUE_ITEM_W>()) };
    let h = PDH_HCOUNTER(counter as *mut _);
    let (mut size, mut count) = (0u32, 0u32);
    let st = unsafe { PdhGetFormattedCounterArrayW(h, PDH_FMT_DOUBLE, &mut size, &mut count, None) };
    if st != PDH_MORE_DATA || size == 0 {
        return None;
    }
    let words = (size as usize).div_ceil(size_of::<u64>());
    buf.resize(words, 0);
    let buf_bytes = buf.len() * size_of::<u64>();
    let mut cap = u32::try_from(buf_bytes).ok()?;
    let ptr = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
    let st = unsafe { PdhGetFormattedCounterArrayW(h, PDH_FMT_DOUBLE, &mut cap, &mut count, Some(ptr)) };
    if st != 0 || count == 0 {
        return None;
    }
    let needed_bytes = (count as usize).checked_mul(size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>())?;
    if needed_bytes > buf_bytes {
        return None;
    }
    let slice = unsafe { std::slice::from_raw_parts(ptr, count as usize) };
    let mut owned: Vec<(String, f64)> = Vec::with_capacity(slice.len());
    for item in slice {
        if item.FmtValue.CStatus > 1 || item.szName.0.is_null() {
            continue;
        }
        let val = unsafe { item.FmtValue.Anonymous.doubleValue };
        if !val.is_finite() || val < 0.0 {
            continue;
        }
        let name = unsafe { item.szName.to_string().unwrap_or_default() };
        owned.push((name, val));
    }
    aggregate_gpu_engines(owned.iter().map(|(n, v)| (n.as_str(), *v)))
}

fn filetime_u64(ft: windows::Win32::Foundation::FILETIME) -> u64 {
    (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime)
}

fn read_system_times() -> Option<CpuTimes> {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::GetSystemTimes;
    let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).ok()? };
    Some(CpuTimes { idle: filetime_u64(idle), kernel: filetime_u64(kernel), user: filetime_u64(user) })
}

fn cpu_delta_pct(prev: CpuTimes, now: CpuTimes) -> Option<f32> {
    let d_idle = now.idle.saturating_sub(prev.idle);
    let d_kernel = now.kernel.saturating_sub(prev.kernel);
    let d_user = now.user.saturating_sub(prev.user);
    // On Windows, `kernel` includes `idle`.
    let total = d_kernel.saturating_add(d_user);
    if total == 0 {
        return None;
    }
    let busy = total.saturating_sub(d_idle);
    Some(((busy as f64 / total as f64) * 100.0).clamp(0.0, 100.0) as f32)
}

fn read_memory() -> Option<(f32, u64, u64, u64)> {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe { GlobalMemoryStatusEx(&mut m).ok()? };
    let total = m.ullTotalPhys;
    let avail = m.ullAvailPhys.min(total);
    let used = total.saturating_sub(avail);
    let pct = if total > 0 { ((used as f64 / total as f64) * 100.0).clamp(0.0, 100.0) as f32 } else { m.dwMemoryLoad as f32 };
    Some((pct, used, avail, total))
}

fn read_net_octets() -> Option<(u64, u64)> {
    use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
    use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    const IF_TYPE_SOFTWARE_LOOPBACK: u32 = 24;
    const IF_TYPE_TUNNEL: u32 = 131;

    let mut table_ptr: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    let err = unsafe { GetIfTable2(&mut table_ptr) };
    if err.is_err() || table_ptr.is_null() {
        return None;
    }
    let (mut rx, mut tx) = (0u64, 0u64);
    unsafe {
        let count = (*table_ptr).NumEntries as usize;
        let rows = std::slice::from_raw_parts((*table_ptr).Table.as_ptr(), count);
        for row in rows {
            if row.OperStatus != IfOperStatusUp {
                continue;
            }
            if row.Type == IF_TYPE_SOFTWARE_LOOPBACK || row.Type == IF_TYPE_TUNNEL {
                continue;
            }
            // Bit 0 = HardwareInterface, Bit 1 = FilterInterface, Bit 2 = ConnectorPresent.
            // Skip NDIS lightweight filter layers so traffic is not double-counted.
            let flags = row.InterfaceAndOperStatusFlags._bitfield;
            let is_filter = (flags & 0x02) != 0;
            let is_real_adapter = (flags & 0x05) != 0;
            if is_filter || !is_real_adapter {
                continue;
            }
            rx = rx.saturating_add(row.InOctets);
            tx = tx.saturating_add(row.OutOctets);
        }
        FreeMibTable(table_ptr as *const _);
    }
    Some((rx, tx))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_time() -> ClockTime {
        ClockTime { year: 2026, month: 12, day: 10, hour: 9, minute: 5, second: 42, millisecond: 0 }
    }

    fn sample_snap() -> MetricsSnapshot {
        MetricsSnapshot {
            cpu_pct: Some(7.4),
            ram_pct: Some(54.2),
            ram_used_bytes: 17 * 1024 * 1024 * 1024,
            ram_total_bytes: 32 * 1024 * 1024 * 1024,
            ram_avail_bytes: 15 * 1024 * 1024 * 1024,
            disk_pct: Some(12.0),
            disk_read_bps: 24.5 * 1024.0 * 1024.0,
            disk_write_bps: 3.0 * 1024.0 * 1024.0,
            gpu_pct: Some(33.8),
            net_down_bps: 2.5 * 1024.0 * 1024.0,
            net_up_bps: 512.0 * 1024.0,
            battery_pct: Some(88),
        }
    }

    #[test]
    fn template_scanner_requests_only_referenced_sensors() {
        let none = MetricNeeds::from_templates(&["%time%", "%weekday_short%, %date%"], MetricNeeds::default());
        assert!(!none.any());
        assert!(!templates_use_metrics(&["%time%", "%date%"]));

        let some = MetricNeeds::from_templates(&["CPU %cpu% · DSK %disk_read%"], MetricNeeds::default());
        assert!(some.cpu && some.disk && !some.ram && !some.gpu && !some.net && !some.battery);
        assert!(templates_use_metrics(&["CPU %cpu%"]));
    }

    #[test]
    fn rate_and_percentage_formatters_respect_units_decimals_and_padding() {
        assert_eq!(format_pct(Some(4.2), true), " 4%");
        assert_eq!(format_pct(Some(4.2), false), "4%");
        assert_eq!(format_pct(Some(100.0), true), "100%");
        assert_eq!(format_pct(None, true), "--%");

        assert_eq!(format_rate(1_536.0 * 1024.0, NetUnit::AutoBytes, 1), "1.5 MB/s");
        assert_eq!(format_rate(512.0 * 1024.0, NetUnit::AutoBytes, 0), "512 KB/s");
        assert_eq!(format_rate(1_250_000.0, NetUnit::AutoBits, 1), "10.0 Mbps");
        assert_eq!(format_rate(1_250_000.0, NetUnit::FixedMbps, 2), "10.00 Mbps");
        assert_eq!(format_rate(2048.0, NetUnit::FixedKBs, 1), "2.0 KB/s");
        assert_eq!(format_rate(1024.0 * 1024.0, NetUnit::FixedMBs, 1), "1.0 MB/s");
    }

    #[test]
    fn template_expansion_fills_time_date_locale_and_all_metrics() {
        let t = sample_time();
        let names = LocaleNames::default();
        let snap = sample_snap();
        let opts = FormatOpts { net_unit: NetUnit::AutoBytes, decimals: 1, pad_percent: false };

        let line1 = expand_template("%time% · %weekday_short% %day% %month_short% (W%week%)", &t, "09:05", "10.12.2026", &names, &snap, opts);
        assert_eq!(line1, "09:05 · Thu 10 Dec (W50)");

        let line2 = expand_template("CPU %cpu% · RAM %ram% (%ram_used%/%ram_total%) · DSK %disk% (%disk_read%)", &t, "09:05", "10.12.2026", &names, &snap, opts);
        assert_eq!(line2, "CPU 7% · RAM 54% (17.0 GB/32.0 GB) · DSK 12% (24.5 MB/s)");

        let line3 = expand_template("GPU %gpu% · ↓%net_down% ↑%net_up% · %bat% · %unknown%", &t, "09:05", "10.12.2026", &names, &snap, opts);
        assert_eq!(line3, "GPU 34% · ↓2.5 MB/s ↑512.0 KB/s · 88% · %unknown%");
    }

    #[test]
    fn custom_labels_icons_order_and_row_modes_format_cleanly() {
        let snap = sample_snap();
        let opts = FormatOpts { net_unit: NetUnit::AutoBytes, decimals: 1, pad_percent: false };
        let labels = MeterLabels {
            cpu: "CPU:".into(),
            ram: "RAM:".into(),
            disk: "DSK 💽".into(),
            gpu: ":GPU".into(),
            net_down: "↓".into(),
            net_up: "↑".into(),
        };

        // In Icons mode, default labels render as vector icons while explicitly customized labels keep their custom text!
        let icon_cfg = MeterRenderCfg {
            order: &[MeterKind::Cpu, MeterKind::Ram, MeterKind::Gpu, MeterKind::Disk],
            show: MetricNeeds { cpu: true, ram: true, disk: true, gpu: true, ..Default::default() },
            labels: &labels,
            style: MeterDisplayStyle::Icons,
            item_sep: " | ",
            disk_display: DiskDisplay::Percent,
            rows: MeterRows::Auto,
            opts,
        };
        let chips = build_inline_meter_chips(&icon_cfg, &snap);
        assert_eq!(chips.len(), 4);
        assert!(chips[0].use_icon && chips[0].text == "7%");
        assert!(chips[1].use_icon && chips[1].text == "54%");
        assert!(!chips[2].use_icon && chips[2].text == ":GPU 34%");
        assert!(!chips[3].use_icon && chips[3].text == "DSK 💽 12%");

        // In Text mode, all labels render verbatim; TwoRows splits 4 items into 2 + 2
        let text_cfg = MeterRenderCfg { style: MeterDisplayStyle::Text, rows: MeterRows::TwoRows, ..icon_cfg };
        let rows = build_meter_chip_rows(&text_cfg, &snap);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0][0].text, "CPU:7%");
        assert_eq!(rows[0][1].text, "RAM:54%");
        assert_eq!(rows[1][0].text, ":GPU 34%");
        assert_eq!(rows[1][1].text, "DSK 💽 12%");

        // Short style uses compact 1-letter labels for defaults
        let def_labels = MeterLabels::default();
        let short_cfg = MeterRenderCfg {
            labels: &def_labels,
            style: MeterDisplayStyle::Short,
            rows: MeterRows::OneRow,
            ..icon_cfg
        };
        let short_chips = build_inline_meter_chips(&short_cfg, &snap);
        assert_eq!(short_chips.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), vec!["C:7%", "R:54%", "G:34%", "D:12%"]);

        // Network alone in Icons + Auto splits into 2 clean icon rows
        let net_cfg = MeterRenderCfg {
            order: &MeterKind::DEFAULT_ORDER,
            show: MetricNeeds { net: true, ..Default::default() },
            labels: &def_labels,
            style: MeterDisplayStyle::Icons,
            item_sep: " | ",
            disk_display: DiskDisplay::Percent,
            rows: MeterRows::Auto,
            opts,
        };
        let net_rows = build_meter_chip_rows(&net_cfg, &snap);
        assert_eq!(net_rows.len(), 2);
        assert!(net_rows[0][0].use_icon && net_rows[0][0].text == "2.5 MB/s" && net_rows[0][0].net_up.is_none());
        assert!(net_rows[1][0].use_icon && net_rows[1][0].net_up.as_deref() == Some("512.0 KB/s"));

        // FixedKBs floor stays compact (~999.9 KB/s instead of 102297.6 KB/s)
        let kbs_cfg = MeterRenderCfg {
            opts: FormatOpts { net_unit: NetUnit::FixedKBs, decimals: 1, pad_percent: false },
            ..net_cfg
        };
        let kbs_floor = stable_meter_floor_chips(&kbs_cfg);
        assert_eq!(kbs_floor[0][0].text, "999.9 KB/s");
        assert_eq!(kbs_floor[1][0].net_up.as_deref(), Some("999.9 KB/s"));
    }

    #[test]
    fn scan_tokens_matches_expand_template_after_literal_percent() {
        let lines = ["100% %cpu%", "50% | %ram%", "%%disk%%", "%unknown%gpu%", "100% %sec%"];
        let needs = MetricNeeds::from_templates(&lines, MetricNeeds::default());
        assert!(needs.cpu && needs.ram && needs.disk && needs.gpu && !needs.net);
        assert!(templates_need_seconds(&["100% %sec%"], "HH:mm", false));
    }

    #[test]
    fn gpu_engine_aggregator_sums_processes_per_engine_and_takes_max() {
        let samples = [
            ("pid_100_luid_0x0_0x1_phys_0_eng_0_engtype_3D", 18.5),
            ("pid_200_luid_0x0_0x1_phys_0_eng_0_engtype_3D", 22.0),
            ("pid_300_luid_0x0_0x1_phys_0_eng_1_engtype_VideoDecode", 12.0),
        ];
        assert_eq!(aggregate_gpu_engines(samples), Some(40.5));
        assert_eq!(aggregate_gpu_engines(std::iter::empty::<(&str, f64)>()), None);
    }

    #[test]
    fn live_sampler_smoke_test_is_safe_and_sane() {
        let mut s = MetricsSampler::new();
        // Idle when nothing is needed
        let empty = s.sample(MetricNeeds::default(), CpuMode::Utility);
        assert!(empty.cpu_pct.is_none() && empty.ram_pct.is_none());

        // Basic RAM + CPU + Disk + Net read must not panic and must stay in valid ranges
        let needs = MetricNeeds { cpu: true, ram: true, disk: true, gpu: false, net: true, battery: false };
        let snap = s.sample(needs, CpuMode::Time);
        assert!(snap.ram_pct.is_some_and(|p| (0.0..=100.0).contains(&p)));
        assert!(snap.ram_total_bytes > 0);
        assert!(snap.net_down_bps >= 0.0 && snap.net_up_bps >= 0.0);
        s.close();
    }
}
