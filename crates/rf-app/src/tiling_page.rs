//! Settings -> Pencere döşeme: COSMIC-inspired Auto-Tiling Window Manager controls.
//!
//! Off by default (`tiling_enabled = false`). Provides live workspace switching, layout selection,
//! gap & margin tuning, minimum dimension bounds, monitor/focus behavior, application window rules,
//! and configurable keyboard shortcuts without blocking GPUI's main thread.

use rf_ui::IconName as L;
use rf_ui::{Icon, h_flex, v_flex};
use rf_ui::FluentBuilder as _;
use gpui::*;
use rf_core::tiling::{LayoutKind, RuleAction, TilingKeybindings, WindowRule, WmCommand, WorkspaceId};

use crate::settings::{self, Settings};
use crate::settings_view::{button, card, card_body, dropdown, section, shell, sw, switch};
use crate::t;
use crate::theme::{self, Palette};
use crate::tiling;

fn layout_options() -> Vec<(LayoutKind, String)> {
    LayoutKind::ALL
        .into_iter()
        .map(|k| (k, tiling::layout_display_name(k).to_string()))
        .collect()
}

fn gap_options() -> Vec<(u8, String)> {
    [0u8, 4, 6, 8, 12, 16, 20, 24, 32]
        .into_iter()
        .map(|v| (v, if v == 0 { t!("Yok").to_string() } else { format!("{v} px") }))
        .collect()
}

fn master_ratio_options() -> Vec<(u8, String)> {
    [40u8, 45, 50, 55, 60, 65, 70]
        .into_iter()
        .map(|v| (v, format!("%{v}")))
        .collect()
}

fn min_width_options() -> Vec<(u16, String)> {
    [120u16, 160, 200, 240, 300, 360, 480]
        .into_iter()
        .map(|v| (v, format!("{v} px")))
        .collect()
}

fn min_height_options() -> Vec<(u16, String)> {
    [100u16, 120, 140, 180, 240, 300, 360]
        .into_iter()
        .map(|v| (v, format!("{v} px")))
        .collect()
}

fn workspace_count_options() -> Vec<(u8, String)> {
    [2u8, 4, 6, 8, 9, 12]
        .into_iter()
        .map(|v| (v, format!("{v}")))
        .collect()
}

fn live_workspace_card(p: &Palette, s: &Settings) -> AnyElement {
    let snap = tiling::status();
    let count = s.tiling_workspace_count.clamp(1, 12);

    let mut pills = h_flex().gap_2().flex_wrap();
    for i in 1..=u32::from(count) {
        let ws_id = WorkspaceId(i);
        let active = snap.active_workspace == ws_id;
        let win_count = snap
            .workspaces
            .iter()
            .find(|w| w.id == ws_id)
            .map_or(0, |w| w.window_count);
        let label = if win_count > 0 {
            format!("{i} ({win_count})")
        } else {
            format!("{i}")
        };
        let s_clone = s.clone();
        pills = pills.child(
            div()
                .id(("tiling-ws", i as usize))
                .px_3()
                .py_1()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(if active { p.accent } else { p.border })
                .bg(if active { p.accent.opacity(0.18) } else { p.hover })
                .text_xs()
                .text_color(if active { p.accent } else { p.text })
                .cursor_pointer()
                .hover(|st| st.bg(p.pressed))
                .child(label)
                .on_click(move |_, window, _| {
                    tiling::dispatch(WmCommand::SwitchWorkspace(ws_id), &s_clone);
                    window.refresh();
                }),
        );
    }

    let summary = if s.tiling_enabled {
        format!(
            "{}: {} · {}: {} · {}: {}",
            t!("Etkin düzen"),
            tiling::layout_display_name(snap.active_layout),
            t!("Yönetilen pencere"),
            snap.managed_windows,
            t!("Monitör"),
            snap.monitor_count.max(1)
        )
    } else {
        t!("Otomatik döşeme kapalı. Açıldığında çalışma alanları ve canlı döşeme denetimleri burada etkinleşir.").to_string()
    };

    let s_cycle = s.clone();
    let s_float = s.clone();
    let s_retile = s.clone();

    shell(p)
        .child(card_body(
            p,
            L::LayoutGrid,
            t!("Çalışma alanları ve canlı denetim").into(),
            Some(summary.into()),
            None,
        ))
        .when(s.tiling_enabled, |this| {
            this.child(
                v_flex()
                    .pl(px(56.))
                    .pr_4()
                    .pb_3()
                    .gap_3()
                    .child(pills)
                    .child(
                        h_flex()
                            .gap_2()
                            .flex_wrap()
                            .child(button("tiling-cycle-layout", p, t!("Düzeni değiştir"), move |window, _| {
                                tiling::dispatch(WmCommand::CycleLayout { forward: true }, &s_cycle);
                                window.refresh();
                            }))
                            .child(button("tiling-toggle-float", p, t!("Yüzer / döşeli değiştir"), move |window, _| {
                                tiling::dispatch(WmCommand::ToggleFloating, &s_float);
                                window.refresh();
                            }))
                            .child(button("tiling-retile", p, t!("Yeniden döşe"), move |window, _| {
                                tiling::dispatch(WmCommand::Retile, &s_retile);
                                window.refresh();
                            })),
                    ),
            )
        })
        .into_any_element()
}

fn rule_action_label(action: &RuleAction) -> String {
    match action {
        RuleAction::Float => t!("Yüzer (Float)").to_string(),
        RuleAction::Tile => t!("Döşeli (Tile)").to_string(),
        RuleAction::Ignore => t!("Yok say (Ignore)").to_string(),
        RuleAction::Workspace(ws) => format!("{} {ws}", t!("Çalışma alanı")),
        RuleAction::Monitor(m) => format!("{} {m}", t!("Monitör")),
    }
}

fn ask_new_rule(action: RuleAction, window: &mut Window, cx: &mut App) {
    let title = match &action {
        RuleAction::Float => t!("Yüzer pencere kuralı ekle"),
        RuleAction::Tile => t!("Döşeli pencere kuralı ekle"),
        RuleAction::Ignore => t!("Yok sayılan pencere kuralı ekle"),
        _ => t!("Pencere kuralı ekle"),
    };
    crate::prompt::show(
        title,
        Some(t!("Uygulama yürütülebilir dosya adını yazın (ör. spotify.exe veya *discord*).").to_string()),
        Some((String::new(), "spotify.exe".to_string())),
        vec![
            crate::prompt::Button::new(t!("Ekle"), crate::prompt::Kind::Primary, move |text, _, cx| {
                let exe = text.unwrap_or_default().trim().to_string();
                if exe.is_empty() {
                    return Err(t!("Bir uygulama adı yazın.").to_string());
                }
                let act = action.clone();
                settings::update(cx, move |s| {
                    s.tiling_rules.push(WindowRule {
                        name: format!("{} ({})", exe, rule_action_label(&act)),
                        enabled: true,
                        exe: Some(exe),
                        class: None,
                        title: None,
                        action: act,
                    });
                });
                Ok(())
            }),
            crate::prompt::Button::cancel(),
        ],
        window,
        cx,
    );
}

fn rules_card(p: &Palette, s: &Settings) -> AnyElement {
    let mut list = v_flex().pl(px(56.)).pr_4().pb_3().gap_2();
    if s.tiling_rules.is_empty() {
        list = list.child(
            div()
                .text_xs()
                .text_color(p.text_secondary)
                .child(t!("Özel kural yok. İletişim kutuları, araç pencereleri, Resim İçinde Resim ve Windows kabuk katmanları varsayılan olarak korunur.")),
        );
    } else {
        for (idx, rule) in s.tiling_rules.iter().enumerate() {
            let target_desc = rule
                .exe
                .as_deref()
                .or(rule.class.as_deref())
                .or(rule.title.as_deref())
                .unwrap_or("*");
            let label = format!("{} -> {}", target_desc, rule_action_label(&rule.action));
            list = list.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .justify_between()
                    .px_3()
                    .py_1()
                    .rounded(theme::RADIUS_SM)
                    .border_1()
                    .border_color(p.border)
                    .child(div().text_xs().text_color(p.text).child(label))
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(switch(
                                ("tiling-rule-en", idx),
                                p,
                                rule.enabled,
                                move |window, cx| {
                                    settings::update(cx, move |s| {
                                        if let Some(r) = s.tiling_rules.get_mut(idx) {
                                            r.enabled = !r.enabled;
                                        }
                                    });
                                    window.refresh();
                                },
                            ))
                            .child(
                                div()
                                    .id(("tiling-rule-del", idx))
                                    .p_1()
                                    .rounded(theme::RADIUS_SM)
                                    .cursor_pointer()
                                    .hover(|st| st.bg(p.pressed))
                                    .child(Icon::new(L::X).size(px(12.)).text_color(p.text_secondary))
                                    .on_click(move |_, window, cx| {
                                        settings::update(cx, move |s| {
                                            if idx < s.tiling_rules.len() {
                                                s.tiling_rules.remove(idx);
                                            }
                                        });
                                        window.refresh();
                                    }),
                            ),
                    ),
            );
        }
    }

    list = list.child(
        h_flex()
            .gap_2()
            .flex_wrap()
            .pt_1()
            .child(button("tiling-rule-add-float", p, t!("Yüzer kural ekle…"), |window, cx| {
                ask_new_rule(RuleAction::Float, window, cx);
            }))
            .child(button("tiling-rule-add-tile", p, t!("Döşeli kural ekle…"), |window, cx| {
                ask_new_rule(RuleAction::Tile, window, cx);
            }))
            .child(button("tiling-rule-add-ignore", p, t!("Yok say kuralı ekle…"), |window, cx| {
                ask_new_rule(RuleAction::Ignore, window, cx);
            })),
    );

    shell(p)
        .child(card_body(
            p,
            L::ListFilter,
            t!("Pencere kuralları").into(),
            Some(t!("Belirli uygulamaların her zaman yüzer kalmasını, döşenmesini veya tamamen yok sayılmasını sağlayın.").into()),
            None,
        ))
        .child(list)
        .into_any_element()
}

fn ask_shortcut_edit(
    label: &'static str,
    current: String,
    apply: fn(&mut TilingKeybindings, String),
    window: &mut Window,
    cx: &mut App,
) {
    crate::prompt::show(
        label,
        Some(t!("Kısayolu yazın (ör. alt-h, alt-shift-f, win-ctrl-1). Temizlemek için boş bırakın.").to_string()),
        Some((current, "alt-h".to_string())),
        vec![
            crate::prompt::Button::new(t!("Kaydet"), crate::prompt::Kind::Primary, move |text, _, cx| {
                let val = text.unwrap_or_default().trim().to_ascii_lowercase();
                settings::update(cx, move |s| apply(&mut s.tiling_keybindings, val));
                Ok(())
            }),
            crate::prompt::Button::cancel(),
        ],
        window,
        cx,
    );
}

fn shortcuts_card(p: &Palette, s: &Settings) -> AnyElement {
    let editable: [(&'static str, String, fn(&mut TilingKeybindings, String)); 13] = [
        (t!("Sola odaklan"), s.tiling_keybindings.focus_left.clone(), |k, v| k.focus_left = v),
        (t!("Sağa odaklan"), s.tiling_keybindings.focus_right.clone(), |k, v| k.focus_right = v),
        (t!("Yukarı odaklan"), s.tiling_keybindings.focus_up.clone(), |k, v| k.focus_up = v),
        (t!("Aşağı odaklan"), s.tiling_keybindings.focus_down.clone(), |k, v| k.focus_down = v),
        (t!("Pencereyi sola taşı"), s.tiling_keybindings.move_left.clone(), |k, v| k.move_left = v),
        (t!("Pencereyi sağa taşı"), s.tiling_keybindings.move_right.clone(), |k, v| k.move_right = v),
        (t!("Yüzer / döşeli değiştir"), s.tiling_keybindings.toggle_floating.clone(), |k, v| k.toggle_floating = v),
        (t!("Tam ekranı aç/kapat"), s.tiling_keybindings.toggle_fullscreen.clone(), |k, v| k.toggle_fullscreen = v),
        (t!("Döşeme düzenini değiştir"), s.tiling_keybindings.cycle_layout.clone(), |k, v| k.cycle_layout = v),
        (t!("Bölme yönünü çevir"), s.tiling_keybindings.toggle_split.clone(), |k, v| k.toggle_split = v),
        (t!("Pencereleri yeniden döşe"), s.tiling_keybindings.retile.clone(), |k, v| k.retile = v),
        (t!("Sonraki monitöre odaklan"), s.tiling_keybindings.focus_next_monitor.clone(), |k, v| k.focus_next_monitor = v),
        (t!("Pencereyi sonraki monitöre taşı"), s.tiling_keybindings.move_to_next_monitor.clone(), |k, v| k.move_to_next_monitor = v),
    ];

    let mut rows = v_flex().pl(px(56.)).pr_4().pb_3().gap_1();
    for (i, (label, val, setter)) in editable.into_iter().enumerate() {
        let cur = val.clone();
        rows = rows.child(
            h_flex()
                .justify_between()
                .items_center()
                .py_1()
                .child(div().text_xs().text_color(p.text).child(label))
                .child(button(
                    ("tiling-kb", i),
                    p,
                    if val.is_empty() { t!("Yok").to_string() } else { val },
                    move |window, cx| {
                        ask_shortcut_edit(label, cur.clone(), setter, window, cx);
                    },
                )),
        );
    }

    rows = rows.child(
        h_flex()
            .pt_2()
            .justify_between()
            .items_center()
            .child(
                div()
                    .text_xs()
                    .text_color(p.text_secondary)
                    .child(format!("{}: alt-1..6 / alt-shift-1..6", t!("Çalışma alanı kısayolları"))),
            )
            .child(button("tiling-kb-reset", p, t!("Kısayolları sıfırla"), |window, cx| {
                settings::update(cx, |s| s.tiling_keybindings = TilingKeybindings::default());
                window.refresh();
            })),
    );

    shell(p)
        .child(card_body(
            p,
            L::Keyboard,
            t!("Döşeme klavye kısayolları").into(),
            Some(t!("Küresel kısayollar yalnızca otomatik döşeme açıkken kaydedilir. Değiştirmek için herhangi bir kısayola tıklayın.").into()),
            None,
        ))
        .child(rows)
        .into_any_element()
}

fn ask_border_color(window: &mut Window, cx: &mut App) {
    let cur = cx.global::<Settings>().tiling_active_border_color.clone();
    crate::prompt::show(
        t!("Etkin pencere kenarlık rengi"),
        Some(t!("Onaltılık RGB renk kodu yazın (ör. #4C8BF5).").to_string()),
        Some((cur, "#4C8BF5".to_string())),
        vec![
            crate::prompt::Button::new(t!("Kaydet"), crate::prompt::Kind::Primary, |text, _, cx| {
                let raw = text.unwrap_or_default().trim().to_string();
                if rf_core::tiling::parse_hex_rgb(&raw).is_none() {
                    return Err(t!("Geçerli bir #RRGGBB rengi yazın.").to_string());
                }
                let formatted = if raw.starts_with('#') { raw } else { format!("#{raw}") };
                settings::update(cx, move |s| s.tiling_active_border_color = formatted);
                Ok(())
            }),
            crate::prompt::Button::cancel(),
        ],
        window,
        cx,
    );
}

/// Builds the Settings -> Pencere döşeme page.
pub(crate) fn page(p: &Palette, s: &Settings, _cx: &mut App) -> Vec<AnyElement> {
    vec![
        card(
            p,
            L::LayoutGrid,
            t!("Otomatik pencere döşemeyi kullan"),
            Some(t!("Pencereleri COSMIC benzeri bir döşeme ağacı, çalışma alanları ve klavye kısayollarıyla otomatik olarak yerleştirir. Varsayılan olarak kapalıdır ve İstediğiniz zaman kapatılabilir.")),
            sw("tiling-enabled", p, s.tiling_enabled, |s, v| s.tiling_enabled = v),
        ),
        live_workspace_card(p, s),
        section(p, t!("DÜZEN VE BOŞLUKLAR")),
        card(
            p,
            L::Columns2,
            t!("Varsayılan döşeme düzeni"),
            Some(t!("Yeni çalışma alanlarında kullanılan yerleşim algoritması: İkili bölme (BSP), Ana + Yığın, Sütunlar, Satırlar, Izgara, Tek pencere veya Sarmal.")),
            dropdown("tiling-layout", p, s.tiling_layout, layout_options(), |s, v| s.tiling_layout = v),
        ),
        card(
            p,
            L::Maximize,
            t!("Pencereler arası boşluk"),
            Some(t!("Döşeli pencereler arasındaki iç boşluk (fiziksel piksel).")),
            dropdown("tiling-inner-gap", p, s.tiling_inner_gap, gap_options(), |s, v| s.tiling_inner_gap = v),
        ),
        card(
            p,
            L::AppWindow,
            t!("Ekran kenar boşluğu"),
            Some(t!("Çalışma alanı kenarları ile döşeli pencereler arasındaki dış boşluk.")),
            dropdown("tiling-outer-gap", p, s.tiling_outer_gap, gap_options(), |s, v| s.tiling_outer_gap = v),
        ),
        card(
            p,
            L::Maximize,
            t!("Akıllı boşluklar (Smart gaps)"),
            Some(t!("Çalışma alanında tek pencere açıkken iç ve dış boşlukları kaldırır.")),
            sw("tiling-smart-gaps", p, s.tiling_smart_gaps, |s, v| s.tiling_smart_gaps = v),
        ),
        card(
            p,
            L::Columns2,
            t!("Ana pencere oranı"),
            Some(t!("Ana + Yığın düzeninde ana pencerenin kapladığı genişlik oranı.")),
            dropdown("tiling-master-ratio", p, s.tiling_master_percent, master_ratio_options(), |s, v| s.tiling_master_percent = v),
        ),
        card(
            p,
            L::AppWindow,
            t!("En küçük pencere genişliği"),
            Some(t!("Döşeme hesaplamasında pencerelerin altına inmeyeceği en küçük genişlik.")),
            dropdown("tiling-min-width", p, s.tiling_min_width, min_width_options(), |s, v| s.tiling_min_width = v),
        ),
        card(
            p,
            L::AppWindow,
            t!("En küçük pencere yüksekliği"),
            Some(t!("Döşeme hesaplamasında pencerelerin altına inmeyeceği en küçük yükseklik.")),
            dropdown("tiling-min-height", p, s.tiling_min_height, min_height_options(), |s, v| s.tiling_min_height = v),
        ),
        section(p, t!("ÇALIŞMA ALANLARI VE MONİTÖRLER")),
        card(
            p,
            L::Monitor,
            t!("Monitör başına bağımsız çalışma alanı"),
            Some(t!("Açıkken her monitör kendi etkin çalışma alanını tutar; başka monitördeki çalışma alanına geçmek monitörleri değiştirir.")),
            sw("tiling-per-mon", p, s.tiling_per_monitor_workspaces, |s, v| s.tiling_per_monitor_workspaces = v),
        ),
        card(
            p,
            L::Copy,
            t!("Çalışma alanı sayısı"),
            Some(t!("Kullanılabilir sanal çalışma alanı sayısı.")),
            dropdown("tiling-ws-count", p, s.tiling_workspace_count, workspace_count_options(), |s, v| s.tiling_workspace_count = v),
        ),
        card(
            p,
            L::Save,
            t!("Çalışma alanı düzenlerini hatırla"),
            Some(t!("Her çalışma alanının seçili düzenini ve oranlarını yeniden başlatmalar arasında saklar.")),
            sw("tiling-persist", p, s.tiling_persist_layouts, |s, v| s.tiling_persist_layouts = v),
        ),
        section(p, t!("ODAK, TAM EKRAN VE KENARLIK")),
        card(
            p,
            L::MousePointer,
            t!("İmleç odağı izlesin (Focus follows cursor)"),
            Some(t!("Fare imleci bir pencerenin üzerine geldiğinde odağı otomatik olarak o pencereye taşır.")),
            sw("tiling-ffc", p, s.tiling_focus_follows_cursor, |s, v| s.tiling_focus_follows_cursor = v),
        ),
        card(
            p,
            L::MousePointer,
            t!("İmleç yeni odağı izlesin"),
            Some(t!("Klavyeyle pencere değiştirdiğinizde imleci odaklanan pencerenin ortasına taşır.")),
            sw("tiling-cff", p, s.tiling_cursor_follows_focus, |s, v| s.tiling_cursor_follows_focus = v),
        ),
        card(
            p,
            L::Maximize,
            t!("Tam ekran pencerelere saygı duy"),
            Some(t!("Tam ekran bir oyun veya video açıkken o monitörde döşemeyi geçici olarak duraklatır.")),
            sw("tiling-fs", p, s.tiling_respect_fullscreen, |s, v| s.tiling_respect_fullscreen = v),
        ),
        card(
            p,
            L::Palette,
            t!("Etkin pencere vurgu kenarlığı"),
            Some(t!("Windows 11'de odaklanan pencerenin kenarlık rengini vurgular.")),
            h_flex()
                .gap_2()
                .items_center()
                .child(button("tiling-border-color", p, s.tiling_active_border_color.clone(), |window, cx| {
                    ask_border_color(window, cx);
                }))
                .child(sw("tiling-border-on", p, s.tiling_active_border, |s, v| s.tiling_active_border = v))
                .into_any_element(),
        ),
        card(
            p,
            L::Keyboard,
            t!("Küresel döşeme kısayolları"),
            Some(t!("Pencere odağı, taşıma, yüzer mod ve çalışma alanı geçişi için global kısayolları etkinleştirir.")),
            sw("tiling-hotkeys-on", p, s.tiling_hotkeys_enabled, |s, v| s.tiling_hotkeys_enabled = v),
        ),
        rules_card(p, s),
        shortcuts_card(p, s),
    ]
}
