    // (no `use super::*`: it brings gpui's own `test` attribute in and `#[test]` then recurses)
    use super::{Entry, Filter, GroupBy, Instant, SortKey, SortSpec, SortThen, a11y_item_description, compute_view, sort_click_off_thread, sort_reads_size, sorts_off_thread, view_from_sorted};
    use rf_core::EntryKind;

    fn big(n: usize) -> Vec<Entry> {
        let now = 1_800_000_000_000i64;
        (0..n)
            .map(|i| {
                let name = match i % 5 {
                    0 => format!("Rapor Şubat {i}.PDF"),
                    1 => format!("IMG_{i:06}.JPG"),
                    2 => format!("notes-{}-{i}.txt", i * 7 % 997),
                    3 => format!("Çalışma_{i}.docx"),
                    _ => format!("Photo {i}.png"),
                };
                let kind = if i % 400 == 0 { EntryKind::Dir } else { EntryKind::File };
                Entry::new(&name, kind, (i as u64 * 2654435761) % 5_000_000, now - ((i as i64 * 40_503_977) % (5 * 365 * 86_400_000)), now - (i as i64 * 1_000_003 % 900_000_000), 0)
            })
            .collect()
    }

    /// What a view shows, as one number: the visible order and the headers with their counts.
    fn fingerprint(v: &super::View) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        v.visible.hash(&mut h);
        v.row_of_vi.hash(&mut h);
        for r in &v.rows {
            match r {
                super::Row::Header(l, n) => (l.as_ref(), n).hash(&mut h),
                super::Row::Item(i) => i.hash(&mut h),
            }
        }
        h.finish()
    }

    fn time<R>(what: &str, f: impl FnOnce() -> R) -> R {
        let t = Instant::now();
        let r = f();
        println!("{what}: {:?}", t.elapsed());
        r
    }

    #[test]
    #[ignore]
    fn view_cost_sorts_and_groupings() {
        let es = big(100_000);
        let f = Filter { show_hidden: true, show_system: true, ..Filter::default() };
        for key in [SortKey::Name, SortKey::Size, SortKey::Modified] {
            let spec = SortSpec { key, ..SortSpec::default() };
            time(&format!("sort {key:?}"), || compute_view(&es, &f, spec, SortThen::NONE, GroupBy::None, None));
        }
        // what a screen reader's description costs a row, which a frame of 40 rows paid whether or not one was connected
        time("a11y description of 40,000 rows", || es.iter().take(40_000).map(|e| a11y_item_description(e, None).len()).sum::<usize>());
        // what the click handler still pays on the interface thread when the sort runs in the background
        time("clone of the entries", || es.clone());
        let spec = SortSpec::default();
        let sorted = compute_view(&es, &f, spec, SortThen::NONE, GroupBy::None, None).sorted;
        for g in [GroupBy::Modified, GroupBy::Created, GroupBy::Day, GroupBy::Month, GroupBy::Year, GroupBy::Type, GroupBy::Size, GroupBy::Name] {
            let v = time(&format!("group {g:?}"), || view_from_sorted(&es, sorted.clone(), &f, spec, SortThen::NONE, g, None));
            println!("   rows {} fingerprint {}", v.rows.len(), fingerprint(&v));
        }
        for q in ["ş", "rapor", "çalış", "IMG_00"] {
            let fq = Filter { query: q.into(), ..f.clone() };
            let v = time(&format!("filter {q:?}"), || view_from_sorted(&es, sorted.clone(), &fq, spec, SortThen::NONE, GroupBy::None, None));
            println!("   kept {}", v.visible.len());
        }
    }

    #[test]
    fn only_big_folders_sort_off_the_thread_and_only_when_the_entries_alone_decide_the_order() {
        let by = |key| SortSpec { key, ..SortSpec::default() };
        assert!(!sorts_off_thread(19_999, GroupBy::None, by(SortKey::Name)));
        assert!(sorts_off_thread(20_000, GroupBy::None, by(SortKey::Name)));
        assert!(sorts_off_thread(100_000, GroupBy::Modified, by(SortKey::Size)));
        // a grouping that asks the tag store or the parents, and the sorts by rank, are made where that state is
        assert!(!sorts_off_thread(100_000, GroupBy::Tag, by(SortKey::Name)));
        assert!(!sorts_off_thread(100_000, GroupBy::Folder, by(SortKey::Name)));
        assert!(!sorts_off_thread(100_000, GroupBy::None, by(SortKey::Tag)));
        // while the listing streams in the sort is made once, on this thread (the background one could never be installed)
        assert!(sort_click_off_thread(false, 100_000, GroupBy::None, by(SortKey::Name)));
        assert!(!sort_click_off_thread(true, 100_000, GroupBy::None, by(SortKey::Name)));
    }

    #[test]
    fn a_sort_that_reads_sizes_is_the_one_a_measured_folder_size_spoils() {
        let by = |key| SortSpec { key, ..SortSpec::default() };
        assert!(!sort_reads_size(by(SortKey::Name), SortThen::NONE, GroupBy::Modified));
        assert!(sort_reads_size(by(SortKey::Size), SortThen::NONE, GroupBy::None));
        assert!(sort_reads_size(by(SortKey::Name), SortThen::NONE, GroupBy::Size));
        let then = SortThen::from_list(SortKey::Name, &[(SortKey::Size, rf_core::SortDir::Asc)]);
        assert!(sort_reads_size(by(SortKey::Name), then, GroupBy::None));
    }

    /// The headers of a grouped view, in order, with how many items each holds.
    fn headers(v: &super::View) -> Vec<(String, usize)> {
        v.rows.iter().filter_map(|r| if let super::Row::Header(l, n) = r { Some((l.to_string(), *n)) } else { None }).collect()
    }

    #[test]
    fn grouping_by_size_orders_the_groups_and_keeps_the_sort_inside_each() {
        let f = Filter { show_hidden: true, show_system: true, ..Filter::default() };
        let es = vec![
            Entry::new("big.bin", EntryKind::File, 5_000_000, 1, 0, 0),
            Entry::new("a-dir", EntryKind::Dir, 0, 1, 0, 0),
            Entry::new("empty.txt", EntryKind::File, 0, 1, 0, 0),
            Entry::new("big2.bin", EntryKind::File, 6_000_000, 1, 0, 0),
            Entry::new("tiny.txt", EntryKind::File, 10, 1, 0, 0),
        ];
        let v = compute_view(&es, &f, SortSpec::default(), SortThen::NONE, GroupBy::Size, None);
        assert_eq!(headers(&v), [("Klasörler".into(), 1), ("Boş".into(), 1), ("Çok küçük (< 16 KB)".into(), 1), ("Orta (≤ 128 MB)".into(), 2)]);
        let names: Vec<&str> = v.visible.iter().map(|&i| &*es[i as usize].name).collect();
        assert_eq!(names, ["a-dir", "empty.txt", "tiny.txt", "big.bin", "big2.bin"]);
        // every item row points at its place in the visible list, after its header
        assert_eq!(v.row_of_vi, [1, 3, 5, 7, 8]);
    }

    #[test]
    fn grouping_by_year_puts_the_newest_first_and_unknown_dates_last() {
        let f = Filter { show_hidden: true, show_system: true, ..Filter::default() };
        let ms = |y: i32| chrono::TimeZone::with_ymd_and_hms(&chrono::Local, y, 6, 15, 12, 0, 0).unwrap().timestamp_millis();
        let es = vec![
            Entry::new("old.txt", EntryKind::File, 1, ms(2019), 0, 0),
            Entry::new("none.txt", EntryKind::File, 1, 0, 0, 0),
            Entry::new("new.txt", EntryKind::File, 1, ms(2024), 0, 0),
            Entry::new("new2.txt", EntryKind::File, 1, ms(2024), 0, 0),
        ];
        let v = compute_view(&es, &f, SortSpec::default(), SortThen::NONE, GroupBy::Year, None);
        assert_eq!(headers(&v), [("2024".into(), 2), ("2019".into(), 1), ("Bilinmiyor".into(), 1)]);
    }

    /// The patch as it was made before `patch_entries` took the allocations out (kept to compare with, and to time).
    fn patch_before(old: &[Entry], found: &[(String, Option<Entry>)], old_ranks: Option<&[u32]>) -> (Vec<Entry>, Vec<u32>, usize, std::collections::HashMap<String, u32>) {
        use std::collections::{HashMap, HashSet};
        fn fold(s: &str) -> std::borrow::Cow<'_, str> {
            if s.bytes().all(|b| b.is_ascii() && !b.is_ascii_uppercase()) { s.into() } else { s.to_lowercase().into() }
        }
        let mut gone: HashSet<String> = found.iter().map(|(n, _)| fold(n).into_owned()).collect();
        gone.extend(found.iter().filter_map(|(_, e)| e.as_ref()).map(|e| fold(&e.name).into_owned()));
        let mut gone_ranks: HashMap<String, u32> = HashMap::new();
        let mut remap = vec![u32::MAX; old.len()];
        let mut fresh = Vec::with_capacity(old.len() + found.len());
        for (i, e) in old.iter().enumerate() {
            if gone.contains(fold(&e.name).as_ref()) {
                if let Some(r) = old_ranks {
                    gone_ranks.insert(fold(&e.name).into_owned(), r[i]);
                }
                continue;
            }
            remap[i] = fresh.len() as u32;
            fresh.push(e.clone());
        }
        let kept = fresh.len();
        let mut added = HashSet::new();
        for e in found.iter().filter_map(|(_, e)| e.clone()) {
            if added.insert(e.name.clone()) {
                fresh.push(e);
            }
        }
        (fresh, remap, kept, gone_ranks)
    }

    fn file(name: &str) -> Entry {
        Entry::new(name, EntryKind::File, 1, 1, 0, 0)
    }

    #[test]
    fn a_patch_keeps_the_rest_in_order_and_follows_names_without_case() {
        let old: Vec<Entry> = ["a.txt", "B.TXT", "İşlem.doc", "ΟΔΥΣΣΕΑΣ.txt", "keep.me", "gone.txt"].iter().map(|n| file(n)).collect();
        let ranks: Vec<u32> = (10..16).collect();
        let found = vec![
            // a rename that only changes case reports the old spelling
            ("A.TXT".to_string(), Some(file("A.txt"))),
            ("b.txt".to_string(), None),
            ("i̇şlem.doc".to_string(), Some(file("İşlem.doc"))),
            ("οδυσσεασ.txt".to_string(), Some(file("οδυσσεας.txt"))),
            ("gone.txt".to_string(), None),
            // the Kelvin sign folds to an ASCII k
            ("\u{212A}eep.me".to_string(), None),
            ("new.txt".to_string(), Some(file("new.txt"))),
            ("new.txt".to_string(), Some(file("new.txt"))),
        ];
        let p = super::patch_entries(&old, found.clone(), Some(&ranks));
        let (fresh, remap, kept, gone_ranks) = patch_before(&old, &found, Some(&ranks));
        let names = |v: &[Entry]| v.iter().map(|e| e.name.to_string()).collect::<Vec<_>>();
        assert_eq!(names(&p.fresh), names(&fresh));
        assert_eq!((p.remap.clone(), p.kept, p.gone_ranks.clone()), (remap, kept, gone_ranks));
        assert_eq!(names(&p.fresh)[..p.kept], [] as [&str; 0]);
        assert_eq!(p.remap, [u32::MAX; 6]);
        assert_eq!(p.gone_ranks.get("a.txt"), Some(&10));
        assert_eq!(p.fresh.len(), 4, "A.txt, İşlem.doc, οδυσσεας.txt and new.txt once");
        // with more changed names than a few the lookup is a hash set: the same result
        let many: Vec<(String, Option<Entry>)> = (0..20).map(|i| (format!("x{i}.dat"), None)).chain(found.clone()).collect();
        let q = super::patch_entries(&old, many.clone(), Some(&ranks));
        let (fresh, remap, kept, gone_ranks) = patch_before(&old, &many, Some(&ranks));
        assert_eq!((names(&q.fresh), q.remap, q.kept, q.gone_ranks), (names(&fresh), remap, kept, gone_ranks));
    }

    #[test]
    #[ignore]
    fn view_cost_a_patch_of_100000_entries() {
        let es = big(100_000);
        let found = vec![("IMG_000001.JPG".to_string(), Some(file("IMG_000001.JPG"))), ("Photo 4.png".to_string(), None)];
        time("clone loop alone", || es.iter().cloned().collect::<Vec<_>>());
        for _ in 0..3 {
            time("patch before", || patch_before(&es, &found, None));
            time("patch after", || super::patch_entries(&es, found.clone(), None));
        }
        let before = patch_before(&es, &found, None);
        let after = super::patch_entries(&es, found.clone(), None);
        assert_eq!(before.2, after.kept);
        assert_eq!(before.1, after.remap);
    }
