//! The context menu items' IDs and the order the user chose for them (issue 285).
//! Only the items with a switch in Settings › Context menu are here: the rest stay in their fixed places.

use crate::fluent_menu::Item;
use crate::settings::MenuPrefs;

/// The ID and Turkish label of every reorderable context menu item, in their built-in order.
/// This is the order a user who has not reordered anything sees.
pub const ITEMS: &[(&str, &str)] = &[
    ("open", "Aç"),
    ("open_in_new_tab", "Yeni sekmede aç"),
    ("open_in_background_tab", "Yeni sekmede arka planda aç"),
    ("open_in_new_window", "Yeni pencerede aç"),
    ("copy_path", "Öğe yolunu kopyala"),
    ("create_shortcut", "Kısayol oluştur"),
    ("pin", "Kenar çubuğuna sabitle"),
    ("compress", "Sıkıştır / Çıkar"),
    ("convert", "Dönüştür"),
    ("tags", "Etiketler"),
    ("select", "Seç"),
    ("shelf", "Rafa ekle"),
    ("terminal", "Terminalde aç"),
    ("send_to", "Gönder"),
    ("print", "Yazdır"),
    ("properties", "Özellikler"),
    // background menu items
    ("refresh", "Yenile"),
    ("show_hidden", "Gizli öğeleri göster"),
];

/// The IDs in the order the user chose, with the built-in order for any item the user did
/// not name (a new item in a new version), so a saved order never hides a command.
pub fn order_keys(mp: &MenuPrefs) -> Vec<&'static str> {
    if mp.order.is_empty() {
        return ITEMS.iter().map(|(id, _)| *id).collect();
    }
    let mut out: Vec<&'static str> = Vec::with_capacity(ITEMS.len());
    for id in &mp.order {
        if let Some((key, _)) = ITEMS.iter().find(|(k, _)| *k == id.as_str()) {
            if !out.contains(key) {
                out.push(key);
            }
        }
    }
    // new items not in the saved order: appended at their built-in place
    for (key, _) in ITEMS {
        if !out.contains(key) {
            out.push(key);
        }
    }
    out
}

/// The Turkish label of an item ID (for the settings page).
pub fn label_of(id: &str) -> Option<&'static str> {
    ITEMS.iter().find(|(k, _)| *k == id).map(|(_, l)| crate::i18n::t(l))
}

/// Reorders the switchable items in `v` according to the user's order (issue 285).
/// Items that are not switchable stay where they are. The switchable items are moved
/// as a block: the first switchable item's position is where the reordered block goes.
pub fn reorder_in_place(v: &mut Vec<Item>, mp: &MenuPrefs) {
    use crate::fluent_menu::Item;
    
    if mp.order.is_empty() {
        return;
    }
    // 1. Find the indices of the switchable items and remember their items by ID.
    let mut positions: Vec<(usize, &'static str)> = Vec::new();
    let mut taken: std::collections::HashMap<&'static str, Item> = std::collections::HashMap::new();

    let mut i = 0;
    while i < v.len() {
        if let Some(id) = item_id(&v[i]) {
            if positions.iter().any(|(_, k)| *k == id) {
            // already taken (a duplicate like the side button)? leave it
            } else {
                positions.push((i, id));
            }
        }
        i += 1;
    }

    if positions.is_empty() {
        return;
    }

    // 2. Take each switchable item out of v, preserving the order it was found in.
    //    We take them out from the back to keep the indices stable.
    for &(ix, id) in positions.iter().rev() {
        let item = v.remove(ix);
        taken.insert(id, item);
    }
    let at = positions.iter().map(|(ix, _)| *ix).min().unwrap_or(0);

    // 3. Push them back in the user's order, starting at `at`.
    let mut put_back = Vec::new();
    for key in order_keys(mp) {
        if let Some(item) = taken.remove(key) {
            put_back.push(item);
        }
    }
    for item in put_back.into_iter().rev() {
        v.insert(at, item);
    }
}

/// The switchable ID of a menu item, if it has one.
fn item_id(item: &crate::fluent_menu::Item) -> Option<&'static str> {
    use crate::fluent_menu::Item;
    let label = match item {
        Item::Action { label, .. } | Item::Sub { label, .. } => label.as_ref(),
        _ => return None, // Separator, Pair, etc.
    };
    ITEMS.iter().find(|(_, l)| crate::i18n::t(l) == label).map(|(id, _)| *id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_order_is_the_built_in_order() {
        let mp = MenuPrefs::default();
        let order = order_keys(&mp);
        assert_eq!(order.len(), ITEMS.len());
        for (i, (id, _)) in ITEMS.iter().enumerate() {
            assert_eq!(order[i], *id);
        }
    }

    #[test]
    fn a_saved_order_wins_and_new_items_are_appended() {
        let mut mp = MenuPrefs::default();
        mp.order = vec!["open".to_string(), "refresh".to_string()];
        let order = order_keys(&mp);
        assert_eq!(order[0], "open");
        assert_eq!(order[1], "refresh");
        // everything else is still there, after
        assert_eq!(order.len(), ITEMS.len());
    }

    #[test]
    fn an_unknown_id_is_ignored() {
        let mut mp = MenuPrefs::default();
        mp.order = vec!["nonsense".to_string(), "open".to_string()];
        let order = order_keys(&mp);
        assert_eq!(order[0], "open");
        assert_eq!(order.len(), ITEMS.len());
    }
}