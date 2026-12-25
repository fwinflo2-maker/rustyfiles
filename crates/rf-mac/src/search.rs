//! Searching a folder and every folder under it by name (the Windows app's `Location::Search`
//! when no index covers the folder: the disk is walked), plus file contents through Spotlight
//! when the query is plain words. The walk runs on rayon's threads, one task per folder; the
//! Swift side polls the hits and shows them as a gathered listing.

use std::collections::HashSet;
use std::io::BufRead;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Mutex};


/// Folders that are one item to the user: they are found, not walked into.
const PACKAGES: &[&str] = &["app", "bundle", "framework", "photoslibrary", "musiclibrary", "tvlibrary", "plugin", "kext", "xcarchive", "pkg", "rtfd", "pages", "numbers", "key", "imovielibrary", "fcpbundle"];

/// The most hits a search keeps.
const MAX_HITS: usize = 50_000;

/// What a typed query asks for: see namequery (words, a * / ? pattern, ext:, kind:).
type Query = crate::namequery::NameQuery;

/// A search running in the background; dropped or cancelled, it stops.
#[derive(uniffi::Object)]
pub struct SearchJob {
    hits: Arc<Mutex<Vec<String>>>,
    done: Arc<AtomicBool>,
    cancelled: Arc<AtomicBool>,
    folders: Arc<AtomicU64>,
}

#[uniffi::export]
impl SearchJob {
    /// Starts looking under `root` for names matching `query`. Hidden items (a leading dot)
    /// only with `include_hidden`; other disks mounted inside the folder are not walked.
    /// `extra_roots` are other disks (an external one under /Volumes) walked as well, each on its
    /// own: Settings > Files > Search external disks too, for a search from the Home folder.
    #[uniffi::constructor]
    pub fn start(root: String, query: String, include_hidden: bool, extra_roots: Vec<String>) -> Arc<Self> {
        let job = Arc::new(SearchJob {
            hits: Arc::new(Mutex::new(Vec::new())),
            done: Arc::new(AtomicBool::new(false)),
            cancelled: Arc::new(AtomicBool::new(false)),
            folders: Arc::new(AtomicU64::new(0)),
        });
        let (hits, done, cancelled, folders) = (job.hits.clone(), job.done.clone(), job.cancelled.clone(), job.folders.clone());
        let q = Query::parse(&query);
        let seen = Arc::new(Mutex::new(HashSet::new()));
        std::thread::Builder::new()
            .name("rf-search".into())
            .spawn(move || {
                // reading root metadata can block on a network mount, so keep it off the caller's thread
                let root_path = PathBuf::from(&root);
                let dev = std::fs::metadata(&root_path).map(|m| m.dev()).unwrap_or(0);
                let spot = q.content_terms().and_then(|terms| {
                    let (q, root_path, hits, seen, cancelled) = (q.clone(), root_path.clone(), hits.clone(), seen.clone(), cancelled.clone());
                    std::thread::Builder::new()
                        .name("rf-search-spotlight".into())
                        .spawn(move || spotlight_content(&root_path, &q, include_hidden, dev, &terms, &hits, &seen, &cancelled))
                        .ok()
                });
                let q = Arc::new(q);
                for root in std::iter::once(root).chain(extra_roots) {
                    let root = Path::new(&root);
                    let dev = std::fs::metadata(root).map(|m| m.dev()).unwrap_or(0);
                    let w = Walk { q: q.clone(), include_hidden, dev, hits: hits.clone(), seen: seen.clone(), cancelled: cancelled.clone(), folders: folders.clone() };
                    w.walk(root);
                }
                // the search is done only once Spotlight has finished too (or was stopped)
                if let Some(spot) = spot {
                    let _ = spot.join();
                }
                done.store(true, Ordering::Release);
            })
            .ok();
        job
    }

    /// The hits found since the last call (full paths).
    pub fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.hits.lock().unwrap())
    }

    /// Whether the walk has finished (or was cancelled).
    pub fn is_done(&self) -> bool {
        self.done.load(Ordering::Acquire)
    }

    /// How many folders were looked through so far.
    pub fn folders_seen(&self) -> u64 {
        self.folders.load(Ordering::Relaxed)
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

impl Drop for SearchJob {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

struct Walk {
    q: Arc<Query>,
    include_hidden: bool,
    dev: u64,
    hits: Arc<Mutex<Vec<String>>>,
    seen: Arc<Mutex<HashSet<String>>>,
    cancelled: Arc<AtomicBool>,
    folders: Arc<AtomicU64>,
}

impl Walk {
    fn walk(&self, dir: &Path) {
        if self.cancelled.load(Ordering::Relaxed) {
            return;
        }
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        self.folders.fetch_add(1, Ordering::Relaxed);
        let mut found = Vec::new();
        let mut below = Vec::new();
        for e in rd.flatten() {
            let name = e.file_name();
            let name = name.to_string_lossy();
            if !self.include_hidden && name.starts_with('.') {
                continue;
            }
            let path = e.path();
            if !self.q.is_empty() && self.q.matches(&name) {
                found.push(path.display().to_string());
            }
            // folders (not links to them, not packages, not other disks) are walked too
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                let ext = name.rsplit_once('.').map(|(_, x)| x.to_ascii_lowercase()).unwrap_or_default();
                if PACKAGES.contains(&ext.as_str()) {
                    continue;
                }
                if std::fs::symlink_metadata(&path).is_ok_and(|m| m.dev() == self.dev) {
                    below.push(path);
                }
            }
        }
        if !found.is_empty() {
            let mut seen = self.seen.lock().unwrap();
            let mut hits = self.hits.lock().unwrap();
            for p in found {
                if !seen.insert(p.clone()) {
                    continue;
                }
                if hits.len() < MAX_HITS {
                    hits.push(p);
                } else {
                    self.cancelled.store(true, Ordering::Relaxed);
                    break;
                }
            }
        }
        use rayon::prelude::*;
        below.par_iter().for_each(|d| self.walk(d));
    }
}

/// Adds a hit unless the path was already listed (by the walk or by Spotlight).
fn push_hit(hits: &Mutex<Vec<String>>, seen: &Mutex<HashSet<String>>, cancelled: &AtomicBool, path: String) {
    let mut seen = seen.lock().unwrap();
    if !seen.insert(path.clone()) {
        return;
    }
    let mut hits = hits.lock().unwrap();
    if hits.len() < MAX_HITS {
        hits.push(path);
    } else {
        cancelled.store(true, Ordering::Relaxed);
    }
}

/// Spotlight predicate for files whose text contains every term (case/diacritic-insensitive).
fn spotlight_predicate(terms: &[String]) -> String {
    terms
        .iter()
        .map(|t| {
            let escaped = t.replace('\\', "\\\\").replace('"', "\\\"");
            format!("kMDItemTextContent == \"*{escaped}*\"cd")
        })
        .collect::<Vec<_>>()
        .join(" && ")
}

/// Pure filters for a Spotlight hit at `rel` (under the search root): hidden components,
/// package ancestors and extension/kind filters. Name words are not required.
fn spotlight_rel_ok(rel: &Path, q: &Query, include_hidden: bool) -> bool {
    let mut parts = Vec::new();
    for c in rel.components() {
        match c {
            Component::Normal(s) => parts.push(s),
            _ => return false,
        }
    }
    let Some((file, dirs)) = parts.split_last() else {
        return false;
    };
    if !include_hidden && parts.iter().any(|p| p.to_string_lossy().starts_with('.')) {
        return false;
    }
    let in_package = dirs.iter().any(|d| {
        let name = d.to_string_lossy();
        let ext = name.rsplit_once('.').map(|(_, x)| x.to_ascii_lowercase()).unwrap_or_default();
        PACKAGES.contains(&ext.as_str())
    });
    if in_package {
        return false;
    }
    q.allows_extension(&file.to_string_lossy())
}

/// Turns a line from mdfind into a hit path, or None when it is outside the root, hidden,
/// inside a package, filtered by extension, on another disk or not a regular file.
fn spotlight_hit(root: &Path, spot_root: &Path, q: &Query, include_hidden: bool, dev: u64, line: &str) -> Option<String> {
    if line.is_empty() {
        return None;
    }
    let path = Path::new(line);
    let rel = path.strip_prefix(spot_root).or_else(|_| path.strip_prefix(root)).ok()?;
    if !spotlight_rel_ok(rel, q, include_hidden) {
        return None;
    }
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.dev() != dev {
        return None;
    }
    Some(root.join(rel).display().to_string())
}

/// Runs `/usr/bin/mdfind` for text content and streams hits into the shared list. Missing or
/// failing Spotlight is ignored: the name walk still gives its results.
fn spotlight_content(
    root: &Path,
    q: &Query,
    include_hidden: bool,
    dev: u64,
    terms: &[String],
    hits: &Arc<Mutex<Vec<String>>>,
    seen: &Arc<Mutex<HashSet<String>>>,
    cancelled: &Arc<AtomicBool>,
) {
    // mdfind prints paths as Spotlight stores them (for example /private/tmp for /tmp)
    let spot_root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let predicate = spotlight_predicate(terms);
    let Ok(mut child) = Command::new("/usr/bin/mdfind")
        .arg("-onlyin")
        .arg(&spot_root)
        .arg(&predicate)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return;
    };
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return;
    };
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let reader = std::thread::Builder::new()
        .name("rf-search-mdfind".into())
        .spawn(move || {
            let mut reader = std::io::BufReader::new(stdout);
            let mut line = Vec::new();
            loop {
                line.clear();
                match reader.read_until(b'\n', &mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        while matches!(line.last(), Some(b'\n' | b'\r')) {
                            line.pop();
                        }
                        let text = String::from_utf8_lossy(&line).into_owned();
                        if tx.send(text).is_err() {
                            break;
                        }
                    }
                }
            }
        })
        .ok();
    loop {
        if cancelled.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            break;
        }
        match rx.recv_timeout(std::time::Duration::from_millis(50)) {
            Ok(line) => {
                if let Some(full) = spotlight_hit(root, &spot_root, q, include_hidden, dev, &line) {
                    push_hit(hits, seen, cancelled, full);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                let _ = child.wait();
                break;
            }
        }
    }
    if let Some(reader) = reader {
        let _ = reader.join();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_by_words_and_patterns_and_skips_hidden() {
        let d = std::env::temp_dir().join(format!("rf-mac-search-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("a/b")).unwrap();
        std::fs::create_dir_all(d.join(".secret")).unwrap();
        for p in ["a/Rapor 2024.pdf", "a/b/rapor-eski.txt", "a/b/notes.md", ".secret/rapor.pdf"] {
            std::fs::write(d.join(p), b"x").unwrap();
        }
        let run = |q: &str, hidden: bool| {
            let job = SearchJob::start(d.display().to_string(), q.into(), hidden, Vec::new());
            while !job.is_done() {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            let mut names: Vec<String> = job.take().iter().map(|p| Path::new(p).file_name().unwrap().to_string_lossy().into_owned()).collect();
            names.sort();
            names
        };
        assert_eq!(run("rapor", false), ["Rapor 2024.pdf", "rapor-eski.txt"]);
        assert_eq!(run("rapor 2024", false), ["Rapor 2024.pdf"]);
        assert_eq!(run("*.pdf", false), ["Rapor 2024.pdf"]);
        assert_eq!(run("*.pdf", true), ["Rapor 2024.pdf", "rapor.pdf"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn spotlight_predicate_joins_terms_and_escapes_quotes_and_backslashes() {
        let terms = vec!["foo".to_string(), "bar".to_string()];
        assert_eq!(
            spotlight_predicate(&terms),
            "kMDItemTextContent == \"*foo*\"cd && kMDItemTextContent == \"*bar*\"cd"
        );
        let terms = vec!["a\"b".to_string(), "c\\d".to_string()];
        assert_eq!(
            spotlight_predicate(&terms),
            "kMDItemTextContent == \"*a\\\"b*\"cd && kMDItemTextContent == \"*c\\\\d*\"cd"
        );
    }

    #[test]
    fn spotlight_hit_filters_hidden_packages_and_extensions() {
        let q = Query::parse("ext:pdf rapor");
        assert!(spotlight_rel_ok(Path::new("docs/notes.pdf"), &q, false));
        assert!(!spotlight_rel_ok(Path::new("docs/notes.txt"), &q, false));
        assert!(!spotlight_rel_ok(Path::new(".hidden/notes.pdf"), &q, false));
        assert!(spotlight_rel_ok(Path::new(".hidden/notes.pdf"), &q, true));
        assert!(!spotlight_rel_ok(Path::new(".hidden/notes.pdf"), &Query::parse("ext:pdf"), false));
        assert!(spotlight_rel_ok(Path::new(".hidden/notes.pdf"), &Query::parse("ext:pdf"), true));
        assert!(!spotlight_rel_ok(Path::new("Mail.app/Contents/notes.pdf"), &q, false));
        assert!(!spotlight_rel_ok(Path::new("Mail.app/notes.pdf"), &q, true));
        assert!(spotlight_rel_ok(Path::new("Mail.app"), &Query::parse("ext:app"), false));
        assert!(!spotlight_rel_ok(Path::new(""), &q, false));
        assert!(!spotlight_rel_ok(Path::new("notes.pdf"), &Query::parse("ext:txt"), false));
        let q = Query::parse("-ext:lnk rapor");
        assert!(spotlight_rel_ok(Path::new("a.pdf"), &q, false));
        assert!(!spotlight_rel_ok(Path::new("a.lnk"), &q, false));
    }
}
