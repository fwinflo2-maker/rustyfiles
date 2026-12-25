    /// The sub-page a setting's row lands on, read from its page function's source: the last `part_at(…, Sub::X)` before its title
    /// (`None`: before any mark, the page's own sub-page).
    fn sub_in_source(func: &str, title: &str) -> Option<String> {
        let src = include_str!("../../settings_view.rs");
        let start = src.find(&format!("\nfn {func}(")).unwrap_or_else(|| panic!("fn {func} is not in the file"));
        let end = src[start + 1..].find("\nfn ").map_or(src.len(), |e| start + 1 + e);
        let body = &src[start..end];
        let at = body.find(&format!("t!(\"{title}\")")).unwrap_or_else(|| panic!("{title} is not in fn {func}"));
        let before = &body[..at];
        let mark = before.rfind("part_at(")?;
        let sub = &before[mark..];
        let s = sub.find("Sub::")? + 5;
        Some(sub[s..].chars().take_while(|c| c.is_alphanumeric()).collect())
    }

    /// D1268: a result picked from the search opens its page with the query kept; typing again, or Back, shows the results.
    #[test]
    fn a_picked_result_shows_its_page_until_the_query_changes() {
        use super::shows_page;
        assert!(shows_page("", None), "no search: the page");
        assert!(!shows_page("arşiv", None), "a search: the results");
        assert!(shows_page("arşiv", Some("arşiv")), "a result picked for this query: its page");
        assert!(!shows_page("arşivler", Some("arşiv")), "the query changed since: the results again");
    }

    /// Guard 9's `#id` part (design 4.13, 5.2): every field a row is known by (the Dock's and the desktop's tables, the labels) opens
    /// the sub-page that draws it with its title to mark, also with capitals in the page part; an unknown id opens the page unmarked;
    /// `--settings=` alone opens nothing new (Settings where it was last).
    #[test]
    fn every_id_opens_its_rows_page_with_its_title() {
        use crate::settings_nav::{Place, Sub};
        let dock = crate::dock_page::entries();
        let desktop = crate::desktop_page::entries();
        let mut resolved = 0;
        for place in crate::settings_spec::PLACEMENT {
            let Some(page) = place.page else { continue };
            let Some((sub, title)) = super::row_of_id(place.field) else { continue };
            resolved += 1;
            for addr in [page.address().to_string(), page.address().to_uppercase()] {
                let (opened, mark) = super::link_place(&format!("{addr}#{}", place.field));
                assert_eq!(opened, Some(Place::sub(sub)), "{addr}#{}", place.field);
                assert!(mark.is_some() && mark == title, "{addr}#{}: no title to mark", place.field);
            }
            // (the sub-page is the one that draws the row: its table's, or one whose reset lists the field)
            let drawn = dock.iter().any(|e| e.field == place.field && e.section.sub() == sub)
                || desktop.iter().any(|e| e.field == place.field && sub == Sub::Desktop)
                || crate::settings_reset::fields_on(sub).contains(&place.field);
            assert!(drawn, "{} resolves to {sub:?}, which does not draw it", place.field);
        }
        for f in crate::settings_spec::LABELS.iter().map(|l| l.0).chain(dock.iter().map(|e| e.field)).chain(desktop.iter().map(|e| e.field)) {
            assert!(super::row_of_id(f).is_some(), "{f} has a row but its id does not resolve");
        }
        assert!(resolved > 250, "only {resolved} ids resolve");
        assert_eq!(super::link_place("Dock/Dock#dock_autohide").0, Some(Place::sub(Sub::DockGeneral)));
        assert_eq!(super::link_place("dock/dock#no_such_setting"), (Some(Place::sub(Sub::DockGeneral)), None));
        assert_eq!(super::link_place("dock/dock#Dock_Autohide"), (Some(Place::sub(Sub::DockGeneral)), None), "ids are kept as typed");
        assert_eq!(super::link_place("system/diagnostics#action:speed_test"), (Some(Place::sub(Sub::Diagnostics)), None));
        assert_eq!(super::link_place("#dock_autohide").0, Some(Place::sub(Sub::DockGeneral)));
        assert_eq!(super::link_place(""), (None, None));
    }

    /// Back in Settings (review findings): from a picked result to the results; with the results themselves on screen, out of
    /// Settings (the tab's own Back), not up a level nobody sees; else up a level.
    #[test]
    fn back_goes_to_the_results_then_out_of_them_and_otherwise_up() {
        use super::{BackStep, back_step};
        use crate::settings_nav::{Cat, Place, Sub};
        let sub = Place::sub(Sub::FilesCopy);
        assert_eq!(back_step("kopya", Some("kopya"), sub), BackStep::Results);
        assert_eq!(back_step("kopya", None, sub), BackStep::Leave, "the results are on screen");
        // a later page of a category goes up to its first page; the first page is the top, the tab's own Back goes on
        assert_eq!(back_step("", None, sub), BackStep::To(Place::cat(Cat::Files)));
        assert_eq!(back_step("", None, Place::cat(Cat::Files)), BackStep::Leave);
        // a box cleared since a result was picked: that pick is over
        assert_eq!(super::result_for_now("", Some("kopya")), None);
        assert_eq!(super::result_for_now("kopya", Some("kopya")).as_deref(), Some("kopya"));
    }

    /// Issue 3166: Enter in the search box, or a click into it, brings the results back after a result was picked; typing and leaving
    /// the box do not.
    #[test]
    fn enter_and_a_click_in_the_search_box_show_the_results_again() {
        use rf_ui::input::InputEvent;
        assert!(super::shows_results_again(&InputEvent::PressEnter { secondary: false, shift: false }));
        assert!(super::shows_results_again(&InputEvent::Focus));
        assert!(!super::shows_results_again(&InputEvent::Change));
        assert!(!super::shows_results_again(&InputEvent::Blur));
    }

    /// The subs named in a function's marks (`part_at`, `note_as`), from its source.
    fn marked_subs(src: &str, func: &str) -> Vec<String> {
        let start = src.find(&format!("fn {func}(")).unwrap_or_else(|| panic!("fn {func}"));
        let end = src[start..].find("\n}").map_or(src.len(), |e| start + e);
        let body = &src[start..end];
        let mut out = Vec::new();
        for mark in ["part_at(", "note_as("] {
            for (i, _) in body.match_indices(mark) {
                let rest = &body[i..];
                let line = &rest[..rest.find('\n').unwrap_or(rest.len())];
                if let Some(at) = line.find("Sub::") {
                    out.push(line[at + 5..].chars().take_while(|c| c.is_alphanumeric()).collect());
                }
            }
        }
        out
    }

    /// Nothing is lost when the pages are split: every sub-page a page's rows are marked for is one the page gives rows to
    /// (`SOURCES`; a part for a sub-page not listed there would never be drawn), and every sub-page has rows from some page.
    #[test]
    fn every_marked_row_is_drawn_and_no_sub_page_is_empty() {
        use super::{PAGES, Page, sources_of};
        use crate::settings_nav::SUBS;
        let view = include_str!("../../settings_view.rs");
        let dock = include_str!("../../dock_page.rs");
        let name = |sub: crate::settings_nav::Sub| format!("{sub:?}");
        for (func, src, page) in [
            ("general", view, Page::General),
            ("files", view, Page::Files),
            ("advanced", view, Page::Advanced),
            ("look", view, Page::Look),
            ("build_page", view, Page::Advanced),
        ] {
            let fed: Vec<String> = sources_of(page).into_iter().map(name).collect();
            for sub in marked_subs(src, func) {
                assert!(fed.contains(&sub), "fn {func} marks rows for {sub}, which {page:?} does not give rows to: they would never show");
            }
        }
        // Only the Windows Dock defines sections (#5071).
        #[cfg(windows)]
        // (the HyperTask add-on's row is drawn by its add-on page itself, `dock_page::rows_of`, not cut out of the Dock's page)
        for sec in crate::dock_page::Section::ALL.into_iter().filter(|s| !matches!(s, crate::dock_page::Section::HyperTask | crate::dock_page::Section::Keys)) {
            assert!(sources_of(Page::Dock).contains(&sec.sub()), "{sec:?}");
        }
        assert!(include_str!("../../addons_page.rs").contains("crate::dock_page::rows_of(p, cx.global::<crate::settings::Settings>(), crate::dock_page::Section::HyperTask)"));
        let _ = dock;
        let fed: std::collections::HashSet<_> = PAGES.iter().flat_map(|x| sources_of(x.0)).collect();
        // (the Overview is drawn by `settings_overview`, M26: it holds no setting of its own)
        for info in SUBS.iter().filter(|i| i.sub != crate::settings_nav::Sub::Overview) {
            assert!(fed.contains(&info.sub), "{:?} gets rows from no page: an empty page in the list", info.sub);
        }
    }

    #[test]
    fn a_heading_that_repeats_its_sub_page_name_is_not_drawn_and_one_that_says_more_is() {
        use super::heading_repeats;
        assert!(heading_repeats("Sağ tık menüsü", "Sağ tık menüsü"));
        assert!(heading_repeats("Ana sayfa", "Ana Sayfa"), "case does not matter");
        assert!(heading_repeats("SOL ADA", "Dock: sol ada"), "a part of the name");
        assert!(heading_repeats("Davranışlar", "Davranış"), "the name is a part of it");
        assert!(heading_repeats("Tema", "Tema ve renkler"));
        assert!(!heading_repeats("Sürücüler", "Kenar çubuğu"));
        assert!(!heading_repeats("Deneysel", "Windows ile bütünleşme"));
        assert!(!heading_repeats("Yazı", "Tema ve renkler"));
    }

    #[test]
    fn every_heading_of_the_appearance_page_lands_on_its_sub_page() {
        use super::AppearanceGroup as G;
        use crate::settings_nav::Sub;
        let want = [
            (G::Theme, Sub::AppearanceTheme),
            (G::Glass, Sub::AppearanceGlass),
            (G::Text, Sub::AppearanceText),
            (G::Window, Sub::AppearanceWindow),
            (G::WinIcons, Sub::AppearanceWindow),
            (G::Tabs, Sub::Tabs),
            (G::Toolbar, Sub::AppearanceBars),
            (G::Sidebar, Sub::AppearanceSidebar),
            (G::Files, Sub::FilesView),
            (G::Preview, Sub::FilesPreview),
            (G::Home, Sub::AppearanceHome),
        ];
        assert_eq!(want.len(), G::ALL.len());
        for (g, sub) in want {
            assert_eq!(g.sub(), sub);
            assert!(super::sources_of(super::Page::Appearance).contains(&sub), "{sub:?} is not fed by the Appearance page");
        }
    }

    #[test]
    fn the_settings_people_looked_for_elsewhere_are_on_the_sub_page_they_belong_to() {
        let on = |func: &str, title: &str| sub_in_source(func, title);
        // (design 1.9, M20: the keys that work everywhere on a page of their own, a key of the file list with the keys)
        assert_eq!(on("actions", "Win+V ile rustyfiles pano geçmişini aç").as_deref(), Some("ShortcutsGlobal"));
        assert_eq!(on("actions", "Win+. ile rustyfiles emoji panelini aç").as_deref(), Some("ShortcutsGlobal"));
        assert_eq!(on("actions", "Backspace ile üst klasöre git"), None, "a key of the file list stays on Shortcuts in rustyfiles");
        // Discord, Dugl: the context menu's switches are with the context menu now, not among the tabs
        assert_eq!(on("general", "Tüm komutları göster").as_deref(), Some("ContextMenu"));
        assert_eq!(on("general", "Benzer komutlar satırın yanında düğme olarak").as_deref(), Some("ContextMenu"));
        assert_eq!(on("general", "Sekmelerde kapatma düğmesi").as_deref(), Some("Tabs"));
        assert_eq!(on("general", "Dil"), None, "the language stays on the page's own sub-page");
        assert_eq!(on("files", "Arşivleri klasör gibi aç").as_deref(), Some("FilesArchives"));
        assert_eq!(on("files", "rustyfiles'ın ad dizini (hızlı)").as_deref(), Some("FileSearch"));
        assert_eq!(on("files", "Boyut biçimi").as_deref(), Some("GeneralLanguage"));
        assert_eq!(on("files", "Silmeden önce sor").as_deref(), Some("FilesDelete"));
        assert_eq!(on("advanced", "Windows kabuğu olarak rustyfiles (deneysel)").as_deref(), Some("WindowsExplorer"));
        // (the Windows category's three pages, M14: rows of the old Integration page and of General's startup page)
        assert_eq!(on("advanced", "Klasörleri başka bir program açıyor").as_deref(), Some("WindowsExplorer"));
        assert_eq!(on("advanced", "Explorer pencereleri rustyfiles'a taşınsın").as_deref(), Some("WindowsExplorer"));
        assert_eq!(on("advanced", "Pencere kapatılınca arka planda çalışmaya devam et").as_deref(), Some("WindowsStartup"));
        assert_eq!(on("advanced", "Tepsi simgesini gizle").as_deref(), Some("WindowsStartup"));
        assert_eq!(on("advanced", "Aç / Kaydet pencerelerinde rustyfiles").as_deref(), Some("WindowsDialogs"));
        assert_eq!(on("advanced", "Windows'un Aç / Kaydet penceresini alan programlar").as_deref(), Some("WindowsDialogs"));
        assert_eq!(on("advanced", "Kopyaları doğrula").as_deref(), Some("FilesCopy"));
        assert_eq!(on("advanced", "Günlük dosyası").as_deref(), Some("Diagnostics"));
        assert_eq!(on("advanced", "Ayarları dışa aktar").as_deref(), Some("GeneralBackup"));
        // (review: DirectLook's window settings had landed on İçerik)
        assert_eq!(on("look", "Her zaman üstte"), None, "a window setting stays on DirectLook › Pencere");
        assert_eq!(on("look", "Videoları döngüde oynat").as_deref(), Some("LookContent"));
        assert_eq!(on("look", "Önizlenecek uzantılar").as_deref(), Some("LookContent"));
    }

    #[test]
    fn shell_prompt_warns_when_shell_app_runtime_is_missing() {
        let with_rt = super::shell_prompt_body(true);
        let without_rt = super::shell_prompt_body(false);
        assert!(!with_rt.contains("ShellAppRuntime.exe"));
        assert!(without_rt.contains("ShellAppRuntime.exe"));
    }
