//! One window with some text, for measuring how soon the first frame arrives
//! (`GPUI_TRACE_START=1`, see `crates/gpui_renderer_d3d11/src/start_trace.rs`).
//! `GPUI_PROBE_X` and `GPUI_PROBE_Y` place the window, `GPUI_PROBE_W` and `GPUI_PROBE_H` size it (a
//! program's window is large, and what a frame costs on the CPU depends on its size).
//! `GPUI_PROBE_ROWS=<n>` adds that many rows of coloured cells with text, a file list's worth of
//! content, so that a frame has something to draw. `GPUI_PROBE_BUSY_MS=<ms>` keeps the window
//! drawing a changing colour for that long after the first frame, as a program does while its
//! content arrives.

use gpui::{
    App, Bounds, Context, Window, WindowBounds, WindowOptions, div, point, prelude::*, px, rgb,
    size,
};
use gpui_platform::application;

struct Probe {
    started: std::time::Instant,
    busy_ms: u128,
    frames: u32,
    rows: u32,
}

impl Render for Probe {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.started.elapsed().as_millis() < self.busy_ms;
        if busy {
            window.request_animation_frame();
            self.frames += 1;
        }
        let rows = self.rows;
        div()
            .flex()
            .flex_col()
            .size_full()
            .justify_center()
            .items_center()
            // (the colour of the still window is 0x1e6f50)
            .bg(rgb(if busy {
                0x1e6f50 + (self.frames % 8)
            } else {
                0x1e6f50
            }))
            .text_xl()
            .text_color(rgb(0xffffff))
            .child("start probe: first frame")
            .children((0..rows).map(|row| {
                div()
                    .flex()
                    .gap_2()
                    .p_1()
                    .border_b_1()
                    .border_color(rgb(0x2f8f70))
                    .children((0..6).map(move |cell| {
                        div()
                            .w(px(150.0))
                            .px_2()
                            .rounded_md()
                            .bg(rgb(0x1e6f50 + ((row + cell) % 5) * 0x080808))
                            .text_sm()
                            .child(format!(
                                "name {row}.{cell} 2026-12-16 {} KB",
                                row * 7 + cell
                            ))
                    }))
            }))
    }
}

fn number(name: &str, default: f32) -> f32 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

fn main() {
    // (the renderer's policy, for measuring what it costs the start: `GPUI_PROBE_POLICY=1` asks
    // for the automatic one, `GPUI_PROBE_MODE=gpu` fixes the mode to the card)
    #[cfg(target_os = "windows")]
    {
        use gpui_platform_windows::hybrid;
        if std::env::var("GPUI_PROBE_POLICY").is_ok_and(|v| v == "1") {
            hybrid::set_auto_policy(true);
        }
        if std::env::var("GPUI_PROBE_MODE").is_ok_and(|v| v == "gpu") {
            hybrid::set_mode(hybrid::RendererMode::Gpu);
        }
    }
    application().run(|cx: &mut App| {
        let bounds = Bounds::new(
            point(
                px(number("GPUI_PROBE_X", 2700.0)),
                px(number("GPUI_PROBE_Y", 100.0)),
            ),
            size(
                px(number("GPUI_PROBE_W", 500.0)),
                px(number("GPUI_PROBE_H", 300.0)),
            ),
        );
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |_, cx| {
                cx.new(|_| Probe {
                    started: std::time::Instant::now(),
                    busy_ms: number("GPUI_PROBE_BUSY_MS", 0.0) as u128,
                    frames: 0,
                    rows: number("GPUI_PROBE_ROWS", 0.0) as u32,
                })
            },
        )
        .detach_and_log_err(cx);
    });
}
