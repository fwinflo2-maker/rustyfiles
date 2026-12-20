//! Bounded software compositor for wallpaper transitions.

use std::f32::consts::TAU;
use std::hash::{BuildHasher, RandomState};

/// A wallpaper effect or a policy for choosing the next effect.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    #[default]
    Off,
    Cycle,
    Random,
    Fade,
    Wipe,
    Disc,
    Stripes,
    Zoom,
    Honeycomb,
    Vortex,
    Pixel,
    Diamond,
    Golden,
    Melt,
    Crt,
    Push,
    Shutters,
    Ripple,
}

impl Effect {
    pub const PLAYABLE: [Self; 15] = [
        Self::Fade,
        Self::Wipe,
        Self::Disc,
        Self::Stripes,
        Self::Zoom,
        Self::Honeycomb,
        Self::Vortex,
        Self::Pixel,
        Self::Diamond,
        Self::Golden,
        Self::Melt,
        Self::Crt,
        Self::Push,
        Self::Shutters,
        Self::Ripple,
    ];

    pub fn resolve(self, generation: u64, previous: Self) -> Self {
        let count = Self::PLAYABLE.len();
        match self {
            Self::Cycle => Self::PLAYABLE[(generation % count as u64) as usize],
            Self::Random => {
                let seed = RandomState::new().hash_one(generation);
                let excluded = Self::PLAYABLE.iter().position(|effect| *effect == previous);
                let choices = count - usize::from(excluded.is_some());
                let index = (seed % choices as u64) as usize;
                Self::PLAYABLE[index + usize::from(excluded.is_some_and(|slot| index >= slot))]
            }
            effect => effect,
        }
    }
}

fn length(x: f32, y: f32) -> f32 {
    (x * x + y * y).sqrt()
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Coverage of the incoming wallpaper at normalized coordinates.
pub fn coverage(effect: Effect, u: f32, v: f32, aspect: f32, t: f32) -> f32 {
    let x = (u - 0.5) * aspect;
    let y = v - 0.5;
    let radius = length(aspect, 1.0) * 0.5;
    let reveal = |threshold: f32, feather: f32| {
        smooth((t * (1.0 + 2.0 * feather) - threshold) / (2.0 * feather))
    };
    let cell = 0.075;
    let cx = (x / cell).floor();
    let cy = (y / cell).floor();
    match effect {
        Effect::Off | Effect::Cycle | Effect::Random => 1.0,
        Effect::Fade | Effect::Zoom | Effect::Crt => t,
        Effect::Wipe => reveal(u, 0.04),
        Effect::Disc => reveal(length(x, y) / radius, 0.04),
        Effect::Stripes => {
            let stripe = (u + v * 0.38) * 7.0;
            let fraction = stripe.fract();
            let sweep = if stripe.floor() as i32 % 2 == 0 {
                fraction
            } else {
                1.0 - fraction
            };
            reveal(sweep * 0.9 + v * 0.1, 0.018)
        }
        Effect::Honeycomb => {
            let spacing = cell * 3.0_f32.sqrt();
            let gx = x / (1.5 * cell);
            let nearest = |col: f32| {
                let stagger = col.rem_euclid(2.0) * 0.5;
                let row = (y / spacing - stagger).round() + stagger;
                (col * 1.5 * cell, row * spacing)
            };
            let a = nearest(gx.floor());
            let b = nearest(gx.ceil());
            let (hx, hy) = if length(x - a.0, y - a.1) < length(x - b.0, y - b.1) {
                a
            } else {
                b
            };
            let delay = (length(hx, hy) / radius).min(1.0) * 0.72;
            let dx = (x - hx).abs() / cell;
            let dy = (y - hy).abs() / cell;
            let hex = (dy * 1.154_7).max(dx + dy * 0.577_35);
            reveal(delay + hex.min(1.0) * 0.28, 0.009)
        }
        Effect::Vortex => {
            let arm = (y.atan2(x) / TAU * 3.0 - t * 1.5).rem_euclid(1.0);
            reveal(0.44 * length(x, y) / radius + 0.56 * arm, 0.012)
        }
        Effect::Pixel => {
            let hash = (cx as i32).wrapping_mul(73_856_093) ^ (cy as i32).wrapping_mul(19_349_663);
            let noise = hash.wrapping_mul(83_492_791) as u32 as f32 / u32::MAX as f32;
            reveal(noise, 0.018)
        }
        Effect::Diamond => {
            let diamond = (x / cell - cx - 0.5).abs() + (y / cell - cy - 0.5).abs();
            let delay = (length((cx + 0.5) * cell, (cy + 0.5) * cell) / radius).min(1.0);
            reveal(diamond * 0.82 + delay * 0.18, 0.012)
        }
        Effect::Golden => {
            let phase = (y.atan2(x) - t * TAU).rem_euclid(TAU);
            reveal(
                (length(x, y) / radius * (-0.306_349 * phase).exp()).sqrt(),
                0.012,
            )
        }
        Effect::Melt => {
            let drip = melt_offset(u);
            reveal((v + drip + 0.20) / 1.40, 0.025)
        }
        Effect::Push => {
            if u < 1.0 - t {
                0.0
            } else {
                1.0
            }
        }
        Effect::Shutters => {
            let slat = (v * 10.0).fract();
            reveal((slat - 0.5).abs() * 2.0, 0.025)
        }
        Effect::Ripple => {
            let distance = length(x, y) / radius;
            let front = distance - t;
            let wave = (front * 54.0).sin() * (-front.abs() * 14.0).exp();
            reveal(distance + wave * 0.065, 0.055)
        }
    }
}

fn melt_offset(u: f32) -> f32 {
    (u * 23.0).sin() * 0.12 + (u * 51.0).cos() * 0.05 + (u * 9.0).cos() * 0.03
}
