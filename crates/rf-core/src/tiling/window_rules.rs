//! Application-specific window matching rules and built-in exclusion heuristics.

use serde::{Deserialize, Serialize};

use super::layout_engine::WorkspaceId;

/// Action taken when a window rule matches.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleAction {
    /// Leave the window completely unmanaged (never move, hide, or tile).
    Ignore,
    /// Manage the window as floating (included in workspace switching, not tiled).
    #[default]
    Float,
    /// Force tiling even if heuristics suggest floating.
    Tile,
    /// Automatically place the window onto a specific workspace (1-based).
    Workspace(u32),
    /// Automatically place the window onto a monitor matching its device name (e.g. `\\.\DISPLAY2`).
    Monitor(String),
}

/// Criteria for matching a window. Every specified (`Some`) field must match.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowRule {
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Executable file name (e.g. `"notepad.exe"`) or glob (`"*helper*"`), case-insensitive.
    #[serde(default)]
    pub exe: Option<String>,
    /// Win32 class name (e.g. `"#32770"` or `"Mozilla*"`), case-insensitive.
    #[serde(default)]
    pub class: Option<String>,
    /// Window title substring or glob (`"*Picture-in-Picture*"`), case-insensitive.
    #[serde(default)]
    pub title: Option<String>,
    pub action: RuleAction,
}

const fn default_true() -> bool {
    true
}

/// Immutable facts about a window used for rule evaluation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WindowDescriptor {
    pub exe: String,
    pub class: String,
    pub title: String,
    pub is_dialog: bool,
    pub is_popup: bool,
    pub is_tool_window: bool,
    pub is_topmost: bool,
    pub is_resizable: bool,
    pub has_owner: bool,
    pub is_elevated: bool,
    pub is_own_shell_overlay: bool,
}

/// Combined outcome of evaluating rules and heuristics for a window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleVerdict {
    pub managed: bool,
    pub floating: bool,
    pub workspace: Option<WorkspaceId>,
    pub monitor_name: Option<String>,
}

impl Default for RuleVerdict {
    fn default() -> Self {
        Self {
            managed: true,
            floating: false,
            workspace: None,
            monitor_name: None,
        }
    }
}

/// Case-insensitive wildcard matcher supporting `*` and `?`.
pub fn glob_matches(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.trim().to_ascii_lowercase().chars().collect();
    let t: Vec<char> = text.trim().to_ascii_lowercase().chars().collect();
    if p.is_empty() {
        return true;
    }
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_p, mut star_t) = (None, 0usize);

    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_p = Some(pi);
            star_t = ti;
            pi += 1;
        } else if let Some(sp) = star_p {
            pi = sp + 1;
            star_t += 1;
            ti = star_t;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn exe_basename(exe: &str) -> &str {
    exe.rsplit(['\\', '/']).next().unwrap_or(exe)
}

impl WindowRule {
    pub fn matches(&self, desc: &WindowDescriptor) -> bool {
        if !self.enabled {
            return false;
        }
        let has_any = self.exe.as_ref().is_some_and(|s| !s.trim().is_empty())
            || self.class.as_ref().is_some_and(|s| !s.trim().is_empty())
            || self.title.as_ref().is_some_and(|s| !s.trim().is_empty());
        if !has_any {
            return false;
        }
        if let Some(pat) = self.exe.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            let base = exe_basename(&desc.exe);
            if !glob_matches(pat, base) && !glob_matches(pat, &desc.exe) {
                return false;
            }
        }
        if let Some(pat) = self.class.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            if !glob_matches(pat, &desc.class) {
                return false;
            }
        }
        if let Some(pat) = self.title.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            let ok = if pat.contains('*') || pat.contains('?') {
                glob_matches(pat, &desc.title)
            } else {
                desc.title.to_ascii_lowercase().contains(&pat.to_ascii_lowercase())
            };
            if !ok {
                return false;
            }
        }
        true
    }
}

/// Built-in executables that should never be tiled (overlays, security prompts, capture tools).
const BUILTIN_IGNORE_EXES: &[&str] = &[
    "SearchHost.exe",
    "StartMenuExperienceHost.exe",
    "ShellExperienceHost.exe",
    "LockApp.exe",
    "consent.exe",
    "ScreenClippingHost.exe",
    "SnippingTool.exe",
    "ScreenSketch.exe",
    "PixPin.exe",
    "ShareX.exe",
    "flameshot.exe",
    "Greenshot.exe",
    "Lightshot.exe",
    "PowerToys.ColorPickerUI.exe",
    "PowerToys.PowerLauncher.exe",
    "Flow.Launcher.exe",
    "Raycast.exe",
];

/// Built-in executables that work best floating by default.
const BUILTIN_FLOAT_EXES: &[&str] = &[
    "Taskmgr.exe",
    "CalculatorApp.exe",
    "calc.exe",
    "mspaint.exe",
    "SnippingTool.exe",
    "CredentialUIBroker.exe",
    "ApplicationFrameHost.exe",
];

/// Built-in class names that are always ignored by the tiling engine.
const BUILTIN_IGNORE_CLASSES: &[&str] = &[
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "Shell_LightDismissOverlay",
    "MultitaskingViewFrame",
    "TaskListThumbnailWnd",
    "XamlExplorerHostIslandWindow",
    "Windows.UI.Core.CoreWindow",
    "ForegroundStaging",
    "tooltips_class32",
    "NotifyIconOverflowWindow",
    "TopLevelWindowForOverflowXamlIsland",
];

/// Rule evaluator combining user rules with safe Windows defaults.
#[derive(Clone, Debug, Default)]
pub struct WindowRuleEngine {
    user_rules: Vec<WindowRule>,
}

impl WindowRuleEngine {
    pub fn new(user_rules: Vec<WindowRule>) -> Self {
        Self { user_rules }
    }

    pub fn rules(&self) -> &[WindowRule] {
        &self.user_rules
    }

    pub fn set_rules(&mut self, rules: Vec<WindowRule>) {
        self.user_rules = rules;
    }

    /// Evaluates `desc` against user rules first, then built-in exclusions & style heuristics.
    pub fn evaluate(&self, desc: &WindowDescriptor) -> RuleVerdict {
        if desc.is_own_shell_overlay {
            return RuleVerdict {
                managed: false,
                floating: true,
                workspace: None,
                monitor_name: None,
            };
        }
        if BUILTIN_IGNORE_CLASSES
            .iter()
            .any(|c| c.eq_ignore_ascii_case(&desc.class))
        {
            return RuleVerdict {
                managed: false,
                floating: true,
                workspace: None,
                monitor_name: None,
            };
        }

        let mut verdict = RuleVerdict::default();
        let mut explicit_tile = false;
        let mut explicit_float = false;

        for rule in &self.user_rules {
            if !rule.matches(desc) {
                continue;
            }
            match &rule.action {
                RuleAction::Ignore => {
                    verdict.managed = false;
                    return verdict;
                }
                RuleAction::Float => {
                    explicit_float = true;
                    verdict.floating = true;
                }
                RuleAction::Tile => {
                    explicit_tile = true;
                    verdict.floating = false;
                }
                RuleAction::Workspace(ws) => {
                    if *ws >= 1 {
                        verdict.workspace = Some(WorkspaceId(*ws));
                    }
                }
                RuleAction::Monitor(mon) => {
                    if !mon.trim().is_empty() {
                        verdict.monitor_name = Some(mon.trim().to_string());
                    }
                }
            }
        }

        let base_exe = exe_basename(&desc.exe);
        if !explicit_tile
            && BUILTIN_IGNORE_EXES
                .iter()
                .any(|e| e.eq_ignore_ascii_case(base_exe))
        {
            verdict.managed = false;
            return verdict;
        }

        // Elevated windows cannot be moved/resized by a standard-integrity process; mark unmanaged
        // unless explicitly matched so we never spin retrying SetWindowPos.
        if desc.is_elevated {
            verdict.managed = false;
            return verdict;
        }

        if !explicit_tile && !explicit_float {
            let title_lower = desc.title.to_ascii_lowercase();
            let pip = title_lower.contains("picture-in-picture") || title_lower.contains("picture in picture");
            let builtin_float = BUILTIN_FLOAT_EXES
                .iter()
                .any(|e| e.eq_ignore_ascii_case(base_exe));

            if desc.is_dialog
                || desc.is_popup
                || desc.is_tool_window
                || desc.has_owner
                || !desc.is_resizable
                || pip
                || builtin_float
            {
                verdict.floating = true;
            }
        }

        verdict
    }
}
