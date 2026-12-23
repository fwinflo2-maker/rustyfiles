//! Copies within one SFTP server, made by the server itself (`copy-data`, issue 1379): nothing goes down to the PC and back up.

use std::collections::HashSet;
use std::sync::atomic::Ordering;

use russh_sftp::client::RawSftpSession;
use russh_sftp::client::error::Error;
use russh_sftp::protocol::{FileAttributes, OpenFlags, Packet, StatusCode};

use super::*;
use crate::fileops::Tracker;

/// The bytes asked for in one request: the answer comes only when they are copied, and a pause, a cancel and the progress wait for it.
const CHUNK: u64 = 64 << 20;
/// How long one answer may take: a disk that has to wake up, or one that writes 1 MB/s.
const COPY_ASK_SECS: u64 = 120;
const DEPTH: u32 = 64;

/// A session of its own for the copies, on the connection already open: [`SftpSession`] keeps the calls `copy-data` needs to itself,
/// and the server answers one session's requests in order, so a big copy on the shared one would hold up every listing. `None` when
/// the server does not list `copy-data`, or gives no second session.
async fn copier(c: &Conn) -> Option<RawSftpSession> {
    let channel = c._handle.channel_open_session().await.map_err(|e| log::info!("sftp: no second session: {e}")).ok()?;
    channel.request_subsystem(true, "sftp").await.ok()?;
    let raw = RawSftpSession::new(channel.into_stream());
    let version = raw.init().await.ok()?;
    if version.extensions.get("copy-data").map(String::as_str) != Some("1") {
        return None;
    }
    raw.set_timeout(COPY_ASK_SECS);
    Some(raw)
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Dir,
    File,
    Link,
}

/// One thing to make: a folder comes before what it holds.
struct Step {
    from: String,
    to: String,
    kind: Kind,
    own: FileAttributes,
}

/// What became of one copied item.
#[derive(Default)]
struct Plan {
    steps: Vec<Step>,
    left_out: Vec<String>,
}

fn kind_of(a: &FileAttributes) -> Option<Kind> {
    if a.is_symlink() {
        Some(Kind::Link)
    } else if a.is_dir() {
        Some(Kind::Dir)
    } else if a.is_regular() {
        Some(Kind::File)
    } else {
        None
    }
}

/// Whether an item of a server's folder can be named to the server again. Less is refused than by [`safe_name`]: the name never
/// becomes a path on this PC, so `a:b` or `CON` is copied like any other. A name that is no UTF-8 was changed on its way here.
fn nameable(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\0', '\u{FFFD}'])
}

/// Everything under `from`, read before anything is made: the total is known, and a copy made beside its original is not met again.
async fn plan(sftp: &SftpSession, from: &str, to: &str, t: &Tracker) -> std::io::Result<Plan> {
    let mut p = Plan::default();
    let own = sftp.symlink_metadata(from).await.map_err(|e| sftp_error("SFTP copy", from, e))?;
    let mut todo = vec![(from.to_string(), to.to_string(), own, 0)];
    while let Some((from, to, own, depth)) = todo.pop() {
        go_on(t).await?;
        let Some(kind) = kind_of(&own) else {
            // (a pipe, a socket, a device: the server would wait on opening a pipe, with nobody to write to it)
            p.left_out.push(format!("{from}: {}", crate::tr::tr("not a file or a folder")));
            continue;
        };
        if kind == Kind::Dir {
            if depth > DEPTH {
                return Err(sftp_error("SFTP copy", &from, "folders too deep"));
            }
            match sftp.read_dir(from.as_str()).await {
                Ok(read) => {
                    for e in read {
                        let name = e.file_name();
                        let inner = join(&from, &name);
                        if !nameable(&name) {
                            p.left_out.push(inner);
                            continue;
                        }
                        // (the type is in the listing; a server that leaves it out is asked)
                        let mut own = e.metadata();
                        if own.permissions.is_none() {
                            match sftp.symlink_metadata(inner.as_str()).await {
                                Ok(a) => own = a,
                                Err(e) => {
                                    p.left_out.push(format!("{inner}: {}", says(&e)));
                                    continue;
                                }
                            }
                        }
                        todo.push((inner, join(&to, &name), own, depth + 1));
                    }
                }
                Err(e) => p.left_out.push(format!("{from}: {}", says(&e))),
            }
        }
        p.steps.push(Step { from, to, kind, own });
    }
    Ok(p)
}

/// Waits while the card is paused; `Interrupted` once it is cancelled.
async fn go_on(t: &Tracker) -> std::io::Result<()> {
    while t.paused.load(Ordering::Relaxed) && !t.cancel.load(Ordering::Relaxed) {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    if t.cancel.load(Ordering::Relaxed) { Err(std::io::ErrorKind::Interrupted.into()) } else { Ok(()) }
}

/// A `copy-data` request: read handle, offset, length (0 would mean to the end), write handle, offset.
fn copy_request(from: &[u8], to: &[u8], at: u64, len: u64) -> Vec<u8> {
    let mut b = Vec::with_capacity(32 + from.len() + to.len());
    let handle = |b: &mut Vec<u8>, h: &[u8]| {
        b.extend((h.len() as u32).to_be_bytes());
        b.extend(h);
    };
    handle(&mut b, from);
    b.extend(at.to_be_bytes());
    b.extend(len.to_be_bytes());
    handle(&mut b, to);
    b.extend(at.to_be_bytes());
    b
}

/// The attributes a copy takes over: the permissions (never set-user-id and its like, the copy may have another owner) and the
/// times. Only these: the attributes as read also hold the size, and setting that would cut the file.
fn kept(own: &FileAttributes, times: bool) -> FileAttributes {
    let mut a = FileAttributes::empty();
    a.permissions = own.permissions.map(|p| p & 0o777);
    if times && own.mtime.is_some() {
        a.atime = own.atime.or(own.mtime);
        a.mtime = own.mtime;
    }
    a
}

/// Why a file was not copied: the file itself (the others go on), or something that stops the whole copy.
enum Trouble {
    Source(String),
    Stop(std::io::Error),
}

struct Count<'a> {
    t: &'a Tracker,
    done: u64,
    total: u64,
}

impl Count<'_> {
    fn add(&mut self, n: u64, name: Option<&str>) {
        self.done += n;
        self.t.bytes.set(self.done, self.total);
        let part = if self.total == 0 { 0 } else { (self.done.min(self.total) as f64 / self.total as f64 * 10_000.0) as u32 };
        (self.t.on_progress)(10_000, part, name.map(str::to_string));
    }
}

/// Copies one file to a name that must be free. A copy that stops halfway is removed: only this one, made here.
async fn copy_file(sftp: &SftpSession, raw: &RawSftpSession, s: &mut Step, count: &mut Count<'_>) -> Result<(), Trouble> {
    let stop = |e: Error| Trouble::Stop(sftp_error("SFTP copy", &s.to, e));
    let from = raw.open(s.from.as_str(), OpenFlags::READ, FileAttributes::empty()).await.map_err(|e| Trouble::Source(says(&e)))?.handle;
    // (as it is now, not as listed: it may have been written to since)
    let own = match raw.fstat(from.clone()).await {
        Ok(a) => a.attrs,
        Err(e) => {
            let _ = raw.close(from).await;
            return Err(Trouble::Source(says(&e)));
        }
    };
    // (no size said: an empty copy would pass for a whole one, and a move would then delete the original)
    let Some(size) = own.size else {
        let _ = raw.close(from).await;
        return Err(Trouble::Source(crate::tr::tr("the server did not say its size").into()));
    };
    // (with the original's permissions from the start: a private file is at no moment open to others)
    let made = raw.open(s.to.as_str(), OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::EXCLUDE, kept(&own, false)).await;
    let to = match made {
        Ok(h) => h.handle,
        Err(e) => {
            let e = stop(e);
            let _ = raw.close(from).await;
            return Err(e);
        }
    };
    let r = async {
        let mut at = 0;
        while at < size {
            go_on(count.t).await.map_err(Trouble::Stop)?;
            let len = CHUNK.min(size - at);
            match raw.extended("copy-data", copy_request(from.as_bytes(), to.as_bytes(), at, len)).await.map_err(stop)? {
                Packet::Status(st) if st.status_code == StatusCode::Ok => {}
                Packet::Status(st) => return Err(stop(Error::Status(st))),
                _ => return Err(stop(Error::UnexpectedPacket)),
            }
            at += len;
            // OpenSSH (10.0, process_extended_copy_data) answers OK whatever became of the last 64 KB of a request: a full disk
            // there left a file cut short and no error. So what was written is looked at, after each request.
            let there = raw.fstat(to.clone()).await.map_err(stop)?.attrs.size;
            if there != Some(at) {
                return Err(Trouble::Stop(sftp_error("SFTP copy", &s.to, crate::tr::tr("the server did not write all of it"))));
            }
            count.add(len, None);
        }
        // (the server's umask may have taken some permissions away)
        if let Err(e) = raw.fsetstat(to.clone(), kept(&own, true)).await {
            log::info!("sftp copy: {}: times and permissions not kept: {}", s.to, says(&e));
        }
        Ok(())
    }
    .await;
    let _ = raw.close(from).await;
    let closed = raw.close(to).await;
    let r = r.and_then(|()| closed.map(|_| ()).map_err(stop));
    if let Err(e) = r {
        if let Err(gone) = sftp.remove_file(s.to.as_str()).await {
            // (the connection went: the part cannot be removed, so it is named)
            log::warn!("sftp copy: the unfinished {} stays: {}", s.to, says(&gone));
            let why = match e {
                Trouble::Source(w) => w,
                Trouble::Stop(e) => e.to_string(),
            };
            let stays = crate::tr::tr("an unfinished copy was left at {path}").replace("{path}", &s.to);
            return Err(Trouble::Stop(fail(format!("{why}; {stays}"))));
        }
        return Err(e);
    }
    s.own = own;
    Ok(())
}

/// Makes a link that says the same as `s.from`: it is never followed, so links that point at each other cannot make the copy grow.
async fn copy_link(sftp: &SftpSession, s: &Step) -> Result<(), Trouble> {
    let says_to = sftp.read_link(s.from.as_str()).await.map_err(|e| Trouble::Source(says(&e)))?;
    // (OpenSSH takes the two paths the other way round than the standard, and it is what offers `copy-data`)
    sftp.symlink(says_to, s.to.as_str()).await.map_err(|e| Trouble::Stop(sftp_error("SFTP copy", &s.to, e)))?;
    match sftp.symlink_metadata(s.to.as_str()).await {
        Ok(a) if a.is_symlink() => Ok(()),
        _ => Err(Trouble::Source(crate::tr::tr("the link could not be made").into())),
    }
}

async fn run(sftp: &SftpSession, raw: &RawSftpSession, p: &mut Plan, count: &mut Count<'_>) -> std::io::Result<()> {
    let mut left_out = Vec::new();
    for s in &mut p.steps {
        go_on(count.t).await?;
        count.add(0, Some(s.from.rsplit('/').next().unwrap_or(&s.from)));
        let r = match s.kind {
            Kind::Dir => {
                // (open to its owner while it is filled; its own permissions follow below)
                let mut a = kept(&s.own, false);
                a.permissions = a.permissions.map(|p| p | 0o700);
                raw.mkdir(s.to.as_str(), a).await.map(|_| ()).map_err(|e| Trouble::Stop(sftp_error("SFTP copy", &s.to, e)))
            }
            Kind::File => copy_file(sftp, raw, s, count).await,
            Kind::Link => copy_link(sftp, s).await,
        };
        match r {
            Ok(()) => {}
            Err(Trouble::Source(why)) => left_out.push(format!("{}: {why}", s.from)),
            Err(Trouble::Stop(e)) => return Err(e),
        }
    }
    // the innermost first: a folder's time changes with each item made in it
    for s in p.steps.iter().rev().filter(|s| s.kind == Kind::Dir) {
        if let Err(e) = sftp.set_metadata(s.to.as_str(), kept(&s.own, true)).await {
            log::info!("sftp copy: {}: times and permissions not kept: {}", s.to, says(&e));
        }
    }
    p.left_out.append(&mut left_out);
    Ok(())
}

/// Removes the originals of a move between two disks, once all of the item is copied: only what was copied and is still as it was
/// then, so a file put there or written to meanwhile stays, and its folder with it.
async fn remove_copied(sftp: &SftpSession, p: &mut Plan) {
    for s in p.steps.iter().rev() {
        let gone = match s.kind {
            Kind::Dir => sftp.remove_dir(s.from.as_str()).await,
            _ => match sftp.symlink_metadata(s.from.as_str()).await {
                Ok(a) if kind_of(&a) == Some(s.kind) && a.size == s.own.size && a.mtime == s.own.mtime => sftp.remove_file(s.from.as_str()).await,
                Ok(_) => {
                    p.left_out.push(format!("{}: {}", s.from, crate::tr::tr("changed while it was copied; the original stays")));
                    continue;
                }
                Err(e) => Err(e),
            },
        };
        if let Err(e) = gone {
            p.left_out.push(format!("{}: {}", s.from, says(&e)));
        }
    }
}

/// `name` with a number in it: "a (2).txt". A folder's name, and one that only starts with a dot, has no extension to keep.
fn numbered(name: &str, is_dir: bool, n: u32) -> String {
    match name.rsplit_once('.').filter(|(stem, _)| !is_dir && !stem.is_empty()) {
        Some((stem, ext)) => format!("{stem} ({n}).{ext}"),
        None => format!("{name} ({n})"),
    }
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("/", |(p, _)| if p.is_empty() { "/" } else { p })
}

/// Whether the folder `dir` is `item` or inside it (both resolved by the server).
fn inside(dir: &str, item: &str) -> bool {
    dir == item || dir.strip_prefix(item.trim_end_matches('/')).is_some_and(|r| r.starts_with('/'))
}

/// Whether nothing has the name `path`. WHY only the server's own "no such file" counts: on some servers a rename takes the place of a
/// file, so a question that failed for another reason (no answer in time, no right to look) must not pass for a free name.
async fn free(sftp: &SftpSession, path: &str) -> std::io::Result<bool> {
    match sftp.symlink_metadata(path).await {
        Ok(_) => Ok(false),
        Err(Error::Status(st)) if st.status_code == StatusCode::NoSuchFile => Ok(true),
        Err(e) => Err(sftp_error("SFTP copy", path, e)),
    }
}

/// Whether `url`'s server copies by itself (it lists `copy-data`): a copy pasted there is then made by [`into_folder`].
pub fn copies_itself(url: &str) -> std::io::Result<bool> {
    on_conn(url, async |c, _| Ok(copier(c).await.is_some()))
}

/// Copies (`cut`: moves) the items `urls` into the folder `dir_url` of the same server, on the server. Returns what was left out, each
/// with its reason; `None` when the server cannot copy by itself (no `copy-data`): nothing was done and the caller copies through the PC.
/// `Interrupted` when cancelled: what was finished until then stays.
///
/// Nothing is ever written over: a copy into the items' own folder gets a number, another taken name is left out. A move is a
/// rename; between two of the server's disks, where that fails, the item is copied and its original then removed, and with no
/// `copy-data` it is left out.
pub fn into_folder(urls: &[String], dir_url: &str, cut: bool, t: &Tracker) -> std::io::Result<Option<Vec<String>>> {
    let target = SftpUrl::parse(dir_url).ok_or_else(|| fail(crate::tr::tr("invalid SFTP address")))?.target();
    let mut items = Vec::new();
    for url in urls {
        let u = SftpUrl::parse(url).filter(|u| u.target() == target).ok_or_else(|| fail(crate::tr::tr("invalid SFTP address")))?;
        items.push(u.path);
    }
    on_conn(dir_url, async |c, dir| {
        let sftp = &c.sftp;
        let mut raw = None;
        if !cut {
            raw = copier(c).await;
            if raw.is_none() {
                return Ok(None);
            }
        }
        // (with links resolved: a folder reached through a link is still the same folder)
        let real = |p: String| async move {
            let r = sftp.canonicalize(p.as_str()).await.map_err(|e| sftp_error("SFTP copy", &p, e))?;
            Ok::<_, std::io::Error>(String::from_utf8_lossy(r.as_bytes()).into_owned())
        };
        let dir = real(dir).await?;
        let mut left_out = Vec::new();
        let mut plans = Vec::new();
        // (two chosen items never get one name: they come from one folder; but a search's do not)
        let mut taken = HashSet::new();
        for path in &items {
            go_on(t).await?;
            let path = real_path(sftp, path).await?;
            let name = path.rsplit('/').next().unwrap_or_default().to_string();
            let own = match sftp.symlink_metadata(path.as_str()).await {
                Ok(a) if nameable(&name) => a,
                Ok(_) => {
                    left_out.push(path);
                    continue;
                }
                Err(e) => {
                    left_out.push(format!("{path}: {}", says(&e)));
                    continue;
                }
            };
            // (a link is copied itself, so it is its own folder that is resolved, not what it points to)
            let from = join(&real(parent(&path).to_string()).await?, &name);
            if own.is_dir() && inside(&dir, &from) {
                left_out.push(format!("{path}: {}", crate::tr::tr("a folder cannot go into itself")));
                continue;
            }
            let here = parent(&from) == dir;
            if here && cut {
                continue;
            }
            let mut to = join(&dir, &name);
            if here {
                let mut n = 2;
                loop {
                    to = join(&dir, &numbered(&name, own.is_dir(), n));
                    if !taken.contains(&to) && free(sftp, &to).await? {
                        break;
                    }
                    n += 1;
                }
            } else if taken.contains(&to) || !free(sftp, &to).await? {
                left_out.push(format!("{to}: {}", crate::tr::tr("already exists")));
                continue;
            }
            taken.insert(to.clone());
            if cut {
                // (the plain rename, not posix-rename@openssh.com: that one takes the place of a file made there since it was looked)
                match sftp.rename(from.as_str(), to.as_str()).await {
                    Ok(()) => continue,
                    // ("Failure", with no word of why, is what another disk gives; a refusal has a code of its own)
                    Err(Error::Status(st)) if st.status_code == StatusCode::Failure => {
                        if raw.is_none() {
                            raw = copier(c).await;
                        }
                        if raw.is_none() {
                            left_out.push(format!("{from}: {}", says(&Error::Status(st))));
                            continue;
                        }
                    }
                    Err(e) => {
                        left_out.push(format!("{from}: {}", says(&e)));
                        continue;
                    }
                }
            }
            plans.push(plan(sftp, &from, &to, t).await?);
        }
        let total = plans.iter().flat_map(|p| &p.steps).filter(|s| s.kind == Kind::File).map(|s| s.own.size.unwrap_or(0)).sum();
        let mut count = Count { t, done: 0, total };
        for mut p in plans {
            let Some(raw) = &raw else { break };
            run(sftp, raw, &mut p, &mut count).await?;
            if cut && p.left_out.is_empty() {
                remove_copied(sftp, &mut p).await;
            }
            left_out.append(&mut p.left_out);
        }
        if let Some(raw) = raw {
            let _ = raw.close_session();
        }
        Ok(Some(left_out))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_is_laid_out_as_openssh_reads_it() {
        let b = copy_request(b"ab", b"c", 5, 7);
        assert_eq!(b, [&[0, 0, 0, 2, b'a', b'b'][..], &[0, 0, 0, 0, 0, 0, 0, 5], &[0, 0, 0, 0, 0, 0, 0, 7], &[0, 0, 0, 1, b'c'], &[0, 0, 0, 0, 0, 0, 0, 5]].concat());
    }

    #[test]
    fn a_number_goes_before_the_extension() {
        assert_eq!(numbered("a.txt", false, 2), "a (2).txt");
        assert_eq!(numbered(".bashrc", false, 3), ".bashrc (3)");
        assert_eq!(numbered("v1.2", true, 2), "v1.2 (2)");
        assert_eq!(numbered("Makefile", false, 2), "Makefile (2)");
    }

    #[test]
    fn a_folder_is_not_copied_into_itself() {
        assert!(inside("/a/b", "/a/b") && inside("/a/b/c", "/a/b") && inside("/a", "/"));
        assert!(!inside("/a/bc", "/a/b") && !inside("/a", "/a/b"));
    }

    #[test]
    fn names_only_windows_minds_are_copied() {
        for ok in ["CON", "trailing.", "what?.txt", "a:b", r"a\b", "line\nbreak"] {
            assert!(nameable(ok), "{ok:?}");
        }
        for bad in ["", ".", "..", "a/b", "x\0", "bad\u{FFFD}"] {
            assert!(!nameable(bad), "{bad:?}");
        }
    }

    #[test]
    fn a_copy_takes_the_permissions_and_never_the_size() {
        let own = FileAttributes { size: Some(9), uid: Some(1), permissions: Some(0o104755), mtime: Some(7), ..FileAttributes::empty() };
        let a = kept(&own, true);
        assert_eq!((a.size, a.uid, a.permissions, a.atime, a.mtime), (None, None, Some(0o755), Some(7), Some(7)));
        assert_eq!(kept(&own, false).mtime, None);
    }

    /// Needs a server that lists `copy-data` and a folder that may be emptied: RF_SFTP_COPY=sftp://user@host/folder, signed in as in
    /// `live_server`. A file of `RF_SFTP_COPY_MB` (200) is copied and timed.
    #[test]
    fn live_copy() {
        let Ok(base) = std::env::var("RF_SFTP_COPY") else { return };
        let t = crate::fileops::Tracker::new(Box::new(|_, _, _| {}), std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)));
        let names = |dir: &str| {
            let mut v: Vec<String> = list(&format!("{base}/{dir}")).expect("list").iter().map(|e| e.name.to_string()).collect();
            v.sort();
            v
        };
        let copy = |items: &[&str], dir: &str, cut: bool| {
            let urls: Vec<String> = items.iter().map(|i| format!("{base}/{i}")).collect();
            into_folder(&urls, &format!("{base}/{dir}"), cut, &t).expect("ran").expect("the server lists copy-data")
        };
        // (left by an earlier run: `delete` passes over a name with a colon, so its folder would stay)
        on_server(&base, async |sftp, p| {
            for d in ["src/tree", "src/tree (2)", "dst/tree", "moved/tree"] {
                let _ = sftp.remove_file(format!("{p}/{d}/a:b")).await;
            }
            Ok(())
        })
        .expect("a way in");
        for e in list(&base).expect("the folder is there") {
            delete(&format!("{base}/{}", e.name), e.is_dir()).expect("emptied");
        }
        for d in ["src", "dst", "moved"] {
            make_dir(&base, d).unwrap();
        }
        make_dir(&format!("{base}/src"), "tree").unwrap();
        // names only a server can hold together, a link out, a link back up, permissions and an old time
        let body: Vec<u8> = (0..3_000_000u32).map(|i| (i * 7 >> 3) as u8).collect();
        on_server(&format!("{base}/src/tree"), async |sftp, p| {
            use tokio::io::AsyncWriteExt;
            for (name, data) in [("File.txt", &b"UPPER"[..]), ("file.txt", b"lower"), ("CON", b"con"), ("trailing.", b"dot"), ("a:b", b"colon"), ("empty", b""), ("big.bin", &body)] {
                let mut f = sftp.create(join(&p, name)).await.unwrap();
                f.write_all(data).await.unwrap();
                f.shutdown().await.unwrap();
            }
            sftp.symlink("..", join(&p, "up")).await.unwrap();
            sftp.symlink("/nowhere/at all", join(&p, "broken")).await.unwrap();
            let a = FileAttributes { permissions: Some(0o700), atime: Some(1_577_836_800), mtime: Some(1_577_836_800), ..FileAttributes::empty() };
            sftp.set_metadata(join(&p, "big.bin"), a.clone()).await.unwrap();
            sftp.set_metadata(p, FileAttributes { permissions: Some(0o750), ..a }).await.unwrap();
            Ok(())
        })
        .unwrap();
        let same = |dir: &str| {
            on_server(&format!("{base}/{dir}/tree"), async |sftp, p| {
                for (name, data) in [("File.txt", &b"UPPER"[..]), ("file.txt", b"lower"), ("CON", b"con"), ("trailing.", b"dot"), ("a:b", b"colon"), ("empty", b""), ("big.bin", &body)] {
                    assert!(sftp.read(join(&p, name)).await.unwrap() == data, "{name}");
                }
                assert_eq!(sftp.read_link(join(&p, "up")).await.unwrap().as_bytes(), b"..");
                assert_eq!(sftp.read_link(join(&p, "broken")).await.unwrap().as_bytes(), b"/nowhere/at all");
                let big = sftp.metadata(join(&p, "big.bin")).await.unwrap();
                assert_eq!((big.permissions.unwrap() & 0o7777, big.mtime), (0o700, Some(1_577_836_800)));
                let own = sftp.metadata(p).await.unwrap();
                assert_eq!((own.permissions.unwrap() & 0o7777, own.mtime), (0o750, Some(1_577_836_800)));
                Ok(())
            })
            .unwrap()
        };
        assert_eq!(copy(&["src/tree"], "dst", false), Vec::<String>::new());
        same("dst");
        same("src");
        // a taken name is left out and kept as it is, the others go on; beside the original a copy gets a number
        upload_text(&format!("{base}/src"), "one.txt", "one");
        upload_text(&format!("{base}/dst"), "one.txt", "there before");
        upload_text(&format!("{base}/src"), "two.txt", "two");
        assert_eq!(copy(&["src/one.txt", "src/two.txt"], "dst", false).len(), 1);
        assert_eq!(text(&format!("{base}/dst/one.txt")), "there before");
        assert_eq!(text(&format!("{base}/dst/two.txt")), "two");
        assert!(copy(&["src/one.txt", "src/tree"], "src", false).is_empty() && copy(&["src/one.txt"], "src", false).is_empty());
        assert_eq!(names("src"), ["one (2).txt", "one (3).txt", "one.txt", "tree", "tree (2)", "two.txt"]);
        // not into itself, not even by a link to it
        on_server(&base, async |sftp, p| sftp.symlink("src/tree", join(&p, "way")).await.map_err(|e| fail(says(&e)))).unwrap();
        assert_eq!((copy(&["src/tree"], "src/tree", false).len(), copy(&["src/tree"], "way", false).len()), (1, 1));
        // a move: a rename here
        assert!(copy(&["src/two.txt"], "moved", true).is_empty());
        assert_eq!((names("moved"), names("src").contains(&"two.txt".into())), (vec!["two.txt".to_string()], false));
        // what a move between two disks does after the rename failed: copied, then the originals go, but not one written to meanwhile
        make_dir(&format!("{base}/src"), "far").unwrap();
        for n in ["goes", "changes"] {
            upload_text(&format!("{base}/src/far"), n, n);
        }
        let left = on_conn(&base, async |c, p| {
            let raw = copier(c).await.unwrap();
            let mut plan = plan(&c.sftp, &format!("{p}/src/far"), &format!("{p}/moved/far"), &t).await?;
            run(&c.sftp, &raw, &mut plan, &mut Count { t: &t, done: 0, total: 0 }).await?;
            c.sftp.write(format!("{p}/src/far/changes"), b"longer than before").await.map_err(|e| fail(says(&e)))?;
            remove_copied(&c.sftp, &mut plan).await;
            Ok(plan.left_out)
        })
        .unwrap();
        assert_eq!(left.len(), 2, "the changed file and its folder: {left:?}");
        assert_eq!((names("src/far"), names("moved/far")), (vec!["changes".to_string()], vec!["changes".to_string(), "goes".to_string()]));
        // a real second disk, when one is given: its folder must be free to be written to
        if let Ok(other) = std::env::var("RF_SFTP_OTHER_DISK") {
            for n in ["File.txt", "file.txt"] {
                upload_text(&format!("{base}/src/far"), n, n);
            }
            let left = into_folder(&[format!("{base}/src/far")], &other, true, &t).unwrap().unwrap();
            assert!(left.is_empty() && !names("src").contains(&"far".into()), "{left:?}");
            assert_eq!((text(&format!("{other}/far/File.txt")), text(&format!("{other}/far/file.txt"))), ("File.txt".into(), "file.txt".into()));
        }
        // cancelled between two requests: the part copied so far goes, the original stays
        let mb: u64 = std::env::var("RF_SFTP_COPY_MB").ok().and_then(|v| v.parse().ok()).unwrap_or(200);
        let local = std::env::temp_dir().join(format!("rf-sftp-copy-{}.bin", std::process::id()));
        std::fs::write(&local, (0..mb << 20).map(|i| (i ^ (i >> 11)) as u8).collect::<Vec<u8>>()).unwrap();
        let began = std::time::Instant::now();
        upload(&local, &format!("{base}/src")).unwrap();
        eprintln!("{mb} MB up from the PC: {:?}", began.elapsed());
        let big = format!("src/{}", local.file_name().unwrap().to_string_lossy());
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let c2 = cancel.clone();
        let stops = Tracker::new(Box::new(move |_, done, _| c2.store(done > 0, Ordering::Relaxed)), cancel);
        let e = into_folder(&[format!("{base}/{big}")], &format!("{base}/moved"), false, &stops).expect_err("cancelled");
        assert_eq!(e.kind(), std::io::ErrorKind::Interrupted);
        assert_eq!(names("moved"), ["far", "two.txt"]);
        let began = std::time::Instant::now();
        assert!(copy(&[&big], "dst", false).is_empty());
        eprintln!("{mb} MB copied on the server: {:?}", began.elapsed());
        let back = local.with_extension("back");
        download(&format!("{base}/dst/{}", local.file_name().unwrap().to_string_lossy()), &back).unwrap();
        assert!(std::fs::read(&back).unwrap() == std::fs::read(&local).unwrap(), "byte for byte");
        let _ = (std::fs::remove_file(&local), std::fs::remove_file(&back));
        // each copy gives its session back, however it ends: with one left open each time, the server would refuse the tenth, and the
        // copies would go through the PC from then on without a word
        for i in 0..24 {
            let r = match i % 3 {
                0 => into_folder(&[format!("{base}/src/one.txt")], &format!("{base}/moved"), false, &t).map(|r| r.is_some()),
                1 => into_folder(&[format!("{base}/src/one.txt")], &format!("{base}/nowhere"), false, &t).map(|r| r.is_some()),
                _ => {
                    stops.cancel.store(true, Ordering::Relaxed);
                    into_folder(&[format!("{base}/src/one.txt")], &format!("{base}/moved"), false, &stops).map(|r| r.is_some())
                }
            };
            assert!(if i % 3 == 0 { matches!(r, Ok(true)) } else { r.is_err() }, "{i}: {r:?}");
        }
    }

    fn upload_text(dir: &str, name: &str, text: &str) {
        on_server(dir, async |sftp, p| {
            use tokio::io::AsyncWriteExt;
            let mut f = sftp.create(join(&p, name)).await.unwrap();
            f.write_all(text.as_bytes()).await.unwrap();
            f.shutdown().await.map_err(|e| fail(e.to_string()))
        })
        .unwrap()
    }

    fn text(url: &str) -> String {
        on_server(url, async |sftp, p| Ok(String::from_utf8(sftp.read(p).await.unwrap()).unwrap())).unwrap()
    }
}
