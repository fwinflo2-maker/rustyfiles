//! What `~/.ssh/config` says of a server (issue 3712), so that an address `ssh` takes works in `sftp://` too: a `Host` alias with its
//! `HostName`, `User`, `Port` and `IdentityFile`. As in OpenSSH the first value found wins, `Host` takes `*`, `?` and `!`, and
//! `Include` is followed. Of the `Match` blocks only `Match all` is read: the others ask things (a command's answer, the network)
//! that a listing does not find out, and their lines are left out rather than guessed. Other keywords are ignored.

use std::path::{Path, PathBuf};

/// Files included by files included by… (OpenSSH's own limit).
const MAX_DEPTH: u32 = 16;

/// The lines that apply to one host, as they are written (`%h` and `~` not filled in yet, see [`Host::address`] and [`Host::keys`]).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Host {
    host_name: Option<String>,
    pub user: Option<String>,
    pub port: Option<u16>,
    identity_files: Vec<String>,
}

impl Host {
    /// The address `alias` stands for: `HostName`, or `alias` itself.
    pub fn address(&self, alias: &str) -> String {
        self.host_name.as_deref().map_or_else(|| alias.to_string(), |h| fill(h, &[('h', alias)]))
    }

    /// The key files named for the host, `None` when there are none (OpenSSH's usual ones are tried then). `IdentityFile none`
    /// gives an empty list: no key file at all.
    pub fn keys(&self, home: &Path, alias: &str, address: &str, user: &str) -> Option<Vec<PathBuf>> {
        if self.identity_files.is_empty() {
            return None;
        }
        let home_text = home.to_string_lossy();
        let named = self.identity_files.iter().filter(|f| !f.eq_ignore_ascii_case("none"));
        Some(named.map(|f| in_home(&fill(f, &[('d', &home_text), ('h', address), ('n', alias), ('r', user)]), home)).collect())
    }
}

/// What `home`'s `.ssh/config` says of `alias`. A file that is missing or cannot be read says nothing.
pub fn lookup(home: &Path, alias: &str) -> Host {
    let mut out = Host::default();
    read(&home.join(".ssh").join("config"), home, alias, 0, &mut out);
    out
}

fn read(file: &Path, home: &Path, alias: &str, depth: u32, out: &mut Host) {
    let Ok(bytes) = std::fs::read(file) else { return };
    let text = String::from_utf8_lossy(&bytes);
    // the lines before the first Host apply to every host
    let mut applies = true;
    // (Notepad may put a mark at the start of the file)
    for line in text.trim_start_matches('\u{feff}').lines() {
        let Some((keyword, args)) = split_line(line) else { continue };
        match keyword.as_str() {
            "host" => applies = host_matches(&args, alias),
            "match" => applies = args.len() == 1 && args[0].eq_ignore_ascii_case("all"),
            _ if !applies => {}
            "include" if depth < MAX_DEPTH => {
                for f in args.iter().flat_map(|a| included(a, home)) {
                    read(&f, home, alias, depth + 1, out);
                }
            }
            "identityfile" => out.identity_files.extend(args.into_iter().next()),
            "hostname" if out.host_name.is_none() => out.host_name = args.into_iter().next(),
            "user" if out.user.is_none() => out.user = args.into_iter().next(),
            "port" if out.port.is_none() => out.port = args.first().and_then(|p| p.parse().ok()),
            _ => {}
        }
    }
}

/// A line's keyword (in lower case) and its arguments: `Keyword a "b c"` or `Keyword=a`. `None` for a comment, an empty line and a
/// keyword without an argument. A backslash is an ordinary character: Windows' paths are written with it.
fn split_line(line: &str) -> Option<(String, Vec<String>)> {
    let line = line.trim();
    if line.starts_with('#') {
        return None;
    }
    let (keyword, rest) = line.split_at(line.find(|c: char| c.is_whitespace() || c == '=')?);
    let rest = rest.trim_start();
    let mut rest = rest.strip_prefix('=').unwrap_or(rest).trim_start();
    let mut args = Vec::new();
    while !rest.is_empty() && !rest.starts_with('#') {
        let (arg, after) = match rest.strip_prefix('"') {
            // (a quote never closed takes the rest of the line)
            Some(quoted) => quoted.split_once('"').unwrap_or((quoted, "")),
            None => rest.split_at(rest.find(char::is_whitespace).unwrap_or(rest.len())),
        };
        args.push(arg.to_string());
        rest = after.trim_start();
    }
    (!args.is_empty()).then(|| (keyword.to_ascii_lowercase(), args))
}

/// Whether a `Host` line is for `alias`: one of its patterns matches, and none of those written with `!`.
fn host_matches(patterns: &[String], alias: &str) -> bool {
    let mut any = false;
    for p in patterns {
        match p.strip_prefix('!') {
            Some(p) if wild(p, alias) => return false,
            Some(_) => {}
            None => any |= wild(p, alias),
        }
    }
    any
}

/// `*` for any characters, `?` for one.
fn wild(pattern: &str, text: &str) -> bool {
    let (p, t): (Vec<char>, Vec<char>) = (pattern.chars().collect(), text.chars().collect());
    let (mut i, mut j) = (0, 0);
    // the last `*` and the text it has taken so far; a mismatch gives it one character more
    let mut star: Option<(usize, usize)> = None;
    while j < t.len() {
        if p.get(i) == Some(&'*') {
            star = Some((i, j));
            i += 1;
        } else if p.get(i).is_some_and(|c| *c == '?' || *c == t[j]) {
            i += 1;
            j += 1;
        } else if let Some((s, taken)) = star {
            star = Some((s, taken + 1));
            i = s + 1;
            j = taken + 1;
        } else {
            return false;
        }
    }
    p[i..].iter().all(|c| *c == '*')
}

/// Puts the values in for `%h` and the like; `%%` is a percent sign, and one that is not known stays as it is written.
fn fill(text: &str, values: &[(char, &str)]) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('%') => out.push('%'),
            Some(k) => match values.iter().find(|(name, _)| *name == k) {
                Some((_, v)) => out.push_str(v),
                None => out.extend(['%', k]),
            },
            None => out.push('%'),
        }
    }
    out
}

/// `~` and `~/…` in the home folder.
fn in_home(path: &str, home: &Path) -> PathBuf {
    match path.strip_prefix('~') {
        Some("") => home.to_path_buf(),
        Some(rest) if rest.starts_with(['/', '\\']) => home.join(&rest[1..]),
        _ => PathBuf::from(path),
    }
}

/// The files an `Include` names: one that is not a full path is in `~/.ssh`, and `*` and `?` stand for names, in their order.
fn included(arg: &str, home: &Path) -> Vec<PathBuf> {
    let path = home.join(".ssh").join(in_home(arg, home));
    let mut found = vec![PathBuf::new()];
    for part in path.components() {
        let part = part.as_os_str();
        let name = part.to_string_lossy();
        if !name.contains(['*', '?']) || name.starts_with(r"\\?\") {
            found.iter_mut().for_each(|f| f.push(part));
            continue;
        }
        found = found
            .iter()
            .flat_map(|dir| {
                let mut names: Vec<PathBuf> = std::fs::read_dir(dir)
                    .into_iter()
                    .flatten()
                    .flatten()
                    // (as a shell does: `*` leaves out a name that starts with a dot)
                    .filter(|e| wild(&name, &e.file_name().to_string_lossy()) && (name.starts_with('.') || !e.file_name().to_string_lossy().starts_with('.')))
                    .map(|e| e.path())
                    .collect();
                names.sort();
                names
            })
            .collect();
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A home folder of its own with the given files under `.ssh`, removed when it goes.
    struct Home(PathBuf);

    impl Home {
        fn new(name: &str, files: &[(&str, &str)]) -> Home {
            let home = std::env::temp_dir().join(format!("rf-ssh-config-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&home);
            for (file, text) in files {
                let file = home.join(".ssh").join(file);
                std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                std::fs::write(file, text).unwrap();
            }
            Home(home)
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn an_alias_gives_its_address_user_port_and_key() {
        let home = Home::new("alias", &[(
            "config",
            "# my servers\r\nHost mybox\r\n    HostName 203.0.113.10\r\n    User demo\r\n    Port 2222\r\n    IdentityFile ~/.ssh/id_demo_custom\r\n\r\nHost other\r\n    User nobody\r\n",
        )]);
        let h = lookup(&home.0, "mybox");
        assert_eq!((h.address("mybox").as_str(), h.user.as_deref(), h.port), ("203.0.113.10", Some("demo"), Some(2222)));
        assert_eq!(h.keys(&home.0, "mybox", "203.0.113.10", "demo"), Some(vec![home.0.join(".ssh/id_demo_custom")]));
        let plain = lookup(&home.0, "example.com");
        assert_eq!(plain, Host::default());
        assert_eq!(plain.address("example.com"), "example.com");
        assert_eq!(plain.keys(&home.0, "example.com", "example.com", "me"), None, "the usual keys are tried");
        assert_eq!(lookup(Path::new("no-such-home"), "mybox"), Host::default());
    }

    #[test]
    fn the_first_value_found_wins_and_keys_add_up() {
        let home = Home::new("first", &[(
            "config",
            "\u{feff}IdentityFile /keys/all\nHost web-?\n  User=first\n  IdentityFile \"/keys/a b\"\nHost * !web-9\n  User second\n  HostName %h.example.com\n  Port = 2200 # not 22\nMatch exec \"true\"\n  Port 1\nMatch all\n  IdentityFile /keys/%r@%h-%n-%%\n",
        )]);
        let h = lookup(&home.0, "web-1");
        assert_eq!((h.address("web-1").as_str(), h.user.as_deref(), h.port), ("web-1.example.com", Some("first"), Some(2200)));
        let keys = h.keys(&home.0, "web-1", "web-1.example.com", "first").unwrap();
        assert_eq!(keys, ["/keys/all", "/keys/a b", "/keys/first@web-1.example.com-web-1-%"].map(PathBuf::from));
        let nine = lookup(&home.0, "web-9");
        assert_eq!((nine.address("web-9").as_str(), nine.user.as_deref(), nine.port), ("web-9", Some("first"), None), "`!` leaves it out");
    }

    #[test]
    fn included_files_are_read_where_they_stand() {
        let home = Home::new("include", &[
            ("config", "Include config.d/*.conf\nHost work\n  Include work-only\nHost box\n  User late\n"),
            ("config.d/10-a.conf", "Host box\n  User early\n"),
            ("config.d/20-b.conf", "Host box\n  User later\n  Port 2022\n"),
            ("config.d/30-c.txt", "Host box\n  HostName wrong\n"),
            ("work-only", "HostName 192.0.2.7\n"),
        ]);
        let h = lookup(&home.0, "box");
        assert_eq!((h.address("box").as_str(), h.user.as_deref(), h.port), ("box", Some("early"), Some(2022)));
        assert_eq!(lookup(&home.0, "work").address("work"), "192.0.2.7");
        // a file that includes itself ends
        let home = Home::new("loop", &[("config", "Include config\nUser me\n")]);
        assert_eq!(lookup(&home.0, "h").user.as_deref(), Some("me"));
    }

    #[test]
    fn no_key_file_is_not_the_usual_ones() {
        let home = Home::new("none", &[("config", "Host a\n  IdentityFile none\n")]);
        assert_eq!(lookup(&home.0, "a").keys(&home.0, "a", "a", "me"), Some(Vec::new()));
    }

    #[test]
    fn a_line_is_split_as_ssh_does() {
        let split = |l: &str| split_line(l).map(|(k, a)| (k, a.join("|")));
        assert_eq!(split(r#"  IdentityFile "C:\Users\a b\.ssh\key" "#), Some(("identityfile".into(), r"C:\Users\a b\.ssh\key".into())));
        assert_eq!(split("Host a  b\t!c # d"), Some(("host".into(), "a|b|!c".into())));
        assert_eq!(split("Port=22"), Some(("port".into(), "22".into())));
        for nothing in ["", "   ", "# Host a", "Host", "Host #a"] {
            assert_eq!(split(nothing), None, "{nothing:?}");
        }
    }

    #[test]
    fn a_pattern_takes_stars_and_question_marks() {
        for (p, t) in [("*", ""), ("*", "a"), ("a*c", "abbc"), ("*.example.com", "x.example.com"), ("10.0.0.?", "10.0.0.7"), ("*a*b", "xaab")] {
            assert!(wild(p, t), "{p} {t}");
        }
        for (p, t) in [("", "a"), ("a", "ab"), ("a?", "a"), ("*.example.com", "example.com"), ("Box", "box")] {
            assert!(!wild(p, t), "{p} {t}");
        }
    }
}
