    const VIEW: &str = include_str!("../../settings_view.rs");

    /// The source of `fn name` in `src`, to the next function.
    fn fn_body<'a>(src: &'a str, name: &str) -> &'a str {
        let start = src.find(&format!("\nfn {name}(")).or_else(|| src.find(&format!("\npub(crate) fn {name}("))).or_else(|| src.find(&format!("\npub fn {name}("))).unwrap_or_else(|| panic!("fn {name}"));
        let end = src[start + 1..].find("\n}\n").map_or(src.len(), |e| start + 1 + e);
        &src[start..end]
    }

    /// The part of a page function from its `part_at(…, Sub::<sub>)` mark to the next mark (`None`: from its start, its home part).
    fn part<'a>(body: &'a str, sub: Option<&str>) -> &'a str {
        let from = match sub {
            None => 0,
            Some(sub) => body.find(&format!("Sub::{sub});")).unwrap_or_else(|| panic!("no mark for {sub}")),
        };
        let to = body[from + 1..].find("part_at(").map_or(body.len(), |e| from + 1 + e);
        &body[from..to]
    }

    /// The places in `body` that leave rows out by a value: an `if` whose block pushes a row (with the lines it pushes), or an early
    /// `return` of the list.
    fn value_hidden_rows(body: &str) -> Vec<String> {
        let lines: Vec<&str> = body.lines().collect();
        let mut out = Vec::new();
        for (i, l) in lines.iter().enumerate() {
            let t = l.trim();
            let conditional = (t.starts_with("if ") || t.starts_with("} else")) && t.ends_with('{');
            // (the first lines of the block only: an `if` that adds a choice to a list is not one that leaves a row out)
            let indent = l.len() - l.trim_start().len();
            let next = lines[i + 1..].iter().take_while(|n| n.len() - n.trim_start().len() > indent).take(3).copied().collect::<Vec<_>>().join("\n");
            if conditional && ["v.push(", "out.push(", "v.extend(", "out.extend("].iter().any(|w| next.contains(w)) {
                out.push(format!("{t}\n{next}"));
            }
            if t.starts_with("return v") || t.starts_with("return out") {
                out.push(t.to_string());
            }
        }
        out
    }

    #[test]
    fn the_guard_sees_a_row_left_out_by_a_value() {
        let src = "fn f() {\n    if s.x {\n        v.push(card());\n    }\n    if s.y { 1 } else { 2 };\n}\n";
        assert_eq!(value_hidden_rows(src).len(), 1);
        assert_eq!(value_hidden_rows("    if !enabled {\n        return v;\n    }\n").len(), 1);
    }

    /// Files › What the list shows (M2): its rows in `files` and the appearance page's "Files" group.
    #[test]
    fn what_the_list_shows_leaves_no_row_out_by_a_value() {
        let files = part(fn_body(VIEW, "files"), None);
        assert_eq!(value_hidden_rows(files), Vec::<String>::new());
        for found in value_hidden_rows(fn_body(VIEW, "appearance")) {
            assert!(!found.contains("AppearanceGroup::Files"), "{found}");
        }
        for key in ["\"hidden\"", "\"extensions\"", "\"thumbnails\""] {
            assert!(files.contains(&format!("toggle_expander(\n        {key}")), "{key} is an expander with its switch");
        }
        assert!(fn_body(VIEW, "appearance").contains("toggle_expander(\n                \"heatmap\""));
    }

    /// Every part of a page function marked for `sub` (a sub-page may get several parts of one function).
    fn parts_of<'a>(body: &'a str, sub: &str) -> Vec<&'a str> {
        let mark = format!("Sub::{sub});");
        let parts: Vec<&str> = body
            .match_indices(&mark)
            .map(|(at, _)| {
                let to = body[at + 1..].find("part_at(").map_or(body.len(), |e| at + 1 + e);
                &body[at..to]
            })
            .collect();
        assert!(!parts.is_empty(), "no part of {sub}");
        parts
    }

    /// Tabs and windows › Tabs (M3): its rows in `general` and the appearance page's "Tabs" group.
    #[test]
    fn the_tabs_page_leaves_no_row_out_by_a_value() {
        for part in parts_of(fn_body(VIEW, "general"), "Tabs") {
            assert_eq!(value_hidden_rows(part), Vec::<String>::new());
        }
        for found in value_hidden_rows(fn_body(VIEW, "appearance")) {
            assert!(!found.contains("AppearanceGroup::Tabs"), "{found}");
        }
    }

    /// Files and folders › Archives (M5): its parts in `files` and `advanced`; "Open archives with rustyfiles" is always made, and
    /// dimmed while rustyfiles is not the default file manager.
    #[test]
    fn the_archives_page_leaves_no_row_out_by_a_value() {
        for func in ["files", "advanced"] {
            for part in parts_of(fn_body(VIEW, func), "FilesArchives") {
                assert_eq!(value_hidden_rows(part), Vec::<String>::new(), "fn {func}");
            }
        }
        assert!(!fn_body(VIEW, "advanced").contains("dfm_on.then("));
    }

    /// Search › Search in folders (M6).
    #[test]
    fn the_search_in_folders_page_leaves_no_row_out_by_a_value() {
        for part in parts_of(fn_body(VIEW, "files"), "FileSearch") {
            assert_eq!(value_hidden_rows(part), Vec::<String>::new());
        }
    }

    /// Previews › DirectLook and its two other pages (M7): `look` no longer returns early with DirectLook off. The one card it still
    /// makes by a condition is a warning that stands for this PC's state, not a value (QuickLook running: `Hidden::Data`).
    #[test]
    fn the_directlook_pages_leave_no_row_out_by_a_value() {
        for found in value_hidden_rows(fn_body(VIEW, "look")) {
            assert!(found.contains("quicklook_running()"), "{found}");
        }
        assert!(fn_body(VIEW, "look").contains("needs_on(p, (\"dl-needs\""));
    }

    /// Add-ons › Ferry (M8): the page no longer ends at its switch. What it still makes by a condition is the list of devices it
    /// finds and its trouble line, which stand for what Ferry sees on the network, not for a value (`Hidden::Data`).
    #[test]
    fn the_ferry_page_leaves_no_row_out_by_a_value() {
        let page = fn_body(include_str!("../../ferry.rs"), "page");
        for found in value_hidden_rows(page) {
            assert!(["peers.is_empty()", "trusted.is_empty()", "Some(problem) = problem"].iter().any(|data| found.contains(data)), "{found}");
        }
        // (the visibility row is built from its parts, for the line under it while the page shows this PC to everyone)
        assert_eq!(page.matches("v.push(need(card(").count() + page.matches("v.push(need(shell(p).child(card_body(").count(), 5, "the four settings and the search for devices wait for Ferry");
    }

    /// Add-ons › Add-on store (M8): its one setting is made before the page waits for the list and while the search reads it.
    #[test]
    fn the_store_makes_its_setting_before_the_list_comes() {
        // (the store is a function of its own since the add-ons got pages, M23: `page` is the search's branch and the store)
        let search = fn_body(include_str!("../../addons_page.rs"), "page");
        assert_eq!(search.matches("auto_update_card(p, cx)").count(), 1, "in the search's branch");
        let page = fn_body(include_str!("../../addons_page.rs"), "store");
        assert_eq!(page.matches("auto_update_card(p, cx)").count(), 1, "on the page");
        let loading = page.find("Eklenti listesi okunuyor").expect("the page says so while the list loads");
        for (at, _) in page.match_indices("auto_update_card(p, cx)") {
            assert!(at < loading, "made before the page waits for the list");
        }
        assert!(!page.contains("addons_auto_update"), "no second card for it after the list");
    }

    /// rustyfiles and Windows (M14): its three pages' parts in `advanced`. The shell switch is made only for an installed copy with
    /// the guard and not in the Store edition (`Hidden::Edition`), and the warning about another folder handler only while one is
    /// registered (`Hidden::Data`); every other row is made whatever the settings say.
    #[test]
    fn the_windows_pages_leave_no_row_out_by_a_value() {
        let body = fn_body(VIEW, "advanced");
        for sub in ["WindowsExplorer", "WindowsStartup", "WindowsDialogs"] {
            for part in parts_of(body, sub) {
                for found in value_hidden_rows(part) {
                    assert!(["Some(guard) =", "Some(other) ="].iter().any(|ok| found.contains(ok)), "{sub}: {found}");
                }
            }
        }
        assert!(body.contains("toggle_expander(\n            \"run-in-background\""), "background mode heads its expander");
        assert!(body.contains("need_expander(\n        \"dialogs\""), "the Open / Save switch heads its expander");
        assert!(body.contains("needs_on(p, \"dlg-windows-needs\""), "the programs' list waits for the switch");
    }

    /// Look and feel › Glass and transparency (M15): the HyperGlass sliders and ClearType are made whatever the material is (dimmed
    /// while they do nothing), and the page starts with the Glass choice.
    #[test]
    fn the_glass_page_leaves_no_row_out_by_a_value() {
        for found in value_hidden_rows(fn_body(VIEW, "appearance")) {
            assert!(!found.contains("AppearanceGroup::Glass"), "{found}");
        }
        assert!(!fn_body(VIEW, "appearance").contains("v.insert("), "no row is put in by a value");
        assert!(!fn_body(VIEW, "backdrop_card").contains(".when(s.backdrop_in_use() == BackdropPref::Solid"), "ClearType is always made");
        let order: Vec<usize> = ["glass_preset_card(p, s)", "backdrop_card(p, s)", "\"menu-material\"", "hyperglass_tuning(p, s, cx)"]
            .iter()
            .map(|r| fn_body(VIEW, "appearance").find(r).unwrap_or_else(|| panic!("{r}")))
            .collect();
        assert!(order.windows(2).all(|w| w[0] < w[1]), "the Glass page's order: {order:?}");
    }

    /// Files and folders › Clicking and selecting, Copy and move, Folder sizes, Layout and sorting (M17): the folder size on hover is
    /// made with the hover box off too (it was left out then), dimmed with a Turn on; the three folder-size settings are on one page.
    #[test]
    fn the_files_pages_leave_no_row_out_by_a_value() {
        let files = fn_body(VIEW, "files");
        for sub in ["FilesBehaviour", "FilesCopy", "FilesSizes"] {
            for part in parts_of(files, sub) {
                assert_eq!(value_hidden_rows(part), Vec::<String>::new(), "{sub}");
            }
        }
        for part in parts_of(fn_body(VIEW, "advanced"), "FilesCopy") {
            assert_eq!(value_hidden_rows(part), Vec::<String>::new());
        }
        assert_eq!(value_hidden_rows(fn_body(VIEW, "layout")), Vec::<String>::new());
        let sizes = parts_of(files, "FilesSizes").concat();
        for row in ["toggle_expander(\n        \"folder-sizes\"", "needs_on(p, \"calc-size-hover-on\"", "\"preview-folder-size\"", "\"dupes-min\""] {
            assert!(sizes.contains(row), "Folder sizes has {row}");
        }
        assert!(!fn_body(VIEW, "appearance").contains("preview_folder_size_on_request"), "the preview's folder size has one home");
        let copy = parts_of(files, "FilesCopy").concat();
        assert!(copy.contains("\"paste-image-format\""), "the pasted picture's format is a Copy and move row");
        assert!(fn_body(VIEW, "layout").contains("apply_layout_card(p)"), "Layout and sorting starts with the apply row");
    }

    /// Tabs and windows › Opening folders and windows (M18): every row in one part of `general`, in the design's order, and no other
    /// page function draws them (the window rows were on General's page and its startup part both).
    #[test]
    fn the_opening_page_holds_its_rows_once_in_order() {
        let parts = parts_of(fn_body(VIEW, "general"), "TabsOpening");
        assert_eq!(parts.len(), 1);
        assert_eq!(value_hidden_rows(parts[0]), Vec::<String>::new());
        let order: Vec<usize> = ["launch_window_card(p, s)", "reuse_window_card(p, s)", "\"reuse-tab\"", "\"dir-newtab\"", "\"pages-new-tab\"", "\"session-here\"", "t!(\"Açılışta\")", "expander(\n        \"startup\""]
            .iter()
            .map(|r| parts[0].find(r).unwrap_or_else(|| panic!("{r}")))
            .collect();
        assert!(order.windows(2).all(|w| w[0] < w[1]), "the page's order: {order:?}");
        for func in ["files", "advanced", "appearance"] {
            for row in ["launch_window_card(p, s)", "reuse_window_card(p, s)", "\"dir-newtab\""] {
                assert!(!fn_body(VIEW, func).contains(row), "{func} draws {row} too");
            }
        }
    }

    /// Tabs and windows › Dual pane (M4).
    #[test]
    fn the_dual_pane_page_leaves_no_row_out_by_a_value() {
        for part in parts_of(fn_body(VIEW, "general"), "TwinPane") {
            assert_eq!(value_hidden_rows(part), Vec::<String>::new());
        }
    }
