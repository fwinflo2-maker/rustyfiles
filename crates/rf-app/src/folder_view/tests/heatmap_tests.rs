    use super::{heat_badge, heat_color, heat_fill};

    /// The heatmap follows One Commander's badges as measured: red now, yellow at a day, green by three weeks, turquoise at a
    /// month, blue at six months, lilac at a year and paler after; the same strength of tint for every age, none for an unknown
    /// date.
    #[test]
    fn the_colours_follow_one_commanders_badges() {
        let day = 1440.;
        let hue = |m: f32| heat_color(m).0;
        let near = |a: f32, b: f32| (a - b).abs() < 0.5;
        assert!(near(hue(0.), 0.));
        assert!(near(hue(day), 52.));
        assert!(near(hue(3. * day), 70.));
        assert!(near(hue(20. * day), 162.));
        assert!(near(hue(180. * day), 225.));
        assert!(near(hue(365. * day), 254.));
        assert!(near(hue(50. * 365. * day), 275.));
        // two days and three weeks are told apart (the first scale had them 18° apart)
        assert!(hue(20. * day) - hue(2. * day) > 80.);
        // older is always further along, and from a year on paler
        let ages = [1., 5., 30., 100., 300., 600., day, 1.5 * day, 5. * day, 60. * day, 300. * day, 3. * 365. * day, 8. * 365. * day];
        assert!(ages.windows(2).all(|w| hue(w[0]) < hue(w[1])));
        assert!(heat_color(3. * 365. * day).1 < heat_color(180. * day).1);
        let now = 1_800_000_000_000;
        let (fresh, old) = (heat_fill(now - 60_000, now, false).unwrap(), heat_fill(now - 400 * 24 * 3_600_000, now, false).unwrap());
        assert_eq!(fresh.a, old.a);
        assert_eq!(heat_fill(0, now, false), None);
        assert_eq!(heat_badge(0, now, false, false), None);
        // the badge keeps its hue in every theme; it is opaque but on glass, where it has an edge
        let day_old = now - 24 * 3_600_000;
        let (light, dark, glass) = (heat_badge(day_old, now, false, false).unwrap(), heat_badge(day_old, now, true, false).unwrap(), heat_badge(day_old, now, true, true).unwrap());
        assert_eq!((light.fill.h, light.fill.a, light.edge), (dark.fill.h, 1., None));
        assert!(dark.fill.l < 0.5 && light.fill.l > 0.7 && dark.text.l > light.text.l);
        assert!(glass.fill.a < 1. && glass.edge.is_some());
        // a date in the future (a clock that was ahead) counts as just now
        assert_eq!(heat_fill(now + 3_600_000, now, true).map(|c| c.h), heat_fill(now, now, true).map(|c| c.h));
    }
