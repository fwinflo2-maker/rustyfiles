//! Settings → Dock ve kabuk → Çentik: the notch's settings directly inside RustyFiles' own Settings page,
//! without opening PixelPerch's separate Settings window.
//!
//! Data-driven from `rf_notch::bridge::shown_pages()`: every toggle, choice, slider, tab switch, theme, and
//! language writes straight to `%APPDATA%\rustyfiles\notch\config.toml`, which the running `--notch` process
//! watches and reloads live.

use std::path::PathBuf;

use gpui_kit::assets::IconName as L;
use gpui_kit::component::h_flex;
use gpui_kit::*;

use crate::select_box::{Choice, select_box};
use crate::settings::Settings;
use crate::settings_view::{button, card, section, sw, switch};
use crate::t;
use crate::theme::Palette;

#[cfg(windows)]
fn notch_dir() -> PathBuf {
    crate::settings::path()
        .and_then(|p| p.parent().map(|d| d.join("notch")))
        .unwrap_or_else(|| PathBuf::from("notch"))
}

#[cfg(windows)]
fn open_path(path: &std::path::Path) {
    let _ = std::fs::create_dir_all(if path.extension().is_some() { path.parent().unwrap_or(path) } else { path });
    let _ = std::process::Command::new("cmd").args(["/C", "start", "", &path.to_string_lossy()]).spawn();
}

#[cfg(windows)]
fn icon_for_page(title: &str) -> L {
    match title {
        "General" => L::Settings,
        "Appearance" => L::Palette,
        "Behaviour" => L::Gauge,
        "Popups" => L::Info,
        "Tabs" => L::LayoutGrid,
        "AI" => L::WandSparkles,
        "Music" => L::PanelTop,
        "Calendar" => L::FileText,
        "Clipboard" => L::Copy,
        "Notifications" => L::Info,
        "Data & about" => L::Folder,
        _ => L::PanelTop,
    }
}

#[cfg(windows)]
pub(crate) fn page(p: &Palette, s: &Settings, _cx: &mut App) -> Vec<AnyElement> {
    use rf_notch::bridge::{self, Control};

    bridge::sync_lang(crate::i18n::active().code());
    let dir = notch_dir();
    let cfg = bridge::load_config(&dir);

    let mut out: Vec<AnyElement> = Vec::new();

    // Master switch right at the top so the notch can be toggled here too.
    out.push(card(
        p,
        L::PanelTop,
        t!("Çentiği göster"),
        Some(t!("Ekranın üst ortasında küçük bir çentik durur. Fareyi üzerine getirince açılır: müzik, takvim, yapılacaklar, notlar, dosya rafı, pano ve daha fazlası.")),
        sw("notch-page-enabled", p, s.notch_enabled, |s, v| s.notch_enabled = v),
    ));

    for (pi, npage) in bridge::shown_pages().into_iter().enumerate() {
        let sec_title = bridge::tr(npage.title);
        let icon = icon_for_page(npage.title);
        let mut page_cards: Vec<AnyElement> = Vec::new();

        for (ri, row) in npage.rows.into_iter().enumerate() {
            let label = bridge::tr(row.label);
            let desc = (!row.desc.is_empty()).then(|| bridge::tr(row.desc));
            let id_str = format!("notch-{pi}-{ri}");
            let dir_c = dir.clone();

            let control: Option<AnyElement> = match row.control {
                Control::Toggle { table, key, get } => {
                    let val = get(&cfg);
                    Some(switch(SharedString::from(id_str), p, val, move |_, cx| {
                        let next = if val { "false" } else { "true" };
                        if let Err(e) = bridge::save_key(&dir_c, table, key, next) {
                            log::warn!("notch setting {table}.{key}: {e}");
                        }
                        cx.refresh_windows();
                    }))
                }
                Control::Panel(name) => {
                    let on = bridge::panel_enabled(&cfg, name);
                    Some(switch(SharedString::from(id_str), p, on, move |_, cx| {
                        if let Err(e) = bridge::save_panel_toggle(&dir_c, name, !on) {
                            log::warn!("notch panel {name}: {e}");
                        }
                        cx.refresh_windows();
                    }))
                }
                Control::Choice { table, key, options, get } => {
                    let cur = get(&cfg);
                    let cur_label = options.iter().find(|(v, _)| *v == cur).map_or(cur, |(_, l)| bridge::tr(l));
                    Some(select_box(SharedString::from(id_str), p, cur_label, move |_| {
                        options
                            .iter()
                            .map(|&(v, l)| {
                                let d = dir_c.clone();
                                Choice::new(bridge::tr(l), v == cur, move |_, cx| {
                                    if let Err(e) = bridge::save_key(&d, table, key, &bridge::toml_string(v)) {
                                        log::warn!("notch setting {table}.{key}: {e}");
                                    }
                                    cx.refresh_windows();
                                })
                            })
                            .collect()
                    }))
                }
                Control::Slider { table, key, min, max, step, unit, get } => {
                    let val = get(&cfg).clamp(min, max);
                    let shown = format!("{}{unit}", bridge::slider_toml(val, step));
                    let dec_val = (val - step).clamp(min, max);
                    let inc_val = (val + step).clamp(min, max);
                    let d_dec = dir_c.clone();
                    let d_inc = dir_c;
                    let dec_id = SharedString::from(format!("notch-dec-{pi}-{ri}"));
                    let inc_id = SharedString::from(format!("notch-inc-{pi}-{ri}"));
                    let dec_btn = button(dec_id, p, "−", move |_, cx| {
                        let s_val = bridge::slider_toml(dec_val, step);
                        if let Err(e) = bridge::save_key(&d_dec, table, key, &s_val) {
                            log::warn!("notch slider {table}.{key}: {e}");
                        }
                        cx.refresh_windows();
                    });
                    let inc_btn = button(inc_id, p, "+", move |_, cx| {
                        let s_val = bridge::slider_toml(inc_val, step);
                        if let Err(e) = bridge::save_key(&d_inc, table, key, &s_val) {
                            log::warn!("notch slider {table}.{key}: {e}");
                        }
                        cx.refresh_windows();
                    });
                    Some(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(dec_btn)
                            .child(div().min_w(px(54.)).text_center().text_sm().text_color(p.text).child(shown))
                            .child(inc_btn)
                            .into_any_element(),
                    )
                }
                Control::Themes => {
                    let names = bridge::theme_names(&cfg);
                    let cur = bridge::theme_name(&cfg).to_string();
                    Some(select_box(SharedString::from(id_str), p, cur.clone(), move |_| {
                        names
                            .iter()
                            .map(|name| {
                                let name_c = name.clone();
                                let d = dir_c.clone();
                                Choice::new(name.clone(), *name == cur, move |_, cx| {
                                    if let Err(e) = bridge::save_key(&d, "", "theme", &bridge::toml_string(&name_c)) {
                                        log::warn!("notch theme: {e}");
                                    }
                                    cx.refresh_windows();
                                })
                            })
                            .collect()
                    }))
                }
                Control::Language => {
                    let cur = bridge::language_code(&cfg);
                    let langs = bridge::languages();
                    let cur_label = langs.iter().find(|(v, _)| *v == cur).map_or(cur, |(v, l)| if *v == "system" { bridge::tr(l) } else { *l });
                    Some(select_box(SharedString::from(id_str), p, cur_label, move |_| {
                        langs
                            .iter()
                            .map(|&(v, l)| {
                                let d = dir_c.clone();
                                let text = if v == "system" { bridge::tr(l) } else { l };
                                Choice::new(text, v == cur, move |_, cx| {
                                    if let Err(e) = bridge::save_key(&d, "general", "language", &bridge::toml_string(v)) {
                                        log::warn!("notch language: {e}");
                                    }
                                    cx.refresh_windows();
                                })
                            })
                            .collect()
                    }))
                }
                Control::DataFolder => {
                    let d_open = dir_c.clone();
                    let cfg_file = dir_c.join("config.toml");
                    Some(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(button("notch-open-folder", p, t!("Klasörü aç"), move |_, _| open_path(&d_open)))
                            .child(button("notch-open-config", p, "config.toml", move |_, _| open_path(&cfg_file)))
                            .into_any_element(),
                    )
                }
                Control::Skipped => {
                    let apps = bridge::skipped_apps(&cfg);
                    if apps.is_empty() {
                        Some(div().text_xs().text_color(p.text_secondary).child(t!("Yok")).into_any_element())
                    } else {
                        let summary = apps.join(", ");
                        let d_clr = dir_c;
                        Some(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(div().max_w(px(220.)).truncate().text_xs().text_color(p.text_secondary).child(summary))
                                .child(button("notch-clear-skipped", p, t!("Temizle"), move |_, cx| {
                                    let _ = bridge::save_key(&d_clr, "clipboard", "skip_apps", "[]");
                                    cx.refresh_windows();
                                }))
                                .into_any_element(),
                        )
                    }
                }
                Control::Muted => {
                    let apps = bridge::muted_apps(&cfg);
                    if apps.is_empty() {
                        Some(div().text_xs().text_color(p.text_secondary).child(t!("Yok")).into_any_element())
                    } else {
                        let summary = apps.join(", ");
                        let d_clr = dir_c;
                        Some(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(div().max_w(px(220.)).truncate().text_xs().text_color(p.text_secondary).child(summary))
                                .child(button("notch-clear-muted", p, t!("Temizle"), move |_, cx| {
                                    let _ = bridge::save_key(&d_clr, "notifications", "muted_apps", "[]");
                                    cx.refresh_windows();
                                }))
                                .into_any_element(),
                        )
                    }
                }
                Control::Calendars | Control::AiAssistants | Control::AiAdd | Control::Player => {
                    let cfg_file = dir_c.join("config.toml");
                    let btn_id = SharedString::from(format!("notch-cfg-{pi}-{ri}"));
                    Some(button(btn_id, p, "config.toml", move |_, _| open_path(&cfg_file)))
                }
                Control::Updates => None,
            };

            if let Some(ctrl) = control {
                page_cards.push(card(p, icon, label, desc, ctrl));
            }
        }

        if !page_cards.is_empty() {
            out.push(section(p, sec_title));
            out.extend(page_cards);
        }
    }

    out
}

#[cfg(not(windows))]
pub(crate) fn page(_p: &Palette, _s: &Settings, _cx: &mut App) -> Vec<AnyElement> {
    Vec::new()
}
