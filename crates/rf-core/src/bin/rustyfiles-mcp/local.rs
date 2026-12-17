//! One connection per call. The app checks its own switch each time, including after a client has initialized.
use std::io::{self, Read, Write};
use std::time::Duration;
use serde_json::Value;

const OFF: &str = "Start rustyfiles and turn on Settings > Advanced > Allow read-only MCP access.";
const MAX_REPLY: u64 = 16 * 1024 * 1024;

pub fn ask(request: &str) -> Result<Value, &'static str> {
    let bytes = exchange(request).map_err(|_| OFF)?;
    if bytes.len() as u64 > MAX_REPLY {
        return Err("The window state exceeds 16 MiB. Reduce the selection and retry.");
    }
    let data: Value = serde_json::from_slice(&bytes).map_err(|_| "No valid reply from rustyfiles")?;
    if data["enabled"] == false {
        return Err(OFF);
    }
    if data.get("error").is_some() {
        return Err("rustyfiles could not answer. Check that the app and its name index are ready.");
    }
    Ok(data)
}

#[cfg(unix)]
fn exchange(request: &str) -> io::Result<Vec<u8>> {
    use std::{env, os::unix::net::UnixStream, path::PathBuf};
    let path = match env::var_os("RUSTYFILES_CONFIG_DIR") {
        Some(dir) => PathBuf::from(dir).join("mcp.sock"),
        None => {
            let home = env::var_os("HOME").ok_or(io::ErrorKind::NotFound)?;
            let path = PathBuf::from(home).join("Library/Application Support/rustyfiles/mcp.sock");
            if path.as_os_str().len() < 100 { path } else { env::temp_dir().join("rustyfiles-mcp.sock") }
        }
    };
    let mut socket = UnixStream::connect(path)?;
    socket.set_read_timeout(Some(Duration::from_secs(8)))?;
    socket.set_write_timeout(Some(Duration::from_secs(2)))?;
    socket.write_all(format!("{request}\n").as_bytes())?;
    let mut data = Vec::new();
    socket.take(MAX_REPLY + 1).read_to_end(&mut data)?;
    Ok(data)
}

#[cfg(windows)]
fn exchange(request: &str) -> io::Result<Vec<u8>> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use std::{env, fs::OpenOptions, ptr::null_mut, thread, time::Instant};

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn ProcessIdToSessionId(pid: u32, session: *mut u32) -> i32;
        fn PeekNamedPipe(pipe: *mut std::ffi::c_void, buf: *mut u8, size: u32, read: *mut u32, available: *mut u32, left: *mut u32) -> i32;
    }

    let mut session = 0;
    // SAFETY: the session output is a writable DWORD for the duration of this call.
    if unsafe { ProcessIdToSessionId(std::process::id(), &mut session) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let user = env::var("USERNAME").unwrap_or_default().to_lowercase();
    let path = format!(r"\\.\pipe\rustyfiles-state-{user}-{session}-mcp");
    let start = Instant::now();
    let mut pipe = loop {
        // SECURITY_SQOS_PRESENT | SECURITY_ANONYMOUS: the server cannot impersonate the assistant.
        match OpenOptions::new().read(true).write(true).security_qos_flags(0x0010_0000).open(&path) {
            Err(e) if e.raw_os_error() == Some(231) && start.elapsed() < Duration::from_secs(2) => thread::sleep(Duration::from_millis(20)),
            other => break other?,
        }
    };
    pipe.write_all(format!("{request}\n").as_bytes())?;
    let mut data = Vec::new();
    // Like rf-win's statepipe, only read available bytes so an unresponsive app cannot hang the client.
    while data.len() as u64 <= MAX_REPLY {
        if start.elapsed() > Duration::from_secs(8) {
            return Err(io::ErrorKind::TimedOut.into());
        }
        let mut available = 0;
        // SAFETY: pipe stays open throughout the peek. Only the valid 'available' output is requested.
        if unsafe { PeekNamedPipe(pipe.as_raw_handle(), null_mut(), 0, null_mut(), &mut available, null_mut()) } == 0 {
            break;
        }
        if available == 0 {
            thread::sleep(Duration::from_millis(5));
        } else {
            let mut buf = [0; 16384];
            let n = pipe.read(&mut buf[..(available as usize).min(16384)])?;
            if n == 0 { break }
            data.extend_from_slice(&buf[..n]);
        }
    }
    Ok(data)
}
