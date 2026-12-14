//! Settings -> Dock: radically simplified, progressive-disclosure card for customizing the right island's clock and live system
//! performance meters (CPU, RAM, Disk, GPU, Network).
//!
//! Main view shows only the 5 high-frequency controls (quick presets, clickable/draggable meter chips, 1-click placement, 1-click
//! style, and clock layout). Fine-tuning lives inside 3 calm collapsed drawers with live current-value summaries, preserving 100%
//! of customization freedom with zero wall-of-settings clutter.

use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::assets::IconName as L;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::settings::{
    self, ClockAlign, ClockLayout, ClockWeight, CpuMetricMode, DateFormatPreset, DiskDisplayPref, DockClockSettings,
    ItemSeparator, MeterKindPref, MeterLabelsPref, MeterStylePref, MetersPlacement, MetersRowsPref, MetersSeparator,
    NetUnitPref, Settings, TimeFormatPreset,
};
use crate::settings_view::{button, dropdown, expander, sub, switch};
use crate::t;
use crate::theme::Palette;

/// Collapse state of the 3 secondary drawers inside the clock card (all collapsed by default so the primary view stays uncluttered).
static DRAWER_SIZE: AtomicBool = AtomicBool::new(false);
static DRAWER_METERS: AtomicBool = AtomicBool::new(false);
static DRAWER_FORMAT: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockPreset {
    /// Default compact-readable layout: `10 Dec | 3:20 PM` over crisp icon chips (`115%`, Medium).
    CompactIcons,
    /// Full-text `Date | Time` over `CPU:27% | RAM:70% | GPU:13%` (System locale date, `130%`, Medium).
    FullText,
    /// Single horizontal row of full-text meters to the left of the classic 2-line clock with a crisp divider.
    LeftOneRow,
    /// Two compact icon rows of meters to the left of the classic 2-line clock.
    LeftTwoRows,
    /// Restores the default layout while keeping customization enabled.
    Reset,
}

/// Pure preset builder so quick layouts stay consistent and unit-testable.
pub fn preset_settings(preset: ClockPreset) -> DockClockSettings {
    match preset {
        ClockPreset::CompactIcons | ClockPreset::Reset => DockClockSettings {
            enabled: true,
            ..Default::default()
        },
        ClockPreset::FullText => DockClockSettings {
            enabled: true,
            layout: ClockLayout::DateTimeOverMeters,
            date_preset: DateFormatPreset::System,
            align: ClockAlign::Center,
            font_scale: 130,
            meters_scale: 130,
            font_weight: ClockWeight::Medium,
            item_separator: ItemSeparator::Pipe,
            meters_placement: MetersPlacement::BelowClock,
            meter_style: MeterStylePref::Text,
            divider_spacing: 6,
            show_cpu: true,
            show_ram: true,
            show_disk: false,
            show_gpu: true,
            show_net: false,
            pad_percent: false,
            ..Default::default()
        },
        ClockPreset::LeftOneRow => DockClockSettings {
            enabled: true,
            layout: ClockLayout::TimeAboveDate,
            date_preset: DateFormatPreset::System,
            align: ClockAlign::Center,
            font_scale: 120,
            meters_scale: 120,
            font_weight: ClockWeight::Semibold,
            item_separator: ItemSeparator::Pipe,
            meters_placement: MetersPlacement::LeftOfClock,
            meter_style: MeterStylePref::Text,
            meters_separator: MetersSeparator::Divider,
            divider_spacing: 6,
            meters_rows: MetersRowsPref::OneRow,
            show_cpu: true,
            show_ram: true,
            show_disk: true,
            show_gpu: true,
            show_net: false,
            pad_percent: false,
            ..Default::default()
        },
        ClockPreset::LeftTwoRows => DockClockSettings {
            enabled: true,
            layout: ClockLayout::TimeAboveDate,
            date_preset: DateFormatPreset::DayMonthOnly,
            align: ClockAlign::Center,
            font_scale: 110,
            meters_scale: 110,
            font_weight: ClockWeight::Medium,
            item_separator: ItemSeparator::Pipe,
            meters_placement: MetersPlacement::LeftOfClock,
            meter_style: MeterStylePref::Icons,
            meters_separator: MetersSeparator::Divider,
            divider_spacing: 6,
            meters_rows: MetersRowsPref::TwoRows,
            show_cpu: true,
            show_ram: true,
            show_disk: true,
            show_gpu: true,
            show_net: false,
            pad_percent: false,
            ..Default::default()
        },
    }
}

fn normalized_order(order: &[MeterKindPref]) -> Vec<MeterKindPref> {
    let mut norm = Vec::with_capacity(5);
    for &k in order {
        if !norm.contains(&k) {
            norm.push(k);
        }
    }
    for k in MeterKindPref::DEFAULT_ORDER {
        if !norm.contains(&k) {
            norm.push(k);
        }
    }
    norm
}

/// Moves `kind` one slot left (`delta = -1`) or right (`delta = 1`) in `order`, normalizing to all 5 sensors first.
pub fn move_meter(order: &[MeterKindPref], kind: MeterKindPref, delta: isize) -> Vec<MeterKindPref> {
    let mut norm = normalized_order(order);
    if let Some(ix) = norm.iter().position(|&k| k == kind) {
        let target = (ix as isize + delta).clamp(0, (norm.len() - 1) as isize) as usize;
        if target != ix {
            norm.swap(ix, target);
        }
    }
    norm
}

/// Places `kind` at slot `to_idx` (used by drag-and-drop on the top-level sensor chips).
pub fn place_meter(order: &[MeterKindPref], kind: MeterKindPref, to_idx: usize) -> Vec<MeterKindPref> {
    let mut norm = normalized_order(order);
    if let Some(from) = norm.iter().position(|&k| k == kind) {
        let item = norm.remove(from);
        let at = to_idx.min(norm.len());
        norm.insert(at, item);
    }
    norm
}

fn meter_icon(kind: MeterKindPref) -> L {
    match kind {
        MeterKindPref::Cpu => L::Cpu,
        MeterKindPref::Ram => L::MemoryStick,
        MeterKindPref::Disk => L::HardDrive,
        MeterKindPref::Gpu => L::Gpu,
        MeterKindPref::Net => L::ArrowUpDown,
    }
}

fn meter_short_name(kind: MeterKindPref) -> &'static str {
    match kind {
        MeterKindPref::Cpu => "CPU",
        MeterKindPref::Ram => "RAM",
        MeterKindPref::Disk => t!("Disk"),
        MeterKindPref::Gpu => "GPU",
        MeterKindPref::Net => t!("Ağ"),
    }
}

fn meter_enabled(c: &DockClockSettings, kind: MeterKindPref) -> bool {
    match kind {
        MeterKindPref::Cpu => c.show_cpu,
        MeterKindPref::Ram => c.show_ram,
        MeterKindPref::Disk => c.show_disk,
        MeterKindPref::Gpu => c.show_gpu,
        MeterKindPref::Net => c.show_net,
    }
}

fn toggle_meter(dc: &mut DockClockSettings, kind: MeterKindPref) {
    match kind {
        MeterKindPref::Cpu => dc.show_cpu = !dc.show_cpu,
        MeterKindPref::Ram => dc.show_ram = !dc.show_ram,
        MeterKindPref::Disk => dc.show_disk = !dc.show_disk,
        MeterKindPref::Gpu => dc.show_gpu = !dc.show_gpu,
        MeterKindPref::Net => dc.show_net = !dc.show_net,
    }
}

/// Floating pill shown while dragging a sensor chip to reorder meters left/right.
#[derive(Clone)]
struct ChipDrag {
    kind: MeterKindPref,
    ix: usize,
    label: SharedString,
}

impl Render for ChipDrag {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window);
        h_flex()
            .px_2p5()
            .py_1()
            .gap_1p5()
            .items_center()
            .rounded(crate::theme::RADIUS_SM)
            .bg(p.card_bg)
            .border_1()
            .border_color(p.accent)
            .text_xs()
            .text_color(p.text)
            .shadow_md()
            .child(Icon::new(meter_icon(self.kind)).size(px(13.)).text_color(p.accent))
            .child(self.label.clone())
    }
}

fn inert_pill(p: &Palette, text: impl Into<SharedString>) -> AnyElement {
    div()
        .h(px(30.))
        .px_3()
        .flex()
        .items_center()
        .rounded(crate::theme::RADIUS_SM)
        .border_1()
        .border_color(p.border)
        .text_sm()
        .text_color(p.text_secondary)
        .opacity(0.45)
        .child(text.into())
        .into_any_element()
}

/// Compact 1-click segmented selector (replaces verbose multi-click dropdowns for 2–5 short choices).
fn segmented<T: Copy + PartialEq + 'static>(
    p: &Palette,
    current: T,
    items: &[(&'static str, T, &'static str)],
    live: bool,
    set: fn(&mut DockClockSettings, T),
) -> AnyElement {
    let mut bar = h_flex()
        .p(px(2.))
        .gap(px(2.))
        .flex_wrap()
        .rounded(crate::theme::RADIUS_SM)
        .bg(p.hover)
        .border_1()
        .border_color(p.border);

    for &(id, val, label) in items {
        let active = current == val;
        let pressed = p.pressed;
        let text_hi = p.text;
        let pill = div()
            .id(id)
            .h(px(26.))
            .px_2p5()
            .flex()
            .items_center()
            .justify_center()
            .rounded(crate::theme::RADIUS_SM)
            .border_1()
            .text_xs()
            .when(active, |d| {
                d.bg(p.accent.opacity(0.20))
                    .border_color(p.accent)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.text)
            })
            .when(!active, |d| {
                d.border_color(hsla(0., 0., 0., 0.))
                    .text_color(p.text_secondary)
                    .when(live, move |d| d.hover(move |s| s.bg(pressed).text_color(text_hi)))
            })
            .when(live, |d| {
                d.cursor_pointer().on_click(move |_, _, cx| {
                    settings::update(cx, move |s| set(&mut s.dock_clock, val));
                })
            })
            .child(label);
        bar = bar.child(pill);
    }

    if live {
        bar.into_any_element()
    } else {
        bar.opacity(0.45).into_any_element()
    }
}

/// Clickable + draggable sensor toggle chip for the top-level `System meters` row.
fn meter_chip(p: &Palette, kind: MeterKindPref, idx: usize, on: bool, live: bool) -> AnyElement {
    let id = match kind {
        MeterKindPref::Cpu => "dock-chip-cpu",
        MeterKindPref::Ram => "dock-chip-ram",
        MeterKindPref::Disk => "dock-chip-disk",
        MeterKindPref::Gpu => "dock-chip-gpu",
        MeterKindPref::Net => "dock-chip-net",
    };
    let label = meter_short_name(kind);
    let accent = p.accent;
    let pressed = p.pressed;
    let text_hi = p.text;

    h_flex()
        .id(id)
        .h(px(30.))
        .px_2p5()
        .gap_1p5()
        .items_center()
        .rounded(crate::theme::RADIUS_SM)
        .border_1()
        .text_xs()
        .when(on, |d| {
            d.bg(p.accent.opacity(0.18))
                .border_color(p.accent)
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.text)
        })
        .when(!on, |d| {
            d.bg(p.hover)
                .border_color(p.border)
                .text_color(p.text_secondary)
                .when(live, move |d| d.hover(move |s| s.bg(pressed).text_color(text_hi)))
        })
        .when(live, |d| {
            d.cursor_pointer()
                .on_click(move |_, _, cx| {
                    settings::update(cx, move |s| toggle_meter(&mut s.dock_clock, kind));
                })
                .on_drag(ChipDrag { kind, ix: idx, label: label.into() }, |d: &ChipDrag, _, _, cx| cx.new(|_| d.clone()))
                .drag_over::<ChipDrag>(move |s, d: &ChipDrag, _, _| {
                    if d.ix < idx {
                        s.border_r_2().border_color(accent)
                    } else if d.ix > idx {
                        s.border_l_2().border_color(accent)
                    } else {
                        s
                    }
                })
                .on_drop(move |d: &ChipDrag, _, cx| {
                    let dragged = d.kind;
                    settings::update(cx, move |s| s.dock_clock.meter_order = place_meter(&s.dock_clock.meter_order, dragged, idx));
                })
        })
        .when(!live, |d| d.opacity(0.45))
        .child(Icon::new(meter_icon(kind)).size(px(13.)).text_color(if on { p.accent } else { p.text_secondary }))
        .child(label)
        .into_any_element()
}

/// Calm collapsible drawer header with icon, title, and live summary of current values.
fn drawer_row(
    id: &'static str,
    icon: L,
    title: &'static str,
    summary: String,
    p: &Palette,
    open: bool,
    flag: &'static AtomicBool,
) -> AnyElement {
    let pressed = p.pressed;
    v_flex()
        .pt_1()
        .child(div().h(px(1.)).mx(px(16.)).bg(p.divider))
        .child(
            h_flex()
                .id(id)
                .min_h(px(44.))
                .pl(px(56.))
                .pr_4()
                .py_2()
                .gap_3()
                .items_center()
                .justify_between()
                .rounded(crate::theme::RADIUS_SM)
                .cursor_pointer()
                .hover(move |s| s.bg(pressed))
                .on_click(move |_, window, _| {
                    flag.fetch_xor(true, Ordering::Relaxed);
                    window.refresh();
                })
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_2p5()
                        .items_center()
                        .child(Icon::new(icon).size(px(15.)).flex_shrink_0().text_color(p.text_secondary))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap_0p5()
                                .child(div().text_sm().font_weight(FontWeight::MEDIUM).text_color(p.text).child(title))
                                .child(div().text_xs().text_color(p.text_secondary).child(summary)),
                        ),
                )
                .child(Icon::new(if open { L::ChevronUp } else { L::ChevronDown }).size(px(14.)).text_color(p.text_secondary)),
        )
        .into_any_element()
}

fn text_row_control(
    id: &'static str,
    clear_id: &'static str,
    p: &Palette,
    current: &str,
    live: bool,
    title: &'static str,
    message: Option<String>,
    hint: &'static str,
    set: fn(&mut DockClockSettings, String),
) -> AnyElement {
    let cur = current.to_string();
    if !live {
        return inert_pill(p, t!("Değiştir…"));
    }
    h_flex()
        .gap_2()
        .child(button(id, p, t!("Değiştir…"), {
            let cur = cur.clone();
            move |window, cx| {
                let ok = crate::prompt::Button::new(t!("Kaydet"), crate::prompt::Kind::Primary, move |text, _, cx| {
                    let val = text.unwrap_or_default().trim().to_string();
                    settings::update(cx, move |s| set(&mut s.dock_clock, val));
                    Ok(())
                });
                crate::prompt::show(title, message.clone(), Some((cur.clone(), hint.to_string())), vec![ok, crate::prompt::Button::cancel()], window, cx);
            }
        }))
        .children((!cur.is_empty()).then(|| {
            button(clear_id, p, t!("Temizle"), move |_, cx| {
                settings::update(cx, move |s| set(&mut s.dock_clock, String::new()));
            })
        }))
        .into_any_element()
}

fn label_button(
    id: &'static str,
    btn_text: &'static str,
    p: &Palette,
    current: String,
    live: bool,
    title: &'static str,
    hint: &'static str,
    set: fn(&mut MeterLabelsPref, String),
) -> AnyElement {
    if !live {
        return inert_pill(p, btn_text);
    }
    let msg = Some(t!("Ön eki dilediğiniz gibi yazın (ör. DISK:, :DISK, DSK 💽); boş bırakırsanız yalnızca değer gösterilir.").to_string());
    button(id, p, btn_text, move |window, cx| {
        let ok = crate::prompt::Button::new(t!("Kaydet"), crate::prompt::Kind::Primary, move |text, _, cx| {
            let val = text.unwrap_or_default().replace(['\r', '\n'], "");
            settings::update(cx, move |s| set(&mut s.dock_clock.labels, val));
            Ok(())
        });
        crate::prompt::show(title, msg.clone(), Some((current.clone(), hint.to_string())), vec![ok, crate::prompt::Button::cancel()], window, cx);
    })
}

fn small_move_btn(id: &'static str, icon: L, tip: &'static str, p: &Palette, enabled: bool, kind: MeterKindPref, delta: isize) -> AnyElement {
    if !enabled {
        return div()
            .h(px(30.))
            .w(px(28.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(crate::theme::RADIUS_SM)
            .border_1()
            .border_color(p.border)
            .opacity(0.32)
            .child(Icon::new(icon).size(px(13.)).text_color(p.text_secondary))
            .into_any_element();
    }
    let pressed = p.pressed;
    div()
        .id(id)
        .h(px(30.))
        .w(px(28.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(crate::theme::RADIUS_SM)
        .border_1()
        .border_color(p.border)
        .bg(p.hover)
        .hover(move |s| s.bg(pressed))
        .active(|s| s.opacity(0.8))
        .cursor_pointer()
        .tooltip(move |w, cx| gpui_kit::component::tooltip::Tooltip::new(tip).build(w, cx))
        .child(Icon::new(icon).size(px(13.)).text_color(p.text))
        .on_click(move |_, _, cx| {
            settings::update(cx, move |s| {
                s.dock_clock.meter_order = move_meter(&s.dock_clock.meter_order, kind, delta);
            });
        })
        .into_any_element()
}

fn opt_switch(id: &'static str, p: &Palette, on: bool, live: bool, set: fn(&mut DockClockSettings, bool)) -> AnyElement {
    if live {
        switch(id, p, on, move |_, cx| settings::update(cx, move |s| set(&mut s.dock_clock, !on)))
    } else {
        div().opacity(0.45).child(switch(id, p, on, |_, _| {})).into_any_element()
    }
}

fn opt_dropdown<T: Copy + PartialEq + 'static>(
    id: &'static str,
    p: &Palette,
    current: T,
    options: Vec<(T, String)>,
    live: bool,
    set: fn(&mut Settings, T),
) -> AnyElement {
    if live {
        dropdown(id, p, current, options, set)
    } else {
        let label = options.iter().find(|(v, _)| *v == current).map(|(_, l)| l.clone()).unwrap_or_default();
        inert_pill(p, label)
    }
}

fn meter_order_row(
    p: &Palette,
    c: &DockClockSettings,
    kind: MeterKindPref,
    idx: usize,
    total: usize,
    live: bool,
) -> AnyElement {
    let left_id = match kind {
        MeterKindPref::Cpu => "dock-meter-left-cpu",
        MeterKindPref::Ram => "dock-meter-left-ram",
        MeterKindPref::Disk => "dock-meter-left-disk",
        MeterKindPref::Gpu => "dock-meter-left-gpu",
        MeterKindPref::Net => "dock-meter-left-net",
    };
    let right_id = match kind {
        MeterKindPref::Cpu => "dock-meter-right-cpu",
        MeterKindPref::Ram => "dock-meter-right-ram",
        MeterKindPref::Disk => "dock-meter-right-disk",
        MeterKindPref::Gpu => "dock-meter-right-gpu",
        MeterKindPref::Net => "dock-meter-right-net",
    };
    let on = meter_enabled(c, kind);
    let def = MeterLabelsPref::default();
    let show_lbl = |val: &str, def_val: &str, short_val: &str| -> String {
        let base = if val.is_empty() {
            t!("Etiket yok").to_string()
        } else if val == def_val {
            match c.meter_style {
                MeterStylePref::Icons => t!("Simge").to_string(),
                MeterStylePref::Short => short_val.to_string(),
                MeterStylePref::Text => val.to_string(),
            }
        } else {
            val.to_string()
        };
        if on { base } else { format!("{base} · {}", t!("Kapalı")) }
    };

    let (title, desc, label_controls): (&'static str, String, Vec<AnyElement>) = match kind {
        MeterKindPref::Cpu => (
            t!("İşlemci (CPU)"),
            show_lbl(&c.labels.cpu, &def.cpu, "C:"),
            vec![label_button("dock-clock-lbl-cpu", t!("Etiket…"), p, c.labels.cpu.clone(), live, t!("CPU etiketi"), "CPU:", |l, v| l.cpu = v)],
        ),
        MeterKindPref::Ram => (
            t!("Bellek (RAM)"),
            show_lbl(&c.labels.ram, &def.ram, "R:"),
            vec![label_button("dock-clock-lbl-ram", t!("Etiket…"), p, c.labels.ram.clone(), live, t!("RAM etiketi"), "RAM:", |l, v| l.ram = v)],
        ),
        MeterKindPref::Disk => (
            t!("Disk etkinliği"),
            show_lbl(&c.labels.disk, &def.disk, "D:"),
            vec![label_button("dock-clock-lbl-disk", t!("Etiket…"), p, c.labels.disk.clone(), live, t!("Disk etiketi"), "DSK 💽", |l, v| l.disk = v)],
        ),
        MeterKindPref::Gpu => (
            t!("Grafik işlemci (GPU)"),
            show_lbl(&c.labels.gpu, &def.gpu, "G:"),
            vec![label_button("dock-clock-lbl-gpu", t!("Etiket…"), p, c.labels.gpu.clone(), live, t!("GPU etiketi"), "GPU:", |l, v| l.gpu = v)],
        ),
        MeterKindPref::Net => (
            t!("Ağ hızı (İndirme / Yükleme)"),
            {
                let base = if c.meter_style == MeterStylePref::Icons && c.labels.net_down == def.net_down && c.labels.net_up == def.net_up {
                    t!("Simge").to_string()
                } else {
                    let dn = if c.labels.net_down.is_empty() { t!("Etiket yok").to_string() } else { c.labels.net_down.clone() };
                    let up = if c.labels.net_up.is_empty() { t!("Etiket yok").to_string() } else { c.labels.net_up.clone() };
                    format!("{dn} / {up}")
                };
                if on { base } else { format!("{base} · {}", t!("Kapalı")) }
            },
            vec![
                label_button("dock-clock-lbl-net-dn", t!("İndirme…"), p, c.labels.net_down.clone(), live, t!("İndirme etiketi"), "↓", |l, v| l.net_down = v),
                label_button("dock-clock-lbl-net-up", t!("Yükleme…"), p, c.labels.net_up.clone(), live, t!("Yükleme etiketi"), "↑", |l, v| l.net_up = v),
            ],
        ),
    };

    let mut right = h_flex()
        .gap_2()
        .items_center()
        .child(small_move_btn(left_id, L::ArrowLeft, t!("Sola taşı"), p, live && idx > 0, kind, -1))
        .child(small_move_btn(right_id, L::ArrowRight, t!("Sağa taşı"), p, live && idx + 1 < total, kind, 1));
    for el in label_controls {
        right = right.child(el);
    }
    sub(p, title, Some(&desc), right.into_any_element())
}

fn size_drawer_summary(c: &DockClockSettings, meters_on: bool) -> String {
    if meters_on {
        format!("{} {}% · {} {}% · {} {} px", t!("Saat"), c.font_scale, t!("Sayaçlar"), c.meters_scale, t!("Ayırıcı"), c.divider_spacing)
    } else {
        format!("{} {}% · {} {} px", t!("Saat"), c.font_scale, t!("Ayırıcı"), c.divider_spacing)
    }
}

fn meters_drawer_summary(c: &DockClockSettings) -> String {
    let eff = c.effective_needs();
    let active: Vec<&str> = c
        .normalized_meter_order()
        .into_iter()
        .filter(|&k| {
            let eff_on = match k {
                MeterKindPref::Cpu => eff.cpu,
                MeterKindPref::Ram => eff.ram,
                MeterKindPref::Disk => eff.disk,
                MeterKindPref::Gpu => eff.gpu,
                MeterKindPref::Net => eff.net,
            };
            (c.meters_placement != MetersPlacement::Off && meter_enabled(c, k)) || eff_on
        })
        .map(meter_short_name)
        .collect();
    if active.is_empty() {
        t!("Kapalı").to_string()
    } else {
        format!("{} · {}s", active.join(" · "), c.clamped_refresh_secs())
    }
}

fn format_drawer_summary(c: &DockClockSettings) -> String {
    let date_lbl = match c.date_preset {
        DateFormatPreset::System => t!("Windows yerel biçimi"),
        DateFormatPreset::DayMonthOnly => "30 Sep",
        DateFormatPreset::DayMonthShortNum => "30/09",
        DateFormatPreset::MonthDayShort => "09/30",
        DateFormatPreset::DayMonthShort => "Wed, 30 Sep",
        DateFormatPreset::DayMonthLong => "Wednesday, 30 Sep",
        DateFormatPreset::Iso => "ISO",
        DateFormatPreset::DayMonthYear => "30/09/2026",
        DateFormatPreset::MonthDayYear => "09/30/2026",
        DateFormatPreset::Custom => t!("Özel biçim…"),
    };
    let align_lbl = match c.align {
        ClockAlign::Left => t!("Sola"),
        ClockAlign::Center => t!("Ortala"),
        ClockAlign::Right => t!("Sağa"),
    };
    format!("{date_lbl} · {align_lbl}")
}

/// Renders the expandable "Clock customization & system meters" card on the Dock settings page.
pub(crate) fn card(p: &Palette, s: &Settings, cx: &mut App) -> AnyElement {
    // Built right before `dock_page::page` runs; tag every setting inside this card under `Sub::DockRight` so Settings Search navigates here.
    crate::settings_view::note_as(crate::settings_nav::Sub::DockRight);
    let dock_live = s.dock_enabled;
    let enabled = s.dock_clock.enabled;
    let opt_live = dock_live && enabled;
    let beside = matches!(s.dock_clock.meters_placement, MetersPlacement::LeftOfClock | MetersPlacement::RightOfClock);
    let meters_on = s.dock_clock.meters_placement != MetersPlacement::Off;
    let eff = s.dock_clock.effective_needs();
    let custom_uses_metrics = s.dock_clock.layout == ClockLayout::Custom && eff.any();
    let meters_live = opt_live && meters_on;
    let units_live = opt_live && (meters_on || custom_uses_metrics);

    let master_switch: AnyElement = if dock_live {
        switch("dock-clock-enabled", p, enabled, move |_, cx| {
            settings::update(cx, move |s| s.dock_clock.enabled = !enabled);
        })
    } else {
        div().opacity(0.45).child(switch("dock-clock-enabled", p, enabled, |_, _| {})).into_any_element()
    };

    let c = s.dock_clock.clone();
    let pp = *p;
    let el = expander(
        "dock-clock-custom",
        p,
        L::Clock,
        t!("Saat özelleştirme ve sistem sayaçları"),
        Some(t!("Saat düzeni ve canlı sistem sayaçlarını (CPU, RAM, Disk, GPU, Ağ) özelleştirin.")),
        Some(master_switch),
        move || {
            let indexing = crate::settings_view::collecting();
            // ---- 1. Quick presets (5 concise buttons; active preset subtly highlighted; Reset stays inert while feature is off)
            let preset_btn = |id: &'static str, label: &'static str, preset: ClockPreset| -> AnyElement {
                if !dock_live || (preset == ClockPreset::Reset && !opt_live) {
                    return inert_pill(&pp, label);
                }
                let is_active = preset != ClockPreset::Reset && c.enabled && c == preset_settings(preset);
                let pressed = pp.pressed;
                div()
                    .id(id)
                    .h(px(30.))
                    .px_3()
                    .flex()
                    .items_center()
                    .rounded(crate::theme::RADIUS_SM)
                    .border_1()
                    .text_xs()
                    .cursor_pointer()
                    .when(is_active, |d| {
                        d.bg(pp.accent.opacity(0.16))
                            .border_color(pp.accent)
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(pp.text)
                    })
                    .when(!is_active, |d| {
                        d.bg(pp.hover)
                            .border_color(pp.border)
                            .text_color(pp.text)
                            .hover(move |s| s.bg(pressed))
                    })
                    .active(|s| s.opacity(0.8))
                    .child(label)
                    .on_click(move |_, _, cx| {
                        let next = preset_settings(preset);
                        settings::update(cx, move |s| s.dock_clock = next);
                    })
                    .into_any_element()
            };
            let presets_bar = h_flex()
                .flex_wrap()
                .gap_2()
                .child(preset_btn("dock-clock-preset-compact", t!("Kompakt simgeler"), ClockPreset::CompactIcons))
                .child(preset_btn("dock-clock-preset-text", t!("Tam metin"), ClockPreset::FullText))
                .child(preset_btn("dock-clock-preset-left1", t!("Solda (tek satır)"), ClockPreset::LeftOneRow))
                .child(preset_btn("dock-clock-preset-left2", t!("Solda (2 satır)"), ClockPreset::LeftTwoRows))
                .child(preset_btn("dock-clock-preset-reset", t!("Sıfırla"), ClockPreset::Reset))
                .into_any_element();

            // ---- 2. Clickable + draggable system meter chips (1 clean row instead of 5!)
            let order = c.normalized_meter_order();
            let mut chips = h_flex().flex_wrap().gap_1p5();
            for (idx, &kind) in order.iter().enumerate() {
                chips = chips.child(meter_chip(&pp, kind, idx, meter_enabled(&c, kind), meters_live));
            }

            // ---- 3. 1-click segmented placement & meter style
            let placement_seg = segmented(
                &pp,
                c.meters_placement,
                &[
                    ("dock-place-below", MetersPlacement::BelowClock, t!("Altında")),
                    ("dock-place-left", MetersPlacement::LeftOfClock, t!("Solda")),
                    ("dock-place-right", MetersPlacement::RightOfClock, t!("Sağda")),
                    ("dock-place-off", MetersPlacement::Off, t!("Kapalı")),
                ],
                opt_live,
                |dc, v| dc.meters_placement = v,
            );

            let style_seg = segmented(
                &pp,
                c.meter_style,
                &[
                    ("dock-style-icons", MeterStylePref::Icons, t!("Simgeler")),
                    ("dock-style-short", MeterStylePref::Short, t!("Kısa")),
                    ("dock-style-text", MeterStylePref::Text, t!("Metin")),
                ],
                meters_live,
                |dc, v| dc.meter_style = v,
            );

            // ---- 4. Clock layout (strictly clock-only wording — zero conflict with Placement)
            let layout_opts = vec![
                (ClockLayout::DateTimeOverMeters, t!("Tarih | Saat (tek satır)").to_string()),
                (ClockLayout::TimeDateOverMeters, t!("Saat | Tarih (tek satır)").to_string()),
                (ClockLayout::TimeAboveDate, t!("Saat üstte, tarih altta (klasik)").to_string()),
                (ClockLayout::DateAboveTime, t!("Tarih üstte, saat altta").to_string()),
                (ClockLayout::TimeOnly, t!("Yalnızca saat").to_string()),
                (ClockLayout::Custom, t!("Özel şablon").to_string()),
            ];

            let mut rows = vec![
                sub(&pp, t!("Hazır şablonlar"), None, presets_bar),
                sub(&pp, t!("Sistem sayaçları"), Some(t!("Tıklayarak açıp kapatın; sürükleyerek sıralayın.")), chips.into_any_element()),
                sub(&pp, t!("Yerleşim"), None, placement_seg),
            ];

            if beside || indexing {
                let rows_seg = segmented(
                    &pp,
                    c.meters_rows,
                    &[
                        ("dock-rows-auto", MetersRowsPref::Auto, t!("Otomatik")),
                        ("dock-rows-one", MetersRowsPref::OneRow, t!("1 satır")),
                        ("dock-rows-two", MetersRowsPref::TwoRows, t!("2 satır")),
                    ],
                    meters_live,
                    |dc, v| dc.meters_rows = v,
                );
                rows.push(sub(&pp, t!("Satır sayısı"), None, rows_seg));
            }

            if meters_on || indexing {
                rows.push(sub(&pp, t!("Sayaç stili"), None, style_seg));
            }

            rows.push(sub(
                &pp,
                t!("Saat düzeni"),
                None,
                opt_dropdown("dock-clock-layout", &pp, c.layout, layout_opts, opt_live, |s, v| s.dock_clock.layout = v),
            ));

            if c.layout == ClockLayout::Custom {
                let show_val = |v: &str| -> String {
                    if v.trim().is_empty() { t!("Boş bırakılırsa gizlenir.").to_string() } else { v.to_string() }
                };
                let tokens_help = Some(t!("Kullanılabilir yer tutucular: %time%, %date%, %weekday%, %weekday_short%, %month%, %month_short%, %week%, %cpu%, %ram%, %ram_used%, %disk%, %disk_read%, %disk_write%, %gpu%, %net_down%, %net_up%, %net%, %bat%").to_string());
                let top_d = show_val(&c.top_line);
                let bot_d = show_val(&c.bottom_line);
                let ext_d = show_val(&c.extra_line);
                rows.push(sub(&pp, t!("Üst satır"), Some(&top_d), text_row_control("dock-clock-top", "dock-clock-top-clear", &pp, &c.top_line, opt_live, t!("Üst satır"), tokens_help.clone(), "%date% | %time%", |dc, v| dc.top_line = v)));
                rows.push(sub(&pp, t!("Alt satır"), Some(&bot_d), text_row_control("dock-clock-bot", "dock-clock-bot-clear", &pp, &c.bottom_line, opt_live, t!("Alt satır"), tokens_help.clone(), "CPU:%cpu% | RAM:%ram%", |dc, v| dc.bottom_line = v)));
                rows.push(sub(&pp, t!("Üçüncü satır"), Some(&ext_d), text_row_control("dock-clock-ext", "dock-clock-ext-clear", &pp, &c.extra_line, opt_live, t!("Üçüncü satır"), tokens_help, "DISK:%disk% | GPU:%gpu%", |dc, v| dc.extra_line = v)));
            }

            // ---- Drawer 1: Size & spacing
            let size_titles = [t!("Saat boyutu"), t!("Sayaç boyutu"), t!("Ayırıcı boşluğu"), t!("Sayaç ve saat arası ayırıcı")];
            let size_open = DRAWER_SIZE.load(Ordering::Relaxed) || indexing || crate::settings_view::finding_any(&size_titles);
            rows.push(drawer_row("dock-clock-drawer-size", L::SlidersHorizontal, t!("Boyut ve boşluklar"), size_drawer_summary(&c, meters_on), &pp, size_open, &DRAWER_SIZE));
            if size_open {
                let clock_scale_opts = vec![
                    (75u8, "75%".to_string()),
                    (85, "85%".to_string()),
                    (90, "90%".to_string()),
                    (100, "100%".to_string()),
                    (110, "110%".to_string()),
                    (115, "115%".to_string()),
                    (120, "120%".to_string()),
                    (130, "130%".to_string()),
                    (140, "140%".to_string()),
                ];
                let meter_scale_opts = vec![
                    (75u8, "75%".to_string()),
                    (85, "85%".to_string()),
                    (90, "90%".to_string()),
                    (100, "100%".to_string()),
                    (110, "110%".to_string()),
                    (115, "115%".to_string()),
                    (120, "120%".to_string()),
                    (130, "130%".to_string()),
                ];
                let divider_gap_opts = vec![
                    (0u8, "0 px".to_string()),
                    (2, "2 px".to_string()),
                    (4, "4 px".to_string()),
                    (6, "6 px".to_string()),
                    (8, "8 px".to_string()),
                    (12, "12 px".to_string()),
                    (16, "16 px".to_string()),
                ];
                rows.push(sub(&pp, t!("Saat boyutu"), None, opt_dropdown("dock-clock-scale", &pp, c.font_scale, clock_scale_opts, opt_live, |s, v| s.dock_clock.font_scale = v)));
                if meters_on || indexing {
                    rows.push(sub(&pp, t!("Sayaç boyutu"), None, opt_dropdown("dock-clock-mscale", &pp, c.meters_scale, meter_scale_opts, meters_live, |s, v| s.dock_clock.meters_scale = v)));
                }
                rows.push(sub(&pp, t!("Ayırıcı boşluğu"), Some(t!("Saat, sayaçlar ve sistem simgeleri arasındaki dikey çizgilerin sağındaki ve solundaki boşluk.")), opt_dropdown("dock-clock-divgap", &pp, c.divider_spacing, divider_gap_opts, opt_live, |s, v| s.dock_clock.divider_spacing = v)));
                if beside || indexing {
                    let sep_seg = segmented(
                        &pp,
                        c.meters_separator,
                        &[
                            ("dock-msep-line", MetersSeparator::Divider, t!("Çizgi")),
                            ("dock-msep-space", MetersSeparator::Space, t!("Boşluk")),
                            ("dock-msep-tight", MetersSeparator::Compact, t!("Sıkışık")),
                        ],
                        meters_live,
                        |dc, v| dc.meters_separator = v,
                    );
                    rows.push(sub(&pp, t!("Sayaç ve saat arası ayırıcı"), None, sep_seg));
                }
            }

            // ---- Drawer 2: Meter order, custom labels & sensor units (also shown when Custom template uses `%cpu%`/`%net%`/`%disk%`)
            if meters_on || custom_uses_metrics || indexing {
                let meter_titles = [
                    t!("İşlemci (CPU)"),
                    t!("Bellek (RAM)"),
                    t!("Disk etkinliği"),
                    t!("Grafik işlemci (GPU)"),
                    t!("Ağ hızı (İndirme / Yükleme)"),
                    t!("CPU ölçüm yöntemi"),
                    t!("Disk gösterimi"),
                    t!("Ağ hızı birimi"),
                    t!("Ondalık basamak"),
                    t!("Yenileme sıklığı"),
                    t!("Sabit genişlikli yüzde"),
                ];
                let meters_open = DRAWER_METERS.load(Ordering::Relaxed) || indexing || crate::settings_view::finding_any(&meter_titles);
                rows.push(drawer_row("dock-clock-drawer-meters", L::ArrowLeftRight, t!("Sıralama, etiketler ve birimler"), meters_drawer_summary(&c), &pp, meters_open, &DRAWER_METERS));
                if meters_open {
                    if meters_on || indexing {
                        let total = order.len();
                        for (idx, &kind) in order.iter().enumerate() {
                            rows.push(meter_order_row(&pp, &c, kind, idx, total, meters_live));
                        }
                    }
                    let want_cpu = (meters_on && c.show_cpu) || eff.cpu || indexing;
                    let want_disk = (meters_on && c.show_disk) || eff.disk || indexing;
                    let want_net = (meters_on && c.show_net) || eff.net || indexing;
                    if want_cpu {
                        let cpu_seg = segmented(
                            &pp,
                            c.cpu_mode,
                            &[
                                ("dock-cpu-util", CpuMetricMode::Utility, t!("Görev Yöneticisi")),
                                ("dock-cpu-time", CpuMetricMode::Time, t!("Klasik")),
                            ],
                            units_live,
                            |dc, v| dc.cpu_mode = v,
                        );
                        rows.push(sub(&pp, t!("CPU ölçüm yöntemi"), None, cpu_seg));
                    }
                    if want_disk {
                        let disk_seg = segmented(
                            &pp,
                            c.disk_display,
                            &[
                                ("dock-disk-pct", DiskDisplayPref::Percent, t!("Yüzde (%)")),
                                ("dock-disk-spd", DiskDisplayPref::Speed, t!("Hız")),
                                ("dock-disk-both", DiskDisplayPref::Both, t!("İkisi de")),
                            ],
                            units_live,
                            |dc, v| dc.disk_display = v,
                        );
                        rows.push(sub(&pp, t!("Disk gösterimi"), None, disk_seg));
                    }
                    if want_net {
                        let net_opts = vec![
                            (NetUnitPref::AutoBytes, t!("Otomatik (B/s · KB/s · MB/s)").to_string()),
                            (NetUnitPref::AutoBits, t!("Otomatik (bps · Kbps · Mbps)").to_string()),
                            (NetUnitPref::FixedKBs, "KB/s".to_string()),
                            (NetUnitPref::FixedMBs, "MB/s".to_string()),
                            (NetUnitPref::FixedMbps, "Mbps".to_string()),
                        ];
                        rows.push(sub(&pp, t!("Ağ hızı birimi"), None, opt_dropdown("dock-clock-net-unit", &pp, c.net_unit, net_opts, units_live, |s, v| s.dock_clock.net_unit = v)));
                    }
                    if want_net || (want_disk && (c.disk_display != DiskDisplayPref::Percent || custom_uses_metrics)) || indexing {
                        let dec_seg = segmented(
                            &pp,
                            c.speed_decimals,
                            &[("dock-dec-0", 0u8, "0"), ("dock-dec-1", 1, "1"), ("dock-dec-2", 2, "2")],
                            units_live,
                            |dc, v| dc.speed_decimals = v,
                        );
                        rows.push(sub(&pp, t!("Ondalık basamak"), None, dec_seg));
                    }
                    let rate_seg = segmented(
                        &pp,
                        c.refresh_secs,
                        &[("dock-rate-1", 1u8, "1s"), ("dock-rate-2", 2, "2s"), ("dock-rate-5", 5, "5s")],
                        units_live,
                        |dc, v| dc.refresh_secs = v,
                    );
                    rows.push(sub(&pp, t!("Yenileme sıklığı"), None, rate_seg));
                    rows.push(sub(&pp, t!("Sabit genişlikli yüzde"), Some(t!("Tek haneli yüzdelerde boşluk bırakarak ada genişliğinin titreşmesini önler.")), opt_switch("dock-clock-pad", &pp, c.pad_percent, units_live, |dc, v| dc.pad_percent = v)));
                }
            }

            // ---- Drawer 3: Clock & date format
            let fmt_titles = [
                t!("Saat biçimi"),
                t!("Özel saat biçimi"),
                t!("Tarih biçimi"),
                t!("Özel tarih biçimi"),
                t!("Öğe ayırıcı"),
                t!("Hizalama"),
                t!("Kalınlık"),
                t!("Hafta numarasını göster"),
            ];
            let fmt_open = DRAWER_FORMAT.load(Ordering::Relaxed) || indexing || crate::settings_view::finding_any(&fmt_titles);
            rows.push(drawer_row("dock-clock-drawer-format", L::Calendar, t!("Saat ve tarih biçimi"), format_drawer_summary(&c), &pp, fmt_open, &DRAWER_FORMAT));
            if fmt_open {
                let time_opts = vec![
                    (TimeFormatPreset::System, t!("Windows yerel biçimi").to_string()),
                    (TimeFormatPreset::H24, t!("24 saat (21:20)").to_string()),
                    (TimeFormatPreset::H24Seconds, t!("24 saat + saniye (21:20:04)").to_string()),
                    (TimeFormatPreset::H12, t!("12 saat (09:20 PM)").to_string()),
                    (TimeFormatPreset::H12Seconds, t!("12 saat + saniye (09:20:04 PM)").to_string()),
                    (TimeFormatPreset::Custom, t!("Özel biçim…").to_string()),
                ];
                let date_opts = vec![
                    (DateFormatPreset::System, t!("Windows yerel biçimi").to_string()),
                    (DateFormatPreset::DayMonthOnly, t!("Yalnızca gün + ay (30 Eyl)").to_string()),
                    (DateFormatPreset::DayMonthShortNum, "30/09 (dd/MM)".to_string()),
                    (DateFormatPreset::MonthDayShort, "09/30 (MM/dd)".to_string()),
                    (DateFormatPreset::DayMonthShort, t!("Kısa gün + tarih (Çar, 30 Eyl)").to_string()),
                    (DateFormatPreset::DayMonthLong, t!("Uzun gün + tarih (Çarşamba, 30 Eylül)").to_string()),
                    (DateFormatPreset::Iso, "2026-09-30 (ISO)".to_string()),
                    (DateFormatPreset::DayMonthYear, "30/09/2026".to_string()),
                    (DateFormatPreset::MonthDayYear, "09/30/2026".to_string()),
                    (DateFormatPreset::Custom, t!("Özel biçim…").to_string()),
                ];
                rows.push(sub(&pp, t!("Saat biçimi"), None, opt_dropdown("dock-clock-time-preset", &pp, c.time_preset, time_opts, opt_live, |s, v| s.dock_clock.time_preset = v)));
                if c.time_preset == TimeFormatPreset::Custom {
                    let tf_desc = if c.time_format.trim().is_empty() { t!("Windows yerel biçimi").to_string() } else { c.time_format.clone() };
                    rows.push(sub(&pp, t!("Özel saat biçimi"), Some(&tf_desc), text_row_control("dock-clock-tf", "dock-clock-tf-clear", &pp, &c.time_format, opt_live, t!("Özel saat biçimi"), Some(t!("Örn. HH:mm:ss veya hh:mm:ss tt · boş bırakılırsa Windows yerel biçimi kullanılır.").to_string()), "HH:mm:ss", |dc, v| dc.time_format = v)));
                }
                rows.push(sub(&pp, t!("Tarih biçimi"), None, opt_dropdown("dock-clock-date-preset", &pp, c.date_preset, date_opts, opt_live, |s, v| s.dock_clock.date_preset = v)));
                if c.date_preset == DateFormatPreset::Custom {
                    let df_desc = if c.date_format.trim().is_empty() { t!("Windows yerel biçimi").to_string() } else { c.date_format.clone() };
                    rows.push(sub(&pp, t!("Özel tarih biçimi"), Some(&df_desc), text_row_control("dock-clock-df", "dock-clock-df-clear", &pp, &c.date_format, opt_live, t!("Özel tarih biçimi"), Some(t!("Örn. ddd, d MMM yyyy · boş bırakılırsa Windows yerel biçimi kullanılır.").to_string()), "ddd, d MMM yyyy", |dc, v| dc.date_format = v)));
                }
                let item_sep_seg = segmented(
                    &pp,
                    c.item_separator,
                    &[
                        ("dock-isep-pipe", ItemSeparator::Pipe, "|"),
                        ("dock-isep-dot", ItemSeparator::Dot, "·"),
                        ("dock-isep-dash", ItemSeparator::Dash, "-"),
                        ("dock-isep-slash", ItemSeparator::Slash, "/"),
                        ("dock-isep-space", ItemSeparator::Space, t!("Boşluk")),
                    ],
                    opt_live,
                    |dc, v| dc.item_separator = v,
                );
                let align_seg = segmented(
                    &pp,
                    c.align,
                    &[
                        ("dock-align-l", ClockAlign::Left, t!("Sola")),
                        ("dock-align-c", ClockAlign::Center, t!("Ortala")),
                        ("dock-align-r", ClockAlign::Right, t!("Sağa")),
                    ],
                    opt_live,
                    |dc, v| dc.align = v,
                );
                let weight_seg = segmented(
                    &pp,
                    c.font_weight,
                    &[
                        ("dock-wt-norm", ClockWeight::Normal, t!("Normal")),
                        ("dock-wt-med", ClockWeight::Medium, t!("Orta kalın")),
                        ("dock-wt-semi", ClockWeight::Semibold, t!("Yarı kalın")),
                        ("dock-wt-bold", ClockWeight::Bold, t!("Kalın")),
                    ],
                    opt_live,
                    |dc, v| dc.font_weight = v,
                );
                rows.push(sub(&pp, t!("Öğe ayırıcı"), None, item_sep_seg));
                rows.push(sub(&pp, t!("Hizalama"), None, align_seg));
                rows.push(sub(&pp, t!("Kalınlık"), None, weight_seg));
                rows.push(sub(&pp, t!("Hafta numarasını göster"), Some(t!("Tarihin sonuna ISO hafta numarasını ekler (ör. W50).")), opt_switch("dock-clock-week", &pp, c.show_week, opt_live, |dc, v| dc.show_week = v)));
            }

            rows
        },
        cx,
    );

    if dock_live {
        el
    } else {
        div().opacity(0.55).child(el).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    // (not `super::*`: `gpui_kit::*` carries its own `test` attribute)
    use super::{
        ClockAlign, ClockLayout, ClockPreset, ClockWeight, DateFormatPreset, MeterKindPref, MeterStylePref,
        MetersPlacement, MetersRowsPref, move_meter, place_meter, preset_settings,
    };

    #[test]
    fn presets_produce_expected_modes_and_sensors() {
        // Default layout when enabled: compact-readable `10 Dec | 3:20 PM` over icon chips (Center, 115%, Medium).
        let compact = preset_settings(ClockPreset::CompactIcons);
        assert!(compact.enabled && compact.layout == ClockLayout::DateTimeOverMeters && compact.meters_placement == MetersPlacement::BelowClock);
        assert_eq!(compact.align, ClockAlign::Center);
        assert_eq!(compact.date_preset, DateFormatPreset::DayMonthOnly);
        assert_eq!(compact.meter_style, MeterStylePref::Icons);
        assert_eq!((compact.font_scale, compact.meters_scale, compact.divider_spacing), (115, 115, 6));
        assert_eq!(compact.font_weight, ClockWeight::Medium);
        assert!(compact.show_cpu && compact.show_ram && !compact.show_disk && compact.show_gpu && !compact.show_net && !compact.pad_percent);

        // Full-text Date | Time + Text preset (130%, System locale date).
        let full = preset_settings(ClockPreset::FullText);
        assert_eq!(full.meter_style, MeterStylePref::Text);
        assert_eq!(full.date_preset, DateFormatPreset::System);
        assert_eq!((full.font_scale, full.meters_scale), (130, 130));

        // Single-row text meters to the left of the classic 2-line clock.
        let left1 = preset_settings(ClockPreset::LeftOneRow);
        assert!(left1.has_standalone_meters() && left1.meters_placement == MetersPlacement::LeftOfClock && left1.meters_rows == MetersRowsPref::OneRow);
        assert_eq!(left1.meter_style, MeterStylePref::Text);
        assert!(left1.show_cpu && left1.show_ram && left1.show_disk && left1.show_gpu && !left1.show_net);

        let left2 = preset_settings(ClockPreset::LeftTwoRows);
        assert!(left2.has_standalone_meters() && left2.meters_placement == MetersPlacement::LeftOfClock && left2.meters_rows == MetersRowsPref::TwoRows);
        assert_eq!(left2.meter_style, MeterStylePref::Icons);

        let reset = preset_settings(ClockPreset::Reset);
        assert_eq!(reset, compact);
    }

    #[test]
    fn move_and_place_meter_reorder_cleanly() {
        let base = MeterKindPref::DEFAULT_ORDER;
        assert_eq!(move_meter(&base, MeterKindPref::Cpu, -1), base);
        assert_eq!(move_meter(&base, MeterKindPref::Net, 1), base);
        let moved = move_meter(&base, MeterKindPref::Gpu, -1);
        assert_eq!(moved, vec![MeterKindPref::Cpu, MeterKindPref::Ram, MeterKindPref::Gpu, MeterKindPref::Disk, MeterKindPref::Net]);

        let dragged = place_meter(&base, MeterKindPref::Gpu, 0);
        assert_eq!(dragged, vec![MeterKindPref::Gpu, MeterKindPref::Cpu, MeterKindPref::Ram, MeterKindPref::Disk, MeterKindPref::Net]);
    }

    #[test]
    fn old_settings_file_loads_with_clock_customization_off_and_round_trips() {
        let old = crate::settings::Settings::parse_lenient_pub("theme = \"dark\"\n").unwrap();
        assert!(!old.dock_clock.enabled);
        assert!(!old.dock_clock.effective_needs().any(), "zero polling while master switch is off");

        // Legacy `meters_placement = "integrated"` still deserializes cleanly to `BelowClock`.
        let legacy = crate::settings::Settings::parse_lenient_pub("[dock_clock]\nenabled = true\nmeters_placement = \"integrated\"\n").unwrap();
        assert_eq!(legacy.dock_clock.meters_placement, MetersPlacement::BelowClock);

        let mut custom = crate::settings::Settings::default();
        custom.dock_clock = preset_settings(ClockPreset::LeftOneRow);
        custom.dock_clock.labels.disk = "DSK 💽".into();
        let toml_text = toml::to_string_pretty(&custom).unwrap();
        let reloaded = crate::settings::Settings::parse_lenient_pub(&toml_text).unwrap();
        assert_eq!(reloaded.dock_clock, custom.dock_clock);
    }

    #[test]
    fn every_clock_card_label_has_an_english_translation() {
        let en: std::collections::HashSet<&str> = crate::i18n_en::EN.iter().map(|(k, _)| *k).collect();
        let src = include_str!("clock_card.rs");
        let bytes = src.as_bytes();
        let mut i = 0;
        while let Some(rel) = src[i..].find("t!(\"") {
            let at = i + rel;
            let boundary_ok = at == 0 || !(bytes[at - 1].is_ascii_alphanumeric() || bytes[at - 1] == b'_');
            let start = at + 4;
            if boundary_ok && let Some(end_rel) = src[start..].find("\")") {
                let key = &src[start..start + end_rel];
                assert!(en.contains(key), "missing English translation in i18n_en.rs for: {key:?}");
                i = start + end_rel + 2;
            } else {
                i = start;
            }
        }
    }
}
