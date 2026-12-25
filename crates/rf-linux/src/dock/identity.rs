//! Process identity and task grouping arrive with Linux window tracking (stage 2); safe stubs for now.

use std::path::Path;

use crate::stubs::tasklist::Task;

pub(super) fn store_id(_exe: &Path) -> Option<String> {
    None
}

pub fn process_aumid(_pid: u32) -> Option<String> {
    None
}

pub fn running_groups() -> Vec<(String, Vec<Task>)> {
    Vec::new()
}

pub fn running_groups_on(_all_desktops: bool) -> Vec<(String, Vec<Task>)> {
    Vec::new()
}
