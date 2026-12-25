use std::collections::HashSet;
use std::path::{Path, PathBuf};

fn card_text_margin() -> f32 {
    use super::{CARD_FACT_LINE, CARD_LINE_GAP, CARD_NAME_LINE, CARD_ROW_H, GRID_GAP};
    (CARD_ROW_H - f32::from(GRID_GAP) - (CARD_NAME_LINE + 3. * CARD_FACT_LINE + 3. * CARD_LINE_GAP)) / 2.
}

fn tile_name_room(size: usize, compact: bool) -> f32 {
    use super::{COMPACT_TILE_SAVE, GRID_GAP, GRID_SIZES, TILE_VISUAL};
    let (_, row, thumb) = GRID_SIZES[size];
    let visual = thumb as f32 * TILE_VISUAL;
    let (row, padding, frame, gap) = if compact { (row - COMPACT_TILE_SAVE, 4., 0., 0.) } else { (row, 8., 4., 4.) };
    row - f32::from(GRID_GAP) - 2. - padding - (visual + frame) - gap
}

fn recent_entry(target: &str, is_dir: bool) -> crate::places::Recent {
    crate::places::Recent {
        name: target.to_string(),
        target: PathBuf::from(target),
        used_ms: 0,
        is_dir,
        size: None,
        created_ms: None,
    }
}

#[test]
fn sorted_recent_paths_is_deterministic() {
    let mut selected = HashSet::new();
    selected.insert(PathBuf::from("c.txt"));
    selected.insert(PathBuf::from("a.txt"));
    selected.insert(PathBuf::from("b.txt"));
    assert_eq!(
        super::sorted_recent_paths(&selected),
        vec![PathBuf::from("a.txt"), PathBuf::from("b.txt"), PathBuf::from("c.txt")]
    );
}

#[test]
fn recent_drag_paths_uses_checked_group_only_when_pressed_is_checked() {
    let shown = vec![
        (PathBuf::from("1.txt"), false),
        (PathBuf::from("2.txt"), false),
        (PathBuf::from("3.txt"), false),
        (PathBuf::from("2.txt"), false),
        (PathBuf::from("10.txt"), false),
        (PathBuf::from("11.txt"), false),
    ];
    let selected: HashSet<PathBuf> = ["1.txt", "2.txt", "3.txt", "10.txt", "11.txt"]
        .into_iter()
        .map(PathBuf::from)
        .collect();

    assert_eq!(
        super::recent_drag_paths(Path::new("1.txt"), &selected, &shown),
        vec![
            PathBuf::from("1.txt"),
            PathBuf::from("2.txt"),
            PathBuf::from("3.txt"),
            PathBuf::from("10.txt"),
            PathBuf::from("11.txt"),
        ]
    );
    assert_eq!(
        super::recent_drag_paths(Path::new("3.txt"), &selected, &shown),
        vec![
            PathBuf::from("3.txt"),
            PathBuf::from("10.txt"),
            PathBuf::from("11.txt"),
            PathBuf::from("1.txt"),
            PathBuf::from("2.txt"),
        ]
    );
    assert_eq!(
        super::recent_drag_paths(Path::new("c.txt"), &selected, &shown),
        vec![PathBuf::from("c.txt")]
    );
    assert_eq!(
        super::recent_drag_paths(Path::new("a.txt"), &HashSet::new(), &shown),
        vec![PathBuf::from("a.txt")]
    );
    let mut with_hidden = selected;
    with_hidden.insert(PathBuf::from("99.txt"));
    assert_eq!(
        super::recent_drag_paths(Path::new("1.txt"), &with_hidden, &shown),
        vec![
            PathBuf::from("1.txt"),
            PathBuf::from("2.txt"),
            PathBuf::from("3.txt"),
            PathBuf::from("10.txt"),
            PathBuf::from("11.txt"),
            PathBuf::from("99.txt"),
        ]
    );
}

#[test]
fn recent_items_with_kind_preserves_order_and_deduplicates() {
    let recent = vec![
        recent_entry("b.txt", false),
        recent_entry("folder", true),
        recent_entry("b.txt", false),
        recent_entry("skip.txt", false),
        recent_entry("a.txt", false),
    ];
    let selected: HashSet<PathBuf> = [PathBuf::from("a.txt"), PathBuf::from("b.txt"), PathBuf::from("folder")]
        .into_iter()
        .collect();

    assert_eq!(
        super::recent_items_with_kind(&recent, &selected),
        vec![
            (PathBuf::from("b.txt"), false),
            (PathBuf::from("folder"), true),
            (PathBuf::from("a.txt"), false),
        ]
    );
}

/// An arrow key must bring the selected tile fully into view with the least scrolling.
#[test]
fn reveal_shift_scrolls_the_least() {
    use super::reveal_shift as shift;
    assert_eq!(shift(100., 500., 200., 250., 8.), 0., "already inside: stays");
    assert_eq!(shift(100., 500., 440., 498., 8.), -6., "below the edge: its bottom comes to the margin");
    assert_eq!(shift(100., 500., 520., 570., 8.), -78., "below the view");
    assert_eq!(shift(100., 500., 90., 140., 8.), 18., "above the edge: its top comes to the margin");
    assert_eq!(shift(100., 500., 20., 70., 8.), 88., "above the view");
    assert_eq!(shift(100., 500., 108., 160., 8.), 0., "exactly on the margin");
    assert_eq!(shift(100., 150., 300., 400., 8.), -192., "taller than the view: lined up by its top");
}

/// The arrow keys on Home (issue 2072): pinned folders in 3 columns (5 tiles), drives in 2 (3 tiles), the recent list (2 rows).
#[test]
fn the_arrow_keys_walk_homes_tiles() {
    use super::{HomeMove::*, home_step as step};
    let g = [(3, 5), (2, 3), (1, 2)];
    assert_eq!(step(&g, None, Down), Some((0, 0)), "nothing selected yet: the first tile");
    assert_eq!(step(&g, None, Up), Some((2, 1)), "or the last");
    assert_eq!(step(&g, Some((0, 0)), Right), Some((0, 1)));
    assert_eq!(step(&g, Some((0, 4)), Right), Some((1, 0)), "past a group's last tile: the next group's first");
    assert_eq!(step(&g, Some((1, 0)), Left), Some((0, 4)));
    assert_eq!(step(&g, Some((0, 0)), Left), Some((0, 0)), "the first tile stays");
    assert_eq!(step(&g, Some((2, 1)), Right), Some((2, 1)), "the last too");
    assert_eq!(step(&g, Some((0, 1)), Down), Some((0, 4)), "the same column of the row below");
    assert_eq!(step(&g, Some((0, 2)), Down), Some((0, 4)), "or its last tile when it is shorter");
    assert_eq!(step(&g, Some((0, 4)), Down), Some((1, 1)), "across a group's title");
    assert_eq!(step(&g, Some((0, 3)), Down), Some((1, 0)));
    assert_eq!(step(&g, Some((1, 2)), Up), Some((1, 0)));
    assert_eq!(step(&g, Some((1, 1)), Up), Some((0, 4)), "into the previous group's last row");
    assert_eq!(step(&g, Some((1, 0)), Up), Some((0, 3)));
    assert_eq!(step(&g, Some((1, 2)), Down), Some((2, 0)), "the recent list is one column");
    assert_eq!(step(&g, Some((2, 0)), Down), Some((2, 1)));
    assert_eq!(step(&g, Some((2, 0)), Up), Some((1, 2)));
    assert_eq!(step(&g, Some((0, 1)), Up), Some((0, 1)), "the top row stays");
    assert_eq!(step(&[(3, 0), (1, 2)], None, Down), Some((1, 0)), "an empty group is passed over");
    assert_eq!(step(&[], None, Down), None, "Home without tiles");
}

/// Home, End, Page Up and Page Down on Home.
#[test]
fn home_end_and_the_pages_on_home() {
    use super::{HomeMove::*, home_jump as jump, home_page_rows};
    let g = [(3, 5), (2, 3), (1, 2)];
    assert_eq!(jump(&g, Some((1, 1)), First, 4), Some((0, 0)));
    assert_eq!(jump(&g, Some((0, 0)), Last, 4), Some((2, 1)));
    assert_eq!(jump(&[(3, 0), (1, 2), (1, 0)], None, Last, 4), Some((1, 1)), "empty groups are passed over");
    assert_eq!(jump(&[(3, 0)], None, First, 4), None, "no tiles");
    // a page is `rows` steps of the arrow key: the column is kept where the row has it
    assert_eq!(jump(&g, Some((0, 0)), PageDown, 2), Some((1, 0)), "(0,0) down is (0,3), then the next group");
    assert_eq!(jump(&g, Some((0, 1)), PageDown, 1), Some((0, 4)));
    assert_eq!(jump(&g, Some((0, 0)), PageDown, 99), Some((2, 1)), "stops on the last row");
    assert_eq!(jump(&g, Some((2, 1)), PageDown, 3), Some((2, 1)), "and stays there");
    assert_eq!(jump(&g, Some((2, 1)), PageUp, 3), Some((1, 0)));
    assert_eq!(jump(&g, Some((0, 4)), PageUp, 99), Some((0, 1)), "the first row, in its column");
    assert_eq!(jump(&g, None, PageDown, 1), Some((0, 0)), "nothing selected: the first tile");
    assert_eq!(jump(&g, Some((0, 0)), Down, 5), Some((0, 3)), "the plain moves are the arrows'");
    assert_eq!(home_page_rows(345., 56.), 4);
    assert_eq!(home_page_rows(345., 0.), 4, "a tile not drawn yet: the usual height");
    assert_eq!(home_page_rows(40., 56.), 1, "never less than a row");
}

/// Letters typed on Home look a tile up by its name.
#[test]
fn typed_letters_find_a_tile_on_home() {
    use super::home_find;
    let names: Vec<Vec<String>> = [vec!["desktop", "downloads", "documents"], vec!["windows (c:)", "data (d:)"], vec!["draft.txt"]]
        .iter()
        .map(|g| g.iter().map(|s| s.to_string()).collect())
        .collect();
    assert_eq!(home_find(&names, None, "d", true), Some((0, 0)), "nothing selected: the first");
    assert_eq!(home_find(&names, Some((0, 0)), "d", true), Some((0, 1)), "a new search goes on after the selected tile");
    assert_eq!(home_find(&names, Some((0, 0)), "do", false), Some((0, 1)), "typing on narrows from the selected one");
    assert_eq!(home_find(&names, Some((0, 1)), "dd", true), Some((0, 2)), "one letter again: the next with it");
    assert_eq!(home_find(&names, Some((2, 0)), "d", true), Some((0, 0)), "wraps round the end");
    assert_eq!(home_find(&names, Some((0, 0)), "w", true), Some((1, 0)));
    assert_eq!(home_find(&names, Some((0, 0)), "x", true), None);
    assert_eq!(home_find(&[], None, "d", true), None);
}

#[test]
fn a_cut_name_keeps_its_extension() {
    use super::split_for_ellipsis as split;
    assert_eq!(split("model v1.2 final.safetensors", false), ("model v1.2 final", ".safetensors"));
    assert_eq!(split("README", false), ("README", ""));
    assert_eq!(split(".gitignore", false), (".gitignore", ""));
    assert_eq!(split("backup.2024", true), ("backup.2024", ""), "a folder");
    assert_eq!(split("Notes. And more words here", false), ("Notes. And more words here", ""), "a dot in a sentence");
}

/// A tile's picture is asked for at the pixels its box has on the screen when that is more than the size step's own, and at
/// those pixels exactly (issue 253).
#[test]
fn a_tiles_picture_is_asked_for_at_the_boxs_own_pixels() {
    use super::picture_px;
    use gpui::px;
    assert_eq!(picture_px(128, px(96.), 1.0), 128, "100 %: the step's own");
    assert_eq!(picture_px(128, px(96.), 1.25), 128, "125 %: the box is 120 px, the step's 128 cover it");
    assert_eq!(picture_px(128, px(96.), 1.5), 144);
    assert_eq!(picture_px(128, px(96.), 1.75), 168, "175 %: 168, not 176");
    assert_eq!(picture_px(96, px(60.), 1.75), 105, "a card");
    assert_eq!(picture_px(32, px(20.), 1.75), 35, "the List layout");
}

/// A card with all four lines (a file: name, type, size, date) keeps them inside itself, and two cards' texts stand further
/// apart than two lines of one card: the eye has to see which lines belong together (issue 366).
#[test]
fn a_cards_four_lines_fit_and_stand_apart_from_the_next_cards() {
    use super::{CARD_LINE_GAP, GRID_GAP};
    let margin = card_text_margin();
    assert!(margin >= 4., "{margin} px above and below a card's text");
    let between_cards = 2. * margin + f32::from(GRID_GAP);
    assert!(between_cards >= 4. * CARD_LINE_GAP, "{between_cards} px between two cards' texts, {CARD_LINE_GAP} between two lines");
}

/// Issue 3845: three cards in a window that has no room for a fourth take a third of the row each.
#[test]
fn tiles_that_fill_the_row_share_it_and_never_get_smaller() {
    use super::filled_tile_w;
    assert_eq!(filled_tile_w(300., 1208., 3, 4.), 400.);
    assert_eq!(filled_tile_w(300., 912., 3, 4.), 301., "three just fit: nearly the size chosen");
    assert_eq!(filled_tile_w(300., 200., 1, 4.), 300., "a list narrower than one tile: as before");
    for cols in 1..20usize {
        let avail = 104. * cols as f32 + 77.;
        let row = (filled_tile_w(100., avail, cols, 4.) + 4.) * cols as f32 - 4.;
        assert!(row <= avail && avail - row < cols as f32, "{cols} tiles: {row} of {avail} px");
    }
}

#[test]
fn a_tiles_name_is_as_large_as_the_lists_and_the_tile_grows_with_it() {
    use super::{TILE_NAME_LINE, tile_name_line, tile_row_h};
    assert_eq!(tile_name_line(12.), TILE_NAME_LINE, "File Explorer's measures: as before");
    assert_eq!(tile_name_line(14.), 19., "the list's 14 px");
    assert_eq!(tile_name_line(15.68), 21., "the larger text size");
    assert_eq!(tile_name_line(10.5), TILE_NAME_LINE, "never lower than before");
    assert_eq!(tile_row_h(150., 0, TILE_NAME_LINE), 150., "lines of 16 px: the row as measured");
    assert_eq!(tile_row_h(150., 0, 19.), 156., "two lines 3 px higher each");
    assert_eq!(tile_row_h(150., 1, 19.), 175., "and a third line of 19 px");
}

#[test]
fn a_tile_has_room_for_two_whole_lines_of_its_name_at_every_size() {
    use super::{GRID_SIZES, TILE_NAME_LINE};
    for size in 0..GRID_SIZES.len() {
        for compact in [false, true] {
            let room = tile_name_room(size, compact);
            assert!(room >= 2. * TILE_NAME_LINE, "size {size}, compact {compact}: {room} px for the name");
        }
    }
}

use super::{grid_hover_step, tile_cols};

#[test]
fn a_sliced_tile_stays_lit_whichever_order_its_slices_are_told_in() {
    // the pointer moves from the tile's first slice to its second: told "on" before "off", or "off" before "on"
    let one = grid_hover_step(None, 3, true);
    assert_eq!(grid_hover_step(grid_hover_step(one, 3, true), 3, false), Some((3, 1)));
    assert_eq!(grid_hover_step(grid_hover_step(one, 3, false), 3, true), Some((3, 1)));
    // onto another tile: the old one's late "off" does not put the new one out
    assert_eq!(grid_hover_step(grid_hover_step(one, 4, true), 3, false), Some((4, 1)));
    // off its last slice: nothing lit
    assert_eq!(grid_hover_step(one, 3, false), None);
}

#[test]
fn cards_stay_between_min_and_max_and_equal() {
    for avail in [300f32, 600., 893., 1000., 1400., 2000.] {
        for (min, max) in [(140f32, 220f32), (240., 340.)] {
            let n = tile_cols(avail, min, max, 12.) as f32;
            let w = (avail - 12. * (n - 1.)) / n;
            assert!(w <= max + 0.01 || n == 1., "{avail}: {n} cols of {w}");
            assert!(w >= min - 0.01 || n == 1., "{avail}: {n} cols of {w}");
        }
    }
    assert_eq!(tile_cols(100., 140., 220., 12.), 1); // narrow: one column
}

/// Grouping by year / month puts the newest first; a key the entry can't give (tag, folder)
/// comes from the caller, and without it everything is one group.
#[test]
fn calendar_and_extra_groups() {
    use super::{GroupBy, Row, compute_view};
    use chrono::TimeZone;
    use rf_core::{Entry, EntryKind, entry::Filter, sort::SortSpec};
    let at = |y: i32, m: u32, d: u32| chrono::Local.with_ymd_and_hms(y, m, d, 12, 0, 0).unwrap().timestamp_millis();
    let entries = vec![
        Entry::new("eski.txt", EntryKind::File, 1, at(2024, 3, 5), 0, 0),
        Entry::new("yeni.txt", EntryKind::File, 1, at(2026, 11, 11), 0, 0),
        Entry::new("ekim.txt", EntryKind::File, 1, at(2026, 10, 2), 0, 0),
    ];
    let headers = |g: GroupBy, extra: super::Extra| -> Vec<(String, usize)> {
        compute_view(&entries, &Filter::default(), SortSpec::default(), rf_core::SortThen::NONE, g, extra)
            .rows
            .iter()
            .filter_map(|r| match r {
                Row::Header(l, n) => Some((l.to_string(), *n)),
                Row::Item(_) => None,
            })
            .collect()
    };
    assert_eq!(headers(GroupBy::Year, None), vec![("2026".to_string(), 2), ("2024".to_string(), 1)]);
    let months = headers(GroupBy::Month, None);
    assert_eq!(months.len(), 3);
    assert!(months[0].0.ends_with("2026") && months[1].0.ends_with("2026") && months[2].0.ends_with("2024"), "{months:?}");
    assert_ne!(months[0].0, months[1].0);
    assert_eq!(headers(GroupBy::Day, None).len(), 3);
    // the first entry has a tag, the others none
    let tag = |i: u32| if i == 0 { (0, "Kırmızı".to_string()) } else { (u32::MAX, "Etiketsiz".to_string()) };
    assert_eq!(headers(GroupBy::Tag, Some(&tag)), vec![("Kırmızı".to_string(), 1), ("Etiketsiz".to_string(), 2)]);
    assert_eq!(headers(GroupBy::Tag, None).len(), 1);
    // every group has an index of its own, kept in folder layouts
    for (i, (g, _)) in GroupBy::ALL.iter().enumerate() {
        assert_eq!((g.index() as usize, GroupBy::from_index(i as u8)), (i, *g));
    }
    assert_eq!(GroupBy::from_index(200), GroupBy::None);
}

/// Filtering the cached sort order gives exactly what sorting the filtered entries gives.
#[test]
fn filtering_the_sorted_order_matches_a_full_sort() {
    use super::{GroupBy, compute_view, view_from_sorted};
    use rf_core::{Entry, EntryKind, entry::Filter, sort::{SortKey, SortSpec}};
    let names = ["Rapor 10.pdf", "rapor 2.pdf", "Çizim.png", "notlar.txt", ".gizli", "Proje", "ışık.svg", "RAPOR eski.docx", "a", "b10", "b9"];
    let entries: Vec<Entry> = names
        .iter()
        .enumerate()
        .map(|(i, n)| Entry::new(n, if *n == "Proje" { EntryKind::Dir } else { EntryKind::File }, (i as u64 * 37) % 11, i as i64, 0, 0))
        .collect();
    for key in [SortKey::Name, SortKey::Size, SortKey::Modified] {
        let sort = SortSpec { key, ..Default::default() };
        let base = compute_view(&entries, &Filter::default(), sort, rf_core::SortThen::NONE, GroupBy::None, None);
        for q in ["", "rapor", "R", "ı", "zzz"] {
            for dot_hidden in [false, true] {
                let f = Filter { query: q.into(), dot_hidden, ..Default::default() };
                let full = compute_view(&entries, &f, sort, rf_core::SortThen::NONE, GroupBy::None, None);
                let fast = view_from_sorted(&entries, base.sorted.clone(), &f, sort, rf_core::SortThen::NONE, GroupBy::None, None);
                assert_eq!(full.visible, fast.visible, "{key:?} {q:?}");
            }
        }
    }
}

/// Shell items (a connected phone, issue 1084) sort, group and filter on all five entry keys, including Date created when the
/// device supplies `PKEY_DateCreated` and undated fallback when it does not.
#[test]
fn shell_entries_sort_group_and_filter_with_creation_dates() {
    use super::{GroupBy, Row, compute_view};
    use chrono::TimeZone;
    use rf_core::{Entry, EntryKind, entry::Filter, sort::{SortDir, SortKey, SortSpec}};
    let at = |y: i32, m: u32, d: u32| chrono::Local.with_ymd_and_hms(y, m, d, 12, 0, 0).unwrap().timestamp_millis();
    let today = chrono::Local::now().timestamp_millis();
    let entries = vec![
        Entry::new("Camera", EntryKind::Dir, 0, at(2025, 1, 10), 0, 0),
        Entry::new("IMG_0002.jpg", EntryKind::File, 4_200_000, at(2026, 5, 2), today, 0),
        Entry::new("IMG_0001.jpg", EntryKind::File, 1_800_000, at(2026, 6, 1), at(2024, 2, 1), 0),
        Entry::new("VID_0003.mp4", EntryKind::File, 9_500_000, at(2026, 4, 1), 0, 0),
    ];
    // Ungrouped sort by Date created newest first: folders first, then newest created, then undated
    let by_created = SortSpec { key: SortKey::Created, dir: SortDir::Desc, ..Default::default() };
    let ungrouped = compute_view(&entries, &Filter::default(), by_created, rf_core::SortThen::NONE, GroupBy::None, None);
    let ungrouped_names: Vec<&str> = ungrouped.visible.iter().map(|&i| &*entries[i as usize].name).collect();
    assert_eq!(ungrouped_names, ["Camera", "IMG_0002.jpg", "IMG_0001.jpg", "VID_0003.mp4"]);

    // Grouped by Date created: Today (IMG_0002), Older (IMG_0001), Undated (Camera before VID_0003)
    let view = compute_view(&entries, &Filter::default(), by_created, rf_core::SortThen::NONE, GroupBy::Created, None);
    let ordered: Vec<&str> = view.visible.iter().map(|&i| &*entries[i as usize].name).collect();
    assert_eq!(ordered, ["IMG_0002.jpg", "IMG_0001.jpg", "Camera", "VID_0003.mp4"]);
    let groups: Vec<(String, usize)> = view
        .rows
        .iter()
        .filter_map(|r| match r {
            Row::Header(l, n) => Some((l.to_string(), *n)),
            Row::Item(_) => None,
        })
        .collect();
    // Today (IMG_0002), Older (IMG_0001), Undated (Camera + VID_0003 whose created_ms is 0)
    assert_eq!(groups.len(), 3, "{groups:?}");
    assert_eq!(groups[0].1, 1);
    assert_eq!(groups[1].1, 1);
    assert_eq!(groups[2].1, 2);

    // Name filter on top of Modified sort
    let filter = Filter { query: "img".into(), ..Default::default() };
    let by_mod = SortSpec { key: SortKey::Modified, dir: SortDir::Desc, ..Default::default() };
    let filtered = compute_view(&entries, &filter, by_mod, rf_core::SortThen::NONE, GroupBy::None, None);
    let names: Vec<&str> = filtered.visible.iter().map(|&i| &*entries[i as usize].name).collect();
    assert_eq!(names, ["IMG_0001.jpg", "IMG_0002.jpg"]);
}

#[test]
fn the_location_column_keeps_the_width_it_was_dragged_to() {
    use super::{location_fit_width, location_width_now};
    // issue 2417: no drag yet, so the automatic share of the free width holds
    assert_eq!(location_width_now(None, 0, 300.), 300.);
    // a width the user dragged it to holds over the automatic share
    assert_eq!(location_width_now(None, 420, 300.), 420.);
    // while the divider is in the hand the live width wins over both
    assert_eq!(location_width_now(Some(250.), 420, 300.), 250.);
    // issue 3738: fitting adds the cell padding and a little air to the widest path shown
    assert_eq!(location_fit_width(200.), 228);
    // and stays inside the range the divider can be dragged to
    assert_eq!(location_fit_width(0.), 70);
    assert_eq!(location_fit_width(2000.), 1000);
}

#[test]
fn a_phone_item_under_the_cursor_is_acted_on_when_nothing_is_marked() {
    // a phone's item has no path: Delete, F8 and Shift+Del reach it through its place in the shell list (`selection_shell`)
    use std::collections::HashSet;
    let none: HashSet<u32> = HashSet::new();
    let marked: HashSet<u32> = [5, 2].into_iter().collect();
    let shown = [5, 3, 2];
    assert_eq!(super::acted_on_of(&none, true, Some(3), &shown), vec![3]);
    assert_eq!(super::acted_on_of(&none, false, Some(3), &shown), Vec::<u32>::new());
    assert_eq!(super::acted_on_of(&none, true, None, &shown), Vec::<u32>::new());
    assert_eq!(super::acted_on_of(&marked, true, Some(3), &shown), vec![5, 2], "in the list's order");
    assert_eq!(super::acted_on_of(&marked, false, Some(3), &shown), vec![5, 2]);
    // (issue 4444) numbered files read as 1, 10, 100, 11, 2 and shown as 1, 2, 10, 11, 100: a rename takes the shown order
    let read_order: HashSet<u32> = [0, 1, 2, 3, 4].into_iter().collect();
    assert_eq!(super::acted_on_of(&read_order, false, None, &[0, 4, 1, 3, 2]), vec![0, 4, 1, 3, 2]);
    // a marked entry the filter hides comes after the shown ones
    let with_hidden: HashSet<u32> = [7, 2, 9].into_iter().collect();
    assert_eq!(super::acted_on_of(&with_hidden, false, None, &[9, 1, 2]), vec![9, 2, 7]);
}

#[test]
fn numbered_files_drag_in_view_order_and_rotate_from_grabbed() {
    // (issue 5139) entries in NTFS read order [1, 10, 11, 2, 3], shown in natural order [1, 2, 3, 10, 11]
    use std::collections::HashSet;
    let read_names = ["1.txt", "10.txt", "11.txt", "2.txt", "3.txt"];
    let selected: HashSet<u32> = (0..5).collect();
    let visible = [0, 3, 4, 1, 2];
    let paths = |order: Vec<u32>| -> Vec<&'static str> { order.into_iter().map(|i| read_names[i as usize]).collect() };

    let base = super::acted_on_of(&selected, false, None, &visible);
    assert_eq!(paths(crate::ops::from_grabbed(base.clone(), Some(&0))), vec!["1.txt", "2.txt", "3.txt", "10.txt", "11.txt"]);
    assert_eq!(paths(crate::ops::from_grabbed(base, Some(&4))), vec!["3.txt", "10.txt", "11.txt", "1.txt", "2.txt"]);
}

#[test]
fn shell_layout_keys_and_item_paths() {
    use super::{Location, columns_walk_continues, own_layout_key, shell_items_have_paths, tags_col_shown, typing_starts_search, up_reselect_name};
    use rf_win::shellfolder::ShellChild;
    use std::path::PathBuf;

    let dcim = Location::Shell { parsing: r"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\\\?\usb#phone\SID-1\{0009}".into(), name: "DCIM".into() };
    let cam = Location::Shell { parsing: r"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\\\?\usb#phone\SID-1\{0009}\{003B}".into(), name: "Camera".into() };
    assert_eq!(own_layout_key(&cam), Some(PathBuf::from(r"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\\\?\usb#phone\SID-1\{0009}\{003B}")));
    assert_eq!(own_layout_key(&Location::Shell { parsing: String::new(), name: String::new() }), None);
    assert_eq!(own_layout_key(&Location::Path(PathBuf::from(r"C:\Photos"))), Some(PathBuf::from(r"C:\Photos")));
    assert_eq!(own_layout_key(&Location::Home), None);
    let library = PathBuf::from(r"C:\Libraries\Pictures.library-ms");
    assert_eq!(own_layout_key(&Location::Library { file: library.clone(), name: "Pictures".into() }), Some(library));
    assert_eq!(own_layout_key(&Location::Search { root: PathBuf::from(r"C:\Photos"), query: "jpg".into() }), None);

    // Columns view stays on while walking down and up a phone's folder tree, and ends when jumping elsewhere
    let (dcim_k, cam_k) = (own_layout_key(&dcim), own_layout_key(&cam));
    assert!(columns_walk_continues(dcim_k.as_deref(), cam_k.as_deref()));
    assert!(columns_walk_continues(cam_k.as_deref(), dcim_k.as_deref()));
    assert!(!columns_walk_continues(cam_k.as_deref(), Some(std::path::Path::new(r"C:\Photos"))));
    assert!(!columns_walk_continues(cam_k.as_deref(), None));

    // Going up in a shell tree reselects the folder left behind (from its resolved shell title or its location name)
    let unnamed_dcim = Location::Shell { parsing: r"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\\\?\usb#phone\SID-1\{0009}".into(), name: String::new() };
    let storage = Location::Shell { parsing: r"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\\\?\usb#phone\SID-1".into(), name: String::new() };
    assert_eq!(up_reselect_name(&cam, &unnamed_dcim, Some("Camera")), Some("Camera".into()));
    assert_eq!(up_reselect_name(&cam, &unnamed_dcim, None), Some("Camera".into()));
    assert_eq!(up_reselect_name(&unnamed_dcim, &storage, Some("DCIM")), Some("DCIM".into()));
    assert_eq!(up_reselect_name(&storage, &Location::Home, Some("Internal shared storage")), None);

    // Both typing modes ("search box" and "filter bar") open the filter strip in shell folders
    assert_eq!(typing_starts_search(true, false, true, false, false), Some(true));
    assert_eq!(typing_starts_search(false, true, true, false, false), Some(false));
    assert_eq!(typing_starts_search(true, false, false, true, false), Some(false));
    assert_eq!(typing_starts_search(false, true, false, true, false), Some(false));
    assert_eq!(typing_starts_search(false, false, false, true, false), None);
    assert_eq!(typing_starts_search(true, true, false, true, true), None);
    assert_eq!(typing_starts_search(true, true, false, false, false), None);

    let mtp_item = ShellChild { name: "IMG_1.jpg".into(), parsing: "::{x}\\1".into(), is_folder: false, fs_path: None, size: Some(1), modified_ms: Some(1), created_ms: None };
    assert!(!shell_items_have_paths(&[]));
    assert!(!shell_items_have_paths(std::slice::from_ref(&mtp_item)));
    let disk_backed = ShellChild { fs_path: Some(PathBuf::from(r"C:\Users\me\Pictures\IMG_1.jpg")), ..mtp_item.clone() };
    assert!(shell_items_have_paths(&[mtp_item, disk_backed]));

    // `auto_cols` sets `tags_any = true` when `location().path()` is `None`; shell folders still hide the File tag column
    assert!(!tags_col_shown(true, false, cam.path().is_some(), true));
    assert!(tags_col_shown(true, false, true, true));
    assert!(!tags_col_shown(true, false, true, false));
    assert!(!tags_col_shown(true, true, true, true));
}

#[test]
fn escape_in_the_list_clears_a_filter_once_nothing_is_selected() {
    use super::escape_clears_filter;

    // issue 5204: the filter box is out of reach once a click put the keyboard in the list
    assert!(escape_clears_filter(0, "AB"));
    // a selection goes first, as before; the next press finds nothing selected
    assert!(!escape_clears_filter(2, "AB"));
    assert!(!escape_clears_filter(0, ""));
}
