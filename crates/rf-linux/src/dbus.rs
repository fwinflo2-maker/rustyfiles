//! Minimal D-Bus session bus wire client for Linux desktop integrations (zero extra dependencies).
//!
//! Used for KDE/Unity taskbar progress (`com.canonical.Unity.LauncherEntry.Update`) and
//! freedesktop `org.freedesktop.FileManager1` ("Show in folder", #5412). All I/O runs on
//! dedicated background threads so nothing blocks the UI thread.

use std::io::{self, Read, Write};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::Duration;

const MSG_METHOD_CALL: u8 = 1;
const MSG_ERROR: u8 = 3;
const MSG_SIGNAL: u8 = 4;

const HDR_PATH: u8 = 1;
const HDR_INTERFACE: u8 = 2;
const HDR_MEMBER: u8 = 3;
const HDR_REPLY_SERIAL: u8 = 5;
const HDR_DESTINATION: u8 = 6;
const HDR_SIGNATURE: u8 = 8;

const FLAG_NO_REPLY_EXPECTED: u8 = 0x01;

const MAX_HEADER_BYTES: usize = 1 << 20;
const MAX_BODY_BYTES: usize = 16 << 20;

/// Parsed session bus endpoint from `DBUS_SESSION_BUS_ADDRESS` or `$XDG_RUNTIME_DIR/bus`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BusAddress {
    Path(PathBuf),
    Abstract(Vec<u8>),
}

pub(crate) fn parse_bus_address(raw: &str) -> Option<BusAddress> {
    for entry in raw.split(';') {
        let Some(params) = entry.trim().strip_prefix("unix:") else { continue };
        for kv in params.split(',') {
            if let Some(val) = kv.strip_prefix("path=") {
                let bytes = unescape_addr(val)?;
                if !bytes.is_empty() && !bytes.contains(&0) {
                    use std::os::unix::ffi::OsStringExt;
                    return Some(BusAddress::Path(PathBuf::from(std::ffi::OsString::from_vec(bytes))));
                }
            } else if let Some(val) = kv.strip_prefix("abstract=") {
                let bytes = unescape_addr(val)?;
                if !bytes.is_empty() {
                    return Some(BusAddress::Abstract(bytes));
                }
            }
        }
    }
    None
}

fn unescape_addr(s: &str) -> Option<Vec<u8>> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hi = hex_nibble(*b.get(i + 1)?)?;
            let lo = hex_nibble(*b.get(i + 2)?)?;
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    Some(out)
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn session_bus_address() -> Option<BusAddress> {
    if let Ok(addr) = std::env::var("DBUS_SESSION_BUS_ADDRESS")
        && let Some(parsed) = parse_bus_address(&addr)
    {
        return Some(parsed);
    }
    let dir = std::env::var_os("XDG_RUNTIME_DIR")?;
    let path = PathBuf::from(dir).join("bus");
    path.exists().then_some(BusAddress::Path(path))
}

fn connect_address(addr: &BusAddress) -> io::Result<UnixStream> {
    match addr {
        BusAddress::Path(p) => UnixStream::connect(p),
        BusAddress::Abstract(name) => {
            let sa = SocketAddr::from_abstract_name(name)?;
            UnixStream::connect_addr(&sa)
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// D-Bus wire encoding (little-endian v1)
// ---------------------------------------------------------------------------------------------------------------------

#[derive(Default)]
pub(crate) struct Writer {
    buf: Vec<u8>,
}

impl Writer {
    pub(crate) fn new() -> Self {
        Self { buf: Vec::with_capacity(128) }
    }

    pub(crate) fn pad(&mut self, align: usize) {
        let rem = self.buf.len() % align;
        if rem != 0 {
            self.buf.resize(self.buf.len() + (align - rem), 0);
        }
    }

    pub(crate) fn u8(&mut self, v: u8) {
        self.buf.push(v);
    }

    pub(crate) fn bool(&mut self, v: bool) {
        self.u32(u32::from(v));
    }

    pub(crate) fn u32(&mut self, v: u32) {
        self.pad(4);
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub(crate) fn f64(&mut self, v: f64) {
        self.pad(8);
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub(crate) fn string(&mut self, s: &str) {
        self.u32(s.len() as u32);
        self.buf.extend_from_slice(s.as_bytes());
        self.buf.push(0);
    }

    pub(crate) fn signature(&mut self, s: &str) {
        self.u8(s.len() as u8);
        self.buf.extend_from_slice(s.as_bytes());
        self.buf.push(0);
    }

    /// Writes an array whose element alignment is `elem_align`, filling in the byte length automatically.
    pub(crate) fn array(&mut self, elem_align: usize, f: impl FnOnce(&mut Self)) {
        self.pad(4);
        let len_pos = self.buf.len();
        self.buf.extend_from_slice(&0u32.to_le_bytes());
        self.pad(elem_align);
        let start = self.buf.len();
        f(self);
        let byte_len = (self.buf.len() - start) as u32;
        self.buf[len_pos..len_pos + 4].copy_from_slice(&byte_len.to_le_bytes());
    }

    pub(crate) fn into_bytes(self) -> Vec<u8> {
        self.buf
    }
}

pub(crate) enum HeaderField<'a> {
    Path(&'a str),
    Interface(&'a str),
    Member(&'a str),
    #[cfg(test)]
    ReplySerial(u32),
    Destination(&'a str),
    Signature(&'a str),
}

pub(crate) fn encode_message(msg_type: u8, flags: u8, serial: u32, fields: &[HeaderField<'_>], body: &[u8]) -> Vec<u8> {
    let mut w = Writer::new();
    w.u8(b'l');
    w.u8(msg_type);
    w.u8(flags);
    w.u8(1);
    w.u32(body.len() as u32);
    w.u32(serial);
    w.array(8, |w| {
        for field in fields {
            w.pad(8);
            match field {
                HeaderField::Path(s) => {
                    w.u8(HDR_PATH);
                    w.signature("o");
                    w.string(s);
                }
                HeaderField::Interface(s) => {
                    w.u8(HDR_INTERFACE);
                    w.signature("s");
                    w.string(s);
                }
                HeaderField::Member(s) => {
                    w.u8(HDR_MEMBER);
                    w.signature("s");
                    w.string(s);
                }
                #[cfg(test)]
                HeaderField::ReplySerial(n) => {
                    w.u8(HDR_REPLY_SERIAL);
                    w.signature("u");
                    w.u32(*n);
                }
                HeaderField::Destination(s) => {
                    w.u8(HDR_DESTINATION);
                    w.signature("s");
                    w.string(s);
                }
                HeaderField::Signature(s) => {
                    w.u8(HDR_SIGNATURE);
                    w.signature("g");
                    w.signature(s);
                }
            }
        }
    });
    w.pad(8);
    let mut bytes = w.into_bytes();
    bytes.extend_from_slice(body);
    bytes
}

// ---------------------------------------------------------------------------------------------------------------------
// D-Bus wire decoding
// ---------------------------------------------------------------------------------------------------------------------

pub(crate) struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
    le: bool,
}

impl<'a> Reader<'a> {
    pub(crate) fn new(buf: &'a [u8], le: bool) -> Self {
        Self { buf, pos: 0, le }
    }

    pub(crate) fn pad(&mut self, align: usize) -> Option<()> {
        let rem = self.pos % align;
        if rem != 0 {
            let next = self.pos.checked_add(align - rem)?;
            if next > self.buf.len() {
                return None;
            }
            self.pos = next;
        }
        Some(())
    }

    pub(crate) fn u8(&mut self) -> Option<u8> {
        let v = *self.buf.get(self.pos)?;
        self.pos += 1;
        Some(v)
    }

    pub(crate) fn u32(&mut self) -> Option<u32> {
        self.pad(4)?;
        let bytes: [u8; 4] = self.buf.get(self.pos..self.pos + 4)?.try_into().ok()?;
        self.pos += 4;
        Some(if self.le { u32::from_le_bytes(bytes) } else { u32::from_be_bytes(bytes) })
    }

    pub(crate) fn string(&mut self) -> Option<&'a str> {
        let len = self.u32()? as usize;
        let end = self.pos.checked_add(len)?;
        let s = std::str::from_utf8(self.buf.get(self.pos..end)?).ok()?;
        // Trailing NUL byte required by the D-Bus wire spec.
        if *self.buf.get(end)? != 0 {
            return None;
        }
        self.pos = end + 1;
        Some(s)
    }

    pub(crate) fn signature(&mut self) -> Option<&'a str> {
        let len = self.u8()? as usize;
        let end = self.pos.checked_add(len)?;
        let s = std::str::from_utf8(self.buf.get(self.pos..end)?).ok()?;
        if *self.buf.get(end)? != 0 {
            return None;
        }
        self.pos = end + 1;
        Some(s)
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Message {
    pub msg_type: u8,
    pub reply_serial: Option<u32>,
    #[cfg(test)]
    pub serial: u32,
    #[cfg(test)]
    pub path: Option<String>,
    #[cfg(test)]
    pub interface: Option<String>,
    #[cfg(test)]
    pub member: Option<String>,
    #[cfg(test)]
    pub signature: Option<String>,
    #[cfg(test)]
    pub body: Vec<u8>,
}

pub(crate) fn read_message(r: &mut impl Read) -> io::Result<Message> {
    let mut fixed = [0u8; 16];
    r.read_exact(&mut fixed)?;
    let le = match fixed[0] {
        b'l' => true,
        b'B' => false,
        _ => return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid D-Bus endianness")),
    };
    let msg_type = fixed[1];
    if fixed[3] != 1 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "unsupported D-Bus protocol version"));
    }
    let read_u32 = |b: [u8; 4]| if le { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) };
    let body_len = read_u32([fixed[4], fixed[5], fixed[6], fixed[7]]) as usize;
    let _serial = read_u32([fixed[8], fixed[9], fixed[10], fixed[11]]);
    let fields_len = read_u32([fixed[12], fixed[13], fixed[14], fixed[15]]) as usize;
    if fields_len > MAX_HEADER_BYTES || body_len > MAX_BODY_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "D-Bus message exceeds size limit"));
    }
    let header_unpadded = 16 + fields_len;
    let header_pad = (8 - (header_unpadded % 8)) % 8;
    let mut fields_and_pad = vec![0u8; fields_len + header_pad];
    r.read_exact(&mut fields_and_pad)?;
    let mut body = vec![0u8; body_len];
    r.read_exact(&mut body)?;

    let mut _path = None;
    let mut _interface = None;
    let mut _member = None;
    let mut reply_serial = None;
    let mut _signature = None;

    // Header field positions start at offset 16 (already 8-byte aligned), so relative offsets align identically.
    let mut hr = Reader::new(&fields_and_pad[..fields_len], le);
    while hr.pos < fields_len {
        let Some(()) = hr.pad(8) else { break };
        if hr.pos >= fields_len {
            break;
        }
        let Some(code) = hr.u8() else { break };
        let Some(sig) = hr.signature() else { break };
        match (code, sig) {
            (HDR_PATH, "o") => _path = hr.string().map(str::to_string),
            (HDR_INTERFACE, "s") => _interface = hr.string().map(str::to_string),
            (HDR_MEMBER, "s") => _member = hr.string().map(str::to_string),
            (HDR_REPLY_SERIAL, "u") => reply_serial = hr.u32(),
            (HDR_SIGNATURE, "g") => _signature = hr.signature().map(str::to_string),
            // Skip any other standard header field (`ERROR_NAME`, `DESTINATION`, `SENDER`, `UNIX_FDS`, ...).
            (_, "s" | "o") => {
                if hr.string().is_none() {
                    break;
                }
            }
            (_, "g") => {
                if hr.signature().is_none() {
                    break;
                }
            }
            (_, "u") => {
                if hr.u32().is_none() {
                    break;
                }
            }
            (_, "y") => {
                if hr.u8().is_none() {
                    break;
                }
            }
            _ => break,
        }
    }

    Ok(Message {
        msg_type,
        reply_serial,
        #[cfg(test)]
        serial: _serial,
        #[cfg(test)]
        path: _path,
        #[cfg(test)]
        interface: _interface,
        #[cfg(test)]
        member: _member,
        #[cfg(test)]
        signature: _signature,
        #[cfg(test)]
        body,
    })
}

// ---------------------------------------------------------------------------------------------------------------------
// Session bus connection + SASL EXTERNAL handshake
// ---------------------------------------------------------------------------------------------------------------------

pub(crate) struct SessionBus {
    pub(crate) stream: UnixStream,
    next_serial: u32,
}

impl SessionBus {
    pub(crate) fn connect() -> io::Result<Self> {
        let addr = session_bus_address().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no D-Bus session bus address"))?;
        let stream = connect_address(&addr)?;
        Self::handshake(stream)
    }

    pub(crate) fn handshake(mut stream: UnixStream) -> io::Result<Self> {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));
        let uid = unsafe { libc::getuid() }.to_string();
        let uid_hex: String = uid.bytes().map(|b| format!("{b:02x}")).collect();
        let auth = format!("\0AUTH EXTERNAL {uid_hex}\r\n");
        stream.write_all(auth.as_bytes())?;
        stream.flush()?;

        let line = read_crlf_line(&mut stream)?;
        if !line.starts_with("OK ") {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, format!("D-Bus auth failed: {line}")));
        }
        stream.write_all(b"BEGIN\r\n")?;
        stream.flush()?;

        let mut bus = Self { stream, next_serial: 1 };
        let hello_serial = bus.send_call("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "Hello", None, &[])?;
        bus.wait_reply(hello_serial)?;
        Ok(bus)
    }

    pub(crate) fn next_serial(&mut self) -> u32 {
        let s = self.next_serial;
        self.next_serial = self.next_serial.wrapping_add(1).max(1);
        s
    }

    pub(crate) fn send_call(
        &mut self,
        dest: &str,
        path: &str,
        iface: &str,
        member: &str,
        sig: Option<&str>,
        body: &[u8],
    ) -> io::Result<u32> {
        let serial = self.next_serial();
        let mut fields = vec![
            HeaderField::Path(path),
            HeaderField::Interface(iface),
            HeaderField::Member(member),
            HeaderField::Destination(dest),
        ];
        if let Some(s) = sig {
            fields.push(HeaderField::Signature(s));
        }
        let msg = encode_message(MSG_METHOD_CALL, 0, serial, &fields, body);
        self.stream.write_all(&msg)?;
        self.stream.flush()?;
        Ok(serial)
    }

    pub(crate) fn send_signal(&mut self, path: &str, iface: &str, member: &str, sig: &str, body: &[u8]) -> io::Result<()> {
        let serial = self.next_serial();
        let fields = [
            HeaderField::Path(path),
            HeaderField::Interface(iface),
            HeaderField::Member(member),
            HeaderField::Signature(sig),
        ];
        let msg = encode_message(MSG_SIGNAL, FLAG_NO_REPLY_EXPECTED, serial, &fields, body);
        self.stream.write_all(&msg)?;
        self.stream.flush()
    }

    pub(crate) fn wait_reply(&mut self, serial: u32) -> io::Result<Message> {
        loop {
            let msg = read_message(&mut self.stream)?;
            if msg.reply_serial == Some(serial) {
                if msg.msg_type == MSG_ERROR {
                    return Err(io::Error::other("D-Bus method call returned an error"));
                }
                return Ok(msg);
            }
        }
    }
}

fn read_crlf_line(r: &mut impl Read) -> io::Result<String> {
    let mut out = Vec::with_capacity(64);
    let mut byte = [0u8; 1];
    while out.len() < 4096 {
        r.read_exact(&mut byte)?;
        out.push(byte[0]);
        if out.ends_with(b"\r\n") {
            out.truncate(out.len() - 2);
            return String::from_utf8(out).map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "non-UTF8 SASL reply"));
        }
    }
    Err(io::Error::new(io::ErrorKind::InvalidData, "SASL line too long"))
}

// ---------------------------------------------------------------------------------------------------------------------
// Taskbar progress over com.canonical.Unity.LauncherEntry.Update (KDE Plasma, GNOME Dock, Plank)
// ---------------------------------------------------------------------------------------------------------------------

pub mod taskbar_progress {
    use super::*;

    const OBJECT_PATH: &str = "/com/rustyfiles/linux";
    const INTERFACE: &str = "com.canonical.Unity.LauncherEntry";
    const MEMBER: &str = "Update";
    const APP_URI: &str = "application://com.rustyfiles.linux.desktop";

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub enum State {
        None,
        Busy,
        Normal(f32),
        Paused(f32),
        Error(f32),
    }

    struct Pending {
        state: Option<State>,
    }

    static STARTED: AtomicBool = AtomicBool::new(false);
    static QUEUE: OnceLock<(Mutex<Pending>, Condvar)> = OnceLock::new();

    /// Reports the running file operations' progress to the Linux desktop taskbar/dock.
    ///
    /// Lazily connects on a background thread only after the first active operation so startup
    /// pays zero threads, sockets or D-Bus round-trips while idle.
    pub fn set(_hwnd: isize, state: State) {
        if state == State::None && !STARTED.load(Ordering::Acquire) {
            return;
        }
        let q = QUEUE.get_or_init(|| (Mutex::new(Pending { state: None }), Condvar::new()));
        {
            let mut lock = q.0.lock().unwrap_or_else(|e| e.into_inner());
            lock.state = Some(state);
        }
        if !STARTED.swap(true, Ordering::AcqRel) {
            let _ = std::thread::Builder::new().name("rf-taskbar-dbus".into()).spawn(worker_loop);
        }
        q.1.notify_one();
    }

    fn worker_loop() {
        let Some(q) = QUEUE.get() else { return };
        let mut bus: Option<SessionBus> = None;
        loop {
            let state = {
                let mut lock = q.0.lock().unwrap_or_else(|e| e.into_inner());
                while lock.state.is_none() {
                    lock = q.1.wait(lock).unwrap_or_else(|e| e.into_inner());
                }
                lock.state.take().unwrap()
            };
            if bus.is_none() {
                match SessionBus::connect() {
                    Ok(conn) => bus = Some(conn),
                    Err(e) => {
                        log::debug!("taskbar_progress: session bus unavailable ({e})");
                        continue;
                    }
                }
            }
            let body = encode_unity_update(APP_URI, state);
            if let Some(conn) = bus.as_mut()
                && conn.send_signal(OBJECT_PATH, INTERFACE, MEMBER, "sa{sv}", &body).is_err()
            {
                // Drop broken connection so the next update retries once cleanly.
                bus = None;
            }
        }
    }

    pub(crate) fn encode_unity_update(app_uri: &str, state: State) -> Vec<u8> {
        let (visible, progress, urgent) = match state {
            State::None => (false, 0.0f64, false),
            State::Busy => (true, 0.0f64, false),
            State::Normal(v) | State::Paused(v) => (true, f64::from(v.clamp(0.0, 1.0)), false),
            State::Error(v) => (true, f64::from(v.clamp(0.0, 1.0)), true),
        };
        let mut w = Writer::new();
        w.string(app_uri);
        w.array(8, |w| {
            // progress-visible: bool
            w.pad(8);
            w.string("progress-visible");
            w.signature("b");
            w.bool(visible);
            if visible {
                // progress: double in [0.0, 1.0]
                w.pad(8);
                w.string("progress");
                w.signature("d");
                w.f64(progress);
            }
            // urgent: bool (highlights the taskbar entry on unseen failure, clears when none)
            w.pad(8);
            w.string("urgent");
            w.signature("b");
            w.bool(urgent);
        });
        w.into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn parses_unix_path_and_abstract_bus_addresses() {
        assert_eq!(
            parse_bus_address("unix:path=/run/user/1000/bus"),
            Some(BusAddress::Path(PathBuf::from("/run/user/1000/bus")))
        );
        assert_eq!(
            parse_bus_address("unix:path=/tmp/my%20bus,guid=abcd"),
            Some(BusAddress::Path(PathBuf::from("/tmp/my bus")))
        );
        assert_eq!(
            parse_bus_address("tcp:host=127.0.0.1;unix:abstract=/tmp/dbus-abc,guid=1234"),
            Some(BusAddress::Abstract(b"/tmp/dbus-abc".to_vec()))
        );
        assert_eq!(parse_bus_address("unix:path=/tmp/bad%00bus"), None);
        assert_eq!(parse_bus_address("tcp:host=127.0.0.1"), None);
    }

    #[test]
    fn unity_launcher_entry_signal_matches_dbus_wire_alignment() {
        let body = taskbar_progress::encode_unity_update(
            "application://com.rustyfiles.linux.desktop",
            taskbar_progress::State::Normal(0.5),
        );
        let wire = encode_message(
            MSG_SIGNAL,
            FLAG_NO_REPLY_EXPECTED,
            7,
            &[
                HeaderField::Path("/com/rustyfiles/linux"),
                HeaderField::Interface("com.canonical.Unity.LauncherEntry"),
                HeaderField::Member("Update"),
                HeaderField::Signature("sa{sv}"),
            ],
            &body,
        );
        // Header + body round-trips cleanly through our decoder.
        let msg = read_message(&mut Cursor::new(&wire)).unwrap();
        assert_eq!(msg.msg_type, MSG_SIGNAL);
        assert_eq!(msg.serial, 7);
        assert_eq!(msg.path.as_deref(), Some("/com/rustyfiles/linux"));
        assert_eq!(msg.interface.as_deref(), Some("com.canonical.Unity.LauncherEntry"));
        assert_eq!(msg.member.as_deref(), Some("Update"));
        assert_eq!(msg.signature.as_deref(), Some("sa{sv}"));

        // Verify the body's sa{sv} encoding byte-by-byte: app_uri, dict array length, 3 entries.
        let mut r = Reader::new(&msg.body, true);
        assert_eq!(r.string(), Some("application://com.rustyfiles.linux.desktop"));
        let dict_len = r.u32().unwrap() as usize;
        r.pad(8).unwrap();
        let dict_end = r.pos + dict_len;
        assert_eq!(dict_end, msg.body.len());

        r.pad(8).unwrap();
        assert_eq!(r.string(), Some("progress-visible"));
        assert_eq!(r.signature(), Some("b"));
        assert_eq!(r.u32(), Some(1));

        r.pad(8).unwrap();
        assert_eq!(r.string(), Some("progress"));
        assert_eq!(r.signature(), Some("d"));
        r.pad(8).unwrap();
        let prog = f64::from_le_bytes(msg.body[r.pos..r.pos + 8].try_into().unwrap());
        assert!((prog - 0.5).abs() < 1e-12);
        r.pos += 8;

        r.pad(8).unwrap();
        assert_eq!(r.string(), Some("urgent"));
        assert_eq!(r.signature(), Some("b"));
        assert_eq!(r.u32(), Some(0));
        assert_eq!(r.pos, dict_end);
    }

    #[test]
    fn unity_none_hides_progress_and_error_sets_urgent() {
        let none_body = taskbar_progress::encode_unity_update("application://x.desktop", taskbar_progress::State::None);
        let mut r = Reader::new(&none_body, true);
        assert_eq!(r.string(), Some("application://x.desktop"));
        let len = r.u32().unwrap() as usize;
        r.pad(8).unwrap();
        let end = r.pos + len;
        r.pad(8).unwrap();
        assert_eq!(r.string(), Some("progress-visible"));
        assert_eq!(r.signature(), Some("b"));
        assert_eq!(r.u32(), Some(0));
        r.pad(8).unwrap();
        assert_eq!(r.string(), Some("urgent"));
        assert_eq!(r.signature(), Some("b"));
        assert_eq!(r.u32(), Some(0));
        assert_eq!(r.pos, end);

        let err_body = taskbar_progress::encode_unity_update("application://x.desktop", taskbar_progress::State::Error(1.5));
        let mut r = Reader::new(&err_body, true);
        assert_eq!(r.string(), Some("application://x.desktop"));
        let _ = r.u32().unwrap();
        r.pad(8).unwrap();
        r.pad(8).unwrap();
        assert_eq!(r.string(), Some("progress-visible"));
        assert_eq!(r.signature(), Some("b"));
        assert_eq!(r.u32(), Some(1));
        r.pad(8).unwrap();
        assert_eq!(r.string(), Some("progress"));
        assert_eq!(r.signature(), Some("d"));
        r.pad(8).unwrap();
        let prog = f64::from_le_bytes(err_body[r.pos..r.pos + 8].try_into().unwrap());
        assert!((prog - 1.0).abs() < 1e-12, "clamped to 1.0");
        r.pos += 8;
        r.pad(8).unwrap();
        assert_eq!(r.string(), Some("urgent"));
        assert_eq!(r.signature(), Some("b"));
        assert_eq!(r.u32(), Some(1));
    }

    #[test]
    fn handshake_and_signal_round_trip_over_unix_socket() {
        let (client, mut server) = UnixStream::pair().unwrap();
        let server_thread = std::thread::spawn(move || {
            // Read leading NUL + AUTH EXTERNAL <hex>
            let mut nul = [0u8; 1];
            server.read_exact(&mut nul).unwrap();
            assert_eq!(nul[0], 0);
            let auth = read_crlf_line(&mut server).unwrap();
            assert!(auth.starts_with("AUTH EXTERNAL "));
            server.write_all(b"OK 0123456789abcdef0123456789abcdef\r\n").unwrap();
            let begin = read_crlf_line(&mut server).unwrap();
            assert_eq!(begin, "BEGIN");
            // Handle Hello
            let hello = read_message(&mut server).unwrap();
            assert_eq!(hello.member.as_deref(), Some("Hello"));
            let mut bw = Writer::new();
            bw.string(":1.99");
            let reply = encode_message(
                2,
                0,
                1,
                &[HeaderField::ReplySerial(hello.serial), HeaderField::Signature("s")],
                &bw.into_bytes(),
            );
            server.write_all(&reply).unwrap();
            // Receive the Unity LauncherEntry signal
            let sig = read_message(&mut server).unwrap();
            assert_eq!(sig.msg_type, MSG_SIGNAL);
            assert_eq!(sig.interface.as_deref(), Some("com.canonical.Unity.LauncherEntry"));
            assert_eq!(sig.member.as_deref(), Some("Update"));
        });
        let mut bus = SessionBus::handshake(client).unwrap();
        let body = taskbar_progress::encode_unity_update(
            "application://com.rustyfiles.linux.desktop",
            taskbar_progress::State::Normal(0.25),
        );
        bus.send_signal("/com/rustyfiles/linux", "com.canonical.Unity.LauncherEntry", "Update", "sa{sv}", &body).unwrap();
        server_thread.join().unwrap();
    }
}
