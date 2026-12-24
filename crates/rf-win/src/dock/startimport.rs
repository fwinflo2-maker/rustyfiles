//! Bringing the pins of another Start menu into the Start panel's own list (`startpins`), with the folders they are in. The other
//! side is only read: a copy of its file is taken and the copy is read, nothing of Windows' is written, started or stopped.
//!
//! The one source for now is Windows 11's own Start ([`Source`] is there so that others can follow). It keeps its pins in
//! `start2.bin`, whose format is not documented; what is known of it comes from people who worked it out (the MyDigitalLife thread
//! "start2.bin File Format and Read Procedure", and two readers written from it under the MIT licence: startmenu-pinned-organizer
//! and Start2Tool), and this reader was written from that description and checked against a real file (Windows 11 build 26300:
//! the same pins in the same order as Windows' own `Export-StartLayout`, and the folders besides; a `start.bin` of 2022 reads the
//! same way). The file is JSON under AES, and the key is worked out from the file's own header, so nothing of the PC or the account is
//! needed. A pin's id in it is the app's id in `shell:AppsFolder`, which is what a pin of ours is too: an app is found by its id,
//! never by its name, and a shortcut that was pinned on purpose has an id of its own there, so it stays that shortcut.
//!
//! An update of Windows may change the file. Then nothing is guessed: [`read`] falls back to `Export-StartLayout`, Windows' own
//! command, which gives the same pins without their folders, and says so ([`Layout::folders`]).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::startpins::{Pin, PinFile, same_id};
use crate::apps::App;

/// Where pins can be brought from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// Windows 11's own Start.
    Windows11,
}

/// The sources this PC has, in the order they are offered.
pub fn sources() -> Vec<Source> {
    let mut out = Vec::new();
    // (Windows 10 has the same folder for its own Start, whose pins are tiles in another store and whose export is XML: not read)
    if crate::osver::is_win11() && windows_state_dir().is_some_and(|d| d.is_dir()) {
        out.push(Source::Windows11);
    }
    out
}

/// One tile of the other Start, by the ids of its apps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tile {
    Pin(String),
    Folder { name: String, pins: Vec<String> },
}

/// What was read of a source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub tiles: Vec<Tile>,
    /// False: the folders could not be read, so every pin stands alone (the list came from `Export-StartLayout`).
    pub folders: bool,
}

// ---- start2.bin ----

/// The header: two marks of 16 bytes, the time the file was written (two halves) and the length of what follows.
const HEAD: usize = 0x2C;
/// The encrypted part lies somewhere inside this many bytes of filling.
const FILL: usize = 0x200;
/// No Start is this large (a full one is a few hundred kilobytes: it carries every app's tile properties).
const MAX_FILE: usize = 64 << 20;

/// The Mersenne Twister of 32 bits (MT19937), the generator Windows draws the key from.
struct Twister {
    s: [u32; 624],
    at: usize,
}

impl Twister {
    fn new(seed: u32) -> Self {
        let mut s = [0u32; 624];
        s[0] = seed;
        for k in 1..624 {
            s[k] = 1_812_433_253u32.wrapping_mul(s[k - 1] ^ (s[k - 1] >> 30)).wrapping_add(k as u32);
        }
        Twister { s, at: 624 }
    }

    fn next(&mut self) -> u32 {
        if self.at >= 624 {
            for k in 0..624 {
                let y = (self.s[k] & 0x8000_0000) | (self.s[(k + 1) % 624] & 0x7fff_ffff);
                self.s[k] = self.s[(k + 397) % 624] ^ (y >> 1) ^ if y & 1 != 0 { 0x9908_B0DF } else { 0 };
            }
            self.at = 0;
        }
        let mut v = self.s[self.at];
        self.at += 1;
        v ^= v >> 11;
        v ^= (v << 7) & 0x9D2C_5680;
        v ^= (v << 15) & 0xEFC6_0000;
        v ^ (v >> 18)
    }

    /// A number from 0 to `top`, each as likely as the other (the draws that would favour the low ones are thrown away).
    fn up_to(&mut self, top: u32) -> u32 {
        let b = top + 1;
        loop {
            let v = self.next();
            if u32::MAX / b <= v / b && u32::MAX % b != top {
                continue;
            }
            return v % b;
        }
    }
}

/// `len` printable characters drawn from `seed`, the way Windows makes its key and its starting block.
fn characters(seed: u32, len: usize) -> Vec<u8> {
    let mut m = Twister::new(seed);
    let skip = loop {
        let v = m.next();
        if v / 0x3E9 <= 0x41_7873 {
            break v % 0x3E9;
        }
    };
    for _ in 0..skip {
        m.next();
    }
    (0..len)
        .map(|_| loop {
            let v = m.next();
            if v / 0x60 <= 0x2AA_AAA9 {
                break (v % 0x60) as u8 + 0x20;
            }
        })
        .collect()
}

/// What the two halves of the header's time give: how much filling stands before the encrypted part, the key and the starting block.
fn keys(low: u32, high: u32) -> (usize, [u8; 32], [u8; 16]) {
    let before = (Twister::new(0x00AF_4D97 ^ low).next() & 0x1FF) as usize;
    let mut m = Twister::new(high ^ low ^ 0x3B21_D91E);
    let key_seed = m.next();
    // (the key is drawn 64 to 128 characters long and its first 32 are used; the length still moves the generator on)
    let key_len = 64 + m.up_to(64) as usize;
    let iv_seed = m.next();
    let (mut key, mut iv) = ([0u8; 32], [0u8; 16]);
    key.copy_from_slice(&characters(key_seed, key_len)[..32]);
    iv.copy_from_slice(&characters(iv_seed, 16));
    (before, key, iv)
}

/// AES-256 in CBC with PKCS7 padding, by Windows itself (CBC is the mode its AES starts in). `None`: it did not come out, which for
/// a decryption means the key was wrong or the bytes are not what they should be.
fn aes(key: &[u8; 32], iv: &[u8; 16], data: &[u8], encrypt: bool) -> Option<Vec<u8>> {
    use windows::Win32::Security::Cryptography::{
        BCRYPT_AES_ALGORITHM, BCRYPT_ALG_HANDLE, BCRYPT_BLOCK_PADDING, BCRYPT_KEY_HANDLE, BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS, BCryptCloseAlgorithmProvider, BCryptDecrypt,
        BCryptDestroyKey, BCryptEncrypt, BCryptGenerateSymmetricKey, BCryptOpenAlgorithmProvider,
    };
    unsafe {
        let mut alg = BCRYPT_ALG_HANDLE::default();
        if BCryptOpenAlgorithmProvider(&mut alg, BCRYPT_AES_ALGORITHM, windows::core::PCWSTR::null(), BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS(0)).is_err() {
            return None;
        }
        let mut out = None;
        let mut handle = BCRYPT_KEY_HANDLE::default();
        if BCryptGenerateSymmetricKey(alg, &mut handle, None, key, 0).is_ok() {
            // (the call writes into the starting block, so it gets a copy)
            let mut iv = *iv;
            let mut buf = vec![0u8; data.len() + 16];
            let mut len = 0u32;
            let done = if encrypt {
                BCryptEncrypt(handle, Some(data), None, Some(&mut iv), Some(&mut buf), &mut len, BCRYPT_BLOCK_PADDING)
            } else {
                BCryptDecrypt(handle, Some(data), None, Some(&mut iv), Some(&mut buf), &mut len, BCRYPT_BLOCK_PADDING)
            };
            if done.is_ok() {
                buf.truncate(len as usize);
                out = Some(buf);
            }
            let _ = BCryptDestroyKey(handle);
        }
        let _ = BCryptCloseAlgorithmProvider(alg, 0);
        out
    }
}

/// The text inside a `start2.bin`. `None`: not such a file, or not one this reader knows (the two marks at its start are not
/// compared: a file that reads is taken, and one that does not is refused by its lengths, its padding or its text).
pub fn decode(file: &[u8]) -> Option<String> {
    if file.len() < HEAD + FILL || file.len() > MAX_FILE {
        return None;
    }
    let word = |at: usize| u32::from_le_bytes([file[at], file[at + 1], file[at + 2], file[at + 3]]);
    let total = word(0x28) as usize;
    if total <= FILL || HEAD + total > file.len() || (total - FILL) % 16 != 0 {
        return None;
    }
    let (before, key, iv) = keys(word(0x20), word(0x24));
    let from = HEAD + before;
    let plain = aes(&key, &iv, &file[from..from + total - FILL], false)?;
    String::from_utf8(plain).ok()
}

/// The tiles in the text of a `start2.bin`, in Start's order. `None`: the text is not Start's list. A tile of a kind that is not
/// known costs only itself, and a folder with nothing readable in it is left out.
pub fn parse(text: &str) -> Option<Vec<Tile>> {
    let v: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    let list = v.get("pinnedList")?.as_array()?;
    let id = |e: &serde_json::Value| e.get("id").and_then(|x| x.as_str()).and_then(app_id);
    let mut out = Vec::new();
    for e in list {
        match e.get("items").and_then(|x| x.as_array()) {
            Some(items) => {
                let pins: Vec<String> = items.iter().filter_map(id).collect();
                if !pins.is_empty() {
                    out.push(Tile::Folder { name: e.get("name").and_then(|x| x.as_str()).unwrap_or("").trim().to_string(), pins });
                }
            }
            None => out.extend(id(e).map(Tile::Pin)),
        }
    }
    Some(out)
}

/// The app's id in `shell:AppsFolder` of a pin's id: Start writes a letter and `~` before it (`W~` a program, `P~` a packaged app).
fn app_id(id: &str) -> Option<String> {
    let rest = match id.as_bytes() {
        [kind, b'~', ..] if kind.is_ascii_alphabetic() => &id[2..],
        _ => id,
    };
    Some(rest.to_string()).filter(|s| !s.trim().is_empty())
}

// ---- Export-StartLayout, when the file cannot be read ----

/// One pin of Windows' own export.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Exported {
    /// An id of `shell:AppsFolder`.
    Id(String),
    /// A shortcut of the Start menu, with environment variables in its path.
    Link(String),
}

/// The pins of an `Export-StartLayout` of Windows 11, in their order. `None`: something else (Windows 10 writes XML).
fn parse_export(text: &str) -> Option<Vec<Exported>> {
    let v: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    let list = v.get("pinnedList")?.as_array()?;
    let mut out = Vec::new();
    for e in list {
        let text = |key: &str| e.get(key).and_then(|x| x.as_str()).map(str::trim).filter(|s| !s.is_empty());
        if let Some(id) = text("packagedAppId").or_else(|| text("desktopAppId")) {
            out.push(Exported::Id(id.to_string()));
        } else if let Some(link) = text("desktopAppLink") {
            out.push(Exported::Link(link.to_string()));
        }
    }
    Some(out)
}

/// The app of "All apps" that a Start menu shortcut is, by position in `apps`: the one with the shortcut's AppUserModelID, else the
/// one that carries the shortcut's name AND starts what the shortcut starts (`target`: the program or shortcut an app starts, as
/// the shell says). A name alone only finds the candidates; an app that starts something else is not it, and neither is one of two
/// that both fit.
fn app_of_link(link: &Path, aumid: Option<&str>, program: Option<&str>, apps: &[App], target: impl Fn(&App) -> Option<PathBuf>) -> Option<usize> {
    if let Some(id) = aumid.filter(|a| !a.is_empty())
        && let Some(i) = apps.iter().position(|a| same_id(&a.id, id))
    {
        return Some(i);
    }
    let name = super::startpins::fold(&link.file_stem()?.to_string_lossy());
    let mut found = None;
    for (i, app) in apps.iter().enumerate().filter(|(_, a)| super::startpins::fold(&a.name) == name) {
        // (an app of which the shell does not say what it starts is not taken on its name)
        let Some(starts) = target(app) else { continue };
        let same = crate::apps_direct::same_target(&starts, link) || program.is_some_and(|p| crate::apps_direct::same_target(&starts, Path::new(p)));
        if same {
            if found.is_some() {
                return None;
            }
            found = Some(i);
        }
    }
    found
}

/// A folder of our own in the temporary folder, removed with everything in it when it goes out of scope.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Option<Scratch> {
        static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("rustyfiles-start-import-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).ok()?;
        Some(Scratch(dir))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// How long PowerShell may take over the export.
const EXPORT_LIMIT: Duration = Duration::from_secs(20);
const SHELL_LIMIT: Duration = Duration::from_secs(20);

/// Runs Windows' `Export-StartLayout` into a file of ours and returns its text. `None`: PowerShell did not start, failed or took
/// too long.
fn export() -> Option<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let scratch = Scratch::new()?;
    let file = scratch.0.join("layout.json");
    // (Windows PowerShell, which every Windows 11 has; the path stands in single quotes, where only a quote itself needs doubling)
    let powershell = PathBuf::from(std::env::var_os("SystemRoot")?).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let command = format!("Export-StartLayout -Path '{}' -ErrorAction Stop", file.to_string_lossy().replace('\'', "''"));
    let mut child = std::process::Command::new(powershell)
        .args(["-NoProfile", "-NonInteractive", "-Command", &command])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .inspect_err(|e| log::warn!("start import: PowerShell did not start: {e}"))
        .ok()?;
    let started = Instant::now();
    let ok = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) if started.elapsed() < EXPORT_LIMIT => std::thread::sleep(Duration::from_millis(40)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
        }
    };
    if !ok {
        log::warn!("start import: Export-StartLayout gave nothing");
        return None;
    }
    std::fs::read_to_string(&file).ok()
}

/// The pins of the export as tiles. A shortcut that is no app of `apps` keeps its name as its id, so that it is listed as left out.
fn exported_tiles(pins: Vec<Exported>, apps: &[App]) -> Option<Vec<Tile>> {
    let apps = apps.to_vec();
    // (shortcuts and apps' targets are read on the shell thread, like every shell call of the dock)
    crate::sta::call(SHELL_LIMIT, move || {
        pins.into_iter()
            .map(|p| match p {
                Exported::Id(id) => Tile::Pin(id),
                Exported::Link(link) => {
                    let path = PathBuf::from(crate::localized::expand_env(&link));
                    let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                    let read = super::pins::pinned_from_shortcut(&path, &name);
                    let (aumid, program) = read.map(|r| (r.aumid, r.exe)).unwrap_or_default();
                    let found = app_of_link(&path, aumid.as_deref(), program.as_deref(), &apps, |a| super::startapps::target_of(&a.parsing()));
                    Tile::Pin(found.map_or(name, |i| apps[i].id.clone()))
                }
            })
            .collect()
    })
}

fn windows_state_dir() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Packages\Microsoft.Windows.StartMenuExperienceHost_cw5n1h2txyewy\LocalState"))
}

/// Start's file in its folder: `start2.bin` since Windows 11 22H2 (`start.bin` before; the one with the highest number is the one
/// in use, and an old one can lie beside it for years).
fn newest_start_file(names: impl Iterator<Item = String>) -> Option<String> {
    names
        .filter_map(|n| {
            let lower = n.to_ascii_lowercase();
            let number = lower.strip_prefix("start")?.strip_suffix(".bin")?;
            let number = if number.is_empty() { 1 } else { number.parse::<u32>().ok()? };
            Some((number, n))
        })
        .max_by_key(|(number, _)| *number)
        .map(|(_, n)| n)
}

/// The tiles in Start's own file, read from a copy of it. `None`: there is none, or it cannot be read.
fn read_start_file() -> Option<Vec<Tile>> {
    let dir = windows_state_dir()?;
    let name = newest_start_file(std::fs::read_dir(&dir).ok()?.flatten().map(|e| e.file_name().to_string_lossy().into_owned()))?;
    // (a copy is read and not the file: StartMenuExperienceHost rewrites its file whenever it likes, and it stays its own)
    let scratch = Scratch::new()?;
    let copy = scratch.0.join(&name);
    std::fs::copy(dir.join(&name), &copy).ok()?;
    let bytes = std::fs::read(&copy).ok()?;
    let tiles = decode(&bytes).as_deref().and_then(parse);
    if tiles.is_none() {
        log::warn!("start import: {name} could not be read ({} bytes): Windows may have changed it", bytes.len());
    }
    tiles
}

/// Reads a source. `None`: nothing of it could be read. Blocks (the disk, and PowerShell and the shell when Start's own file cannot
/// be read): a worker thread.
pub fn read(source: Source, apps: &[App]) -> Option<Layout> {
    match source {
        Source::Windows11 => match read_start_file() {
            Some(tiles) => Some(Layout { tiles, folders: true }),
            None => Some(Layout { tiles: exported_tiles(parse_export(&export()?)?, apps)?, folders: false }),
        },
    }
}

// ---- what an import would do ----

/// Why a pin of the source is not brought over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// It is no app of "All apps" (it was uninstalled, or it is a kind of tile the Start panel has none of).
    NotAnApp,
    /// The source has the same app a second time.
    Twice,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    /// The app's name, or the pin's id when it is no app.
    pub what: String,
    pub why: Why,
}

/// The pins a layout gives, in its order, with the folders they are in, and the ones left out. Two folders of the source with one
/// name stay two (ours are told apart by their names): the later one is "Name 2", "Name 3" ... as a new folder of ours would be.
/// `folder_word`: the name of a folder that has none ("Folder", in the user's language).
pub fn incoming(layout: &Layout, apps: &[App], folder_word: &str) -> (Vec<Pin>, Vec<Skipped>) {
    let (mut pins, mut skipped): (Vec<Pin>, Vec<Skipped>) = (Vec::new(), Vec::new());
    let mut names: Vec<String> = Vec::new();
    let mut take = |id: &str, folder: Option<&str>| match apps.iter().find(|a| same_id(&a.id, id)) {
        None => skipped.push(Skipped { what: id.to_string(), why: Why::NotAnApp }),
        Some(a) if pins.iter().any(|p| same_id(&p.id, &a.id)) => skipped.push(Skipped { what: a.name.clone(), why: Why::Twice }),
        Some(a) => pins.push(Pin { id: a.id.clone(), name: a.name.clone(), folder: folder.map(String::from) }),
    };
    for tile in &layout.tiles {
        match tile {
            Tile::Pin(id) => take(id, None),
            Tile::Folder { name, pins: inside } => {
                let base = if name.is_empty() { folder_word } else { name.as_str() };
                let taken = |n: &str| names.iter().any(|t| t == n);
                let name = if taken(base) { (2..).map(|i| format!("{base} {i}")).find(|n| !taken(n)).unwrap_or_else(|| base.to_string()) } else { base.to_string() };
                for id in inside {
                    take(id, Some(&name));
                }
                names.push(name);
            }
        }
    }
    (pins, skipped)
}

/// What is done with the pins that are there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// They stay as they are, and the new ones come after them.
    Add,
    /// They go, and the list becomes the source's.
    Replace,
}

/// What an import would do, for showing before anything is written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// The file as it would be written.
    pub file: PinFile,
    /// The pins that are new.
    pub added: Vec<Pin>,
    /// The pins of the source that are pinned already, as they are now. Adding leaves them where they are and in the folder they
    /// are in; replacing puts them where the source has them.
    pub kept: Vec<Pin>,
    /// The pins of now that would be gone (only when replacing).
    pub removed: Vec<Pin>,
}

/// The plan of bringing `incoming` (from [`incoming`]) into `present`. A new pin whose folder has the name of a folder that is
/// there already joins that folder.
pub fn plan(present: &PinFile, incoming: &[Pin], mode: Mode) -> Plan {
    let pinned = |id: &str| present.pins.iter().find(|p| same_id(&p.id, id));
    let added: Vec<Pin> = incoming.iter().filter(|p| pinned(&p.id).is_none()).cloned().collect();
    let kept: Vec<Pin> = incoming.iter().filter_map(|p| pinned(&p.id)).cloned().collect();
    let (pins, removed) = match mode {
        Mode::Add => (present.pins.iter().chain(&added).cloned().collect(), Vec::new()),
        Mode::Replace => (incoming.to_vec(), present.pins.iter().filter(|p| !incoming.iter().any(|i| same_id(&i.id, &p.id))).cloned().collect()),
    };
    // (the list is the user's own from here on: the first filling from the taskbar must not run over it)
    Plan { file: PinFile { version: present.version, seeded: true, pins }, added, kept, removed }
}

/// What an import did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Done {
    pub plan: Plan,
    /// The copy of the pin file as it was before (`None`: there was no file).
    pub backup: Option<PathBuf>,
}

/// Brings `incoming` into the pin file at `path`: the file is read now (not as it was when the preview was made), copied beside
/// itself, and written whole (`startpins::save`: a file beside it, renamed over it, so a program that ends in the middle leaves
/// the old list). Nothing is written when the file is there and cannot be read, when the copy cannot be made, or when a
/// replacing has nothing to put in the list's place (a source that read as empty must not empty the list). `stamp`: the time,
/// for the copy's name. Blocks (the disk): a worker thread.
pub fn apply(path: &Path, incoming: &[Pin], mode: Mode, stamp: &str) -> std::io::Result<Done> {
    apply_with(path, incoming, mode, |p| super::startpins::backup(p, stamp))
}

fn apply_with(path: &Path, incoming: &[Pin], mode: Mode, backup: impl FnOnce(&Path) -> std::io::Result<Option<PathBuf>>) -> std::io::Result<Done> {
    if mode == Mode::Replace && incoming.is_empty() {
        return Err(std::io::Error::other("nothing was read to replace the pins with"));
    }
    let present = match super::startpins::load_checked(path) {
        super::startpins::Loaded::Found(f) => f,
        super::startpins::Loaded::Absent => PinFile::default(),
        super::startpins::Loaded::Unreadable => return Err(std::io::Error::other("the pin file is there and cannot be read")),
    };
    let plan = plan(&present, incoming, mode);
    let backup = backup(path)?;
    super::startpins::save(path, &plan.file)?;
    Ok(Done { plan, backup })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str, id: &str) -> App {
        App { name: name.into(), id: id.into() }
    }

    fn pin(id: &str, folder: Option<&str>) -> Pin {
        Pin { id: id.into(), name: id.to_uppercase(), folder: folder.map(String::from) }
    }

    /// A `start2.bin` as Windows would write it at this time, with nothing but zeros as filling.
    fn encode(text: &str, low: u32, high: u32) -> Vec<u8> {
        let (before, key, iv) = keys(low, high);
        let body = aes(&key, &iv, text.as_bytes(), true).unwrap();
        let mut file = vec![0xEEu8; 32];
        file.extend(low.to_le_bytes());
        file.extend(high.to_le_bytes());
        file.extend(((body.len() + FILL) as u32).to_le_bytes());
        file.extend(std::iter::repeat_n(0u8, before));
        file.extend(&body);
        file.extend(std::iter::repeat_n(0u8, FILL - before));
        file
    }

    const START: &str = r#"{"pinnedList":[
        {"id":"{11111111-2222-3333-4444-555555555555}","pinnedBy":4,"pinType":2,"name":"Games","items":[{"id":"W~C:\\Games\\Alpha\\alpha.exe","pinnedBy":4},{"id":"P~Vendor.Beta_abc!App","pinnedBy":4}]},
        {"id":"W~Vendor.Gamma","pinnedBy":4},
        {"id":"{aaaaaaaa-2222-3333-4444-555555555555}","pinnedBy":4,"pinType":2,"name":"Games","items":[{"id":"W~Microsoft.AutoGenerated.{0F0F0F0F-0000-0000-0000-000000000001}","pinnedBy":4}]},
        {"id":"{bbbbbbbb-2222-3333-4444-555555555555}","pinnedBy":4,"pinType":2,"name":"","items":[{"id":"W~{6D809377-6AF0-444B-8957-A3773F02200E}\\Delta\\delta.exe","pinnedBy":4}]},
        {"id":"{cccccccc-2222-3333-4444-555555555555}","pinnedBy":4,"pinType":2,"name":"Empty","items":[]},
        {"pinnedBy":4},
        {"id":"P~Vendor.Beta_abc!App","pinnedBy":4}
    ],"layoutPolicyApplied":false,"tileProperties":[]}"#;

    #[test]
    fn the_generator_is_the_mersenne_twister_everyone_knows() {
        let mut m = Twister::new(5489);
        assert_eq!(m.next(), 3_499_211_612);
        // (the 10000th number of the default seed, as the C++ standard gives it)
        let mut last = 0;
        for _ in 1..10_000 {
            last = m.next();
        }
        assert_eq!(last, 4_123_659_995);
    }

    #[test]
    fn the_key_comes_out_of_the_files_time_as_it_does_for_a_real_file() {
        // (worked out by the reader that read a real start2.bin of Windows 11 build 26300, for two made-up times)
        let (before, key, iv) = keys(0x1234_5678, 0x01DD_0000);
        assert_eq!((before, &key[..], &iv[..]), (359, &b"?!|U!'S1:;8`gCP{N|i%<ROYEfnlwlk&"[..], &b"oh4]]289jF~zT/qw"[..]));
        let (before, key, iv) = keys(0, 0);
        assert_eq!((before, &key[..], &iv[..]), (109, &b"l[\"(@^I8NY/6kQuKA.<T<hcb\"K$6\\,n2"[..], &b"eJ ?htge': /yQw?"[..]));
    }

    #[test]
    fn a_start_file_is_read_whatever_its_time_and_a_damaged_one_is_refused() {
        for (low, high) in [(0x1234_5678, 0x01DD_0000), (0, 0), (0xFFFF_FFFF, 0x01D8_E61B)] {
            let file = encode(START, low, high);
            assert_eq!(decode(&file).as_deref(), Some(START));
            // text after the file's end (a longer file than its header says) does not matter
            let mut longer = file.clone();
            longer.extend([1, 2, 3]);
            assert_eq!(decode(&longer).as_deref(), Some(START));
            // another time is another key
            let mut other = file.clone();
            other[0x24] ^= 1;
            assert_eq!(decode(&other).as_deref().and_then(parse), None);
            // a length that does not fit the file
            let mut short = file.clone();
            short.truncate(file.len() - 40);
            assert_eq!(decode(&short), None);
        }
        assert_eq!(decode(b""), None);
        assert_eq!(decode(&[0u8; 4096]), None);
        assert_eq!(decode(&vec![0x41u8; HEAD + FILL + 64]), None);
    }

    #[test]
    fn the_tiles_come_in_starts_order_with_their_folders_and_without_the_letter_before_an_id() {
        let tiles = parse(START).unwrap();
        assert_eq!(
            tiles,
            vec![
                Tile::Folder { name: "Games".into(), pins: vec![r"C:\Games\Alpha\alpha.exe".into(), "Vendor.Beta_abc!App".into()] },
                Tile::Pin("Vendor.Gamma".into()),
                Tile::Folder { name: "Games".into(), pins: vec!["Microsoft.AutoGenerated.{0F0F0F0F-0000-0000-0000-000000000001}".into()] },
                Tile::Folder { name: String::new(), pins: vec![r"{6D809377-6AF0-444B-8957-A3773F02200E}\Delta\delta.exe".into()] },
                Tile::Pin("Vendor.Beta_abc!App".into()),
            ],
            "the folder with nothing in it and the tile with no id are gone"
        );
        assert_eq!(parse("\u{feff}{\"pinnedList\":[]}"), Some(vec![]));
        assert_eq!(parse("{}"), None);
        assert_eq!(parse("not json"), None);
        assert_eq!(parse(r#"{"pinnedList":5}"#), None);
        // an id with no letter before it, and one that is only the letter
        assert_eq!(app_id("Chrome"), Some("Chrome".into()));
        assert_eq!(app_id("W~"), None);
        assert_eq!(app_id("ş~x"), Some("ş~x".into()));
    }

    fn all_apps() -> Vec<App> {
        vec![
            app("Alpha", r"C:\Games\Alpha\alpha.exe"),
            app("Beta", "vendor.beta_abc!app"),
            app("Gamma", "Vendor.Gamma"),
            app("Alpha (windowed)", "Microsoft.AutoGenerated.{0F0F0F0F-0000-0000-0000-000000000001}"),
            app("Epsilon", "Vendor.Epsilon"),
        ]
    }

    #[test]
    fn pins_are_found_by_id_and_keep_their_folders_and_two_folders_of_one_name_stay_two() {
        let layout = Layout { tiles: parse(START).unwrap(), folders: true };
        let (pins, skipped) = incoming(&layout, &all_apps(), "Folder");
        assert_eq!(
            pins.iter().map(|p| (p.name.as_str(), p.id.as_str(), p.folder.as_deref())).collect::<Vec<_>>(),
            [
                ("Alpha", r"C:\Games\Alpha\alpha.exe", Some("Games")),
                // (the id as "All apps" writes it, whatever the case in Start's file)
                ("Beta", "vendor.beta_abc!app", Some("Games")),
                ("Gamma", "Vendor.Gamma", None),
                // a shortcut to Alpha that was pinned on purpose has its own id: it is no second Alpha, and it stays
                ("Alpha (windowed)", "Microsoft.AutoGenerated.{0F0F0F0F-0000-0000-0000-000000000001}", Some("Games 2")),
            ]
        );
        assert_eq!(
            skipped,
            vec![
                Skipped { what: r"{6D809377-6AF0-444B-8957-A3773F02200E}\Delta\delta.exe".into(), why: Why::NotAnApp },
                Skipped { what: "Beta".into(), why: Why::Twice },
            ]
        );
    }

    #[test]
    fn a_folder_without_a_name_gets_the_word_for_one_and_never_the_name_of_another() {
        let folder = |name: &str, id: &str| Tile::Folder { name: name.into(), pins: vec![id.into()] };
        let layout = Layout { tiles: vec![folder("", "a"), folder("Folder", "b"), folder("", "c"), folder("Folder 2", "d")], folders: true };
        let apps: Vec<App> = ["a", "b", "c", "d"].iter().map(|i| app(i, i)).collect();
        let (pins, _) = incoming(&layout, &apps, "Folder");
        assert_eq!(pins.iter().map(|p| p.folder.as_deref().unwrap()).collect::<Vec<_>>(), ["Folder", "Folder 2", "Folder 3", "Folder 2 2"]);
    }

    #[test]
    fn adding_leaves_every_present_pin_where_it_is_and_puts_the_new_ones_after_them() {
        let present = PinFile { version: 1, seeded: true, pins: vec![pin("mine", None), pin("B", Some("Work")), pin("a", Some("Play"))] };
        let incoming = vec![pin("a", Some("Games")), pin("b", Some("Games")), pin("c", Some("Games")), pin("d", Some("Play")), pin("e", None)];
        let p = plan(&present, &incoming, Mode::Add);
        assert_eq!(
            p.file.pins.iter().map(|x| (x.id.as_str(), x.folder.as_deref())).collect::<Vec<_>>(),
            [("mine", None), ("B", Some("Work")), ("a", Some("Play")), ("c", Some("Games")), ("d", Some("Play")), ("e", None)],
            "a and b keep their place and their folder; d joins the folder of its name"
        );
        assert_eq!(p.added.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), ["c", "d", "e"]);
        // what is pinned already is told as it is now, not as the source has it
        assert_eq!(p.kept, vec![pin("a", Some("Play")), pin("B", Some("Work"))]);
        assert!(p.removed.is_empty());
        assert!(p.file.seeded);
    }

    #[test]
    fn replacing_gives_the_sources_list_and_names_every_pin_that_goes() {
        let present = PinFile { version: 1, seeded: true, pins: vec![pin("mine", None), pin("B", Some("Work")), pin("a", Some("Play")), pin("other", Some("Play"))] };
        let incoming = vec![pin("a", Some("Games")), pin("b", Some("Games")), pin("c", None)];
        let p = plan(&present, &incoming, Mode::Replace);
        assert_eq!(p.file.pins, incoming);
        assert_eq!(p.added, vec![pin("c", None)]);
        assert_eq!(p.removed, vec![pin("mine", None), pin("other", Some("Play"))]);
        assert_eq!(p.kept.len(), 2);
        // nothing to bring: adding changes nothing, replacing would empty the list and says so
        assert_eq!(plan(&present, &[], Mode::Add).file.pins, present.pins);
        assert_eq!(plan(&present, &[], Mode::Replace).removed.len(), 4);
        // a list that was never filled is the user's own after an import
        assert!(plan(&PinFile::default(), &incoming, Mode::Add).file.seeded);
    }

    #[test]
    fn an_import_keeps_a_copy_of_the_file_before_it_writes_and_leaves_an_unreadable_file_alone() {
        let dir = std::env::temp_dir().join(format!("rf-startimport-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join(super::super::startpins::FILE);
        let incoming = vec![pin("a", Some("Games")), pin("b", None)];
        // no file yet: nothing to keep, and the list is written
        let done = apply(&path, &incoming, Mode::Add, "t1").unwrap();
        assert_eq!((done.backup, done.plan.added.len()), (None, 2));
        // replaced: the file of before lies beside the new one
        let before = std::fs::read_to_string(&path).unwrap();
        let done = apply(&path, &[pin("c", None)], Mode::Replace, "t2").unwrap();
        assert_eq!(done.plan.removed.len(), 2);
        assert_eq!(std::fs::read_to_string(done.backup.unwrap()).unwrap(), before);
        assert_eq!(super::super::startpins::load(&path).unwrap().pins, vec![pin("c", None)]);
        // a file that cannot be read may hold the user's pins: no copy, no write
        std::fs::write(&path, "{ not json").unwrap();
        assert!(apply(&path, &incoming, Mode::Replace, "t3").is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ not json");
        assert!(!path.with_extension("json.t3.bak").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn nothing_is_written_without_a_copy_and_an_empty_source_never_empties_the_list() {
        let dir = std::env::temp_dir().join(format!("rf-startimport-safe-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join(super::super::startpins::FILE);
        apply(&path, &[pin("a", None), pin("b", None)], Mode::Add, "t1").unwrap();
        let before = std::fs::read_to_string(&path).unwrap();
        // the copy cannot be made (a full disk): the list stays as it is
        let full = |_: &Path| Err(std::io::Error::other("no room"));
        assert!(apply_with(&path, &[pin("c", None)], Mode::Replace, full).is_err());
        assert!(apply_with(&path, &[pin("c", None)], Mode::Add, full).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
        // a source that read as empty: replacing is refused before anything is copied or written, adding changes nothing
        assert!(apply(&path, &[], Mode::Replace, "t2").is_err());
        assert!(!path.with_extension("json.t2.bak").exists());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
        assert_eq!(apply(&path, &[], Mode::Add, "t3").unwrap().plan.file.pins.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn windows_own_export_is_read_in_its_order_and_xml_is_not() {
        let text = "\u{feff}{\"pinnedList\":[{\"packagedAppId\":\"Vendor.Beta_abc!App\"},{\"desktopAppLink\":\"%APPDATA%\\\\Programs\\\\Alpha.lnk\"},{\"secondaryTile\":{\"tileId\":\"1\"}},{\"desktopAppId\":\"Vendor.Gamma\"}]}";
        assert_eq!(parse_export(text), Some(vec![Exported::Id("Vendor.Beta_abc!App".into()), Exported::Link(r"%APPDATA%\Programs\Alpha.lnk".into()), Exported::Id("Vendor.Gamma".into())]));
        assert_eq!(parse_export("<LayoutModificationTemplate />"), None);
        assert_eq!(parse_export("{}"), None);
    }

    #[test]
    fn a_shortcut_is_an_app_by_its_id_or_by_what_it_starts_and_never_by_its_name_alone() {
        let apps = vec![app("Tool", "VendorA.Tool"), app("Tool", "VendorB.Tool"), app("Alpha", "Vendor.Alpha"), app("Lone", "Vendor.Lone")];
        let link = Path::new(r"C:\Menu\Tool.lnk");
        let starts = |a: &App| match a.id.as_str() {
            "VendorA.Tool" => Some(PathBuf::from(r"C:\VendorA\tool.exe")),
            "VendorB.Tool" => Some(PathBuf::from(r"C:\VendorB\tool.exe")),
            "Vendor.Alpha" => Some(PathBuf::from(r"C:\Menu\Alpha.lnk")),
            _ => None,
        };
        // its AppUserModelID, in any case, whatever its name
        assert_eq!(app_of_link(link, Some("vendorb.tool"), None, &apps, |_| panic!("an id needs no look at the shell")), Some(1));
        // two apps of one name: the one that starts the shortcut's program
        assert_eq!(app_of_link(link, None, Some(r"c:\vendorb\TOOL.exe"), &apps, starts), Some(1));
        assert_eq!(app_of_link(link, None, Some(r"C:\VendorC\tool.exe"), &apps, starts), None, "the name fits twice and the program never");
        // an app that starts the shortcut itself
        assert_eq!(app_of_link(Path::new(r"C:\Menu\Alpha.lnk"), None, None, &apps, starts), Some(2));
        // the only app of that name, of which the shell does not say what it starts: not taken on its name
        assert_eq!(app_of_link(Path::new(r"C:\Menu\Lone.lnk"), None, Some(r"C:\Lone\lone.exe"), &apps, starts), None);
        // both apps of one name start the same program
        assert_eq!(app_of_link(link, None, Some(r"C:\Same\tool.exe"), &apps, |_| Some(PathBuf::from(r"C:\Same\tool.exe"))), None);
    }

    #[test]
    fn starts_file_is_the_one_with_the_highest_number() {
        let names = |n: &[&str]| n.iter().map(|s| s.to_string()).collect::<Vec<_>>().into_iter();
        assert_eq!(newest_start_file(names(&["start.bin", "Start2.bin", "88000530", "ProgrammableTilesAssets"])), Some("Start2.bin".into()));
        assert_eq!(newest_start_file(names(&["start.bin"])), Some("start.bin".into()));
        assert_eq!(newest_start_file(names(&["start10.bin", "start9.bin", "startx.bin", "start2.bin.bak"])), Some("start10.bin".into()));
        assert_eq!(newest_start_file(names(&["other.bin"])), None);
    }

    /// This PC's Start, read both ways: the counts, and what is left out and why. A look, not a check.
    #[test]
    #[ignore]
    fn windows_start_on_this_pc() {
        crate::shell::ensure_com();
        let apps = crate::apps::list().unwrap();
        let t = Instant::now();
        let tiles = read_start_file();
        println!("start file: {:?} tiles in {} ms", tiles.as_ref().map(Vec::len), t.elapsed().as_millis());
        if let Some(tiles) = tiles {
            let folders = tiles.iter().filter(|t| matches!(t, Tile::Folder { .. })).count();
            let (pins, skipped) = incoming(&Layout { tiles, folders: true }, &apps, "Folder");
            println!("  {folders} folders, {} pins found in All apps, {} left out", pins.len(), skipped.len());
            skipped.iter().for_each(|s| println!("    {:?}: {}", s.why, s.what));
        }
        let t = Instant::now();
        let flat = export().as_deref().and_then(parse_export).and_then(|p| exported_tiles(p, &apps));
        println!("export: {:?} pins in {} ms", flat.as_ref().map(Vec::len), t.elapsed().as_millis());
        if let Some(tiles) = flat {
            let (pins, skipped) = incoming(&Layout { tiles, folders: false }, &apps, "Folder");
            println!("  {} pins found in All apps, {} left out", pins.len(), skipped.len());
            skipped.iter().for_each(|s| println!("    {:?}: {}", s.why, s.what));
        }
    }
}
