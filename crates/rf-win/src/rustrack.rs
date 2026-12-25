//! The RustRack add-on's window inside ours (`ALEXEXE420/RustRack`, a manager for Linux servers). The add-on stays a program of its
//! own with its own window; it takes that window's frame off when asked to, and this module lays it over the page's place, as
//! `preview_host` does with a preview handler's window.
//!
//! TALKING. RustRack serves a pipe of the user's; each line is one JSON object. We send wishes (`dock`, `hide`, `upload`), it answers
//! with its state (`{"place":"own"|"docked"|"hidden","window":<hwnd>,"servers":[{"id","name"}]}`) at once and after each change.
//!
//! NOTHING OF IT RUNS ON THE INTERFACE THREAD. An owned window of another program ties the two programs' input together, and a call
//! about its window can wait for that program. So every call is made by one worker ([`place`], [`hide`]), and a RustRack that hangs
//! holds up that worker only.

use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::Deserialize;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient};
use windows::Win32::Foundation::{ERROR_PIPE_BUSY, HANDLE, HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::{
    GW_OWNER, GWLP_HWNDPARENT, GetForegroundWindow, GetWindow, GetWindowRect, HWND_TOP, IsIconic, IsWindow, SET_WINDOW_POS_FLAGS, SW_HIDE, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE,
    SWP_NOOWNERZORDER, SWP_NOZORDER, SWP_SHOWWINDOW, SetWindowLongPtrW, SetWindowPos, ShowWindowAsync,
};

/// How long a RustRack that was just started may take to serve its pipe.
const START: Duration = Duration::from_secs(20);

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    /// A window of its own on the desktop.
    #[default]
    Own,
    Docked,
    /// Ours, but not shown now.
    Hidden,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Server {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct State {
    pub place: Place,
    pub window: isize,
    #[serde(default)]
    pub servers: Vec<Server>,
}

pub enum Event {
    State(State),
    /// It ended, or it never answered (with the reason).
    Gone(Option<String>),
}

/// The way to a running RustRack. Dropped, RustRack takes it that rustyfiles has ended.
#[derive(Clone)]
pub struct Link(tokio::sync::mpsc::UnboundedSender<String>);

impl Link {
    fn say(&self, wish: serde_json::Value) {
        let _ = self.0.send(format!("{wish}\n"));
    }

    /// `look`: our `look.json`, which it follows while it is docked. `take`: also when it is a window of its own now (the user asked for it here).
    pub fn dock(&self, look: Option<&Path>, take: bool) {
        self.say(serde_json::json!({ "do": "dock", "look": look, "take": take }));
    }

    pub fn hide(&self) {
        self.say(serde_json::json!({ "do": "hide" }));
    }

    /// RustRack signs in to `server` when it has to, and asks the user there for the folder: nothing is sent before that.
    pub fn upload(&self, server: &str, files: &[PathBuf]) {
        self.say(serde_json::json!({ "do": "upload", "server": server, "files": files }));
    }
}

fn runtime() -> &'static tokio::runtime::Runtime {
    static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RT.get_or_init(|| tokio::runtime::Builder::new_multi_thread().worker_threads(1).thread_name("rf-rustrack").enable_all().build().expect("tokio runtime"))
}

/// RustRack's own name for the pipe; the suffix keeps its test copies apart.
fn pipe_name() -> String {
    let user: String = std::env::var("USERNAME").unwrap_or_default().chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
    format!(r"\\.\pipe\rustrack-fenster-{user}{}", std::env::var("RUSTRACK_MCP_SUFFIX").unwrap_or_default())
}

async fn open_pipe() -> Option<NamedPipeClient> {
    for _ in 0..20 {
        match ClientOptions::new().open(pipe_name()) {
            // (another user's program could serve a pipe of this name and be told the names of the user's files)
            Ok(p) => return crate::single_instance::server_is_this_user(HANDLE(p.as_raw_handle())).then_some(p),
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32) => tokio::time::sleep(Duration::from_millis(50)).await,
            Err(_) => return None,
        }
    }
    None
}

/// Reaches the RustRack that runs, or starts `exe` for us (without a window until it is placed). `on` is called on a thread of its
/// own; [`Event::Gone`] is the last call. The wishes sent through the link meanwhile wait for the connection.
pub fn connect(exe: PathBuf, on: impl Fn(Event) + Send + 'static) -> Link {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    runtime().spawn(async move {
        let mut pipe = open_pipe().await;
        if pipe.is_none() {
            if let Err(e) = std::process::Command::new(&exe).arg("--docked").spawn() {
                return on(Event::Gone(Some(format!("{}: {e}", exe.display()))));
            }
            let until = Instant::now() + START;
            while pipe.is_none() && Instant::now() < until {
                tokio::time::sleep(Duration::from_millis(60)).await;
                pipe = open_pipe().await;
            }
        }
        let Some(pipe) = pipe else { return on(Event::Gone(Some("RustRack: timeout".into()))) };
        let (r, mut w) = tokio::io::split(pipe);
        let mut lines = BufReader::new(r).lines();
        loop {
            tokio::select! {
                line = lines.next_line() => match line {
                    Ok(Some(l)) => if let Ok(s) = serde_json::from_str(&l) {
                        on(Event::State(s));
                    },
                    _ => break,
                },
                wish = rx.recv() => match wish {
                    Some(t) => if w.write_all(t.as_bytes()).await.is_err() {
                        break;
                    },
                    None => break,
                }
            }
        }
        on(Event::Gone(None));
    });
    Link(tx)
}

/// The servers a RustRack that does not run would show: it prints their ids and names. Blocking (a process start).
pub fn servers(exe: &Path) -> Vec<Server> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new(exe).arg("--servers").creation_flags(CREATE_NO_WINDOW).output();
    out.ok().and_then(|o| serde_json::from_slice(&o.stdout).ok()).unwrap_or_default()
}

// ------------------------------------------------------------------ the window over the page

enum Job {
    Place { hwnd: isize, owner: isize, rect: [i32; 4] },
    /// Off `owner`; the sender is told when that is done.
    Hide { hwnd: isize, owner: isize, done: Sender<()> },
}

fn worker() -> Sender<Job> {
    static TX: OnceLock<Mutex<Sender<Job>>> = OnceLock::new();
    TX.get_or_init(|| {
        let (tx, rx) = channel();
        let _ = std::thread::Builder::new().name("rf-rustrack-win".into()).spawn(move || work(rx));
        Mutex::new(tx)
    })
    .lock()
    .unwrap_or_else(|e| e.into_inner())
    .clone()
}

/// How often, and how many times, a window just placed is looked at again: on a monitor with another scale it takes the size Windows
/// proposes for that scale, a moment after it was given ours.
const LOOK: Duration = Duration::from_millis(60);
const LOOKS: u32 = 10;

fn put(h: HWND, after: Option<HWND>, [l, t, r, b]: [i32; 4], flags: SET_WINDOW_POS_FLAGS) {
    // SAFETY: plain window calls; a handle that is gone makes them fail. Async: RustRack's thread may be busy.
    unsafe {
        let _ = SetWindowPos(h, after, l, t, (r - l).max(1), (b - t).max(1), flags | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS);
    }
}

/// Asked, not remembered: RustRack takes itself off when it goes back to the desktop.
fn owned_by(h: HWND, owner: isize) -> bool {
    // SAFETY: a plain read; it fails for a window without an owner.
    unsafe { GetWindow(h, GW_OWNER) }.is_ok_and(|o| o.0 as isize == owner)
}

fn work(rx: Receiver<Job>) {
    // the window placed last, on which of ours, where, and how many looks are left
    let mut placed: Option<(isize, isize, [i32; 4], u32)> = None;
    loop {
        let job = if placed.is_some() { rx.recv_timeout(LOOK) } else { rx.recv().map_err(|_| RecvTimeoutError::Disconnected) };
        let mut job = match job {
            Ok(j) => j,
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {
                if let Some((hwnd, owner, rect, left)) = placed.take() {
                    let (h, mut r) = (HWND(hwnd as *mut _), RECT::default());
                    // SAFETY: a plain read of a window's rectangle.
                    let there = owned_by(h, owner) && unsafe { GetWindowRect(h, &mut r) }.is_ok();
                    if there && [r.left, r.top, r.right, r.bottom] != rect {
                        put(h, None, rect, SWP_NOZORDER);
                    }
                    if there && left > 1 {
                        placed = Some((hwnd, owner, rect, left - 1));
                    }
                }
                continue;
            }
        };
        // (while the window is dragged only the newest place counts)
        while let Job::Place { .. } = job
            && let Ok(next) = rx.try_recv()
        {
            job = next;
        }
        match job {
            Job::Place { hwnd, owner, rect } => unsafe {
                let (h, o) = (HWND(hwnd as *mut _), HWND(owner as *mut _));
                if !IsWindow(Some(h)).as_bool() || !IsWindow(Some(o)).as_bool() || IsIconic(o).as_bool() {
                    continue;
                }
                if !owned_by(h, owner) {
                    SetWindowLongPtrW(h, GWLP_HWNDPARENT, owner);
                }
                // (an owned window stays above its owner, so "top" without activating never brings it over another program that
                // came to the front: it goes to the top only together with its owner)
                if GetForegroundWindow() == o {
                    put(h, Some(HWND_TOP), rect, SWP_SHOWWINDOW);
                } else {
                    put(h, None, rect, SWP_SHOWWINDOW | SWP_NOZORDER);
                }
                placed = Some((hwnd, owner, rect, LOOKS));
            },
            Job::Hide { hwnd, owner, done } => {
                placed = None;
                let h = HWND(hwnd as *mut _);
                if owned_by(h, owner) {
                    // SAFETY: as above.
                    unsafe {
                        let _ = ShowWindowAsync(h, SW_HIDE);
                        SetWindowLongPtrW(h, GWLP_HWNDPARENT, 0);
                    }
                }
                let _ = done.send(());
            }
        }
    }
}

/// Lays RustRack's window `hwnd` over `rect` (screen pixels: left, top, right, bottom) of our window `owner`.
pub fn place(hwnd: isize, owner: isize, rect: [i32; 4]) {
    let _ = worker().send(Job::Place { hwnd, owner, rect });
}

/// Takes the window off `owner`. `wait`: until it is off, for a window that closes, which would take the window it owns with it and
/// end RustRack's sessions; at most a moment, should RustRack hang.
pub fn hide(hwnd: isize, owner: isize, wait: bool) {
    let (done, off) = channel();
    let _ = worker().send(Job::Hide { hwnd, owner, done });
    if wait && let Err(RecvTimeoutError::Timeout) = off.recv_timeout(Duration::from_millis(300)) {
        log::warn!("rustrack: its window did not come off in time");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_state_is_read_and_a_later_version_may_say_more() {
        let s: State = serde_json::from_str(r#"{"place":"docked","window":123,"servers":[{"id":"a","name":"Web"}],"new":1}"#).unwrap();
        assert_eq!((s.place, s.window), (Place::Docked, 123));
        assert_eq!(s.servers, [Server { id: "a".into(), name: "Web".into() }]);
        assert!(serde_json::from_str::<State>(r#"{"place":"own","window":0}"#).unwrap().servers.is_empty());
    }
}
