//! Linux stand-in for the Windows Chinese pinyin table: sorting falls back to the desktop's alphabetical order.

pub(super) struct Pinyin;

impl Pinyin {
    pub(super) fn new() -> Option<Self> {
        None
    }

    #[allow(dead_code)]
    pub(super) fn name(&self, _name: &str) -> Option<String> {
        None
    }
}
