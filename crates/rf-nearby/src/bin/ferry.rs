//! Ferry for scripts, using the same paired devices as the desktop app.
use std::env;
use std::io::{self, IsTerminal, Write};
use std::net::SocketAddrV4;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use rf_nearby::{NearbyListener, NetStatus, Offer, Peer, SendClient, SpeedResult, TransferResult, Visibility};
use serde_json::json;

const HELP: &str = "\
Ferry — send files to a computer paired in rustyfiles

  ferry devices [--json] [--wait SECONDS]
  ferry send DEVICE [--json] [--wait SECONDS | --address IPv4:PORT] [--] PATH...

DEVICE is a paired device's ID or saved name. Pair in Settings > Ferry first.
Lists paired devices, including offline ones. Discovery waits up to 3 seconds
for devices or 10 for send. Sending waits for the receiver's confirmation.
Use -- before paths starting with a dash. Exit: 0 success, 1 failure, 2 usage.";

#[derive(Debug)]
enum Command {
    Devices,
    Send { device: String, paths: Vec<String>, address: Option<SocketAddrV4> },
}

#[derive(Debug)]
struct Args {
    command: Command,
    wait: Duration,
}

fn parse(mut args: impl Iterator<Item = String>) -> Result<Option<Args>> {
    let mut wait = None;
    let mut address = None;
    let mut positional = Vec::new();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "--json" => continue,
            "--wait" => {
                let seconds: u64 = args.next().context("--wait needs seconds")?.parse().context("invalid --wait")?;
                ensure!((1..=300).contains(&seconds), "--wait must be 1 to 300 seconds");
                wait = Some(seconds);
            }
            "--address" => address = Some(args.next().context("--address needs IPv4:PORT")?.parse::<SocketAddrV4>().context("expected IPv4:PORT")?),
            "--" => {
                positional.extend(args);
                break;
            }
            s if s.starts_with('-') => bail!("unknown option {s}"),
            _ => positional.push(arg),
        }
    }
    let mut words = positional.into_iter();
    let command = match words.next().as_deref() {
        None => bail!("missing command"),
        Some("devices") => {
            ensure!(words.next().is_none() && address.is_none(), "devices takes no device, paths or address");
            Command::Devices
        }
        Some("send") => {
            ensure!(address.is_none() || wait.is_none(), "--address replaces discovery, omit --wait");
            let device = words.next().filter(|s| !s.is_empty()).context("send needs a device")?;
            let paths: Vec<_> = words.collect();
            ensure!(!paths.is_empty(), "send needs at least one path");
            Command::Send { device, paths, address }
        }
        Some(other) => bail!("unknown command {other}"),
    };
    let seconds = wait.unwrap_or(if matches!(command, Command::Devices) { 3 } else { 10 });
    Ok(Some(Args { command, wait: Duration::from_secs(seconds) }))
}

// Match rf-win's portable::data_dir_for without creating or migrating any files.
#[cfg(any(windows, test))]
fn portable(exe: &Path) -> Option<PathBuf> {
    let current = exe.parent()?;
    let root = current.parent()?;
    (current.file_name()?.eq_ignore_ascii_case("current") && root.join(".portable").is_file()).then(|| root.join("data"))
}

fn profile() -> Result<PathBuf> {
    let override_dir = env::var_os("RUSTYFILES_CONFIG_DIR").filter(|s| !s.is_empty()).map(PathBuf::from);
    #[cfg(target_os = "macos")]
    let root = override_dir.or_else(|| env::home_dir().map(|d| d.join("Library/Application Support/rustyfiles")));
    #[cfg(windows)]
    let root = override_dir.or_else(|| env::current_exe().ok().and_then(|p| portable(&p)))
        .or_else(|| env::var_os("APPDATA").map(|d| PathBuf::from(d).join("rustyfiles")));
    #[cfg(not(any(windows, target_os = "macos")))]
    let root = override_dir.or_else(|| env::var_os("XDG_CONFIG_HOME").map(PathBuf::from)
        .or_else(|| env::home_dir().map(|d| d.join(".config"))).map(|d| d.join("rustyfiles")));
    Ok(root.context("cannot find the rustyfiles profile, set RUSTYFILES_CONFIG_DIR")?
        .join(if cfg!(target_os = "macos") { "nearby" } else { "ferry" }))
}

/// Only names recorded at pairing count. Advertised names can change and need not be unique.
fn resolve<'a>(paired: &'a [Peer], device: &str) -> Result<&'a Peer> {
    if let Some(p) = paired.iter().find(|p| p.id == device) {
        return Ok(p);
    }
    let name = device.to_lowercase();
    let mut matches = paired.iter().filter(|p| p.name.to_lowercase() == name);
    let p = matches.next().context("unknown device. Run 'ferry devices' or pair in rustyfiles")?;
    ensure!(matches.next().is_none(), "more than one device has that name. Use an ID from 'ferry devices'");
    Ok(p)
}

enum Event {
    Changed,
    Failed(String),
    Finished(u64, TransferResult),
}

struct Events {
    tx: mpsc::Sender<Event>,
    progress: bool,
}

impl NearbyListener for Events {
    fn peers_changed(&self, _: Vec<Peer>) {
        let _ = self.tx.send(Event::Changed);
    }
    fn status(&self, status: NetStatus) {
        if let NetStatus::DiscoveryUnavailable { reason } = status {
            let _ = self.tx.send(Event::Failed(reason));
        }
    }
    fn progress(&self, _: u64, done: u64, total: u64) {
        if self.progress {
            let _ = write!(io::stderr(), "\r{done} / {total} bytes");
        }
    }
    fn finished(&self, transfer: u64, result: TransferResult) {
        if self.progress {
            eprintln!();
        }
        let _ = self.tx.send(Event::Finished(transfer, result));
    }
    fn offer(&self, _: Offer) {}
    fn receiving(&self, _: Offer) {}
    fn pairing_code(&self, _: String, _: String) {}
    fn paired(&self, _: String, _: bool) {}
    fn visibility_changed(&self, _: Visibility) {}
    fn speed_measured(&self, _: String, _: SpeedResult) {}
}

fn discover(client: &SendClient, rx: &mpsc::Receiver<Event>, wanted: &[Peer], wait: Duration) -> Result<Vec<Peer>> {
    let until = Instant::now() + wait;
    loop {
        let seen = client.peers();
        if wanted.iter().all(|p| seen.iter().any(|s| s.id == p.id)) || Instant::now() >= until {
            return Ok(seen);
        }
        match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(Event::Failed(reason)) => bail!("discovery failed: {reason}"),
            Err(mpsc::RecvTimeoutError::Disconnected) => bail!("Ferry stopped"),
            _ => {}
        }
    }
}

fn run(args: Args, json: bool) -> Result<()> {
    let state = profile()?.into_os_string().into_string().map_err(|_| anyhow::anyhow!("invalid profile path"))?;
    let name = env::var("FERRY_NAME").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| format!("Ferry ({})", env::consts::OS));
    let (tx, rx) = mpsc::channel();
    let events = Events { tx, progress: !json && io::stderr().is_terminal() };
    let browse = !matches!(args.command, Command::Send { address: Some(_), .. });
    let client = SendClient::start(state, name, browse, Arc::new(events))?;
    let paired = client.trusted();
    match args.command {
        Command::Devices => {
            let seen = discover(&client, &rx, &paired, args.wait)?;
            let current = |p: &Peer| seen.iter().find(|s| s.id == p.id);
            if json {
                let devices: Vec<_> = paired.iter().map(|p| {
                    let live = current(p);
                    json!({"id": p.id, "name": p.name, "online": live.is_some(), "os": live.map(|s| &s.os)})
                }).collect();
                println!("{}", serde_json::to_string(&devices)?);
            } else if paired.is_empty() {
                eprintln!("No paired devices. Pair in rustyfiles > Settings > Ferry.");
            } else {
                for p in paired {
                    println!("{}\t{}\t{}", p.id, if current(&p).is_some() { "online" } else { "offline" }, p.name.escape_debug());
                }
            }
        }
        Command::Send { device, paths, address } => {
            let peer = resolve(&paired, &device)?;
            for path in &paths {
                let meta = std::fs::symlink_metadata(path).with_context(|| format!("cannot read {path}"))?;
                ensure!(meta.is_file() || meta.is_dir() || meta.is_symlink(), "not a file or directory: {path}");
                ensure!(Path::new(path).file_name().is_some(), "specify a named file or folder: {path}");
            }
            if address.is_none() {
                let seen = discover(&client, &rx, std::slice::from_ref(peer), args.wait)?;
                ensure!(seen.iter().any(|p| p.id == peer.id), "paired device not found on the network. Check Ferry is running on the receiver");
            }
            let transfer = client.send(peer.id.clone(), address.map(Into::into), paths)?;
            // A transfer ID only means queued. Scripts need the receiver's final result.
            loop {
                if let Event::Finished(id, result) = rx.recv()? && id == transfer {
                    ensure!(result.ok, "{}", result.error.as_deref().unwrap_or("transfer cancelled"));
                    break;
                }
            }
            if json {
                println!("{}", json!({"ok": true, "id": peer.id, "name": peer.name}));
            } else {
                println!("Delivered to {}", peer.name.escape_debug());
            }
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    // Report even usage errors as JSON, but leave a literal --json after -- alone.
    let json = env::args_os().skip(1).take_while(|s| s != "--").any(|s| s == "--json");
    let args = env::args_os().skip(1).map(|s| s.into_string().map_err(|_| anyhow::anyhow!("arguments must be valid Unicode")))
        .collect::<Result<Vec<_>>>().and_then(|v| parse(v.into_iter()));
    match args {
        Ok(Some(args)) => {
            if let Err(e) = run(args, json) {
                if json {
                    eprintln!("{}", json!({"ok": false, "error": format!("{e:#}")}));
                } else {
                    eprintln!("ferry: {e:#}");
                }
                return ExitCode::FAILURE;
            }
        }
        Ok(None) => println!("{HELP}"),
        Err(e) => {
            if json {
                eprintln!("{}", json!({"ok": false, "error": e.to_string()}));
            } else {
                eprintln!("ferry: {e}\n\n{HELP}");
            }
            return ExitCode::from(2);
        }
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_and_device_names_are_not_split_or_treated_as_options_after_the_separator() {
        let args = parse(["send", "--json", "My PC", "--", "--help", "--json", "my dir/one file"].map(String::from).into_iter()).unwrap().unwrap();
        let Command::Send { device, paths, .. } = args.command else { panic!() };
        assert_eq!(device, "My PC");
        assert_eq!(paths, ["--help", "--json", "my dir/one file"]);
    }

    #[test]
    fn bad_arguments_do_not_start_ferry() {
        for line in ["", "send", "send PC", "devices PC", "devices --wait 0", "send PC --bad", "send PC --address bad file"] {
            assert!(parse(line.split_whitespace().map(String::from)).is_err(), "{line}");
        }
    }

    #[test]
    fn ambiguous_names_need_an_id() {
        let a = Peer { id: "a1".into(), name: "Office".into(), ..Peer::default() };
        let b = Peer { id: "b2".into(), name: "OFFICE".into(), ..Peer::default() };
        let paired = [a, b];
        assert_eq!(resolve(&paired[..1], "office").unwrap().id, "a1");
        assert!(resolve(&paired, "Office").is_err());
        assert!(resolve(&paired, "unknown").is_err());
        assert_eq!(resolve(&paired, "b2").unwrap().name, "OFFICE");
    }

    #[test]
    fn portable_uses_the_app_data_folder_only_when_marked() {
        let tmp = tempfile::tempdir().unwrap();
        let exe = tmp.path().join("current/ferry.exe");
        assert!(portable(&exe).is_none());
        std::fs::write(tmp.path().join(".portable"), b"").unwrap();
        assert_eq!(portable(&exe), Some(tmp.path().join("data")));
        assert!(portable(&tmp.path().join("elsewhere/ferry.exe")).is_none());
    }
}
