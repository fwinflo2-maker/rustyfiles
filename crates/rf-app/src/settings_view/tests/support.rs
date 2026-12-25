use crate::t;
use super::{Found, Page, experimental, index_of, kept, ranked_in, slider_key_in, slider_position_at};

/// The heading of a page: its name, and "(deneysel)" after it for an experimental page.
#[cfg(test)]
pub(super) fn page_title(page: Page, name: &str) -> String {
    if experimental(page) { format!("{name} ({})", t!("deneysel")) } else { name.to_string() }
}

/// The search over settings folded for it alone (the tests' way).
#[cfg(test)]
pub(super) fn ranked(all: &[Found], query: &str) -> Vec<(Found, crate::settings_search::Hit)> {
    let kept = kept(all);
    ranked_in(&kept, &index_of(&kept), query)
}

/// [`ranked`] without the how (the tests' view of the order).
#[cfg(test)]
pub(super) fn matching(all: Vec<Found>, query: &str) -> Vec<Found> {
    ranked(&all, query).into_iter().map(|(f, _)| f).collect()
}

/// The page `--settings=<name>` asks for (an unknown name: DirectLook's, what the argument was first made for).
#[cfg(test)]
pub fn page_from_arg(name: &str) -> Page {
    match name {
        "speed" => Page::Speed,
        "general" => Page::General,
        "appearance" => Page::Appearance,
        "dock" => Page::Dock,
        "filetypes" => Page::FileTypes,
        "hypersearch" => Page::Search,
        "advanced" => Page::Advanced,
        "addons" => Page::Addons,
        "about" => Page::About,
        _ => Page::Look,
    }
}

/// The value (0..=100) under the pointer: `left` and `width` are the slider's box, the thumb's centre travels from half a thumb
/// inside the left edge to half a thumb inside the right one. `thumb` is the thumb's width AT REST (the classic round one, or the
/// liquid capsule): a thumb that grows while it is held keeps its centre, so the mapping does not change under the pointer.
#[cfg(test)]
pub(super) fn slider_value_at(x: f32, left: f32, width: f32, thumb: f32) -> u8 {
    slider_position_at(x, left, width, thumb, 100)
}

/// What a key does to a slider that has the focus: the new value, or `None` for a key the slider does not take. Arrows move by 1,
/// Shift or Page Up / Down by 10, Home and End jump to the ends.
#[cfg(test)]
pub(super) fn slider_key(value: u8, key: &str, shift: bool) -> Option<u8> {
    slider_key_in(value, key, shift, 100, 10)
}
