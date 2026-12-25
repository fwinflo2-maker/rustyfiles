use std::collections::HashSet;

// Explicit imports keep GPUI's test attribute from shadowing #[test].
use super::{Control, Entry, Needs, RowState, Section, apps_where_choices, city_line, entries, group_heading, grouped, intro, magnify_choices, maximized_backdrop_choices, page, reset_entry, row_menu, row_state, search_choices, value_words, while_turkish};
use crate::settings_spec::{Changes, changed_tip, path_words, reset_label};
use crate::dock::parts::{self, Part};
use crate::dock::size_pref::DockSizePref;
use crate::settings::Settings;
use crate::theme::Palette;

#[test]
fn ids_and_fields_are_unique() {
    let all = entries();
    let ids: HashSet<_> = all.iter().map(|e| e.id).collect();
    let fields: HashSet<_> = all.iter().map(|e| e.field).collect();
    assert_eq!(ids.len(), all.len(), "an element id is used twice");
    assert_eq!(fields.len(), all.len(), "a setting is on the page twice");
}

/// The `dock_*` and `shell_*` fields the settings struct has (the parts' own values too, since M28: five are rows here, the
/// desktop's is the Desktop page's), read from its source, so a setting added later without a place on the page fails here
/// instead of being lost again.
fn struct_fields() -> HashSet<String> {
    include_str!("../../../../rf-settings/src/lib.rs")
        .lines()
        .filter_map(|l| {
            let rest = l.trim_start().strip_prefix("pub ")?;
            let name = rest.split(':').next()?.trim();
            // (`shell_submenu` is the context menu's "Show more options" switch, nothing to do with the shell host)
            // (the desktop's own value is the Desktop page's hero: `desktop_page.rs`)
            // (`dock_one_switch` is the marker that the one switch's migration ran: written by the program, never shown: `settings.rs`)
            // (`dock_hide_places` is the legacy combined switch migrated into `dock_hide_recycle_bin` and `dock_hide_downloads` on load: `settings.rs`)
            // (`dock_weather_location` is on this page too, drawn by a card of its own right after the weather city's row: `dock/weather_card.rs`,
            // added by `page` above; it shows Windows' own permission, which an entry cannot)
            // (`dock_status_order` and `dock_status_hidden` are on this page too: the list of the right island's own buttons, a card of
            // its own at the end of the right island's section, `dock/status_card.rs`, added by `page` above)
            // (`dock_cc_hidden` is on this page too: what our control centre shows, a card of its own: `dock/cc_card.rs`)
            // (`dock_app_menu_hidden` is on this page too: the rows of the icons' right-click menu, a card of its own: `dock/menu_card.rs`)
            // (`dock_side_*` and `dock_other_*` live in the two size cards right under `dock_size`: `dock/side_card.rs`)
            let own_cards = ["dock_weather_location", "dock_status_order", "dock_status_hidden", "dock_cc_hidden", "dock_app_menu_hidden", "dock_side_same", "dock_side_size", "dock_other_same", "dock_other_size"];
            // Clipboard history lives with Win+. in Shortcuts, including when the Dock is off
            if name == "shell_clip_panel" {
                assert!(uses_field(include_str!("../../settings_view.rs"), name));
                return None;
            }
            let ours = (name.starts_with("dock_") || name.starts_with("shell_")) && name != "shell_submenu" && name != Part::Desktop.field() && !own_cards.contains(&name) && name != "dock_one_switch" && name != "dock_hide_places";
            (ours && rest.contains(':') && !rest.contains('(')).then(|| name.to_string())
        })
        .collect()
}

/// Every `dock_*` / `shell_*` field has exactly one entry, whatever page hosts it (design 5.1 M15: the glass rows are drawn on
/// Look and feel › Glass and transparency, from this same table).
#[test]
fn every_dock_setting_has_one_entry_whatever_page_hosts_it() {
    // (a merged choice's second switch is its row's, design 4.7: `row_fields`)
    let on_page: HashSet<String> = entries().iter().flat_map(|e| super::row_fields(e)).map(str::to_string).collect();
    let in_struct = struct_fields();
    assert!(in_struct.len() >= 12, "the source scan found too little: {in_struct:?}");
    let missing: Vec<_> = in_struct.difference(&on_page).collect();
    let unknown: Vec<_> = on_page.difference(&in_struct).collect();
    assert!(missing.is_empty(), "settings with no entry: {missing:?}");
    assert!(unknown.is_empty(), "entries for a setting that does not exist: {unknown:?}");
}

/// Guard 14 of the design (5.2) in its M28 form (decided 6.1): each part has exactly one home, on the page of what it replaces,
/// and one mirror, under the Dock's switch, and its default is on (the one switch still brings everything).
#[test]
fn each_part_has_one_home_and_one_mirror_and_its_default_is_on() {
    use crate::settings_spec::{Page, place_of};
    let d = Settings::default();
    let dock: Vec<&str> = entries().iter().map(|e| e.field).collect();
    let desktop: Vec<&str> = crate::desktop_page::entries().iter().map(|e| e.field).collect();
    for p in Part::ALL {
        let f = p.field();
        let homes = dock.iter().filter(|x| **x == f).count() + desktop.iter().filter(|x| **x == f).count();
        assert_eq!(homes, 1, "{p:?} has {homes} homes");
        assert_eq!(super::TAKES_OVER.iter().filter(|x| **x == f).count(), 1, "{p:?} is mirrored once under the Dock switch");
        assert!(p.own_value(&d), "{p:?}: on by default");
        let want = match p {
            Part::Taskbar => Page::Dock,
            Part::WinKey => Page::DockStart,
            Part::Switcher => Page::DockAltTab,
            Part::TrayHost | Part::VolumeKeys => Page::DockTray,
            Part::Desktop => Page::DockDesktop,
        };
        assert_eq!(place_of(f).and_then(|pl| pl.page), Some(want), "{p:?} is not on the page of what it replaces");
        // (the home's switch writes the part's own value and nothing else)
        let Some((on, _, set)) = super::switch_of(&Settings { dock_enabled: true, ..d.clone() }, f).or_else(|| crate::desktop_page::switch_of(&d, f).map(|(on, set)| (on, true, set))) else { panic!("{p:?} has no switch") };
        assert!(on);
        let mut s = Settings { dock_enabled: true, ..Default::default() };
        set(&mut s, false);
        assert!(!p.own_value(&s) && !parts::runs(&s, p) && s.dock_enabled, "{p:?}");
    }
    assert_eq!(super::TAKES_OVER.len(), Part::ALL.len());
    // the Alt+Tab page's hero is its part: its rows need it, and Turn on brings it back
    let off = Settings { dock_enabled: true, shell_own_switcher: false, ..Default::default() };
    for e in entries().iter().filter(|e| e.section == Section::AltTab && e.field != "shell_own_switcher") {
        assert_eq!(e.state(&off), RowState::Inert, "{}", e.field);
        let mut fixed = off.clone();
        (e.needs.fix().expect("a Turn on"))(&mut fixed);
        assert_eq!(e.state(&fixed), RowState::Live, "{}", e.field);
    }
}

/// Design 5.2 #3 (F8): the Windows key's switch does nothing with Windows' Start chosen, so its row is inert then, with a Turn on
/// that chooses ours.
#[test]
fn the_windows_key_row_is_inert_with_windows_start_chosen() {
    let e = entries().into_iter().find(|e| e.field == "shell_win_key").unwrap();
    let theirs = Settings { dock_enabled: true, dock_own_start: false, ..Default::default() };
    assert_eq!(e.state(&theirs), RowState::Inert);
    assert_eq!(e.state(&Settings { dock_enabled: true, ..Default::default() }), RowState::Live);
    let mut fixed = theirs.clone();
    (e.needs.fix().unwrap())(&mut fixed);
    assert!(fixed.dock_own_start);
    // Win+S and Win+Q are the Dock's only while the Windows key opens our Start (keylayer's `dock_keys`): their row is inert with
    // either off, and its Turn on turns both on (review of M28)
    let search = entries().into_iter().find(|e| e.field == "dock_win_search").unwrap();
    for off in [theirs.clone(), Settings { dock_enabled: true, shell_win_key: false, ..Default::default() }] {
        assert_eq!(search.state(&off), RowState::Inert);
        let mut fixed = off.clone();
        (search.needs.fix().unwrap())(&mut fixed);
        assert_eq!(search.state(&fixed), RowState::Live);
        #[cfg(windows)]
        assert!(crate::shell::keylayer::wanted(&fixed).0, "the key layer takes the Windows key then");
    }
    assert_eq!(search.state(&Settings { dock_enabled: true, ..Default::default() }), RowState::Live);
}

/// No page but this table's rows draws a `dock_*` setting or a part, wherever those rows are drawn.
#[test]
fn no_page_but_the_dock_rows_draws_a_dock_setting_or_a_part() {
    // the old block lived in settings_view.rs; nothing of it may come back there (or be drawn a second time), also not on the
    // Glass page, which draws the Dock's glass rows through `page` (M15)
    let other = include_str!("../../settings_view.rs");
    for e in entries() {
        assert!(!uses_field(other, e.field), "settings_view.rs still uses {}", e.field);
    }
    for p in Part::ALL {
        assert!(!uses_field(other, p.field()), "settings_view.rs still uses {}", p.field());
        // (the Masaüstü page draws the desktop's own switch, its hero)
        assert!(p == Part::Desktop || !uses_field(include_str!("../../desktop_page.rs"), p.field()), "desktop_page.rs still uses {}", p.field());
    }
}

/// Whether `src` reads or writes `.field` on any binding (`s.`, `st.`, `settings.`, `cx.global::<Settings>().`), not a longer name
/// that only starts with it.
fn uses_field(src: &str, field: &str) -> bool {
    let needle = format!(".{field}");
    src.match_indices(&needle).any(|(at, _)| !src[at + needle.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '_'))
}

#[test]
fn the_field_scan_sees_any_binding_name_and_not_longer_names() {
    assert!(uses_field("let on = s.dock_size;", "dock_size"));
    assert!(uses_field("if settings.dock_size == x {}", "dock_size"));
    assert!(uses_field("st.shell_win_key=true", "shell_win_key"));
    assert!(uses_field("cx.global::<Settings>().dock_reserve.clone()", "dock_reserve"));
    assert!(!uses_field("let on = s.dock_size_extra;", "dock_size"));
    assert!(!uses_field("dock_size without a dot", "dock_size"));
    assert!(!uses_field("s.dock_enabled_x + s.hdock_enabled", "dock_enabled"));
}

/// Guard 15 of the design (5.2) for the Dock's table: every entry is drawn on the page the placement puts it on (its section's
/// page), so a row cannot drift to another page unnoticed (M16).
#[test]
fn every_entry_is_drawn_on_the_page_it_is_placed_on() {
    use crate::settings_spec::{Page, place_of};
    let page_of = |sec: Section| match sec {
        Section::Dock => Page::Dock,
        Section::Look => Page::DockLook,
        Section::Glass => Page::AppearanceGlass,
        Section::Start => Page::DockStart,
        Section::Apps => Page::DockApps,
        Section::AltTab => Page::DockAltTab,
        Section::HyperTask => Page::AddonHyperTask,
        Section::Keys => Page::ShortcutsGlobal,
        Section::Tray => Page::DockTray,
    };
    for e in entries() {
        assert_eq!(place_of(e.field).and_then(|p| p.page), Some(page_of(e.section)), "{} is drawn on {:?}", e.field, e.section);
        // (and the page's address opens the sub-page that draws that section)
        assert_eq!(crate::settings_nav::drawn_on(page_of(e.section)), e.section.sub(), "{:?}", e.section);
    }
}

/// The Glass section is the Glass page's (design 1.2.2): its rows are the entries placed there, and what the glass rows need is
/// as the review found it (F5): the glass's tone waits for glass, the icons' shadow for the Dock alone (light glass also comes
/// from the light theme).
#[test]
fn the_glass_rows_are_the_glass_pages_and_need_what_they_do() {
    use crate::settings_spec::{Page, place_of};
    for e in entries() {
        let placed = place_of(e.field).and_then(|p| p.page);
        assert_eq!(e.section == Section::Glass, placed == Some(Page::AppearanceGlass), "{}", e.field);
    }
    assert_eq!(Section::Glass.sub(), crate::settings_nav::Sub::AppearanceGlass);
    let find = |f: &str| entries().into_iter().find(|e| e.field == f).unwrap();
    let on = Settings { dock_enabled: true, ..Default::default() };
    assert!(!on.dock_adaptive_tone);
    assert_eq!(find("dock_icon_shadow").state(&on), RowState::Live, "F5: the shadow does not wait for the adaptive tone");
    assert_eq!(find("dock_adaptive_tone").state(&on), RowState::Live);
    for solid in [Settings { dock_opaque: true, ..on.clone() }, Settings { dock_performance: true, ..on.clone() }] {
        assert_eq!(find("dock_adaptive_tone").state(&solid), RowState::Inert, "no glass, nothing to adapt");
        assert_eq!(find("dock_icon_shadow").state(&solid), RowState::Live);
        assert_eq!(find("dock_opacity").state(&solid), RowState::Live, "the opacity is the solid Dock's too");
    }
}

#[test]
fn every_section_has_entries_and_follows_the_order() {
    let g = grouped(&entries());
    let secs: Vec<Section> = g.iter().map(|(s, _)| *s).collect();
    assert_eq!(secs, Section::ALL.to_vec(), "an empty section would be a heading with nothing under it");
    // the sections hold what the page promises
    let ids = |sec: Section| g.iter().find(|(s, _)| *s == sec).map(|(_, v)| v.iter().map(|e| e.field).collect::<Vec<_>>()).unwrap();
    assert_eq!(ids(Section::Dock), ["dock_enabled", "dock_size", "dock_side_tall", "dock_position", "dock_edge_gap", "dock_all_monitors", "dock_apps_where", "dock_pins_main_only", "dock_places_main_only", "dock_start_main_only", "dock_autohide", "dock_autohide_windows", "dock_autohide_delay", "dock_autohide_slide", "dock_reveal_delay", "dock_autohide_search", "dock_reserve", "dock_fullscreen_ignored_apps", "shell_hide_taskbar", "shell_taskbar_fully_hidden", "dock_minimize_flight", "dock_gap_menu"]);
    assert_eq!(ids(Section::Look), ["dock_backdrop_always", "dock_maximized_backdrop", "dock_bar_app_theme", "dock_window_titles", "dock_window_title_size", "dock_backdrop_hide_maximized", "dock_corner_radius", "dock_labels", "dock_text_color", "dock_magnify", "dock_lively", "dock_animation_speed", "dock_start_grow", "dock_lock_icons", "dock_thin_when_maximized", "dock_keep_thin_on_hover", "dock_thin_when_idle", "dock_compact_when_thin", "dock_middle_low"]);
    assert_eq!(ids(Section::Glass), ["dock_opaque", "dock_opacity", "dock_adaptive_tone", "dock_icon_shadow", "dock_performance"]);
    assert_eq!(ids(Section::Start), ["dock_apps_left", "dock_left_centre_space", "dock_own_start", "dock_start_icon", "dock_start_logo_round", "dock_start_app_overview", "dock_start_recommended", "dock_start_size", "dock_power_skip_confirmation", "shell_win_key", "dock_win_search", "dock_leave_digits", "dock_search", "dock_search_hypersearch", "dock_weather_city"]);
    assert_eq!(ids(Section::Apps), ["dock_hyperisland", "dock_hyperisland_lock_keys", "dock_hyperisland_hide_music_fullscreen", "dock_hover_previews", "dock_preview_size", "dock_preview_near", "dock_preview_middle_close", "dock_app_menu", "dock_middle_click_close", "dock_attention_bounce", "dock_ignore_attention", "dock_app_badges", "dock_pins_left", "dock_running_divider", "dock_all_desktops", "dock_recent_apps", "dock_hide_recycle_bin", "dock_hide_downloads", "dock_show_task_manager", "dock_task_manager_program", "dock_ignored_apps", "dock_scroll_volume", "dock_scroll_volume_step"]);
    assert_eq!(ids(Section::AltTab), ["shell_own_switcher", "dock_switcher_hover_selects", "dock_switcher_glass", "dock_switcher_leave_grave"]);
    assert_eq!(ids(Section::Keys), ["dock_leave_win_shift_s", "dock_leave_win_v"]);
    assert_eq!(ids(Section::HyperTask), ["dock_hypertask"]);
    assert_eq!(ids(Section::Tray), ["shell_tray_host", "dock_tray_all_icons", "dock_tray_compact", "dock_tray_two_rows", "dock_own_control_centre", "dock_monitor_brightness", "dock_volume_preview_sound", "dock_volume_mixer", "dock_volume_right_click_menu", "dock_cc_windows_button", "shell_volume_keys", "dock_own_calendar", "dock_calendar_weeks", "dock_calendar_url", "dock_own_notifications", "dock_clock_seconds", "dock_clock_hide_date", "dock_battery_level", "dock_battery_block", "dock_show_desktop", "dock_language_hint"]);
}

/// "Reset to defaults" on a page puts back the settings one sees there: a row that moves to another page takes its reset along.
#[test]
fn a_row_is_reset_on_the_page_it_is_on() {
    for e in entries() {
        let on: Vec<Section> = Section::ALL.into_iter().filter(|s| crate::settings_reset::fields_on(s.sub()).contains(&e.field)).collect();
        assert!(on.is_empty() || on.contains(&e.section), "{} is on {:?} and is reset on {on:?}", e.field, e.section);
    }
}

/// Every group heading stands over a setting of the page, each of the four long pages has its groups, and no heading is used twice.
#[test]
fn the_group_headings_start_groups_of_the_page() {
    let all = entries();
    let headed: Vec<&Entry> = all.iter().filter(|e| group_heading(e.field).is_some()).collect();
    assert_eq!(headed.len(), 15, "a heading for a field that is not on the page is never drawn");
    let mut titles: Vec<&str> = headed.iter().filter_map(|e| group_heading(e.field)).collect();
    titles.sort();
    titles.dedup();
    assert_eq!(titles.len(), headed.len(), "two groups with one heading");
    for sec in [Section::Look, Section::Apps, Section::Tray] {
        let rows = &grouped(&all).into_iter().find(|(s, _)| *s == sec).unwrap().1;
        assert!(group_heading(rows[0].field).is_some(), "{sec:?} starts with rows that belong to no group");
    }
}

#[test]
fn each_switch_reads_and_writes_its_own_field_only() {
    let switches: Vec<Entry> = entries().into_iter().filter(|e| matches!(e.control, Control::Switch(..))).collect();
    assert!(switches.len() >= 9);
    for (i, e) in switches.iter().enumerate() {
        let Control::Switch(get, set) = e.control else { unreachable!() };
        for start in [false, true] {
            // begin from a state where every switch has the same value, flip one, and only that one may differ
            let mut s = Settings::default();
            for o in &switches {
                if let Control::Switch(_, set_o) = o.control {
                    set_o(&mut s, start);
                }
            }
            set(&mut s, !start);
            for (j, o) in switches.iter().enumerate() {
                let Control::Switch(get_o, _) = o.control else { unreachable!() };
                assert_eq!(get_o(&s), if i == j { !start } else { start }, "{} was changed through {}", o.field, e.field);
            }
            assert_eq!(get(&s), !start);
        }
    }
}

#[test]
fn a_switch_shows_the_value_the_default_settings_have() {
    let d = Settings::default();
    let get = |f: &str| match entries().into_iter().find(|e| e.field == f).unwrap().control {
        Control::Switch(g, _) => g(&d),
        _ => panic!("{f} is not a switch"),
    };
    assert!(!get("dock_enabled"), "experimental: off until asked for");
    assert!(get("dock_reserve"));
    // the parts come with the dock: their own values default to true (and nothing runs while the dock is off)
    assert!(Part::ALL.iter().all(|p| p.own_value(&d)));
}

#[test]
fn everything_but_the_dock_switch_needs_the_dock() {
    let off = Settings { dock_enabled: false, ..Default::default() };
    let on = Settings { dock_enabled: true, dock_autohide: true, dock_hyperisland: true, ..Default::default() };
    for e in entries() {
        // (the two keys left to other programs need the Windows shell, which a test never is: inert either way)
        if e.section == Section::Keys {
            assert!(matches!(e.needs, Needs::AsShell | Needs::AsShellNoHistory), "{}", e.field);
            assert!(!e.needs.reason().is_empty());
            // (this PC may have rustyfiles as its shell: then they are live)
            let want = if super::shell_holds_dock_on() && (e.needs == Needs::AsShell || !on.shell_clip_panel) { RowState::Live } else { RowState::Inert };
            assert_eq!(e.state(&on), want, "{}", e.field);
            continue;
        }
        if e.field == "dock_enabled" {
            assert_eq!(e.needs, Needs::Nothing);
            assert!(e.needs.met(&off), "the switch that starts the dock must work while the dock is off");
            assert_eq!(e.state(&off), RowState::Live);
        } else {
            assert!(matches!(e.needs, Needs::DockOn | Needs::AutoHide | Needs::HyperIsland | Needs::Glass | Needs::Taskbar | Needs::OwnStart | Needs::WinKey | Needs::Switcher | Needs::TrayHost), "{}", e.field);
            assert!(!e.needs.met(&off), "{} must not be usable while the dock is off", e.field);
            assert!(e.needs.met(&on));
            assert!(!e.needs.reason().is_empty());
            assert_eq!(e.state(&off), RowState::Inert, "{}", e.field);
        }
        assert_eq!(e.state(&on), RowState::Live, "{}", e.field);
    }
    assert!(Needs::Nothing.reason().is_empty());
    // how the dock hides and comes back: only while it hides automatically
    let shown = Settings { dock_enabled: true, dock_autohide: false, ..Default::default() };
    for f in ["dock_autohide_windows", "dock_autohide_delay", "dock_autohide_slide", "dock_reveal_delay", "dock_autohide_search"] {
        let e = entries().into_iter().find(|e| e.field == f).unwrap();
        assert_eq!(e.needs, Needs::AutoHide, "{f}");
        assert_eq!(e.state(&shown), RowState::Inert, "{f} does nothing while the dock never hides");
    }
    assert_eq!(entries().into_iter().find(|e| e.field == "dock_autohide").unwrap().needs, Needs::DockOn);
}

/// Writes a control once with a value other than the current one.
fn change_once(e: &Entry, s: &mut Settings) {
    match e.control {
        Control::Switch(get, set) => set(s, !get(s)),
        Control::Size(get, set) => set(s, DockSizePref::at_position((get(s).position() + 1) % (rf_win::dock::size_live::POSITIONS + 1))),
        Control::Opacity(get, set) => set(s, Some(match get(s) { Some(v) => (v + 10) % 101, None => 70 })),
        Control::Magnify(get, set) => set(s, magnify_choices().into_iter().map(|(v, _)| v).find(|v| *v != get(s)).unwrap()),
        Control::MaximizedBackdrop(get, set) => set(s, maximized_backdrop_choices().into_iter().map(|(v, _)| v).find(|v| *v != get(s)).unwrap()),
        Control::Pick(get, set, choices) => set(s, choices().into_iter().map(|(v, _)| v).find(|v| *v != get(s)).unwrap()),
        Control::AppsWhere(get, set) => set(s, apps_where_choices().into_iter().map(|(v, _)| v).find(|v| *v != get(s)).unwrap()),
        Control::Search(get, set) => set(s, search_choices().into_iter().map(|(v, _)| v).find(|v| *v != get(s)).unwrap()),
        Control::Color(get, set) => {
            assert_ne!(get(s), "#FFFFFF");
            set(s, "#FFFFFF".to_string());
        }
        Control::City(get, set) => {
            assert_ne!(get(s), "Erzincan");
            set(s, "Erzincan".to_string());
        }
        Control::Apps(get, set) => {
            assert_ne!(get(s), "chrome.exe");
            set(s, "chrome.exe".to_string());
        }
        Control::Calendar(get, set) => {
            assert_ne!(get(s), "https://example.com/c.ics");
            set(s, "https://example.com/c.ics".to_string());
        }
        Control::StartIcon(get, set) => {
            assert_ne!(get(s), "custom.png");
            set(s, "custom.png".to_string());
        }
        Control::Program(get, set) => {
            assert_ne!(get(s), "argus.exe");
            set(s, "argus.exe".to_string());
        }
    }
}

/// Every control written once, and the JSON of the settings before and after: exactly the entry's own field may differ. This ties
/// a dropdown's or the city's closure to its entry, which the switches' test above cannot.
#[test]
fn every_control_changes_its_own_field_and_no_other() {
    let before = serde_json::to_value(Settings::default()).unwrap();
    let before = before.as_object().unwrap();
    for e in entries() {
        let mut s = Settings::default();
        change_once(&e, &mut s);
        let after = serde_json::to_value(&s).unwrap();
        let after = after.as_object().unwrap();
        let all: HashSet<&String> = before.keys().chain(after.keys()).collect();
        let changed: Vec<&String> = all.into_iter().filter(|k| before.get(*k) != after.get(*k)).collect();
        // (the Dock's style is made of two fields, see `style_of`: its control may write either)
        if e.field == "dock_backdrop_always" {
            let its_own = ["dock_backdrop_always", "dock_maximized_backdrop", "dock_reserve", "dock_autohide"];
            assert!(!changed.is_empty() && changed.iter().all(|k| its_own.contains(&k.as_str())), "the style changed {changed:?}");
            continue;
        }
        // (a merged choice writes its two switches, `MERGED`)
        let own = super::row_fields(&e);
        assert!(!changed.is_empty() && changed.iter().all(|k| own.contains(&k.as_str())), "the control of {} changed {changed:?}", e.field);
    }
}

/// Guard 13 of the design (5.2): each merged choice writes the switches as the Dock reads them, reading them back gives the
/// choice, and the old both-on state reads as the one the Dock lets win, with a line on its row.
#[test]
fn the_merged_choices_read_and_write_their_switches_as_the_dock_does() {
    use super::{both_on_line, scroll_volume_of, set_scroll_volume, set_taskbar_layout, taskbar_layout_of};
    for v in 0..3u8 {
        let mut s = Settings::default();
        set_taskbar_layout(&mut s, v);
        assert_eq!(taskbar_layout_of(&s), v);
        assert!(!(s.dock_apps_left && s.dock_left_centre), "a choice never writes the both-on state");
        let mut s = Settings { dock_scroll_volume_overall: true, ..Default::default() };
        set_scroll_volume(&mut s, v);
        assert_eq!(scroll_volume_of(&s), v);
    }
    let mut s = Settings::default();
    set_taskbar_layout(&mut s, 2);
    assert!(s.dock_apps_left && !s.dock_left_centre, "Windows 10: the apps at the left");
    set_taskbar_layout(&mut s, 1);
    assert!(!s.dock_apps_left && s.dock_left_centre, "Windows 11: Start and search in the middle");
    let both = Settings { dock_apps_left: true, dock_left_centre: true, ..Default::default() };
    assert_eq!(taskbar_layout_of(&both), 2, "the apps at the left win, as dock/control.rs hands them over");
    let loud = Settings { dock_scroll_volume: true, dock_scroll_volume_overall: true, ..Default::default() };
    assert_eq!(scroll_volume_of(&loud), 2, "the overall volume wins (dock/middle.rs, wheel_target)");
    assert_eq!((taskbar_layout_of(&Settings::default()), scroll_volume_of(&Settings::default())), (0, 1), "the defaults read as before");
    let row = |f: &str| entries().into_iter().find(|e| e.field == f).unwrap();
    assert!(both_on_line(&row("dock_apps_left"), &both).is_some());
    assert!(both_on_line(&row("dock_scroll_volume"), &loud).is_some());
    assert!(both_on_line(&row("dock_apps_left"), &Settings::default()).is_none());
}

/// The fields the Dock's style may write besides its own (see `style_of`, `needs_for_one_bar`).
const STYLE_WRITES: [&str; 4] = ["dock_backdrop_always", "dock_maximized_backdrop", "dock_reserve", "dock_autohide"];

/// Design 5.2 #11 for the Modified bar and the row's reset (step M9): a changed setting marks its own row and no other, and the
/// row's "Reset to default" puts that field back and leaves every other row's field as it was.
#[test]
fn a_changed_setting_marks_its_own_row_and_its_reset_puts_back_only_that_row() {
    let all = entries();
    let fields = |e: &Entry| row_menu(e, false).fields;
    let unchanged = Changes::of(&Settings::default());
    assert!(all.iter().all(|e| !unchanged.any(&fields(e))), "no row is marked with the default settings");
    for e in &all {
        let mut s = Settings::default();
        change_once(e, &mut s);
        let marks = Changes::of(&s);
        assert!(marks.any(&fields(e)), "{} is changed but its row has no bar", e.field);
        let style = e.field == "dock_backdrop_always";
        for other in all.iter().filter(|o| o.field != e.field) {
            // (the style shows the maximized backdrop's field too: a change of one marks both rows)
            let shared = (style && STYLE_WRITES.contains(&other.field)) || (e.field == "dock_maximized_backdrop" && other.field == "dock_backdrop_always");
            if shared {
                continue;
            }
            assert!(!marks.any(&fields(other)), "changing {} marks the row of {}", e.field, other.field);
        }
        let before = serde_json::to_value(&s).unwrap();
        reset_entry(e, &mut s);
        assert!(!Changes::of(&s).any(&fields(e)), "the reset of {} leaves it changed", e.field);
        let after = serde_json::to_value(&s).unwrap();
        let (before, after) = (before.as_object().unwrap(), after.as_object().unwrap());
        let keys: HashSet<&String> = before.keys().chain(after.keys()).collect();
        for k in keys.into_iter().filter(|k| before.get(*k) != after.get(*k)) {
            assert!(super::row_fields(e).contains(&k.as_str()) || style && STYLE_WRITES.contains(&k.as_str()), "the reset of {} also changed {k}", e.field);
        }
    }
}

/// Design 5.2 #11: a field is in the fields of exactly one row, so one change marks one row and gives one line in the page
/// reset's list. The one exception is the maximized backdrop, read by the style's row too (`style_of`): remove it at M16, when
/// the two rows become one.
#[test]
fn every_field_is_in_the_fields_of_exactly_one_row() {
    const IN_TWO_ROWS: &str = "dock_maximized_backdrop";
    let all = entries();
    let mut count: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for e in &all {
        for f in row_menu(e, false).fields {
            *count.entry(f).or_default() += 1;
        }
    }
    for e in &all {
        assert!(count.contains_key(e.field), "{} is in no row's fields", e.field);
    }
    for (f, n) in count {
        let want = if f == IN_TWO_ROWS { 2 } else { 1 };
        assert_eq!(n, want, "{f} is in the fields of {n} rows");
    }
    // and that one field gives one line, the style's
    let s = Settings { dock_maximized_backdrop: crate::settings::DockMaximizedBackdrop::Blur, ..Default::default() };
    let rows = super::changed_rows(&s);
    assert_eq!(rows.len(), 1, "{:?}", rows.iter().map(|r| r.0).collect::<Vec<_>>());
    assert_eq!(rows[0].3, ["dock_backdrop_always", IN_TWO_ROWS]);
}

/// The menu of a row: its default in words where a word says it, no reset for the Dock switch the shell holds on, and the path
/// as the left list shows it, every part of it with an English text for "Copy path in English".
#[test]
fn the_row_menu_names_the_default_and_the_path() {
    while_turkish(|| {
        let all = entries();
        let find = |f: &str| *all.iter().find(|e| e.field == f).unwrap();
        let autohide = row_menu(&find("dock_autohide"), false);
        assert_eq!(autohide.fields, ["dock_autohide"]);
        assert_eq!(row_menu(&find("dock_backdrop_always"), false).fields, ["dock_backdrop_always", "dock_maximized_backdrop"]);
        assert_eq!(autohide.default.as_deref(), Some("Kapalı"));
        assert_eq!(reset_label(autohide.default.as_deref()), "Varsayılana döndür (Kapalı)");
        assert_eq!(changed_tip(autohide.default.as_deref()), "Değiştirildi · varsayılan: Kapalı");
        assert!(autohide.reset.is_some());
        assert!(row_menu(&find("dock_enabled"), true).reset.is_none(), "the shell holds the Dock on: no reset turns it off");
        assert!(row_menu(&find("dock_enabled"), false).reset.is_some());
        assert_eq!(value_words(&find("dock_backdrop_always"), &Settings::default()).as_deref(), Some("Üç ada"));
        assert_eq!(value_words(&find("dock_weather_city"), &Settings::default()), None);
        assert_eq!(autohide.path.first(), Some(&"Ayarlar"));
        assert_eq!(autohide.path.last(), Some(&find("dock_autohide").title));
        assert!(path_words(&autohide.path, false).starts_with("Ayarlar › "));
        let en: HashSet<&str> = crate::i18n_en::EN.iter().map(|(k, _)| *k).collect();
        for e in &all {
            for part in row_menu(e, false).path {
                assert!(en.contains(part), "no English for {part:?} in the path of {}", e.field);
            }
        }
        assert!(path_words(&autohide.path, true).starts_with("Settings › "));
        assert!(!path_words(&autohide.path, true).contains("Ayarlar"));
    });
}

/// "Copy path in English" gives, from any language, the path the English interface shows, every part of it: the titles are
/// translated when the page's list is made, and a German title used to stay German beside the English category
/// ("Einstellungen › Dock and shell › Dock › …").
#[test]
fn the_path_in_english_is_the_same_from_every_language() {
    use crate::i18n::Lang;
    let paths = |english: bool| -> Vec<String> { entries().iter().map(|e| path_words(&row_menu(e, false).path, english)).collect() };
    // (the language a test sets is its own thread's, so this does not reach the tests that read Turkish)
    crate::i18n::set(Lang::En);
    let english = paths(false);
    assert_eq!(paths(true), english);
    for path in &english {
        assert!(path.starts_with("Settings › "), "{path}");
        assert!(path.replace(" › ", "").is_ascii(), "a part of {path:?} is not English");
    }
    for lang in [Lang::Tr, Lang::from_code("de-DE")] {
        // ("de" is no locale's code: it was System, which is English on an English PC, CI's runner)
        assert_ne!(lang, Lang::System);
        crate::i18n::set(lang);
        let shown = paths(false);
        assert!(shown.iter().all(|p| p.starts_with(&format!("{} › ", crate::t!("Ayarlar")))), "{lang:?}");
        assert_ne!(shown, english, "{lang:?} shows its own words");
        assert_eq!(paths(true), english, "the English path from {lang:?}");
    }
    crate::i18n::set(Lang::Tr);
}

#[test]
fn the_dock_switch_has_its_texts_and_every_text_has_its_english_pair() {
    while_turkish(|| {
        let en: HashSet<&str> = crate::i18n_en::EN.iter().map(|(k, _)| *k).collect();
        let has = |text: &str| en.contains(text);
        for e in entries() {
            if e.field == "dock_enabled" {
                assert_eq!(e.title, parts::switch_title());
                assert_eq!(e.desc, Some(parts::switch_description()));
            }
            assert!(has(e.title), "no English for the title of {}", e.field);
            assert!(e.desc.is_none_or(has), "no English for the description of {}", e.field);
        }
        for sec in Section::ALL {
            assert!(has(sec.title()), "{sec:?}");
        }
        for text in [intro(), Needs::DockOn.reason()] {
            assert!(has(text), "{text}");
        }
        for (_, l) in magnify_choices() {
            assert!(has(&l), "{l}");
        }
        for (_, l) in maximized_backdrop_choices() {
            assert!(has(&l), "{l}");
        }
        for (_, l) in apps_where_choices() {
            assert!(has(&l), "{l}");
        }
    });
}

#[test]
fn the_switch_says_what_it_does_in_a_few_short_lines_with_the_old_names_in_them() {
    while_turkish(|| {
        let desc = entries().into_iter().find(|e| e.field == "dock_enabled").unwrap().desc.unwrap();
        assert!(desc.lines().count() >= 4);
        for word in ["Başlat", "arama", "denetim merkezi", "masaüstü", "tepsi simgeleri", "görev çubuğu", "Windows tuşu", "Alt+Tab"] {
            assert!(desc.contains(word), "the description lacks `{word}`");
        }
    });
}

/// The ignored apps row once shared the weather city's control, so its button opened the window "Hava durumu şehri" and its line
/// said that no weather is shown.
#[test]
fn the_ignored_apps_row_has_a_control_of_its_own_and_not_the_weather_cities() {
    let all = entries();
    let apps = all.iter().find(|e| e.field == "dock_ignored_apps").expect("the ignored apps row");
    assert!(matches!(apps.control, Control::Apps(..)), "the row must not use the weather city's control");
    let city = all.iter().find(|e| e.field == "dock_weather_city").expect("the weather city row");
    assert!(matches!(city.control, Control::City(..)));
}

#[test]
fn the_dock_switch_is_inert_while_rustyfiles_is_the_shell() {
    let all = entries();
    let dock = all.iter().find(|e| e.field == "dock_enabled").unwrap();
    let reserve = all.iter().find(|e| e.field == "dock_reserve").unwrap();
    let on = Settings { dock_enabled: true, ..Default::default() };
    assert_eq!(row_state(dock, &on, true), RowState::Inert);
    assert_eq!(row_state(reserve, &on, true), RowState::Live);
    assert_eq!(row_state(dock, &on, false), RowState::Live);
}

#[test]
fn every_entry_has_texts_and_the_city_line_is_made_from_the_city() {
    while_turkish(|| {
        for e in entries() {
            assert!(!e.title.is_empty(), "{}", e.field);
            assert!(e.desc.is_some_and(|d| !d.is_empty()) || matches!(e.control, Control::City(..) | Control::Apps(..) | Control::Calendar(..)), "{} has no description", e.field);
            assert!(!e.id.is_empty());
        }
        assert!(!intro().is_empty());
        assert_eq!(city_line("  Erzincan "), "Erzincan");
        assert!(!city_line("   ").is_empty() && city_line("   ") != "   ");
    });
}

#[test]
fn the_style_is_its_own_row_and_one_bar_picks_a_backdrop() {
    let all = entries();
    let style = all.iter().find(|e| e.field == "dock_backdrop_always").expect("the style entry");
    assert!(matches!(style.control, Control::Pick(..)), "the style is a choice, not a switch inside the backdrop's card");
    // choosing one bar while the backdrop is off gives it the merged glass, so the bar shows at once
    let mut s = Settings { dock_autohide: true, ..Default::default() };
    if let Control::Pick(get, set, _) = style.control {
        assert_eq!(get(&s), 0);
        set(&mut s, 2);
        assert_eq!(get(&s), 2);
        assert!(s.dock_backdrop_always);
        assert_eq!(s.dock_maximized_backdrop, crate::settings::DockMaximizedBackdrop::MergeBar);
        // auto hide stays as the user set it and the band is reserved for the bar
        assert!(s.dock_autohide);
        assert!(s.dock_reserve);
        // back to separate islands: no bar at a maximized window either (it was left on, and people saw one bar there)
        set(&mut s, 0);
        assert_eq!(get(&s), 0);
        assert!(!s.dock_backdrop_always);
        assert!(!s.dock_maximized_backdrop.is_on());
        // one bar only while a window is maximized keeps a look that was picked
        s.dock_maximized_backdrop = crate::settings::DockMaximizedBackdrop::Solid;
        assert_eq!(get(&s), 1);
        set(&mut s, 1);
        assert_eq!((s.dock_backdrop_always, s.dock_maximized_backdrop), (false, crate::settings::DockMaximizedBackdrop::Solid));
    }
    let p = Palette::light();
    let s = Settings { dock_enabled: true, ..Default::default() };
    // (the HyperTask add-on's row is drawn on its add-on page, the two shell keys on Shortcuts everywhere, not on the Dock's; a
    // section that opens with a group shows that group's heading instead of its own)
    let dock_pages = |e: &Entry| !matches!(e.section, Section::HyperTask | Section::Keys);
    let sections = grouped(&all).iter().filter(|(sec, rows)| !matches!(sec, Section::HyperTask | Section::Keys) && group_heading(rows[0].field).is_none()).count() + all.iter().filter(|e| group_heading(e.field).is_some()).count();
    let all: Vec<Entry> = all.into_iter().filter(dock_pages).collect();
    // (+ "What the Dock takes over": its heading and its card under the one switch, M28; + the card of the icons' menu rows;
    // + the Glass section's line under its heading)
    let extras = 2 + crate::dock::weather_card::cards(&p, &s).len() + 3 + 1;
    let ungrouped = 1 + sections + all.len() + extras;
    assert_eq!(page(&p, &s, None, None, None).len(), ungrouped, "every entry is a row of its own: the style is no longer drawn inside the backdrop's card");
    let off = Settings { dock_enabled: false, ..Default::default() };
    let off_extras = 2 + crate::dock::weather_card::cards(&p, &off).len() + 3 + 1;
    assert_eq!(page(&p, &off, None, None, None).len(), 1 + sections + all.len() + off_extras);
}
