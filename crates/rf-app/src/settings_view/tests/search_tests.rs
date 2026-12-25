    use super::{COLLECT, COLLECT_AT, Found, matching};
    use crate::settings_nav::Sub;
    #[cfg(windows)]
    use crate::settings_nav::Cat;
    use crate::settings::Settings;
    use crate::theme::Palette;

    #[test]
    fn settings_are_found_by_every_word_of_the_query() {
        let f = |title: &str, desc: Option<&str>, sub: Sub| Found { title: title.into(), desc: desc.map(str::to_string), sub, expander: None, experimental: false };
        let all = vec![
            f("Arşivleri klasör gibi aç", Some("ZIP, 7z ve tar dosyaları"), Sub::FilesArchives),
            f("Önizleme paneli", None, Sub::FilesPreview),
            f("Önizleme paneli", None, Sub::FilesPreview),
            f("İlerleme çubuğu", None, Sub::AppearanceTheme),
        ];
        let titles = |q: &str| matching(all.clone(), q).into_iter().map(|f| f.title).collect::<Vec<_>>();
        assert_eq!(titles("arşiv"), vec!["Arşivleri klasör gibi aç"]);
        // a word of the description; every word must be there
        assert_eq!(titles("zip klasör"), vec!["Arşivleri klasör gibi aç"]);
        assert!(titles("zip panel").is_empty());
        // the same setting drawn twice is one result; the Turkish İ folds
        assert_eq!(titles("ÖNİZLEME"), vec!["Önizleme paneli"]);
        assert_eq!(titles("ilerleme"), vec!["İlerleme çubuğu"]);
        assert!(titles("   ").is_empty());
    }

    /// The words people ask with find the setting they mean, and every setting the list names still exists under that title.
    #[test]
    fn settings_are_found_by_the_words_people_ask_with() {
        for (title, _) in crate::settings_search::WORDS {
            assert!(crate::i18n_en::EN.iter().any(|(tr, _)| tr == title), "no setting is called {title:?} any more");
        }
        let f = |title: &str| Found { title: title.into(), desc: None, sub: Sub::AppearanceTheme, expander: None, experimental: false };
        let all = vec![f("Düz Dock (camsız)"), f("Simge büyütme"), f("Klasör boyutlarını hesapla"), f("Önizleme paneli")];
        let titles = |q: &str| matching(all.clone(), q).into_iter().map(|f| f.title).collect::<Vec<_>>();
        assert_eq!(titles("transparent"), vec!["Düz Dock (camsız)"]);
        assert_eq!(titles("zoom"), vec!["Simge büyütme"]);
        assert_eq!(titles("folder size"), vec!["Klasör boyutlarını hesapla"]);
        assert_eq!(titles("şeffaf"), vec!["Düz Dock (camsız)"]);
    }

    /// Issue 4694: "weather" found the whole "Start, search, weather" page through its blurb, in page order, with the one weather
    /// setting at the bottom. The settings that name the words themselves come first; the page's others still follow.
    #[test]
    fn a_setting_that_names_the_words_comes_before_those_its_page_names() {
        let f = |title: &str| Found { title: title.into(), desc: None, sub: Sub::DockLeft, expander: None, experimental: false };
        let all = vec![f("Başlat düğmesi"), f("Arama kutusu"), f("Hava durumu şehri")];
        let titles = matching(all, "weather").into_iter().map(|f| f.title).collect::<Vec<_>>();
        assert_eq!(titles.first().map(String::as_str), Some("Hava durumu şehri"), "{titles:?}");
        assert_eq!(titles.len(), 3, "the page's other settings are still found: {titles:?}");
    }

    /// Issue 3448: a setting is found by the name of the sub-page it lives on, although its own title and description never
    /// spell that name ("HyperMouse" found nothing), and by the page's blurb words too.
    #[test]
    fn settings_are_found_by_the_name_of_their_page() {
        let f = |title: &str, sub: Sub| Found { title: title.into(), desc: None, sub, expander: None, experimental: false };
        let all = vec![f("İmleç hareket bulanıklığı", Sub::HyperMouse), f("Sallayınca imleci büyüt", Sub::HyperMouse), f("Akıcı kaydırma", Sub::Scrolling), f("Klavye kısayolları", Sub::Shortcuts)];
        let titles = |q: &str| matching(all.clone(), q).into_iter().map(|f| f.title).collect::<Vec<_>>();
        assert_eq!(titles("HyperMouse"), vec!["İmleç hareket bulanıklığı", "Sallayınca imleci büyüt"]);
        assert_eq!(titles("hyper mouse"), vec!["İmleç hareket bulanıklığı", "Sallayınca imleci büyüt"]);
        // the blurb of the page counts: its words find the page's settings
        assert!(titles("sallayınca büyüyen").contains(&"İmleç hareket bulanıklığı".to_string()));
        // "Mouse and touchpad" is the page's English name (M20): a setting on it is found by it and by "fare" in Turkish
        assert_eq!(titles("fare ve dokunmatik yüzey"), vec!["Akıcı kaydırma"]);
        assert!(titles("mouse").contains(&"Akıcı kaydırma".to_string()));
        // a page name does not pull in settings from other pages
        assert!(!titles("HyperMouse").contains(&"Klavye kısayolları".to_string()));
    }

    /// Pull request 1103: "Klasöre taşı" is a new row of the item menu, so its switch is off by default, and the search finds it by
    /// its name (the row is the menu's own label, translated already), and by its English name in another language (issue 381).
    #[test]
    fn the_move_to_a_folder_switch_is_off_by_default_and_found_by_its_name() {
        assert!(!Settings::default().menu.move_to);
        let both: &[&str] = &["klasöre taşı", "move to a folder", "move"];
        for (lang, queries) in [(crate::i18n::Lang::Tr, both), (crate::i18n::Lang::En, &both[1..])] {
            crate::i18n::set(lang);
            let entry = Found { title: crate::t!("Klasöre taşı").into(), desc: None, sub: Sub::ContextMenu, expander: Some("ctx"), experimental: false };
            for &q in queries {
                assert_eq!(matching(vec![entry.clone()], q).len(), 1, "query {q:?} missed in {lang:?}");
            }
        }
        crate::i18n::set(crate::i18n::Lang::Tr);
    }

    #[test]
    fn sidebar_rail_setting_is_searchable_by_rail_and_sidebar() {
        for lang in [crate::i18n::Lang::Tr, crate::i18n::Lang::En] {
            crate::i18n::set(lang);
            let entry = Found {
                title: crate::t!("Dar kenar çubuğu (yalnızca simgeler)").into(),
                desc: Some(crate::t!("Açıkken kenar çubuğu dar bir simge şeridine dönüşür ve üstüne gelince açılır. Kenarını sürükleyerek de değiştirebilirsiniz.").into()),
                sub: Sub::AppearanceSidebar,
                expander: None,
                experimental: false,
            };
            for q in ["rail", "sidebar", "icon rail"] {
                assert_eq!(matching(vec![entry.clone()], q).len(), 1, "query {q:?} missed in {lang:?}");
            }
        }
        crate::i18n::set(crate::i18n::Lang::Tr);
    }

    /// Builds the Dock page the way the search does (the builders note their texts) and returns what was noted.
    fn noted_on_the_dock_page(s: &Settings, p: &Palette) -> Vec<Found> {
        COLLECT.with(|c| *c.borrow_mut() = Some(Vec::new()));
        COLLECT_AT.with(|a| a.set((Sub::DockGeneral, None)));
        let _ = crate::dock_page::page(p, s, None, None, None);
        COLLECT.with(|c| c.borrow_mut().take()).unwrap_or_default()
    }

    #[test]
    fn the_weather_from_position_card_stands_directly_after_the_weather_city_row() {
        crate::dock_page::while_turkish(|| {
            let p = Palette::light();
            let s = Settings { dock_enabled: true, ..Default::default() };
            let titles: Vec<String> = noted_on_the_dock_page(&s, &p).into_iter().map(|f| f.title).collect();
            let city = titles.iter().position(|t| t == "Hava durumu şehri").expect("the city row");
            assert_eq!(titles.get(city + 1).map(String::as_str), Some("Konumumu kullan"), "{titles:?}");
            // and it is in the left island's section, not after the last one: the next row after it is the middle island's first
            assert!(city + 2 < titles.len(), "the page goes on after the card: {titles:?}");
            assert_eq!(titles.iter().filter(|t| *t == "Konumumu kullan").count(), 1);
        });
    }

    /// Issue 2186: the shortcut editor's rows are made by hand, not by the card builders, so the search index never held
    /// them. Every command is found by its name and by its keys, and opens the keyboard page.
    #[test]
    fn the_shortcut_editor_commands_are_found_by_their_name_and_keys() {
        crate::i18n::set(crate::i18n::Lang::Tr);
        COLLECT.with(|c| *c.borrow_mut() = Some(Vec::new()));
        COLLECT_AT.with(|a| a.set((Sub::Shortcuts, None)));
        // (all of them, although the filter box over the list holds a text that matches none: issue 5004)
        let mut filter = super::ShortcutFilter { query: "no such command".into(), ..Default::default() };
        let entries = crate::command_palette::shortcut_entries();
        let count = entries.len();
        let _ = super::shortcut_grid(&Palette::light(), entries, None, &|_: &str| None, &mut filter);
        let all = COLLECT.with(|c| c.borrow_mut().take()).unwrap_or_default();
        let titles = |q: &str| matching(all.clone(), q).into_iter().map(|f| f.title).collect::<Vec<_>>();
        assert!(titles("kopyala").iter().any(|t| t == "Kopyala"), "a command by its name: {:?}", titles("kopyala"));
        assert!(titles("ctrl+c").iter().any(|t| t == "Kopyala"), "a command by its keys: {:?}", titles("ctrl+c"));
        assert!(all.iter().all(|f| f.sub == Sub::Shortcuts), "every row is on the keyboard page");
        assert_eq!(all.len(), count);
    }

    /// Issue 5004: the filter box over the shortcut list finds a command by its name, in the language shown and in English, and by
    /// the keys it has now.
    #[test]
    fn the_shortcut_filter_finds_a_command_by_its_name_and_its_keys() {
        let m = |query: &str, name: &str, keys: &str| super::shortcut_matches(query, name, crate::i18n::english_of(name).unwrap_or(""), keys);
        crate::dock_page::while_turkish(|| {
            assert!(m("", "Yapıştır", "Ctrl+V"), "an empty box shows everything");
            assert!(m("yapış", "Yapıştır", "Ctrl+V"));
            assert!(m("YAPIŞTIR", "Yapıştır", "Ctrl+V"));
            assert!(m("paste", "Yapıştır", "Ctrl+V"), "the English name");
            assert!(m("ctrl+v", "Yapıştır", "Ctrl+V"));
            assert!(!m("ctrl+v", "Seçili klasöre yapıştır", "Ctrl+Shift+V"), "keys as they are written, not each on its own");
            assert!(m("ctrl+shift", "Seçili klasöre yapıştır", "Ctrl+Shift+V"));
            assert!(m("f5", "Yenile", "F5") && m("f5", "Diğer panele kopyala", "Shift+F5"));
            // several words: each one, wherever it stands
            assert!(m("paste shift", "Seçili klasöre yapıştır", "Ctrl+Shift+V"));
            assert!(!m("paste shift", "Yapıştır", "Ctrl+V"));
            // the arrows and Del, by the names people type
            assert!(m("alt+left", "Geri", "Alt+←") && m("delete", "Geri dönüşüm kutusuna taşı", "Del"));
            assert!(!m("paste", "Ayarlar", "Ctrl+,"));
        });
    }

    /// The commands the filter box leaves in the list, with `custom` as the user's own keys.
    fn filtered(filter: &mut super::ShortcutFilter, query: &str, custom: &dyn Fn(&str) -> Option<String>) -> Vec<String> {
        filter.set_query(query);
        crate::command_palette::shortcut_entries()
            .into_iter()
            .filter(|(label, keys, action)| {
                let keys = custom(action).map(|k| crate::keymap_editor::pretty(&k)).unwrap_or_else(|| keys.to_string());
                filter.shows(action, crate::i18n::t(label), &keys)
            })
            .map(|(_, _, action)| action)
            .collect()
    }

    /// In German "Aktualisieren" is Refresh and Update, "Zurück" is Back and Previous: the command is found by its own English name.
    #[test]
    fn the_shortcut_filter_knows_the_english_name_of_a_text_two_share() {
        crate::i18n::set(crate::i18n::Lang::from_code("de-DE"));
        let shown = |q: &str| filtered(&mut super::ShortcutFilter::default(), q, &|_: &str| None);
        let (refresh, back, german) = (shown("refresh"), shown("back"), shown("aktualisieren"));
        crate::i18n::set(crate::i18n::Lang::Tr);
        assert!(refresh.contains(&"Refresh".to_string()), "{refresh:?}");
        assert!(back.contains(&"GoBack".to_string()), "{back:?}");
        assert!(german.contains(&"Refresh".to_string()), "{german:?}");
        for (_, _, action) in crate::command_palette::shortcut_entries() {
            assert!(!crate::command_palette::english_name(&action).is_empty(), "{action} has no English name");
        }
    }

    #[test]
    fn the_shortcut_filter_goes_by_the_users_own_keys() {
        crate::dock_page::while_turkish(|| {
            let mut f = super::ShortcutFilter::default();
            let none = |_: &str| None;
            assert_eq!(filtered(&mut f, "", &none).len(), crate::command_palette::shortcut_entries().len());
            assert!(filtered(&mut f, "no such command", &none).is_empty());
            assert_eq!(filtered(&mut f, "f5", &none), ["Refresh", "CopyToOtherPane"]);
            // Refresh moved to F9, and Properties without any shortcut: neither is found by the keys it had
            let own = |a: &str| match a {
                "Refresh" => Some("f9".to_string()),
                "Properties" => Some(crate::keymap_editor::cleared_key(a)),
                _ => None,
            };
            let mut f = super::ShortcutFilter::default();
            assert_eq!(filtered(&mut f, "f9", &own), ["Refresh"]);
            assert_eq!(filtered(&mut f, "f5", &own), ["CopyToOtherPane"]);
            assert!(!filtered(&mut f, "alt+enter", &own).contains(&"Properties".to_string()));
        });
    }

    /// A shortcut recorded in a filtered list: the row stays, with its new keys, until the text changes.
    #[test]
    fn a_command_stays_in_the_filtered_list_when_its_keys_change() {
        crate::dock_page::while_turkish(|| {
            let mut f = super::ShortcutFilter::default();
            assert_eq!(filtered(&mut f, "f5", &|_: &str| None), ["Refresh", "CopyToOtherPane"]);
            let recorded = |a: &str| (a == "Refresh").then(|| "f9".to_string());
            assert_eq!(filtered(&mut f, "f5", &recorded), ["Refresh", "CopyToOtherPane"]);
            filtered(&mut f, "f", &recorded);
            assert_eq!(filtered(&mut f, "f5", &recorded), ["CopyToOtherPane"]);
        });
    }

    // Linux has no Dock settings entries to search (#5071).
    #[cfg(windows)]
    #[test]
    fn the_dock_page_follows_the_look_page_and_the_search_finds_every_dock_setting_on_it() {
        crate::dock_page::while_turkish(|| {
            assert_eq!(crate::settings_nav::cat_of(Sub::DockGeneral), Cat::Shell, "the Dock is in Dock and shell");
            for p in [Palette::light(), Palette::dark()] {
                // dock off (the dimmed rows) and on (the live ones): the same texts are noted either way
                for dock_enabled in [false, true] {
                    let s = Settings { dock_enabled, ..Default::default() };
                    let noted = noted_on_the_dock_page(&s, &p);
                    // (the HyperTask add-on's row is drawn on its add-on page, the two shell keys on Shortcuts everywhere)
                    let entries: Vec<_> = crate::dock_page::entries().into_iter().filter(|e| !matches!(e.section, crate::dock_page::Section::HyperTask | crate::dock_page::Section::Keys)).collect();
                    // (the weather-from-position card stands right after the weather city's row, inside the page, and notes its texts too)
                    // (and the card of the right island's own buttons, at the end of the right island's section: one more)
                    // (and the card of what our control centre shows, right under that switch: one more)
                    // (and the card of the rows of the icons' right-click menu, right under that menu's switch: one more)
                    let extra = crate::dock::weather_card::cards(&p, &s).len() + 3;
                    assert_eq!(noted.len(), entries.len() + extra, "one card per entry, none dropped and none twice");
                    assert_eq!(noted.last().map(|f| f.title.as_str()), Some("Ağ, ses, pil ve dil simgeleri"), "the buttons' card closes the page");
                    for e in &entries {
                        // searched by its own title, and by a word of its description, it is found and opens the Dock page
                        let hits = matching(noted.clone(), e.title);
                        // (on its island's own sub-page: the Dock's settings are split by island)
                        assert!(hits.iter().any(|f| f.title == e.title && f.sub == e.section.sub()), "{} is not found by its title on its island's page", e.field);
                        if let Some(d) = e.desc {
                            // (the program's own name tells no row apart)
                            let word = d.split_whitespace().find(|w| w.chars().count() > 6 && *w != "rustyfiles").unwrap_or(d);
                            assert!(matching(noted.clone(), word).iter().any(|f| f.title == e.title), "{} is not found by `{word}`", e.field);
                        }
                    }
                    // (and the Dock's glass rows on the Glass page, design 1.2.2: M15)
                    assert!(noted.iter().all(|f| matches!(f.sub, Sub::DockGeneral | Sub::DockLook | Sub::AppearanceGlass | Sub::DockLeft | Sub::DockMiddle | Sub::DockAltTab | Sub::DockRight)));
                }
            }
        });
    }
