//! The colours of a presentation: named in the theme, and changed on the way ("this accent, 40 % lighter").

use std::collections::HashMap;

use roxmltree::Node;

use super::super::{attr, child};

/// Red, green, blue and how much of it is seen, each 0..1.
pub(super) type Rgba = [f32; 4];

#[derive(Default, Clone)]
pub(super) struct Colors {
    /// The theme's (`accent1`, `dk1`).
    pub(super) theme: HashMap<String, Rgba>,
    /// What the master calls them (`tx1` is `dk1`).
    pub(super) map: HashMap<String, String>,
}

pub(super) fn packed(c: Rgba) -> u32 {
    c.iter().fold(0, |n, v| n << 8 | (v.clamp(0.0, 1.0) * 255.0).round() as u32)
}

pub(super) fn hex(v: &str) -> Option<Rgba> {
    let n = (v.len() == 6).then(|| u32::from_str_radix(v, 16).ok()).flatten()?;
    Some([(n >> 16 & 255) as f32 / 255.0, (n >> 8 & 255) as f32 / 255.0, (n & 255) as f32 / 255.0, 1.0])
}

fn preset(name: &str) -> Option<Rgba> {
    hex(match name {
        "black" => "000000",
        "white" => "FFFFFF",
        "red" => "FF0000",
        "green" => "008000",
        "lime" => "00FF00",
        "blue" => "0000FF",
        "yellow" => "FFFF00",
        "cyan" | "aqua" => "00FFFF",
        "magenta" | "fuchsia" => "FF00FF",
        "orange" => "FFA500",
        "purple" => "800080",
        "gray" | "grey" => "808080",
        "ltGray" | "lightGray" => "D3D3D3",
        "dkGray" | "darkGray" => "A9A9A9",
        "navy" => "000080",
        "maroon" => "800000",
        "teal" => "008080",
        "olive" => "808000",
        "silver" => "C0C0C0",
        "brown" => "A52A2A",
        "pink" => "FFC0CB",
        "gold" => "FFD700",
        _ => return None,
    })
}

fn to_linear(v: f32) -> f32 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

fn from_linear(v: f32) -> f32 {
    if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}

/// Hue (0..1), saturation and lightness.
fn to_hsl([r, g, b, _]: Rgba) -> [f32; 3] {
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let (l, d) = ((max + min) / 2.0, max - min);
    if d < 1e-6 {
        return [0.0, 0.0, l];
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-6);
    let h = if max == r { ((g - b) / d).rem_euclid(6.0) } else if max == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    [h / 6.0, s, l]
}

fn from_hsl([h, s, l]: [f32; 3], a: f32) -> Rgba {
    let (s, l) = (s.clamp(0.0, 1.0), l.clamp(0.0, 1.0));
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let h = h.rem_euclid(1.0) * 6.0;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    [r + m, g + m, b + m, a]
}

impl Colors {
    fn named(&self, name: &str, ph: Option<Rgba>) -> Option<Rgba> {
        if name == "phClr" {
            return ph;
        }
        self.theme.get(self.map.get(name).map_or(name, String::as_str)).copied()
    }

    pub(super) fn of_name(&self, name: &str) -> Option<Rgba> {
        self.named(name, None)
    }

    /// The colour in `n` (a `solidFill`, a gradient's stop); `ph` is what the theme calls "the colour asked for".
    pub(super) fn of(&self, n: Node, ph: Option<Rgba>) -> Option<Rgba> {
        n.children().find_map(|c| self.read(c, ph))
    }

    /// The colour a node names itself.
    pub(super) fn read(&self, n: Node, ph: Option<Rgba>) -> Option<Rgba> {
        let v = attr(n, "val");
        let number = |name: &str| attr(n, name).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
        let mut c = match n.tag_name().name() {
            "srgbClr" => hex(v?)?,
            "schemeClr" => self.named(v?, ph)?,
            "sysClr" => attr(n, "lastClr").and_then(hex).or_else(|| hex(if v == Some("window") { "FFFFFF" } else { "000000" }))?,
            "prstClr" => preset(v?)?,
            "scrgbClr" => {
                let of = |name: &str| from_linear((number(name) / 100_000.0).clamp(0.0, 1.0));
                [of("r"), of("g"), of("b"), 1.0]
            }
            "hslClr" => from_hsl([number("hue") / 21_600_000.0, number("sat") / 100_000.0, number("lum") / 100_000.0], 1.0),
            _ => return None,
        };
        for m in n.children().filter(|m| m.is_element()) {
            let v = attr(m, "val").and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0) / 100_000.0;
            let in_hsl = |c: Rgba, f: &dyn Fn(&mut [f32; 3])| {
                let mut hsl = to_hsl(c);
                f(&mut hsl);
                from_hsl(hsl, c[3])
            };
            let in_light = |c: Rgba, f: &dyn Fn(f32) -> f32| [0, 1, 2, 3].map(|i| if i == 3 { c[3] } else { from_linear(f(to_linear(c[i])).clamp(0.0, 1.0)) });
            c = match m.tag_name().name() {
                "alpha" => [c[0], c[1], c[2], v],
                "alphaMod" => [c[0], c[1], c[2], c[3] * v],
                "alphaOff" => [c[0], c[1], c[2], c[3] + v],
                "tint" => in_light(c, &|x| x * v + 1.0 - v),
                "shade" => in_light(c, &|x| x * v),
                "lumMod" => in_hsl(c, &|h| h[2] *= v),
                "lumOff" => in_hsl(c, &|h| h[2] += v),
                "satMod" => in_hsl(c, &|h| h[1] *= v),
                "satOff" => in_hsl(c, &|h| h[1] += v),
                "hueMod" => in_hsl(c, &|h| h[0] *= v),
                // (in 1/60000 of a degree)
                "hueOff" => in_hsl(c, &|h| h[0] += v * 100_000.0 / 21_600_000.0),
                "gray" => {
                    let g = c[0] * 0.3 + c[1] * 0.59 + c[2] * 0.11;
                    [g, g, g, c[3]]
                }
                _ => c,
            };
        }
        Some(c)
    }

    pub(super) fn read_theme(&mut self, scheme: Node) {
        for n in scheme.children().filter(|n| n.is_element()) {
            if let Some(c) = self.of(n, None) {
                self.theme.insert(n.tag_name().name().to_string(), c);
            }
        }
    }

    pub(super) fn read_map(&mut self, map: Option<Node>) {
        for a in map.iter().flat_map(|m| m.attributes()) {
            self.map.insert(a.name().to_string(), a.value().to_string());
        }
    }
}

/// The map a slide or a layout has instead of the master's.
pub(super) fn own_map<'a, 'i>(root: Node<'a, 'i>) -> Option<Node<'a, 'i>> {
    child(root, "clrMapOvr").and_then(|m| child(m, "overrideClrMapping"))
}
