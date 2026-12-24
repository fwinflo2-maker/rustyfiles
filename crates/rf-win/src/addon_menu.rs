//! Local add-on menu requests. The client can supply an item, never a command.
//! A separate, versioned pipe keeps old copies from treating a request as a path.
use std::path::{Component, PathBuf, Prefix};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, ERROR_PIPE_CONNECTED, GetLastError, HANDLE, HLOCAL, LocalFree, POINT};
use windows::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX, ReadFile, WriteFile};
use windows::Win32::System::Pipes::*;
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetForegroundWindow, GetWindowThreadProcessId};
use windows::core::PCWSTR;
use crate::wide::wide;

#[derive(serde::Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub path: PathBuf,
    pub x: i32,
    pub y: i32,
    pub dir: bool,
    pub shift: bool,
}

pub struct Request {
    pub item: Item,
    pub reply: mpsc::Sender<u8>,
    pid: u32,
    expires: Instant,
}

impl Request {
    // Recheck after the UI handoff. Never pop a stale menu after a slow frame or focus change.
    pub fn current(&self) -> bool {
        let mut owner = 0;
        let mut at = POINT::default();
        unsafe {
            GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut owner));
            if GetCursorPos(&mut at).is_err() { return false }
        }
        self.pid == owner && Instant::now() < self.expires && self.item.x.abs_diff(at.x) <= 64 && self.item.y.abs_diff(at.y) <= 64
    }
}

pub fn focus_popup(hwnd: isize) {
    use windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::SetForegroundWindow};
    unsafe { let _ = SetForegroundWindow(HWND(hwnd as _)); }
}

fn decode(bytes: &[u8]) -> Option<Item> {
    let it: Item = serde_json::from_slice(bytes).ok()?;
    let mut parts = it.path.components();
    if !matches!(parts.next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
        || !it.path.is_absolute() || it.path.file_name().is_none()
        || parts.any(|p| matches!(p, Component::ParentDir))
        || it.path.to_str()?[2..].contains([':', '\0', '\r', '\n', '*', '?', '"', '<', '>', '|']) {
        return None;
    }
    Some(it)
}

fn receive(pipe: HANDLE, send: &impl Fn(Request)) -> Option<()> {
    let mut pid = 0;
    let mut session = 0;
    let expires = Instant::now() + Duration::from_millis(500);
    unsafe {
        GetNamedPipeClientProcessId(pipe, &mut pid).ok()?;
        GetNamedPipeClientSessionId(pipe, &mut session).ok()?;
        if session != crate::single_instance::session_id() { return None }
        let mut bytes = [0u8; 32768];
        let mut len = 0;
        loop {
            let mut ready = 0;
            PeekNamedPipe(pipe, None, 0, None, Some(&mut ready), None).ok()?;
            if Instant::now() >= expires || len + ready as usize > bytes.len() { return None }
            if ready == 0 {
                std::thread::sleep(Duration::from_millis(2));
                continue;
            }
            let mut n = 0;
            ReadFile(pipe, Some(&mut bytes[len..len + ready as usize]), Some(&mut n), None).ok()?;
            if n == 0 { return None }
            len += n as usize;
            if bytes[..len].contains(&b'\n') { break }
        }
        let (reply, rx) = mpsc::channel();
        let req = Request { item: decode(&bytes[..len])?, pid, expires, reply };
        if !req.current() { return None }
        send(req);
        // A means the UI claimed the request. Only an explicit F after this can trigger fallback.
        let mut claimed = false;
        loop {
            let b = if claimed {
                loop {
                    match rx.recv_timeout(Duration::from_millis(80)) {
                        Ok(b) => break b,
                        Err(mpsc::RecvTimeoutError::Disconnected) => break b'-',
                        Err(_) => {
                            let mut ready = 0;
                            PeekNamedPipe(pipe, None, 0, None, Some(&mut ready), None).ok()?;
                        }
                    }
                }
            } else { rx.recv_timeout(Duration::from_millis(750)).ok()? };
            let mut written = 0;
            WriteFile(pipe, Some(&[b]), Some(&mut written), None).ok()?;
            if written != 1 { return None }
            if b != b'A' {
                // Give the client a moment to acknowledge the last byte without a blocking flush.
                let end = Instant::now() + Duration::from_millis(300);
                while Instant::now() < end {
                    let mut ready = 0;
                    if PeekNamedPipe(pipe, None, 0, None, Some(&mut ready), None).is_err() || ready != 0 { break }
                    std::thread::sleep(Duration::from_millis(4));
                }
                return Some(());
            }
            claimed = true;
        }
    }
}

pub fn serve(name: String, send: impl Fn(Request) + Send + 'static) {
    let _ = std::thread::Builder::new().name("rf-addon-menu".into()).spawn(move || {
        if crate::single_instance::elevation_of(None) != Some(false) { return }
        let Some(sid) = crate::dock::startuser::current_sid() else { return };
        let text = wide(format!("D:P(A;;GA;;;{sid})"));
        let mut sd = PSECURITY_DESCRIPTOR::default();
        let name = wide(format!(r"\\.\pipe\rustyfiles-menu-v1-{}-{name}", crate::single_instance::session_id()));
        unsafe {
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(PCWSTR(text.as_ptr()), SDDL_REVISION_1, &mut sd, None).is_err() { return }
            let attrs = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd.0, bInheritHandle: false.into() };
            let pipe = CreateNamedPipeW(PCWSTR(name.as_ptr()), PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, 1, 64, 32768, 0, Some(&attrs));
            let _ = LocalFree(Some(HLOCAL(sd.0)));
            if pipe.is_invalid() { return }
            loop {
                if ConnectNamedPipe(pipe, None).is_err() && GetLastError() != ERROR_PIPE_CONNECTED {
                    let _ = CloseHandle(pipe);
                    return;
                }
                receive(pipe, &send);
                let _ = DisconnectNamedPipe(pipe);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_direct_local_item_requests() {
        let request = |p: &str| serde_json::json!({"path":p,"x":-45,"y":40,"dir":false,"shift":false});
        for p in [r"C:\Apps\A & B.lnk",r"D:\Games\Valheim.url",r"C:\文書\A folder"] {
            assert_eq!(decode(request(p).to_string().as_bytes()).unwrap().path, PathBuf::from(p));
        }
        for p in [r"\\server\share\file",r"\\?\C:\test",r"\\.\pipe\test",r"C:\",r"relative",r"C:\x\..\file","C:\\x\0.exe",r"C:\f:stream"] {
            assert!(decode(request(p).to_string().as_bytes()).is_none(), "{p}");
        }
        let mut v = request(r"C:\a.txt");
        v["command"] = "delete".into();
        assert!(decode(v.to_string().as_bytes()).is_none());
    }
}
