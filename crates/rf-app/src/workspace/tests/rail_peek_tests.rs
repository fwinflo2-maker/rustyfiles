use super::{RAIL_ICON, RAIL_W, from_rail_edge, rail_peek_bg_color, rail_peek_color_matches, rail_peek_icon_pad, rail_peek_overlap, rail_peek_width};
use gpui::{Hsla, Styled as _, div, px};

/// The sidebar that comes out of the rail: from the rail's own width to the full one, a little past it while the spring swings,
/// and never narrower than the rail.
#[test]
fn the_sidebar_comes_out_of_the_rail_and_is_never_narrower_than_it() {
    assert_eq!(rail_peek_width(240.0, 0.0), RAIL_W);
    assert_eq!(rail_peek_width(240.0, 1.0), 240.0);
    assert!(rail_peek_width(240.0, 1.05) > 240.0, "the swing past its place");
    assert_eq!(rail_peek_width(240.0, -0.2), RAIL_W);
    assert!(rail_peek_width(240.0, 0.5) > RAIL_W && rail_peek_width(240.0, 0.5) < 240.0);
}

/// Issue 5330: a place's icon stands in the middle of the rail, and the sidebar that comes out of the rail leaves it there,
/// whatever the icon's size and the text size (on whole pixels at 100 % scaling; at some others GPUI's rounding can make it one off).
#[test]
fn icons_keep_their_middle_when_the_sidebar_comes_out_of_the_rail() {
    for rem in [12.0, 16.0, 20.0] {
        for (explorer_look, list_inset) in [(false, rem / 2.0), (true, 2.0)] {
            for icon in [RAIL_ICON, 16.0] {
                let start = list_inset + rail_peek_icon_pad(explorer_look, icon, rem);
                assert_eq!(start + icon / 2.0, RAIL_W / 2.0, "explorer look {explorer_look}, {icon} px icon, {rem} px text");
                assert_eq!(start.fract(), 0.0);
            }
        }
    }
}

#[test]
fn sampled_rail_color_must_match_theme_polarity() {
    let dark_mica = Hsla::from(gpui::rgb(0x202228));
    let light_app = Hsla::from(gpui::rgb(0xf3f3f3));
    let mid_grey = Hsla::from(gpui::rgb(0x808080));

    assert!(rail_peek_color_matches(dark_mica, true));
    assert!(!rail_peek_color_matches(light_app, true));
    assert!(!rail_peek_color_matches(mid_grey, true));

    assert!(rail_peek_color_matches(light_app, false));
    assert!(!rail_peek_color_matches(dark_mica, false));
    assert!(!rail_peek_color_matches(mid_grey, false));
}

#[test]
fn rail_peek_uses_glass_wash_over_hyperglass_and_opaque_over_other_backdrops() {
    let mut content_bg: gpui::Hsla = gpui::rgb(0x141414).into();
    content_bg.a = 0.22;
    let sampled: gpui::Hsla = gpui::rgb(0x2A3B4C).into();

    // Over HyperGlass: keeps content_bg's translucent surface wash even if a stale sampled color was present.
    assert_eq!(rail_peek_bg_color(true, None, content_bg), content_bg);
    assert_eq!(rail_peek_bg_color(true, Some(sampled), content_bg), content_bg);

    // Over Mica / Solid: uses the sampled rail color when available, or opaque content_bg otherwise.
    assert_eq!(rail_peek_bg_color(false, Some(sampled), content_bg), sampled);
    let fallback = rail_peek_bg_color(false, None, content_bg);
    assert_eq!(fallback.a, 1.0);
    assert_eq!(fallback.h, content_bg.h);
    assert_eq!(fallback.s, content_bg.s);
    assert_eq!(fallback.l, content_bg.l);
}

#[test]
fn rail_peek_overlap_matches_extension_beyond_rail() {
    assert_eq!(rail_peek_overlap(240.0, 0.0), 0.0);
    assert_eq!(rail_peek_overlap(240.0, -0.2), 0.0);
    assert_eq!(rail_peek_overlap(240.0, 1.0), 240.0 - RAIL_W);
    assert_eq!(rail_peek_overlap(240.0, 0.5), rail_peek_width(240.0, 0.5) - RAIL_W);
}

/// The sidebar comes out of the rail towards the content: held at the left edge, and at the right one when the layout is right
/// to left, never at both (issue 5055).
#[test]
fn the_sidebar_is_held_at_the_edge_the_rail_stands_at() {
    let mut ltr = from_rail_edge(div(), 12., false);
    assert_eq!((ltr.style().inset.left, ltr.style().inset.right), (Some(px(12.).into()), None));
    let mut rtl = from_rail_edge(div(), 12., true);
    assert_eq!((rtl.style().inset.left, rtl.style().inset.right), (None, Some(px(12.).into())));
}
