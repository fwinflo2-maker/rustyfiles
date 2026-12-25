    use super::{DayCtx, relative_day_in};
    use chrono::TimeZone;

    fn relative_day(ms: i64, now: chrono::DateTime<chrono::Local>) -> (u32, &'static str) {
        relative_day_in(ms, &DayCtx::new(now))
    }

    fn at(y: i32, m: u32, d: u32) -> chrono::DateTime<chrono::Local> {
        chrono::Local.with_ymd_and_hms(y, m, d, 12, 0, 0).single().unwrap()
    }

    /// Discussion 1095: the future, last week, last month and last year have groups of their own, in time order.
    #[test]
    fn dates_fall_into_their_groups_newest_first() {
        // Saturday 5 December 2026
        let now = at(2026, 12, 5);
        let group = |t: chrono::DateTime<chrono::Local>| relative_day(t.timestamp_millis(), now).1;
        assert_eq!(group(at(2026, 12, 9)), "Gelecekte");
        assert_eq!(group(at(2026, 12, 5)), "Bugün");
        assert_eq!(group(at(2026, 12, 4)), "Dün");
        assert_eq!(group(at(2026, 12, 1)), "Bu hafta", "Tuesday of the same week");
        assert_eq!(group(at(2026, 11, 26)), "Geçen hafta");
        assert_eq!(group(at(2026, 11, 20)), "Geçen ay");
        assert_eq!(group(at(2026, 6, 1)), "Bu yıl");
        assert_eq!(group(at(2025, 3, 1)), "Geçen yıl");
        assert_eq!(group(at(2020, 3, 1)), "Daha eski");
        // before 1970 is a real date (issue 2615), not unknown; 0 still is
        assert_eq!(group(at(1965, 6, 15)), "Daha eski");
        assert_eq!(relative_day(0, now).1, "Bilinmiyor");
        // a January: last month is December of the year before
        assert_eq!(relative_day(at(2026, 12, 20).timestamp_millis(), at(2027, 1, 20)).1, "Geçen ay");
        let order: Vec<u32> = [at(2026, 12, 9), at(2026, 12, 5), at(2026, 12, 4), at(2026, 12, 1), at(2026, 11, 26), at(2026, 11, 20), at(2026, 6, 1), at(2025, 3, 1), at(2020, 3, 1)]
            .iter()
            .map(|t| relative_day(t.timestamp_millis(), now).0)
            .collect();
        assert!(order.windows(2).all(|w| w[0] < w[1]), "{order:?}");
    }
