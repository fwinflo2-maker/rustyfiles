//! Starting apps from the Start panel on Linux: the real launcher arrives with the desktop-entry work; these are safe stubs.

use std::path::{Path, PathBuf};

use crate::apps::App;

pub fn launch(_app: &App) -> anyhow::Result<()> {
    anyhow::bail!("not supported on Linux yet")
}

pub fn location(_app: &App) -> Option<PathBuf> {
    None
}

pub fn launch_as_admin(_app: &App) -> anyhow::Result<()> {
    anyhow::bail!("not supported on Linux yet")
}

pub fn launch_file_as_admin(_path: &Path) -> anyhow::Result<()> {
    anyhow::bail!("not supported on Linux yet")
}

pub fn is_cancelled(_e: &anyhow::Error) -> bool {
    false
}

/// The target a shell item's parsing path names ([`App::parsing`]). None on Linux in stage 1: no shell property store.
pub(crate) fn target_of(_parsing: &str) -> Option<PathBuf> {
    None
}
