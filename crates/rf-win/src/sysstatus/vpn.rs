//! Windows owns the phonebooks and all sign-in UI (#2097). Only the Dock process follows
//! connections. Its one worker serializes requests from all views, including rapid double clicks.

use std::collections::HashMap;
use std::sync::{OnceLock, mpsc};
use std::thread;
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE, WAIT_OBJECT_0};
use windows::Win32::NetworkManagement::Rras::*;
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject, INFINITE};

use super::{Hub, Subscription};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub profiles: Vec<Profile>,
    pub error: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Id {
    name: String,
    book: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    id: Id,
    pub shared: bool,
    passwordless: bool,
    pub state: State,
    pub error: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Disconnected,
    Connecting,
    Connected,
    Disconnecting,
}

impl Profile {
    fn new(name: String, book: String, shared: bool) -> Self {
        Self { id: Id { name, book }, shared, passwordless: false, state: State::Disconnected, error: None }
    }

    pub fn name(&self) -> &str {
        &self.id.name
    }

    pub fn needs_sign_in(&self) -> bool {
        self.state == State::Disconnected && matches!(self.error, Some(
            ERROR_INTERACTIVE_MODE | ERROR_AUTHENTICATION_FAILURE | ERROR_SMART_CARD_REQUIRED |
            ERROR_CANNOT_USE_LOGON_CREDENTIALS | ERROR_EAPTLS_CACHE_CREDENTIALS_INVALID |
            ERROR_EAPTLS_SCARD_CACHE_CREDENTIALS_INVALID | ERROR_EAPTLS_PASSWD_INVALID
        ))
    }

    pub fn busy(&self) -> bool {
        matches!(self.state, State::Connecting | State::Disconnecting)
    }

    pub fn active(&self) -> bool {
        matches!(self.state, State::Connected | State::Disconnecting)
    }
}

impl Snapshot {
    pub fn single(&self) -> Option<&Profile> {
        match self.profiles.as_slice() {
            [p] if !p.busy() && self.error.is_none() => Some(p),
            _ => None,
        }
    }
}

enum Request {
    Refresh,
    Toggle(Profile, bool),
    Finished(Id, u32),
    Poll,
}

static HUB: OnceLock<Hub<Snapshot>> = OnceLock::new();
static TX: OnceLock<mpsc::Sender<Request>> = OnceLock::new();

pub fn subscribe(f: impl Fn(&Snapshot) + Send + Sync + 'static) -> Subscription {
    let hub = HUB.get_or_init(Hub::new);
    let sub = hub.subscribe(f);
    TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        let reply = tx.clone();
        if thread::Builder::new().name("vpn".into()).spawn(move || run(hub, rx, reply)).is_err() {
            hub.publish(Snapshot { error: Some(8), ..Default::default() });
        }
        tx
    });
    sub
}

pub fn refresh() {
    if let Some(tx) = TX.get() {
        let _ = tx.send(Request::Refresh);
    }
}

/// A quick toggle is allowed only if the clicked profile is still the sole choice.
pub fn toggle(profile: &Profile, quick: bool) {
    if let Some(tx) = TX.get() {
        let _ = tx.send(Request::Toggle(profile.clone(), quick));
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn text(s: &[u16]) -> String {
    String::from_utf16_lossy(s.split(|c| *c == 0).next().unwrap_or_default())
}

// RAS sizes buffers in bytes. Retry if an entry appeared between calls.
fn enumerate<T: Clone>(first: T, mut read: impl FnMut(*mut T, &mut u32, &mut u32) -> u32) -> Result<Vec<T>, u32> {
    let mut rows = vec![first.clone()];
    for _ in 0..4 {
        let mut bytes = size_of_val(rows.as_slice()) as u32;
        let mut count = 0;
        match read(rows.as_mut_ptr(), &mut bytes, &mut count) {
            0 => {
                rows.truncate(count as usize);
                return Ok(rows);
            }
            603 => rows.resize((bytes as usize).div_ceil(size_of::<T>()).max(1), first.clone()),
            code => return Err(code),
        }
    }
    Err(603)
}

fn profiles() -> Result<Snapshot, u32> {
    let first = RASENTRYNAMEW { dwSize: size_of::<RASENTRYNAMEW>() as u32, ..Default::default() };
    let entries = enumerate(first, |ptr, bytes, n| unsafe {
        RasEnumEntriesW(PCWSTR::null(), PCWSTR::null(), Some(ptr), bytes, n)
    })?;
    let mut s = Snapshot::default();
    for entry in entries {
        let first = RASENTRYW { dwSize: size_of::<RASENTRYW>() as u32, ..Default::default() };
        // Alternate phone numbers may follow the fixed part of RASENTRY.
        let mut data = vec![first];
        let mut bytes = first.dwSize;
        let read = |ptr, len: &mut u32| unsafe {
            RasGetEntryPropertiesW(PCWSTR(entry.szPhonebookPath.as_ptr()), PCWSTR(entry.szEntryName.as_ptr()), Some(ptr), len, None, None)
        };
        let mut code = read(data.as_mut_ptr(), &mut bytes);
        if code == 603 {
            data.resize((bytes as usize).div_ceil(size_of::<RASENTRYW>()).max(1), first);
            data[0] = first;
            code = read(data.as_mut_ptr(), &mut bytes);
        }
        if code != 0 {
            s.error = Some(code);
        } else if data[0].dwType == RASET_Vpn {
            let mut profile = Profile::new(text(&entry.szEntryName), text(&entry.szPhonebookPath), entry.dwFlags & REN_AllUsers != 0);
            profile.passwordless = data[0].dwfOptions & RASEO_UseLogonCredentials != 0
                || data[0].dwfOptions2 & RASEO2_RequireMachineCertificates != 0;
            s.profiles.push(profile);
        }
    }
    Ok(s)
}

fn connections() -> Result<Vec<RASCONNW>, u32> {
    let first = RASCONNW { dwSize: size_of::<RASCONNW>() as u32, ..Default::default() };
    enumerate(first, |ptr, bytes, n| unsafe { RasEnumConnectionsW(Some(ptr), bytes, n) })
}

fn matches_connection(id: &Id, c: &RASCONNW) -> bool {
    id.name.eq_ignore_ascii_case(&text(&c.szEntryName)) && id.book.eq_ignore_ascii_case(&text(&c.szPhonebook))
}

// An empty username and password can make RasDial use the Windows account (#2097).
// Accept only a complete saved login. The password field is an opaque RAS handle.
fn apply_saved(params: &mut RASDIALPARAMSW, saved: &RASCREDENTIALSW) -> Result<(), u32> {
    let required = RASCM_UserName | RASCM_Password;
    if saved.dwMask & required != required || saved.szUserName[0] == 0 || saved.szPassword[0] == 0 {
        return Err(ERROR_INTERACTIVE_MODE);
    }
    params.szUserName = saved.szUserName;
    params.szPassword = saved.szPassword;
    if saved.dwMask & RASCM_Domain != 0 {
        params.szDomain = saved.szDomain;
    }
    Ok(())
}

fn dial(id: &Id, passwordless: bool) -> u32 {
    let book = wide(&id.book);
    let name = wide(&id.name);
    let book = PCWSTR(book.as_ptr());
    let mut params = RASDIALPARAMSW { dwSize: size_of::<RASDIALPARAMSW>() as u32, ..Default::default() };
    params.szEntryName[..name.len()].copy_from_slice(&name);
    let mut ext = RASDIALEXTENSIONS { dwSize: size_of::<RASDIALEXTENSIONS>() as u32, ..Default::default() };
    let mut identity = std::ptr::null_mut();
    let mut saved = RASCREDENTIALSW {
        dwSize: size_of::<RASCREDENTIALSW>() as u32,
        dwMask: RASCM_UserName | RASCM_Password | RASCM_Domain,
        ..Default::default()
    };

    // Ask the configured EAP provider for a silent identity first. Windows owns its
    // variable-length buffer until the synchronous call on this worker returns.
    let entry = PCWSTR(name.as_ptr());
    match unsafe { RasGetEapUserIdentityW(book, entry, RASEAPF_NonInteractive, Default::default(), &mut identity) } {
        0 if !identity.is_null() => unsafe {
            params.szUserName = (*identity).szUserName;
            ext.RasEapInfo.dwSizeofEapInfo = (*identity).dwSizeofEapInfo;
            ext.RasEapInfo.pbEapInfo = std::ptr::addr_of_mut!((*identity).pbEapInfo).cast();
        },
        0 => return ERROR_INTERACTIVE_MODE,
        ERROR_INVALID_FUNCTION_FOR_ENTRY if passwordless => {}
        ERROR_INVALID_FUNCTION_FOR_ENTRY => {
            let code = unsafe { RasGetCredentialsW(book, entry, &mut saved) };
            if code != 0 {
                return code;
            }
            if let Err(code) = apply_saved(&mut params, &saved) {
                return code;
            }
        }
        code => return code,
    }

    let mut connection = HRASCONN::default();
    let code = unsafe { RasDialW(Some(&ext), book, &params, 0, None, &mut connection) };
    if !identity.is_null() {
        unsafe { RasFreeEapUserIdentityW(identity); }
    }
    // A failed dial can still allocate a connection. A successful one stays up until disconnect.
    if code != 0 && !connection.0.is_null() {
        unsafe { let _ = RasHangUpW(connection); }
    }
    code
}

fn watch(tx: mpsc::Sender<Request>) {
    if let Ok(event) = unsafe { CreateEventW(None, false, false, None) } {
        let all = HRASCONN(INVALID_HANDLE_VALUE.0);
        if unsafe { RasConnectionNotificationW(all, event, RASCN_Connection | RASCN_Disconnection) } == 0 {
            let _ = tx.send(Request::Refresh);
            while unsafe { WaitForSingleObject(event, INFINITE) } == WAIT_OBJECT_0 {
                if tx.send(Request::Refresh).is_err() {
                    break;
                }
            }
        }
        unsafe { let _ = CloseHandle(event); }
    }
    let _ = tx.send(Request::Poll);
}

fn eligible(s: &Snapshot, clicked: &Profile, quick: bool) -> bool {
    !clicked.busy() && (!quick || s.single().is_some()) &&
        s.profiles.iter().any(|p| p.id == clicked.id && p.state == clicked.state && p.passwordless == clicked.passwordless)
}

struct Pending {
    start: Instant,
    state: State,
    dialing: bool,
}

fn reconcile(s: &mut Snapshot, live: &[RASCONNW], pending: &mut HashMap<Id, Pending>, errors: &mut HashMap<Id, (u32, bool)>) {
    // Removed profiles must not leave the worker polling forever. An outstanding dial
    // still owns its guard until Windows returns, even if its phonebook disappears.
    if s.error.is_none() {
        pending.retain(|id, job| job.dialing || s.profiles.iter().any(|p| p.id == *id));
        errors.retain(|id, _| s.profiles.iter().any(|p| p.id == *id));
    }
    for p in &mut s.profiles {
        let connected = live.iter().any(|c| matches_connection(&p.id, c));
        p.state = if connected { State::Connected } else { State::Disconnected };
        if let Some(job) = pending.get(&p.id) {
            let done = connected == (job.state == State::Connecting);
            if !job.dialing && done {
                pending.remove(&p.id);
                errors.remove(&p.id);
            } else if job.start.elapsed() > Duration::from_secs(if job.dialing { 120 } else { 30 }) {
                errors.insert(p.id.clone(), (1460, job.state == State::Connecting));
                if job.dialing {
                    p.state = job.state;
                } else {
                    pending.remove(&p.id);
                }
            } else {
                p.state = job.state;
            }
        }
        if errors.get(&p.id).is_some_and(|(_, wanted)| *wanted == connected) {
            errors.remove(&p.id);
        }
        p.error = errors.get(&p.id).map(|(code, _)| *code);
    }
}

fn run(hub: &Hub<Snapshot>, rx: mpsc::Receiver<Request>, tx: mpsc::Sender<Request>) {
    let events = tx.clone();
    let mut poll = thread::Builder::new().name("vpn-events".into()).spawn(move || watch(events)).is_err();
    let mut pending = HashMap::<Id, Pending>::new();
    // Record the intended connection state so a later external success clears the error.
    let mut errors = HashMap::<Id, (u32, bool)>::new();
    let mut request = Request::Refresh;
    loop {
        if let Request::Finished(id, code) = &request {
            if *code == 0 {
                if let Some(job) = pending.get_mut(id) {
                    job.dialing = false;
                    job.start = Instant::now();
                }
            } else {
                pending.remove(id);
                errors.remove(id);
                if *code != 1223 {
                    errors.insert(id.clone(), (*code, true));
                }
            }
        }
        if matches!(request, Request::Poll) {
            poll = true;
        }
        let mut s = profiles().unwrap_or_else(|code| Snapshot { error: Some(code), ..Default::default() });
        match connections() {
            // Without a connection list no row can safely offer a toggle. A single
            // unreadable phonebook entry, however, leaves the other rows usable.
            Err(code) => s = Snapshot { error: Some(code), ..Default::default() },
            Ok(live) => {
                reconcile(&mut s, &live, &mut pending, &mut errors);
                if let Request::Toggle(clicked, quick) = request
                    && eligible(&s, &clicked, quick) && !pending.contains_key(&clicked.id)
                {
                    let connecting = !clicked.active();
                    let id = clicked.id;
                    let code = if connecting {
                        let reply = tx.clone();
                        let target = id.clone();
                        thread::Builder::new().name("vpn-sign-in".into()).spawn(move || {
                            let code = dial(&target, clicked.passwordless);
                            let _ = reply.send(Request::Finished(target, code));
                        }).map_or(8, |_| 0)
                    } else {
                        // Only RAS owns enumerated connection handles. Hang up the selected profile alone.
                        live.iter().filter(|c| matches_connection(&id, c))
                            .map(|c| unsafe { RasHangUpW(c.hrasconn) }).find(|code| *code != 0).unwrap_or(0)
                    };
                    errors.remove(&id);
                    if let Some(p) = s.profiles.iter_mut().find(|p| p.id == id) {
                        p.error = None;
                        if code == 0 {
                            p.state = if connecting { State::Connecting } else { State::Disconnecting };
                            pending.insert(id, Pending { start: Instant::now(), state: p.state, dialing: connecting });
                        } else {
                            p.error = Some(code);
                            errors.insert(id, (code, connecting));
                        }
                    }
                }
            }
        }
        hub.publish(s);
        let delay = if !pending.is_empty() { 1 } else if poll { 5 } else { 60 };
        request = match rx.recv_timeout(Duration::from_secs(delay)) {
            Ok(msg) => msg,
            Err(mpsc::RecvTimeoutError::Timeout) => Request::Refresh,
            Err(_) => break,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn live(name: &str, book: &str) -> RASCONNW {
        let mut c = RASCONNW::default();
        let name = wide(name);
        let book = wide(book);
        c.szEntryName[..name.len()].copy_from_slice(&name);
        c.szPhonebook[..book.len()].copy_from_slice(&book);
        c
    }

    #[test]
    fn only_authentication_errors_offer_windows_sign_in() {
        let mut p = Profile::new("Office".into(), "user".into(), false);
        assert!(!p.needs_sign_in());
        for code in [ERROR_INTERACTIVE_MODE, ERROR_AUTHENTICATION_FAILURE, ERROR_SMART_CARD_REQUIRED] {
            p.error = Some(code);
            assert!(p.needs_sign_in());
        }
        p.error = Some(1460);
        assert!(!p.needs_sign_in());
    }

    #[test]
    fn missing_credentials_never_silently_use_the_windows_account() {
        let mut params = RASDIALPARAMSW::default();
        let mut saved = RASCREDENTIALSW::default();
        for mask in [0, RASCM_UserName, RASCM_Password] {
            saved.dwMask = mask;
            assert_eq!(apply_saved(&mut params, &saved), Err(ERROR_INTERACTIVE_MODE));
        }
        saved.dwMask = RASCM_UserName | RASCM_Password;
        assert_eq!(apply_saved(&mut params, &saved), Err(ERROR_INTERACTIVE_MODE));
        saved.szUserName[0] = 65;
        saved.szPassword[0] = 42;
        saved.szDomain[0] = 66;
        assert_eq!(apply_saved(&mut params, &saved), Ok(()));
        assert_eq!(params.szUserName[0], 65);
        assert_eq!(params.szPassword[0], 42);
        assert_eq!(params.szDomain[0], 0);
        saved.dwMask |= RASCM_Domain;
        assert_eq!(apply_saved(&mut params, &saved), Ok(()));
        assert_eq!(params.szDomain[0], 66);
    }

    #[test]
    fn an_unreadable_entry_prevents_only_the_shortcut() {
        let p = Profile::new("Office".into(), "user".into(), false);
        let s = Snapshot { profiles: vec![p.clone()], error: Some(5) };
        assert!(!eligible(&s, &p, true));
        assert!(eligible(&s, &p, false));
    }

    #[test]
    fn external_success_clears_a_failed_sign_in() {
        let p = Profile::new("Office".into(), "user".into(), false);
        let mut errors = HashMap::from([(p.id.clone(), (691, true))]);
        let mut s = Snapshot { profiles: vec![p], error: None };
        reconcile(&mut s, &[], &mut HashMap::new(), &mut errors);
        assert_eq!(s.profiles[0].error, Some(691));
        reconcile(&mut s, &[live("Office", "user")], &mut HashMap::new(), &mut errors);
        assert_eq!(s.profiles[0].error, None);
    }

    #[test]
    fn external_changes_and_restarts_match_the_right_phonebook() {
        let mut s = Snapshot::default();
        s.profiles.push(Profile::new("Office".into(), "user".into(), false));
        s.profiles.push(Profile::new("Office".into(), "shared".into(), true));
        let mut pending = HashMap::new();
        let mut errors = HashMap::new();
        let both = [live("Office", "USER"), live("Office", "shared")];
        reconcile(&mut s, &both, &mut pending, &mut errors);
        assert!(s.profiles.iter().all(Profile::active));
        reconcile(&mut s, &both[1..], &mut pending, &mut errors);
        assert!(!s.profiles[0].active() && s.profiles[1].active());
        reconcile(&mut s, &[], &mut pending, &mut errors);
        assert!(!s.profiles.iter().any(Profile::active));
    }

    #[test]
    fn timeout_blocks_a_second_dial_until_windows_returns() {
        let p = Profile::new("Office".into(), "user".into(), false);
        let mut s = Snapshot { profiles: vec![p.clone()], error: None };
        let mut pending = HashMap::new();
        let mut errors = HashMap::new();
        pending.insert(p.id.clone(), Pending { start: Instant::now() - Duration::from_secs(121), state: State::Connecting, dialing: true });
        reconcile(&mut s, &[], &mut pending, &mut errors);
        assert_eq!(s.profiles[0].error, Some(1460));
        assert!(s.single().is_none());
        pending.get_mut(&p.id).unwrap().dialing = false;
        reconcile(&mut s, &[live("Office", "user")], &mut pending, &mut errors);
        assert!(pending.is_empty() && errors.is_empty());
        assert!(s.single().unwrap().active());
    }

    #[test]
    fn stale_clicks_and_double_clicks_cannot_retarget_a_connection() {
        let p = Profile::new("Office".into(), "user".into(), false);
        let mut s = Snapshot { profiles: vec![p.clone()], error: None };
        assert!(eligible(&s, &p, true));
        s.profiles[0].passwordless = true;
        assert!(!eligible(&s, &p, true), "the profile changed its sign-in method after the click");
        s.profiles[0].passwordless = false;
        s.profiles.push(Profile::new("Office".into(), "shared".into(), true));
        assert!(!eligible(&s, &p, true));
        assert!(eligible(&s, &p, false));
        s.profiles[0].state = State::Connecting;
        assert!(!eligible(&s, &p, false));
        s.profiles[0].state = State::Connected;
        assert!(!eligible(&s, &p, false));
        s.profiles.remove(0);
        assert!(!eligible(&s, &p, true));
    }

    #[test]
    fn enumeration_retries_a_growing_phonebook_and_reports_failures() {
        let mut attempts = 0;
        let entries = enumerate(0u32, |_, bytes, n| {
            attempts += 1;
            if attempts < 3 {
                *bytes += 4;
                return 603;
            }
            *n = 3;
            0
        });
        assert_eq!(entries, Ok(vec![0; 3]));
        assert_eq!(enumerate(0u32, |_, _, _| 5), Err(5));
    }

    #[test]
    fn only_a_single_idle_profile_can_be_toggled() {
        let mut s = Snapshot::default();
        assert!(s.single().is_none());
        s.profiles.push(Profile::new("Office".into(), "user".into(), false));
        assert!(s.single().is_some());
        s.profiles[0].state = State::Connecting;
        assert!(s.single().is_none());
        s.profiles[0].state = State::Connected;
        assert!(s.single().is_some());
        s.profiles.push(Profile::new("Office".into(), "shared".into(), true));
        assert!(s.single().is_none());
        assert_ne!(s.profiles[0].id, s.profiles[1].id);
    }
}
