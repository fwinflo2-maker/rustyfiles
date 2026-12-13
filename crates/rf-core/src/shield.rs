//! The UAC shield Explorer stamps on an icon (issue 2189). Whether an item gets one is decided here, pure: a program whose
//! manifest asks for administrator rights, a shortcut that says "run as administrator", or a shortcut to such a program.
//! Reading the manifest out of an .exe and the flags out of a .lnk is the platform layer's work (`rf-win`).

/// The `requestedExecutionLevel` of a program's manifest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecLevel {
    /// Runs with the user's own rights: no prompt.
    AsInvoker,
    /// Takes the most it can get: a prompt for an administrator.
    HighestAvailable,
    /// Always asks for an administrator: a prompt for everyone.
    RequireAdministrator,
}

impl ExecLevel {
    /// The level an attribute value names (`requireAdministrator`, ...), in any case.
    pub fn parse(v: &str) -> Option<Self> {
        match v.trim().to_ascii_lowercase().as_str() {
            "asinvoker" => Some(Self::AsInvoker),
            "highestavailable" => Some(Self::HighestAvailable),
            "requireadministrator" => Some(Self::RequireAdministrator),
            _ => None,
        }
    }

    /// Whether starting it can show Windows' consent prompt (UAC), which is what the shield warns about.
    pub fn can_elevate(self) -> bool {
        matches!(self, Self::HighestAvailable | Self::RequireAdministrator)
    }
}

/// The `requestedExecutionLevel` a manifest asks for (`None` for one that names none, as a program from before Vista's
/// manifests does).
pub fn exec_level(manifest: &str) -> Option<ExecLevel> {
    // The element is <requestedExecutionLevel level="..." uiAccess="..."/>, usually below <requestedPrivileges>, and
    // its attributes may come in any order. A commented-out element asks for nothing.
    let text = without_comments(manifest);
    let mut rest = text.as_str();
    while let Some(at) = find_any_case(rest, "requestedexecutionlevel") {
        rest = &rest[at + "requestedexecutionlevel".len()..];
        let Some(end) = rest.find('>') else { break };
        if let Some(level) = attribute(&rest[..end], "level").and_then(|v| ExecLevel::parse(&v)) {
            return Some(level);
        }
        rest = &rest[end..];
    }
    None
}

/// `s` with every `<!-- ... -->` taken out: a manifest may keep an old level in a comment.
fn without_comments(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find("<!--") {
        out.push_str(&rest[..at]);
        match rest[at + 4..].find("-->") {
            Some(end) => rest = &rest[at + 4 + end + 3..],
            None => return out,
        }
    }
    out.push_str(rest);
    out
}

fn find_any_case(hay: &str, needle: &str) -> Option<usize> {
    let lower = hay.to_ascii_lowercase();
    lower.find(needle)
}

/// The value of the attribute `name` (`level="requireAdministrator"`, or single quotes) inside a tag's text.
fn attribute(tag: &str, name: &str) -> Option<String> {
    let mut rest = tag;
    while let Some(at) = find_any_case(rest, name) {
        let after = &rest[at + name.len()..];
        // the name has to be a whole attribute: level=, not uiLevel=
        let whole = rest[..at].chars().next_back().is_none_or(|c| !c.is_ascii_alphanumeric());
        let trimmed = after.trim_start();
        if whole && let Some(value) = trimmed.strip_prefix('=') {
            let value = value.trim_start();
            let quote = value.chars().next()?;
            if quote == '"' || quote == '\'' {
                let end = value[1..].find(quote)?;
                return Some(value[1..1 + end].to_string());
            }
        }
        rest = after;
    }
    None
}

/// What the platform layer found out about one item.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ShieldFacts {
    /// The level of the item itself, when it is a program that has a manifest.
    pub program: Option<ExecLevel>,
    /// A shortcut's "Run as administrator" (SLDF_RUNAS_USER).
    pub runs_as_admin: bool,
    /// The level of a shortcut's target, when that is a program.
    pub target: Option<ExecLevel>,
}

/// Whether the item's icon gets the shield: the answer Explorer's overlay gives.
pub fn needs_shield(f: ShieldFacts) -> bool {
    f.runs_as_admin || f.program.is_some_and(ExecLevel::can_elevate) || f.target.is_some_and(ExecLevel::can_elevate)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ADMIN: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="requireAdministrator" uiAccess="false" />
      </requestedPrivileges>
    </security>
  </trustInfo>
</assembly>"#;
    const NORMAL: &str = r#"<assembly><trustInfo><security><requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
    </requestedPrivileges></security></trustInfo></assembly>"#;

    fn facts(program: Option<&str>, runs_as_admin: bool, target: Option<&str>) -> ShieldFacts {
        ShieldFacts {
            program: program.and_then(exec_level),
            runs_as_admin,
            target: target.and_then(exec_level),
        }
    }

    #[test]
    fn an_admin_program_gets_the_shield() {
        assert!(needs_shield(facts(Some(ADMIN), false, None)));
    }

    #[test]
    fn a_normal_program_does_not() {
        assert!(!needs_shield(facts(Some(NORMAL), false, None)));
    }

    #[test]
    fn a_shortcut_to_an_admin_program_gets_the_shield() {
        assert!(needs_shield(facts(None, false, Some(ADMIN))));
    }

    #[test]
    fn a_shortcut_that_runs_as_admin_gets_the_shield() {
        assert!(needs_shield(facts(None, true, None)));
    }

    #[test]
    fn a_manifest_without_a_level_asks_for_nothing() {
        assert_eq!(exec_level("<assembly><trustInfo/></assembly>"), None);
        assert!(!needs_shield(facts(None, false, None)));
    }

    #[test]
    fn the_level_attribute_is_read_whatever_its_order_and_case() {
        let m = r#"<assembly><requestedExecutionLevel uiAccess="false" Level='REQUIREADMINISTRATOR'/></assembly>"#;
        assert_eq!(exec_level(m), Some(ExecLevel::RequireAdministrator));
        let m = r#"<assembly><requestedExecutionLevel Level="HighestAvailable"/></assembly>"#;
        assert_eq!(exec_level(m), Some(ExecLevel::HighestAvailable));
    }

    #[test]
    fn a_commented_out_level_asks_for_nothing() {
        let m = r#"<assembly><!-- <requestedExecutionLevel level="requireAdministrator"/> --></assembly>"#;
        assert_eq!(exec_level(m), None);
    }

    #[test]
    fn highest_available_may_prompt_an_administrator() {
        assert!(ExecLevel::HighestAvailable.can_elevate());
        assert!(ExecLevel::RequireAdministrator.can_elevate());
        assert!(!ExecLevel::AsInvoker.can_elevate());
    }
}
