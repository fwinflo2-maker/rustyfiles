//! Draws wallpaper transitions from the two full resolution textures already in GPUI.

use std::sync::Arc;

use gpui_kit::*;
use rf_core::desktop::transition::coverage;

pub use rf_core::desktop::transition::Effect;

pub(super) struct Transition {
    pub effect: Effect,
    pub progress: f32,
    pub radius: Pixels,
}

fn scaled(bounds: Bounds<Pixels>, x: f32, y: f32) -> Bounds<Pixels> {
    let size = size(bounds.size.width * x, bounds.size.height * y);
    Bounds::new(
        bounds.center() - point(size.width / 2.0, size.height / 2.0),
        size,
    )
}

fn draw(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    image_bounds: Bounds<Pixels>,
    radius: Pixels,
    image: &Arc<RenderImage>,
) {
    let _ = window.paint_image(bounds, image_bounds, radius.into(), image.clone(), 0, false);
}

pub(super) fn element(
    from: Arc<RenderImage>,
    to: Arc<RenderImage>,
    transition: Transition,
) -> AnyElement {
    let Transition {
        effect,
        progress,
        radius,
    } = transition;
    let base = to.clone();
    let background = canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let image_bounds = if effect == Effect::Zoom {
                scaled(
                    bounds,
                    1.0 + 0.35 * (1.0 - progress),
                    1.0 + 0.35 * (1.0 - progress),
                )
            } else {
                bounds
            };
            draw(window, bounds, image_bounds, radius, &base);
        },
    )
    .absolute()
    .size_full();

    let foreground = canvas(
        |_, _, _| (),
        move |bounds, _, window, _| match effect {
            Effect::Fade => draw(window, bounds, bounds, radius, &from),
            Effect::Zoom => {
                let factor = 1.0 + 0.35 * progress;
                draw(
                    window,
                    bounds,
                    scaled(bounds, factor, factor),
                    radius,
                    &from,
                );
            }
            Effect::Push => {
                let shift = bounds.size.width * progress;
                let old = Bounds::new(bounds.origin - point(shift, px(0.0)), bounds.size);
                let new = Bounds::new(old.origin + point(bounds.size.width, px(0.0)), bounds.size);
                draw(window, bounds, old, radius, &from);
                draw(window, bounds, new, radius, &to);
            }
            Effect::Crt => {
                let smooth = |t: f32| {
                    let t = t.clamp(0.0, 1.0);
                    t * t * (3.0 - 2.0 * t)
                };
                let height = 1.0 - 0.992 * smooth(progress / 0.55);
                let width = 1.0 - 0.992 * smooth((progress - 0.5) / 0.35);
                let box_bounds = scaled(bounds, width, height);
                draw(
                    window,
                    box_bounds,
                    box_bounds,
                    radius.min(box_bounds.size.height / 2.0),
                    &from,
                );
                let glow = smooth((progress - 0.2) / 0.35);
                if glow > 0.0 {
                    window.paint_quad(fill(box_bounds, white().opacity(glow * 0.85)));
                }
            }
            Effect::Wipe => {
                let clip = Bounds::new(
                    bounds.origin + point(bounds.size.width * progress, px(0.0)),
                    size(bounds.size.width * (1.0 - progress), bounds.size.height),
                );
                window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
                    draw(window, bounds, bounds, radius, &from);
                });
            }
            _ => draw_mask(window, bounds, radius, &from, effect, progress),
        },
    )
    .absolute()
    .size_full();
    let opacity = match effect {
        Effect::Fade | Effect::Zoom => 1.0 - progress,
        Effect::Crt => 1.0 - ((progress - 0.85) / 0.15).clamp(0.0, 1.0),
        _ => 1.0,
    };
    div()
        .absolute()
        .size_full()
        .child(background)
        .child(
            div()
                .absolute()
                .size_full()
                .opacity(opacity)
                .child(foreground),
        )
        .into_any_element()
}

fn draw_mask(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    radius: Pixels,
    old: &Arc<RenderImage>,
    effect: Effect,
    progress: f32,
) {
    let aspect = f32::from(bounds.size.width) / f32::from(bounds.size.height).max(1.0);
    // Sample only the mask. Each run still draws the original texture at its full resolution.
    let columns = 128;
    let rows = (columns as f32 / aspect.max(0.5))
        .round()
        .clamp(32.0, 192.0) as usize;
    let dx = bounds.size.width / columns as f32;
    let dy = bounds.size.height / rows as f32;
    let mut active: Vec<(usize, usize, usize)> = Vec::new();
    let mut next = Vec::new();
    let draw_run = |window: &mut Window, (left, right, top), bottom| {
        let clip = Bounds::new(
            bounds.origin + point(dx * left as f32, dy * top as f32),
            size(dx * (right - left) as f32, dy * (bottom - top) as f32),
        );
        window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
            draw(window, bounds, bounds, radius, old);
        });
    };
    for y in 0..rows {
        let v = (y as f32 + 0.5) / rows as f32;
        let mut previous = active.drain(..).peekable();
        let mut start = None;
        for x in 0..=columns {
            let u = (x as f32 + 0.5) / columns as f32;
            if x < columns && coverage(effect, u, v, aspect, progress) < 0.5 {
                start.get_or_insert(x);
            } else if let Some(left) = start.take() {
                // Adjacent rows with identical runs can share one GPU draw.
                while previous.peek().is_some_and(|&(a, b, _)| (a, b) < (left, x)) {
                    if let Some(run) = previous.next() {
                        draw_run(window, run, y);
                    }
                }
                let top = if previous
                    .peek()
                    .is_some_and(|&(a, b, _)| (a, b) == (left, x))
                {
                    previous.next().map_or(y, |(_, _, top)| top)
                } else {
                    y
                };
                next.push((left, x, top));
            }
        }
        for run in previous {
            draw_run(window, run, y);
        }
        std::mem::swap(&mut active, &mut next);
    }
    for run in active {
        draw_run(window, run, rows);
    }
}
