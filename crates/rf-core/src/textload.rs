//! Metin dosyası yükleme: kodlama tanıma (BOM, UTF-16, UTF-8, chardetng ile eski kod sayfaları)
//! ve büyük dosyalar için satır dizini (dosya parça parça okunur, yalnız istenen satırlar çözülür).

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use encoding_rs::{Encoding, UTF_8, UTF_16BE, UTF_16LE};
use parking_lot::{Mutex, RwLock};

/// Tanıma için okunan bayt sayısı.
const SNIFF: usize = 64 * 1024;
/// Dizinleme parçası.
const CHUNK: usize = 4 << 20;
/// The most that is read of one line.
const LINE_MAX: u64 = 1 << 20;
/// The first piece is small, so that the first lines are there at once, from a slow drive too.
const FIRST: usize = 256 << 10;

/// Eski kod sayfası tahmininde kullanılan ülke ipucu (ör. "tr"); uygulama açılışta ayarlar.
static LOCALE_TLD: RwLock<Option<&'static [u8]>> = RwLock::new(Some(b"tr"));

pub fn set_locale_hint(tld: Option<&'static [u8]>) {
    *LOCALE_TLD.write() = tld;
}

fn utf8_valid_prefix(b: &[u8]) -> bool {
    match std::str::from_utf8(b) {
        Ok(_) => true,
        // sonda yarım kalmış bir karakter: parça sınırı, geçerli say
        Err(e) => e.error_len().is_none() && b.len() - e.valid_up_to() < 4,
    }
}

/// Kodlama ve BOM uzunluğu.
pub fn detect(head: &[u8]) -> (&'static Encoding, usize) {
    if let Some((enc, bom)) = Encoding::for_bom(head) {
        return (enc, bom);
    }
    // BOM'suz UTF-16: ASCII ağırlıklı metinde her iki bayttan biri 0
    if head.len() >= 4 {
        let pairs = head.len() / 2;
        let odd0 = head.chunks_exact(2).filter(|p| p[1] == 0 && p[0] != 0).count();
        let even0 = head.chunks_exact(2).filter(|p| p[0] == 0 && p[1] != 0).count();
        if odd0 * 10 > pairs * 4 && even0 * 10 < pairs {
            return (UTF_16LE, 0);
        }
        if even0 * 10 > pairs * 4 && odd0 * 10 < pairs {
            return (UTF_16BE, 0);
        }
    }
    if utf8_valid_prefix(head) {
        return (UTF_8, 0);
    }
    let mut d = chardetng::EncodingDetector::new();
    d.feed(head, true);
    (d.guess(*LOCALE_TLD.read(), true), 0)
}

/// Baytları tanınan kodlamayla çözer.
pub fn detect_and_decode(bytes: &[u8]) -> (String, &'static str) {
    let (enc, bom) = detect(&bytes[..bytes.len().min(SNIFF)]);
    let (s, _) = enc.decode_without_bom_handling(&bytes[bom..]);
    (s.into_owned(), enc.name())
}

/// Where the lines are read from.
enum Source {
    /// The file, kept open. Read at positions (no shared cursor): the indexer's big reads never hold up a line.
    File(File),
    /// Memory, filled by the indexer; the file is open only until it is read.
    Memory { file: Mutex<Option<File>>, data: RwLock<Vec<u8>> },
}

/// Satır satır okunan metin dosyası. Satır başları arka planda dizinlenir; dizinlenmiş her
/// satır hemen okunabilir.
pub struct TextFile {
    path: PathBuf,
    source: Source,
    /// Lines read lately (a list asks for the same rows every frame while it scrolls).
    cache: Mutex<std::collections::HashMap<usize, String>>,
    enc: &'static Encoding,
    start: u64,
    len: u64,
    /// The file goes on after `len` (see [`TextFile::load`]).
    cut: bool,
    /// Satır başlarının bayt konumları (ilk öğe veri başlangıcı).
    starts: RwLock<Vec<u64>>,
    scanned: AtomicU64,
    done: AtomicBool,
}

impl TextFile {
    pub fn open(path: &Path) -> std::io::Result<TextFile> {
        Self::with(path, u64::MAX, false)
    }

    /// As [`TextFile::open`], but read into memory by the indexer, at most its first `max` bytes, and then let go: for a view that
    /// stays while the user works on, as the preview pane does. A file kept open cannot be on a drive that is taken out, and Windows
    /// does not rename a folder with an open file in it. Its lines never wait for the disk either.
    pub fn load(path: &Path, max: u64) -> std::io::Result<TextFile> {
        Self::with(path, max, true)
    }

    fn with(path: &Path, max: u64, memory: bool) -> std::io::Result<TextFile> {
        let mut file = File::open(path)?;
        let whole = file.metadata()?.len();
        let len = whole.min(max);
        let mut head = vec![0u8; SNIFF.min(len as usize)];
        file.read_exact(&mut head)?;
        let (enc, bom) = detect(&head);
        let source = if memory {
            // (`scanned` starts after the byte order mark, and the memory is filled from there on)
            head.truncate(bom);
            Source::Memory { file: Mutex::new((len > bom as u64).then_some(file)), data: RwLock::new(head) }
        } else {
            Source::File(file)
        };
        Ok(TextFile {
            path: path.to_path_buf(),
            source,
            cut: len < whole,
            cache: Mutex::new(std::collections::HashMap::new()),
            enc,
            start: bom as u64,
            len,
            starts: RwLock::new(vec![bom as u64]),
            scanned: AtomicU64::new(bom as u64),
            done: AtomicBool::new(len <= bom as u64),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn encoding_name(&self) -> &'static str {
        self.enc.name()
    }

    pub fn len(&self) -> u64 {
        self.len
    }

    /// Only the file's beginning is here.
    pub fn is_cut(&self) -> bool {
        self.cut
    }

    pub fn is_empty(&self) -> bool {
        self.len <= self.start
    }

    pub fn is_indexed(&self) -> bool {
        self.done.load(Ordering::Acquire)
    }

    fn wide(&self) -> Option<bool> {
        if self.enc == UTF_16LE {
            Some(true)
        } else if self.enc == UTF_16BE {
            Some(false)
        } else {
            None
        }
    }

    /// Bir parça daha dizinler; dosya bittiyse false.
    pub fn index_chunk(&self) -> bool {
        if self.is_indexed() {
            return false;
        }
        let from = self.scanned.load(Ordering::Acquire);
        let piece = if from == self.start { FIRST } else { CHUNK };
        let mut buf = vec![0u8; piece.min((self.len - from) as usize)];
        if self.fetch(&mut buf, from).is_err() {
            self.finish();
            return false;
        }
        let mut found = Vec::new();
        match self.wide() {
            None => found.extend(memchr::memchr_iter(b'\n', &buf).map(|i| from + i as u64 + 1)),
            Some(le) => {
                for i in memchr::memchr_iter(b'\n', &buf) {
                    let pos = from + i as u64;
                    let (lo, other) = if le { (pos, i + 1) } else { (pos - 1, i.wrapping_sub(1)) };
                    if (lo - self.start) % 2 == 0 && buf.get(other) == Some(&0) {
                        found.push(lo + 2);
                    }
                }
            }
        }
        // UTF-16'da parça sınırı çift baytta kalsın
        let next = from + buf.len() as u64;
        self.starts.write().extend(found);
        self.scanned.store(next, Ordering::Release);
        if next >= self.len {
            self.finish();
            return false;
        }
        true
    }

    /// The indexer's next piece, from the file; in memory it is kept as well.
    fn fetch(&self, buf: &mut [u8], from: u64) -> std::io::Result<()> {
        match &self.source {
            Source::File(f) => read_at(f, buf, from),
            Source::Memory { file, data } => {
                match file.lock().as_ref() {
                    Some(f) => read_at(f, buf, from)?,
                    None => return Err(std::io::ErrorKind::UnexpectedEof.into()),
                }
                data.write().extend_from_slice(buf);
                Ok(())
            }
        }
    }

    fn finish(&self) {
        self.done.store(true, Ordering::Release);
        if let Source::Memory { file, .. } = &self.source {
            *file.lock() = None;
        }
    }

    /// The bytes at `from`, which the indexer has passed.
    fn read(&self, buf: &mut [u8], from: u64) -> Option<()> {
        match &self.source {
            Source::File(f) => read_at(f, buf, from).ok(),
            Source::Memory { data, .. } => {
                let data = data.read();
                buf.copy_from_slice(data.get(from as usize..from as usize + buf.len())?);
                Some(())
            }
        }
    }

    pub fn index_all(&self) {
        while self.index_chunk() {}
    }

    /// Dizinlenmiş satır sayısı (dosyanın sonundaki satır sonundan sonra boş satır sayılmaz).
    pub fn line_count(&self) -> usize {
        let s = self.starts.read();
        let n = s.len();
        if self.is_indexed() && n > 1 && *s.last().unwrap() >= self.len { n - 1 } else { n }
    }

    /// Hands the lines from `from` on to `each`, up to some 4 MB of them read at once, until it returns false; gives the line to go on
    /// from. That is `from` itself when no more lines are indexed. For going through the whole file: [`TextFile::line`] reads one line
    /// at a time and keeps the last ones, which are those on screen.
    pub fn read_lines(&self, from: usize, mut each: impl FnMut(usize, &str) -> bool) -> usize {
        // (asked before the line starts are read: when it says the file is done, they are all there)
        let done = self.is_indexed();
        let mut at: Vec<u64> = {
            let s = self.starts.read();
            let Some(&a) = s.get(from) else { return from };
            let mut at: Vec<u64> = s[from..].iter().copied().take_while(|b| b - a <= CHUNK as u64).collect();
            match s.get(from + at.len()) {
                // (a line longer than that goes alone)
                Some(&b) if at.len() == 1 => at.push(b),
                None if done && at.last().is_some_and(|b| *b < self.len) => at.push(self.len),
                _ => {}
            }
            at
        };
        if at.len() < 2 {
            return from;
        }
        // (of a line alone in its piece, no more than `line` gives of it)
        if at.len() == 2 {
            at[1] = at[1].min(at[0] + LINE_MAX);
        }
        let mut buf = vec![0u8; (at[at.len() - 1] - at[0]) as usize];
        if self.read(&mut buf, at[0]).is_none() {
            return from;
        }
        for (k, w) in at.windows(2).enumerate() {
            let line = &buf[(w[0] - at[0]) as usize..(w[1].min(w[0] + LINE_MAX) - at[0]) as usize];
            let (s, _) = self.enc.decode_without_bom_handling(line);
            if !each(from + k, s.trim_end_matches(['\n', '\r'])) {
                return from + k + 1;
            }
        }
        from + at.len() - 1
    }

    /// `i`. satır (satır sonu olmadan); dizinlenmemişse None.
    pub fn line(&self, i: usize) -> Option<String> {
        if let Some(s) = self.cache.lock().get(&i) {
            return Some(s.clone());
        }
        let (a, b) = {
            let s = self.starts.read();
            let a = *s.get(i)?;
            let b = match s.get(i + 1) {
                Some(b) => *b,
                None if self.is_indexed() => self.len,
                None => return None,
            };
            (a, b)
        };
        let mut buf = vec![0u8; (b - a).min(LINE_MAX) as usize];
        self.read(&mut buf, a)?;
        let (s, _) = self.enc.decode_without_bom_handling(&buf);
        let line = s.trim_end_matches(['\n', '\r']).to_string();
        let mut c = self.cache.lock();
        if c.len() >= 1024 {
            c.clear();
        }
        c.insert(i, line.clone());
        Some(line)
    }
}

/// Fills `buf` from `file` at `pos`, without moving a shared cursor.
fn read_at(file: &File, mut buf: &mut [u8], mut pos: u64) -> std::io::Result<()> {
    while !buf.is_empty() {
        #[cfg(windows)]
        let n = std::os::windows::fs::FileExt::seek_read(file, buf, pos)?;
        #[cfg(unix)]
        let n = std::os::unix::fs::FileExt::read_at(file, buf, pos)?;
        if n == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        buf = &mut buf[n..];
        pos += n as u64;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16le_bom(s: &str) -> Vec<u8> {
        let mut v = vec![0xFF, 0xFE];
        for u in s.encode_utf16() {
            v.extend_from_slice(&u.to_le_bytes());
        }
        v
    }

    #[test]
    fn utf8_bom_and_utf16() {
        assert_eq!(detect_and_decode(b"\xEF\xBB\xBFmerhaba").0, "merhaba");
        assert_eq!(detect_and_decode(&utf16le_bom("şöğ")).0, "şöğ");
    }

    #[test]
    fn windows_1254_turkish() {
        let (s, enc) = detect_and_decode(&[0xFE, 0xFD, 0xF0, 0x20, 0x61]);
        assert_eq!(s, "şığ a");
        assert_eq!(enc, "windows-1254");
    }

    #[test]
    fn plain_utf8() {
        assert_eq!(detect_and_decode("çay ve şeker".as_bytes()), ("çay ve şeker".to_string(), "UTF-8"));
    }

    #[test]
    fn line_index_reads_lines_by_number() {
        let path = std::env::temp_dir().join(format!("rf-textload-{}.txt", std::process::id()));
        let mut body = String::new();
        for i in 0..10_000 {
            body.push_str(&format!("satır {i}\r\n"));
        }
        std::fs::write(&path, body.as_bytes()).unwrap();
        let f = TextFile::open(&path).unwrap();
        f.index_all();
        assert_eq!(f.line_count(), 10_000);
        assert_eq!(f.line(0).unwrap(), "satır 0");
        assert_eq!(f.line(9_999).unwrap(), "satır 9999");
        assert_eq!(f.encoding_name(), "UTF-8");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_loaded_file_reads_the_same_and_is_let_go() {
        let dir = std::env::temp_dir().join(format!("rf-textload-dir-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.txt");
        // (longer than the first piece, and with a byte order mark)
        let body: String = (0..60_000).map(|i| format!("line {i}\r\n")).collect();
        std::fs::write(&path, format!("\u{feff}{body}")).unwrap();
        let f = TextFile::load(&path, 64 << 20).unwrap();
        assert!(f.index_chunk(), "there is more than the first piece");
        assert_eq!(f.line(0).unwrap(), "line 0");
        f.index_all();
        // the folder can be renamed: nothing in it is open
        let moved = dir.with_extension("moved");
        std::fs::rename(&dir, &moved).unwrap();
        assert_eq!(f.line_count(), 60_000);
        assert_eq!(f.line(59_999).unwrap(), "line 59999");
        assert!(!f.is_cut());
        let _ = std::fs::remove_file(moved.join("a.txt"));
        let _ = std::fs::remove_dir(&moved);
    }

    #[test]
    fn a_long_file_is_loaded_up_to_the_limit() {
        let path = std::env::temp_dir().join(format!("rf-textload-cut-{}.txt", std::process::id()));
        std::fs::write(&path, "one\ntwo\nthree\n").unwrap();
        let f = TextFile::load(&path, 10).unwrap();
        f.index_all();
        assert!(f.is_cut());
        assert_eq!((f.line_count(), f.line(1).unwrap(), f.line(2).unwrap()), (3, "two".to_string(), "th".to_string()));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn lines_are_read_through_piece_by_piece() {
        let path = std::env::temp_dir().join(format!("rf-textload-through-{}.txt", std::process::id()));
        // over one piece, with a line longer than a piece in it
        let mut lines: Vec<String> = (0..500_000).map(|i| format!("line {i}")).collect();
        lines[300_000] = "x".repeat(5 << 20);
        std::fs::write(&path, lines.join("\r\n") + "\r\n").unwrap();
        let f = TextFile::open(&path).unwrap();
        f.index_all();
        let (mut from, mut seen, mut pieces) = (0, 0, 0);
        loop {
            let next = f.read_lines(from, |i, line| {
                assert_eq!(i, seen);
                assert!(line == lines[i] || i == 300_000 && line.len() == 1 << 20, "line {i}");
                seen += 1;
                true
            });
            if next == from {
                break;
            }
            (from, pieces) = (next, pieces + 1);
        }
        assert_eq!((from, seen), (f.line_count(), 500_000));
        assert!(pieces > 2);
        assert_eq!(f.read_lines(7, |_, _| false), 8, "it stops when asked");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn line_index_utf16() {
        let path = std::env::temp_dir().join(format!("rf-textload16-{}.txt", std::process::id()));
        std::fs::write(&path, utf16le_bom("bir\niki\nüç")).unwrap();
        let f = TextFile::open(&path).unwrap();
        f.index_all();
        assert_eq!(f.line_count(), 3);
        assert_eq!(f.line(2).unwrap(), "üç");
        let mut all = Vec::new();
        f.read_lines(0, |_, l| {
            all.push(l.to_string());
            true
        });
        assert_eq!(all, ["bir", "iki", "üç"]);
        let _ = std::fs::remove_file(&path);
    }
}
