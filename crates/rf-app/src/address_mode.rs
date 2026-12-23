//! What kind of address the text typed in the address field names: a Windows path (as always), a WSL
//! distribution's Linux path, or a network path — optionally on one chosen server. The drop-down left
//! of the address bar's home button shows the mode and lets it be changed; `parse_location` and the
//! address completions read the text in this mode.
//!
//! * WSL: `/home/me/code` becomes `\\wsl.localhost\<distro>\home\me\code`. Paths that are already
//!   Windows or UNC paths are left as typed, and relative names stay relative (resolved inside the
//!   open folder, as before).
//! * Network with a server: `D:\CCF` is read as the share of that name on the server,
//!   `\\server\D\CCF`; `share/dir` becomes `\\server\share\dir`; a full UNC path stays as typed.
//! * Network without a server: `server/share/dir` becomes `\\server\share\dir`.
//!
//! The mode normally FOLLOWS the tab: a tab inside a WSL distribution shows that distribution, a tab
//! on `\\server\share` shows that server (`from_path`). A pick in the menu overrides it until the tab
//! navigates (see `Workspace::address_mode`).
//!
//! Pure text work: no disk, registry or process. The UI loads the distribution and server names
//! separately.

use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum AddressMode {
    /// A Windows path (`C:\...`, `\\server\share`, relative names): the way the field always read text.
    #[default]
    Windows,
    /// A WSL distribution: Linux paths are read inside that distribution.
    Wsl(String),
    /// A network path. `Some(server)`: paths are shares of that server (`D:\CCF` → `\\server\D\CCF`).
    /// `None`: the text names the server itself (`server/share` → `\\server\share`).
    Network(Option<String>),
}

impl AddressMode {
    pub fn is_wsl(&self) -> bool {
        matches!(self, AddressMode::Wsl(_))
    }

    /// The separator that follows a completed folder in this mode.
    pub fn separator(&self) -> char {
        if self.is_wsl() { '/' } else { '\\' }
    }

    /// The mode a tab's folder implies: its WSL distribution, its server, or plain Windows.
    pub fn from_path(path: &Path) -> AddressMode {
        let Some((server, share)) = unc_parts(path) else { return AddressMode::Windows };
        if server.eq_ignore_ascii_case("wsl$") || server.eq_ignore_ascii_case("wsl.localhost") {
            return match share {
                Some(distro) => AddressMode::Wsl(distro),
                None => AddressMode::Windows,
            };
        }
        AddressMode::Network(Some(server))
    }

    /// Turns typed text into the path the window navigates to. Text that does not read as a path of
    /// this mode (a program command, an alias, a Windows drive path outside network mode) is returned
    /// as it was typed.
    pub fn resolve_text(&self, text: &str) -> String {
        match self {
            AddressMode::Windows => text.to_string(),
            AddressMode::Wsl(distro) => wsl_to_unc(distro, text),
            AddressMode::Network(server) => network_to_unc(server.as_deref(), text),
        }
    }

    /// How a path is shown in the address field and its completions: Linux style for a folder of the
    /// selected WSL distribution, otherwise the path as it is.
    pub fn display_path(&self, path: &Path) -> String {
        match self {
            AddressMode::Wsl(distro) => wsl_display(distro, path).unwrap_or_else(|| path.to_string_lossy().into_owned()),
            _ => path.to_string_lossy().into_owned(),
        }
    }
}

/// `\\server\share\rest` → (`server`, Some(`share`)); also the `\\?\UNC\` spelling. Not a UNC path → None.
fn unc_parts(path: &Path) -> Option<(String, Option<String>)> {
    let s = path.to_string_lossy();
    let owned;
    let s = if s.get(..8).is_some_and(|p| p.eq_ignore_ascii_case(r"\\?\UNC\")) {
        owned = format!(r"\\{}", &s[8..]);
        owned.as_str()
    } else {
        s.as_ref()
    };
    let rest = s.strip_prefix(r"\\")?;
    let rest = rest.trim_start_matches('\\');
    if rest.is_empty() {
        return None;
    }
    let (server, tail) = rest.split_once('\\').unwrap_or((rest, ""));
    if server.is_empty() {
        return None;
    }
    let share = tail.split('\\').next().filter(|s| !s.is_empty()).map(str::to_string);
    Some((server.to_string(), share))
}

/// `C:` or `C:\...` (or with `/`).
fn is_drive_path(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b.len() == 2 || matches!(b[2], b'\\' | b'/'))
}

/// Text that already names another kind of place: passed through by the WSL mode.
fn is_other_place(s: &str) -> bool {
    s.starts_with('@')
        || s.starts_with("\\\\")
        || s.starts_with("//")
        || is_drive_path(s)
        || s.contains("://")
        || s.to_lowercase().starts_with("shell:")
}

/// `/home/me/code` → `\\wsl.localhost\<distro>\home\me\code` (the distro root for `/`).
fn wsl_to_unc(distro: &str, text: &str) -> String {
    let t = text.trim().trim_matches('"');
    if t.is_empty() || is_other_place(t) {
        return text.to_string();
    }
    let Some(rest) = t.strip_prefix('/') else { return text.to_string() };
    let mut out = format!(r"\\wsl.localhost\{distro}");
    for seg in rest.split('/').filter(|s| !s.is_empty()) {
        out.push('\\');
        out.push_str(seg);
    }
    out
}

/// The Linux spelling of a path inside `distro`'s WSL share, `None` when the path is elsewhere.
fn wsl_display(distro: &str, path: &Path) -> Option<String> {
    let (server, _) = unc_parts(path)?;
    if !(server.eq_ignore_ascii_case("wsl$") || server.eq_ignore_ascii_case("wsl.localhost")) {
        return None;
    }
    let s = path.to_string_lossy();
    let lower = s.to_lowercase();
    const PREFIXES: [&str; 4] = [r"\\wsl.localhost\", r"\\wsl$\", r"\\?\UNC\wsl.localhost\", r"\\?\UNC\wsl$\"];
    let tail = PREFIXES.iter().find_map(|p| {
        let pl = p.to_lowercase();
        lower.starts_with(&pl).then(|| s.split_at(p.len()).1)
    })?;
    let (name, tail) = tail.split_once('\\').unwrap_or((tail, ""));
    if !name.eq_ignore_ascii_case(distro) {
        return None;
    }
    let mut out = String::from("/");
    if !tail.is_empty() {
        out.push_str(&tail.replace('\\', "/"));
    }
    Some(out)
}

/// Network mode. With a server: `D:\CCF` → `\\server\D\CCF`, `share/dir` → `\\server\share\dir`.
/// Without one: `server/share/dir` or `//server/share/dir` → `\\server\share\dir`.
fn network_to_unc(server: Option<&str>, text: &str) -> String {
    let t = text.trim().trim_matches('"');
    if t.is_empty() || t.starts_with('@') || t.contains("://") || t.to_lowercase().starts_with("shell:") {
        return text.to_string();
    }
    // a path that already names a server: normalized, never re-pointed at the chosen one
    if t.starts_with("\\\\") || t.starts_with("//") {
        let rest = t.trim_start_matches(['\\', '/']);
        if rest.is_empty() {
            return text.to_string();
        }
        let mut out = String::from(r"\\");
        out.push_str(&rest.replace('/', r"\"));
        return out;
    }
    if let Some(server) = server {
        // `D:\CCF` on the chosen server is its `D` share: `\\server\D\CCF` (`D:` alone is the share's root)
        if is_drive_path(t) {
            let rest = t[2..].trim_start_matches(['\\', '/']);
            return unc_join(&format!(r"\\{server}\{}", &t[..1]), rest);
        }
        // `share/dir` names a share of the chosen server
        if share_like(t) {
            return unc_join(&format!(r"\\{server}"), t);
        }
        return text.to_string();
    }
    if is_drive_path(t) {
        return text.to_string();
    }
    // `server/share[/...]`: one token with a separator, no drive and no variable/relative marks. A text
    // with spaces is a command line (`cmd /k dir`), not a network path.
    if share_like(t) {
        return unc_join(r"\\", t);
    }
    text.to_string()
}

/// One token with a separator and no drive/variable/relative mark: `share/dir`, `server/share`.
fn share_like(t: &str) -> bool {
    !t.contains(char::is_whitespace) && t.contains(['/', '\\']) && !t.starts_with(['~', '%', '.']) && !t.contains(':')
}

/// `root` + `rest` with `/` turned into `\` and no doubled separator at the join.
fn unc_join(root: &str, rest: &str) -> String {
    let rest = rest.trim_start_matches(['\\', '/']);
    if rest.is_empty() {
        return root.to_string();
    }
    let mut out = String::from(root);
    if !root.ends_with('\\') {
        out.push('\\');
    }
    out.push_str(&rest.replace('/', r"\"));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_mode_changes_nothing() {
        let m = AddressMode::Windows;
        for t in [r"C:\Users\me", r"\\nas\share", "/home/me", "cmd /k dir", "relative"] {
            assert_eq!(m.resolve_text(t), t);
        }
        assert_eq!(m.display_path(Path::new(r"\\wsl.localhost\Ubuntu\home\me")), r"\\wsl.localhost\Ubuntu\home\me");
    }

    #[test]
    fn wsl_linux_paths_become_the_distributions_unc_path() {
        let m = AddressMode::Wsl("Ubuntu".into());
        assert_eq!(m.resolve_text("/home/wkq/code/"), r"\\wsl.localhost\Ubuntu\home\wkq\code");
        assert_eq!(m.resolve_text("/"), r"\\wsl.localhost\Ubuntu");
        assert_eq!(m.resolve_text("  /mnt/c/Users/me  "), r"\\wsl.localhost\Ubuntu\mnt\c\Users\me");
        assert_eq!(m.resolve_text(r#""/home/me/a b""#), r"\\wsl.localhost\Ubuntu\home\me\a b");
        // anything that is already a Windows/UNC/relative/command text is left for the normal parsing
        for t in [r"C:\Users\me", r"\\nas\share", r"\\wsl$\Debian\home\me", "//nas/share", "cmd /k dir", "relative/dir", "@alias"] {
            assert_eq!(m.resolve_text(t), t, "{t:?}");
        }
    }

    #[test]
    fn wsl_paths_are_shown_as_linux_paths_again() {
        let m = AddressMode::Wsl("Ubuntu".into());
        assert_eq!(m.display_path(Path::new(r"\\wsl.localhost\Ubuntu\home\wkq\code")), "/home/wkq/code");
        assert_eq!(m.display_path(Path::new(r"\\WSL$\ubuntu\home\me")), "/home/me");
        assert_eq!(m.display_path(Path::new(r"\\wsl.localhost\Ubuntu")), "/");
        assert_eq!(m.display_path(Path::new(r"\\?\UNC\wsl.localhost\Ubuntu\root")), "/root");
        // another distribution or a Windows path is shown as it is
        assert_eq!(m.display_path(Path::new(r"\\wsl.localhost\Debian\home\me")), r"\\wsl.localhost\Debian\home\me");
        assert_eq!(m.display_path(Path::new(r"C:\Users\me")), r"C:\Users\me");
        assert_eq!(m.separator(), '/');
    }

    #[test]
    fn network_paths_are_normalized_to_unc() {
        let m = AddressMode::Network(None);
        assert_eq!(m.resolve_text("nas/share/dir"), r"\\nas\share\dir");
        assert_eq!(m.resolve_text("nas\\share"), r"\\nas\share");
        assert_eq!(m.resolve_text("192.168.1.5/media/"), r"\\192.168.1.5\media\");
        assert_eq!(m.resolve_text(r"\\nas\share\dir"), r"\\nas\share\dir");
        assert_eq!(m.resolve_text("//nas/share/dir"), r"\\nas\share\dir");
        assert_eq!(m.resolve_text(r"\\nas\share/a"), r"\\nas\share\a");
        // not network paths: drives, commands, variables, relative names, URLs
        for t in [r"C:\Users\me", "cmd /k dir", "%USERPROFILE%\\x", "relative", "https://example.com/a", "@alias"] {
            assert_eq!(m.resolve_text(t), t, "{t:?}");
        }
        assert_eq!(m.separator(), '\\');
    }

    #[test]
    fn a_chosen_server_reads_a_drive_as_its_share() {
        let m = AddressMode::Network(Some("DESKTOP-5AP70BD".into()));
        assert_eq!(m.resolve_text(r"D:\CCF"), r"\\DESKTOP-5AP70BD\D\CCF");
        assert_eq!(m.resolve_text("D:/CCF"), r"\\DESKTOP-5AP70BD\D\CCF");
        assert_eq!(m.resolve_text("D:"), r"\\DESKTOP-5AP70BD\D");
        assert_eq!(m.resolve_text(r"D:\"), r"\\DESKTOP-5AP70BD\D");
        assert_eq!(m.resolve_text(r"E:\a\b"), r"\\DESKTOP-5AP70BD\E\a\b");
        assert_eq!(m.resolve_text("share/dir"), r"\\DESKTOP-5AP70BD\share\dir");
        // a full UNC path keeps its own server
        assert_eq!(m.resolve_text(r"\\other\x\y"), r"\\other\x\y");
        // commands and the like are untouched
        for t in ["cmd /k dir", "relative", "@alias", "https://example.com/a"] {
            assert_eq!(m.resolve_text(t), t, "{t:?}");
        }

    }

    #[test]
    fn the_mode_follows_the_tabs_folder() {
        assert_eq!(AddressMode::from_path(Path::new(r"C:\Users\me")), AddressMode::Windows);
        assert_eq!(AddressMode::from_path(Path::new(r"\\wsl.localhost\Ubuntu\home\me")), AddressMode::Wsl("Ubuntu".into()));
        assert_eq!(AddressMode::from_path(Path::new(r"\\wsl$\Debian")), AddressMode::Wsl("Debian".into()));
        assert_eq!(AddressMode::from_path(Path::new(r"\\?\UNC\wsl.localhost\Ubuntu\home")), AddressMode::Wsl("Ubuntu".into()));
        assert_eq!(AddressMode::from_path(Path::new(r"\\DESKTOP-5AP70BD\D\CCF")), AddressMode::Network(Some("DESKTOP-5AP70BD".into())));
        assert_eq!(AddressMode::from_path(Path::new(r"\\nas")), AddressMode::Network(Some("nas".into())));
        assert_eq!(AddressMode::from_path(Path::new(r"\\服务器\share")), AddressMode::Network(Some("服务器".into())));
        assert_eq!(AddressMode::from_path(Path::new("/home/me")), AddressMode::Windows);
        // a WSL server with no distribution yet is not a distribution's mode
        assert_eq!(AddressMode::from_path(Path::new(r"\\wsl.localhost")), AddressMode::Windows);
    }
}
