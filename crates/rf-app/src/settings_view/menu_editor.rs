//! Scene-specific menu editor. Only explicit overrides take precedence over global switches.
use super::*;
use crate::prompt::{self, Button, Kind};
use crate::settings::{MenuCommand, MenuLayout, MenuPlace};
use rf_ui::input::InputState;
use std::collections::BTreeMap;

fn scenes() -> [(&'static str, &'static str); 6] {
    [
        ("file", t!("Dosya")),
        ("folder", t!("Klasör")),
        ("background", t!("Klasörün boş alanı")),
        ("desktop_item", t!("Masaüstü öğesi")),
        ("desktop_background", t!("Masaüstünün boş alanı")),
        ("sidebar", t!("Kenar çubuğu")),
    ]
}

fn builtins(scene: &str, quick: bool) -> &'static str {
    if quick {
        return match scene {
            "background" => "quick.paste quick.properties",
            "desktop_item" => "quick.cut quick.copy quick.rename quick.delete",
            "desktop_background" => "",
            _ => "quick.cut quick.copy quick.paste quick.rename quick.share quick.delete quick.properties",
        };
    }
    match scene {
        "file" => "open location new_tab background_tab new_window runas rotate_right rotate_left wallpaper install repair \
            uninstall mount font print extract open_other open_with send_to #1 copy_path quoted_path copy_name stem \
            duplicate lockers permanent shortcut selection_folder pin #2 compress convert torrent remove_tag tags clear_tags \
            select shelf ferry bulk move_to copy_other move_other recent",
        "folder" => "open location new_tab background_tab new_window open_other send_to #1 copy_path quoted_path copy_name \
            duplicate lockers permanent shortcut selection_folder disk pin drive add_group remove_group alias exclude \
            flatten #2 compress remove_tag tags clear_tags select shelf ferry move_to copy_other move_other #3 terminal \
            admin_terminal inalterm admin_inalterm recent",
        "background" => "view sort group refresh select #1 undo redo new paste_shortcut download pin copy_path copy_name disk \
            hidden #2 terminal admin_terminal inalterm admin_inalterm organize git",
        "desktop_item" => "open location open_with dock shortcut empty_bin #1 copy_path compress extract #2 properties",
        "desktop_background" => "view sort refresh #1 paste paste_shortcut undo redo #2 new #3 next_background display personalize #4 \
            terminal admin_terminal rustyfiles",
        "sidebar" => "open new_tab new_window #1 pin recent_folder drive icon add_group remove_group tags clear_tags copy_path disconnect \
            terminal admin_terminal inalterm admin_inalterm disk map unmap flatten collapse properties windows_properties hide_place \
            hide_drive hide_sidebar",
        _ => "",
    }
}

fn label(id: &str) -> &'static str {
    match id.trim_start_matches("quick.") {
        "add_group" => t!("Gruba ekle"),
        "admin_terminal" => crate::ctx_menu::terminal_labels().1,
        "admin_inalterm" => t!("inalterm'de yönetici olarak aç"),
        "alias" => t!("Takma adı düzenle"),
        "background_tab" => t!("Yeni sekmede arka planda aç"),
        "bulk" => t!("Toplu yeniden adlandır…"),
        "collapse" => t!("Tüm klasörleri daralt"),
        "compress" => t!("Sıkıştır"),
        "convert" => t!("Dönüştür"),
        "copy" => t!("Kopyala"),
        "copy_name" => t!("Adı kopyala"),
        "copy_other" => t!("Diğer panele kopyala"),
        "copy_path" => t!("Öğe yolunu kopyala"),
        "cut" => t!("Kes"),
        "delete" => t!("Sil"),
        "disconnect" => t!("Disconnect"),
        "disk" => t!("Disk kullanımını göster"),
        "display" => t!("Görüntü ayarları"),
        "dock" => t!("Dock'a sabitle"),
        "download" => t!("Bağlantıdan indir…"),
        "drive" => t!("Sürücüler bölümüne ekle"),
        "duplicate" => t!("Çoğalt"),
        "empty_bin" => t!("Geri Dönüşüm Kutusu'nu boşalt"),
        "exclude" => t!("Aramada dizine alma"),
        "extract" => t!("Çıkar"),
        "ferry" => t!("Ferry ile gönder"),
        "flatten" => t!("Klasörü düzleştir"),
        "font" => t!("Yazı tipini yükle"),
        "git" => "Git",
        "group" => t!("Gruplandır"),
        "hidden" => t!("Gizli öğeleri göster"),
        "hide_drive" => t!("Bu sürücüyü gizle"),
        "hide_place" => t!("Bu konumu gizle"),
        "hide_sidebar" => t!("Yalnızca kenar çubuğunda gizle"),
        "icon" => t!("Simge"),
        "inalterm" => t!("inalterm'de aç"),
        "install" => t!("Kur"),
        "line" => t!("Ayırıcı"),
        "location" => t!("Dosya konumunu aç"),
        "lockers" => t!("Kullanan programlar"),
        "map" => t!("Ağ sürücüsüne bağlan…"),
        "mount" => t!("Bağla"),
        "move_other" => t!("Diğer panele taşı"),
        "move_to" => t!("Klasöre taşı"),
        "new" => t!("Yeni"),
        "new_tab" => t!("Yeni sekmede aç"),
        "new_window" => t!("Yeni pencerede aç"),
        "next_background" => t!("Sonraki masaüstü arka planı"),
        "open" => t!("Aç"),
        "open_other" => t!("Diğer panelde aç"),
        "open_with" => t!("Şununla aç"),
        "organize" => t!("Klasörü düzenle"),
        "paste" => t!("Yapıştır"),
        "paste_shortcut" => t!("Kısayol yapıştır"),
        "permanent" => t!("Kalıcı olarak sil"),
        "personalize" => t!("Kişiselleştir"),
        "pin" => t!("Kenar çubuğuna sabitle"),
        "print" => t!("Yazdır"),
        "properties" => t!("Özellikler"),
        "quoted_path" => t!("Tırnak içinde kopyala"),
        "recent" => t!("Son kullanılanlardan kaldır"),
        "recent_folder" => t!("Son klasörlerden kaldır"),
        "redo" => t!("Yinele"),
        "refresh" => t!("Yenile"),
        "remove_group" => t!("Gruptan kaldır"),
        "clear_tags" => t!("Tüm etiketleri kaldır"),
        "remove_tag" => t!("Etiketi kaldır"),
        "rename" => t!("Yeniden adlandır"),
        "repair" => t!("Onar"),
        "rotate_left" => t!("Sola döndür"),
        "rotate_right" => t!("Sağa döndür"),
        "runas" => t!("Yönetici olarak çalıştır"),
        "rustyfiles" => t!("rustyfiles'ta aç"),
        "select" => t!("Seç"),
        "selection_folder" => t!("Seçimle klasör oluştur"),
        "send_to" => t!("Gönder"),
        "share" => t!("Paylaş"),
        "shelf" => t!("Rafa ekle"),
        "shortcut" => t!("Kısayol oluştur"),
        "sort" => t!("Sırala"),
        "stem" => t!("Adı uzantısız kopyala"),
        "tags" => t!("Etiketler"),
        "terminal" => crate::ctx_menu::terminal_labels().0,
        "torrent" => t!("hyperdownload ile indir"),
        "undo" => t!("Geri al"),
        "uninstall" => t!("Programı kaldır"),
        "unmap" => t!("Ağ sürücüsü bağlantısını kes…"),
        "view" => t!("Sayfa düzeni"),
        "wallpaper" => t!("Masaüstü arka planı yap"),
        "windows_properties" => t!("Windows özellikleri…"),
        _ => "",
    }
}

#[derive(Default)]
struct Editor {
    scene: usize,
    visible_only: bool,
    search: Option<Entity<InputState>>,
}
impl Global for Editor {}

pub(super) fn ensure_search(window: &mut Window, cx: &mut App) {
    if !cx.has_global::<Editor>() {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Komut ara")));
        cx.observe(&search, |_, cx| cx.refresh_windows()).detach();
        cx.set_global(Editor { search: Some(search), ..Default::default() });
    }
}

fn change(scene: &'static str, cx: &mut App, edit: impl FnOnce(&mut MenuLayout)) {
    settings::update(cx, |s| {
        let layout = s.menu.layouts.entry(scene.to_owned()).or_default();
        edit(layout);
        if *layout == MenuLayout::default() {
            s.menu.layouts.remove(scene);
        }
    });
}

fn catalog(scene: &str, quick: bool, layout: &MenuLayout, prefs: &settings::MenuPrefs) -> Vec<(String, String)> {
    let saved = if quick { &layout.quick_order } else { &layout.order };
    let mut ids = saved.clone();
    let mut names = BTreeMap::new();
    for id in builtins(scene, quick).split_whitespace() {
        if id.starts_with('#') && !saved.is_empty() { continue; }
        names.insert(id.to_string(), label(id).to_string());
        ids.push(id.to_string());
    }
    if !quick {
        for (key, cmd) in &layout.commands {
            names.insert(key.clone(), cmd.name.clone());
            ids.push(key.clone());
        }
        for (key, name, _) in crate::ctx_menu::seen_commands() {
            let id = format!("shell.{key}");
            names.insert(id.clone(), name);
            ids.push(id);
        }
        ids.extend(prefs.hidden_commands.iter().map(|k| crate::ctx_menu::hidden_command_id(k)));
        ids.extend(layout.places.keys().filter(|k| k.starts_with("shell.")).cloned());
    }
    let mut seen = HashSet::new();
    ids.into_iter().filter(|id| seen.insert(id.clone())).map(|id| {
        let name = if id.starts_with('#') { label("line").to_string() }
            else { names.remove(&id).unwrap_or_else(|| id.trim_start_matches("shell.").to_string()) };
        (id, name)
    }).collect()
}

fn default_place(s: &Settings, scene: &str, id: &str) -> MenuPlace {
    if !crate::menu_layout::inherited(&s.menu, scene, id)
        || id.strip_prefix("shell.").is_some_and(|key| s.menu.hidden_commands.iter().any(|k| crate::ctx_menu::hides(k, key))) {
        return MenuPlace::Hidden;
    }
    default_position(s, scene, id)
}

fn default_position(s: &Settings, scene: &str, id: &str) -> MenuPlace {
    if id.starts_with("shell.") && (scene == "sidebar" || s.menu.shell_submenu) { return MenuPlace::More; }
    if id == "rustyfiles" && s.menu.shell_submenu { return MenuPlace::More; }
    if matches!(scene, "file" | "folder") && !s.menu_show_all && matches!(id,
        "duplicate" | "lockers" | "permanent" | "shortcut" | "selection_folder" | "disk" | "drive" | "alias" | "exclude" | "shelf") {
        return MenuPlace::Shift;
    }
    MenuPlace::Main
}

fn effective_place(s: &Settings, scene: &str, layout: &MenuLayout, id: &str) -> MenuPlace {
    layout.places.get(id).copied().unwrap_or_else(|| default_place(s, scene, id))
}

fn set_visible(layout: &mut MenuLayout, id: &str, visible: bool, default: MenuPlace, position: MenuPlace) {
    if !visible {
        if let Some(previous) = layout.places.insert(id.to_owned(), MenuPlace::Hidden)
            && previous != MenuPlace::Hidden {
            layout.previous_places.insert(id.to_owned(), previous);
        }
        return;
    }
    // A command disabled globally needs an explicit position in this scene (#285).
    if let Some(previous) = layout.previous_places.remove(id).filter(|v| *v != MenuPlace::Hidden) {
        layout.places.insert(id.to_owned(), previous);
    } else if default == MenuPlace::Hidden {
        layout.places.insert(id.to_owned(), position);
    } else {
        layout.places.remove(id);
    }
}

fn place_name(place: MenuPlace) -> &'static str {
    match place {
        MenuPlace::Main => t!("Ana menü"),
        MenuPlace::More => t!("Diğer seçenekleri göster"),
        MenuPlace::Shift => t!("Yalnızca Shift"),
        MenuPlace::Hidden => t!("Gizli"),
    }
}

fn placement(p: &Palette, scene: &'static str, id: String, selected: Option<MenuPlace>, default: MenuPlace) -> AnyElement {
    let inherit = format!("{} · {}", t!("Varsayılan"), place_name(default));
    let current = selected.map_or_else(|| inherit.clone(), |v| place_name(v).to_string());
    select_box(format!("layout-{scene}-{id}"), p, current, move |_| {
        [None, Some(MenuPlace::Main), Some(MenuPlace::More), Some(MenuPlace::Shift)]
            .into_iter().filter(|place| place.is_some() || default != MenuPlace::Hidden).map(|place| {
                let key = id.clone();
                let name = place.map_or_else(|| inherit.clone(), |v| place_name(v).to_string());
                Choice::new(name, selected == place, move |_, cx| change(scene, cx, |l| {
                    l.previous_places.remove(&key);
                    if let Some(value) = place { l.places.insert(key.clone(), value); }
                    else { l.places.remove(&key); }
                }))
            }).collect()
    })
}

#[derive(Clone)]
struct Drag {
    scene: &'static str,
    quick: bool,
    id: String,
    title: String,
}
impl Render for Drag {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window);
        div().px_3().py_2().rounded(theme::RADIUS_SM).bg(p.tab_active).text_sm().text_color(p.text)
            .border_1().border_color(p.accent).shadow_md().child(self.title.clone())
    }
}

fn move_row(scene: &'static str, quick: bool, id: &str, target: &str, cx: &mut App) {
    let prefs = &cx.global::<Settings>().menu;
    let layout = prefs.layouts.get(scene).cloned().unwrap_or_default();
    let mut keys: Vec<_> = catalog(scene, quick, &layout, prefs).into_iter().map(|(id, _)| id).collect();
    let Some(from) = keys.iter().position(|k| k == id) else { return };
    let Some(to) = keys.iter().position(|k| k == target) else { return };
    if from == to { return; }
    let row = keys.remove(from);
    keys.insert(to, row);
    change(scene, cx, |l| if quick { l.quick_order = keys } else { l.order = keys });
}

fn edit_command(scene: &'static str, entry: Option<(String, MenuCommand)>, w: &mut Window, cx: &mut App) {
    let initial = entry.as_ref().map(|(_, cmd)| {
        let mut lines = vec![cmd.name.clone(), cmd.program.clone()];
        lines.extend(cmd.args.clone());
        lines.join("\n")
    }).unwrap_or_default();
    prompt::show_multiline(t!("Özel komut"), Some(t!("İlk satıra adı, ikinciye programın yolunu, ardından her satıra bir bağımsız değişken yazın. {path} ilk öğe, {paths} tüm öğeler, {dir} klasördür.").into()),
        Some((initial, "Notepad\nnotepad.exe\n{path}".into())), vec![
            Button::new(t!("Kaydet"), Kind::Primary, move |text, _, cx| {
                let text = text.unwrap_or_default();
                let mut lines = text.lines();
                let name = lines.next().unwrap_or_default().trim().to_owned();
                let program = lines.next().unwrap_or_default().trim().trim_matches('"').to_owned();
                if name.is_empty() || program.is_empty() { return Err(t!("Ad ve program yolu gerekli.").into()); }
                let cmd = MenuCommand { name, program, args: lines.map(str::to_string).collect() };
                change(scene, cx, |l| {
                    let key = entry.as_ref().map(|e| e.0.clone()).unwrap_or_else(|| unique("custom.", |id| l.commands.contains_key(id)));
                    l.commands.insert(key, cmd);
                });
                Ok(())
            }), Button::cancel()], w, cx);
}

fn unique(prefix: &str, used: impl Fn(&str) -> bool) -> String {
    (1..).map(|n| format!("{prefix}{n}")).find(|id| !used(id)).unwrap()
}

fn parse_layout(text: &str) -> Option<MenuLayout> {
    let value = serde_json::from_str::<serde_json::Value>(text).ok()?;
    let object = value.as_object()?;
    for key in ["quick_order", "order", "places", "commands"] {
        if !object.contains_key(key) { return None; }
    }
    let layout: MenuLayout = serde_json::from_value(value).ok()?;
    if layout.commands.iter().any(|(key, c)| !key.starts_with("custom.") || c.name.trim().is_empty() || c.program.trim().is_empty()) {
        return None;
    }
    for (order, quick) in [(&layout.order, false), (&layout.quick_order, true)] {
        let mut seen = HashSet::new();
        if order.iter().any(|id| id.is_empty() || quick != id.starts_with("quick.") || !seen.insert(id)) { return None; }
    }
    Some(layout)
}

fn import(scene: &'static str, w: &mut Window, cx: &mut App) {
    prompt::show_multiline(t!("Düzeni içe aktar"), Some(t!("Bu menünün düzenini değiştirmek için JSON yapıştırın. Kaydetmeden önce özel komutların program yollarını ve bağımsız değişkenlerini kontrol edin.").into()),
        Some((String::new(), "JSON".into())), vec![Button::new(t!("Kaydet"), Kind::Primary, move |text, _, cx| {
            let layout = parse_layout(&text.unwrap_or_default()).ok_or_else(|| t!("Geçersiz menü düzeni").to_string())?;
            change(scene, cx, |l| *l = layout);
            Ok(())
        }), Button::cancel()], w, cx);
}

fn preview(s: &Settings, scene: &'static str, shift: bool, w: &mut Window, cx: &mut App) {
    let layout = s.menu.layouts.get(scene).cloned().unwrap_or_default();
    let mut items = Vec::new();
    let mut buttons = Vec::new();
    let mut more = Vec::new();
    for quick in [true, false] {
        for (id, name) in catalog(scene, quick, &layout, &s.menu) {
            if id.starts_with('#') {
                items.push(Item::Separator);
                more.push(Item::Separator);
                continue;
            }
            let place = effective_place(s, scene, &layout, &id);
            if quick && (place == MenuPlace::Main || (shift && place == MenuPlace::Shift))
                && let Some((_, icon)) = crate::menu_layout::QUICK_ACTIONS.iter().find(|(key, _)| *key == id) {
                buttons.push(fluent_menu::Quick::new(*icon, name, true, |_, _| {}));
                continue;
            }
            let row = Item::action(name, MenuIcon::None, |_, _| {});
            match place {
                MenuPlace::Main => items.push(row),
                MenuPlace::Shift if shift => items.push(row),
                MenuPlace::More => more.push(row),
                _ => {}
            }
        }
    }
    let more = fluent_menu::without_stray_separators(more);
    if !more.is_empty() { items.push(Item::sub(t!("Diğer seçenekleri göster"), MenuIcon::Lucide(L::Ellipsis), more)); }
    let mut items = fluent_menu::without_stray_separators(items);
    if items.is_empty() && buttons.is_empty() { items.push(Item::action(t!("Komut yok"), MenuIcon::None, |_, _| {}).enabled(false)); }
    fluent_menu::show(Menu { quick: buttons, items }, w.mouse_position(), w, cx);
}

fn filtered_entries(s: &Settings, scene: &str, quick: bool, layout: &MenuLayout, query: &str, visible_only: bool) -> Vec<(String, String)> {
    let mut entries = catalog(scene, quick, layout, &s.menu);
    if !query.is_empty() {
        entries.retain(|(id, title)| title.to_lowercase().contains(query) || id.to_lowercase().contains(query));
    }
    if visible_only {
        let mut after_separator = true;
        entries.retain(|(id, _)| {
            if id.starts_with('#') {
                if after_separator { return false; }
                after_separator = true;
                return true;
            }
            if effective_place(s, scene, layout, id) == MenuPlace::Hidden { return false; }
            after_separator = false;
            true
        });
        if entries.last().is_some_and(|(id, _)| id.starts_with('#')) { entries.pop(); }
    }
    entries
}

fn rows(p: &Palette, s: &Settings, scene: &'static str, quick: bool, layout: &MenuLayout, entries: &[(String, String)]) -> Vec<AnyElement> {
    let mut rows = Vec::new();
    for (i, (key, title)) in entries.iter().enumerate() {
        let default = default_place(s, scene, key);
        let visible = layout.places.get(key).copied().unwrap_or(default) != MenuPlace::Hidden;
        let position = default_position(s, scene, key);
        let accent = p.accent;
        let hover = p.hover;
        let id = key.clone();
        let drag = Drag { scene, quick, id: id.clone(), title: title.clone() };
        let mut row = h_flex().id(SharedString::from(format!("layout-row-{key}"))).w_full().min_h(px(40.)).px_2().gap_1()
            .items_center().flex_wrap().rounded(theme::RADIUS_SM).hover(move |r| r.bg(hover))
            .drag_over::<Drag>(move |r, _, _, _| r.border_t_2().border_color(accent))
            .on_drop(move |d: &Drag, _, cx| {
                if d.scene == scene && d.quick == quick { move_row(scene, quick, &d.id, &id, cx); }
            })
            .child(if key.starts_with('#') {
                div().w(px(40.)).into_any_element()
            } else {
                let id = key.clone();
                switch_track(SharedString::from(format!("layout-visible-{scene}-{key}")), p, visible, move |_, cx| {
                    change(scene, cx, |l| set_visible(l, &id, !visible, default, position));
                })
            })
            .child(h_flex().id(SharedString::from(format!("layout-grip-{key}"))).flex_1().min_w(px(115.)).items_center().gap_2()
                .cursor_move().on_drag(drag, |d: &Drag, _, _, cx| cx.new(|_| d.clone()))
                .child(Icon::new(L::MoveVertical).size(px(15.)).text_color(p.text_secondary))
                .when(key.starts_with("shell."), |r| r.child(Icon::new(L::AppWindow).size(px(14.)).text_color(accent)))
                .child(div().text_sm().when(!visible, |r| r.text_color(p.text_secondary)).child(title.clone())));
        for (icon, tip, target) in [(L::ArrowUp, t!("Yukarı taşı"), i.checked_sub(1)), (L::ArrowDown, t!("Aşağı taşı"), Some(i + 1))] {
            if let Some((other, _)) = target.and_then(|n| entries.get(n)) {
                let (id, other) = (key.clone(), other.clone());
                row = row.child(icon_button(SharedString::from(format!("layout-move-{key}-{other}")), p, icon, tip,
                    move |_, cx| move_row(scene, quick, &id, &other, cx)));
            }
        }
        if key.starts_with("shell.") {
            let id = key.clone();
            row = row.child(icon_button(SharedString::from(format!("layout-pin-{key}")), p, L::Pin, t!("Sabitle"), move |_, cx| {
                let prefs = &cx.global::<Settings>().menu;
                let layout = prefs.layouts.get(scene).cloned().unwrap_or_default();
                let mut keys: Vec<_> = catalog(scene, false, &layout, prefs).into_iter().map(|(k, _)| k).filter(|k| k != &id).collect();
                keys.insert(0, id.clone());
                change(scene, cx, |l| {
                    l.order = keys;
                    l.previous_places.remove(&id);
                    l.places.insert(id.clone(), MenuPlace::Main);
                });
            }));
        }
        if let Some(cmd) = layout.commands.get(key) {
            let entry = (key.clone(), cmd.clone());
            row = row.child(icon_button(SharedString::from(format!("layout-edit-{key}")), p, L::PencilLine, t!("Düzenle"),
                move |w, cx| edit_command(scene, Some(entry.clone()), w, cx)));
        }
        if key.starts_with('#') || layout.commands.contains_key(key) {
            let id = key.clone();
            row = row.child(icon_button(SharedString::from(format!("layout-delete-{key}")), p, L::Trash, t!("Sil"), move |_, cx| {
                let prefs = &cx.global::<Settings>().menu;
                let layout = prefs.layouts.get(scene).cloned().unwrap_or_default();
                let keys = catalog(scene, false, &layout, prefs).into_iter().map(|(k, _)| k).filter(|k| k != &id).collect();
                change(scene, cx, |l| {
                    l.order = keys;
                    l.commands.remove(&id);
                    l.previous_places.remove(&id);
                    l.places.remove(&id);
                });
            }));
        }
        if key.starts_with('#') {
            row = row.child(div().h(px(1.)).w(px(180.)).bg(p.border));
        } else if visible {
            row = row.child(placement(p, scene, key.clone(), layout.places.get(key).copied(), default));
        } else {
            let previous = layout.previous_places.get(key).copied().unwrap_or(position);
            row = row.child(div().w(px(180.)).px_3().text_sm().text_color(p.text_secondary).child(place_name(previous)));
        }
        rows.push(row.into_any_element());
    }
    rows
}

pub(super) fn editor(p: &Palette, s: &Settings, cx: &mut App) -> AnyElement {
    let editor = cx.try_global::<Editor>();
    let index = editor.map_or(0, |e| e.scene);
    let visible_only = editor.is_some_and(|e| e.visible_only);
    let (scene, title) = scenes()[index];
    let search = editor.and_then(|e| e.search.clone());
    let query = search.as_ref().map(|e| e.read(cx).value().trim().to_lowercase()).unwrap_or_default();
    expander("menu-layout", p, L::Rows3, t!("Menü düzenleyici"), Some(t!("Komutları sürükleyin veya oklarla taşıyın. Buradaki seçimler genel ayarlardan önce gelir.")), None, || {
        if collecting() || search.is_none() { return Vec::new(); }
        let layout = s.menu.layouts.get(scene).cloned().unwrap_or_default();
        let select = select_box("menu-layout-scene", p, title, move |_| {
            scenes().into_iter().enumerate().map(|(i, (_, name))| Choice::new(name, index == i, move |_, cx| {
                cx.global_mut::<Editor>().scene = i;
                cx.refresh_windows();
            })).collect()
        });
        let mut panel = v_flex().px_3().py_2().gap_2().child(h_flex().flex_wrap().items_center().gap_2().child(select)
            .when_some(search, |r, e| r.child(div().flex_1().min_w(px(130.)).child(crate::text_menu::search(&e, p))))
            .child(button("menu-preview", p, t!("Önizleme"), move |w, cx| preview(&cx.global::<Settings>().clone(), scene, false, w, cx)))
            .child(button("menu-preview-shift", p, "Shift", move |w, cx| preview(&cx.global::<Settings>().clone(), scene, true, w, cx))));
        let json = serde_json::to_string_pretty(&layout).unwrap_or_default();
        panel = panel.child(h_flex().flex_wrap().gap_2()
            .child(button("menu-add", p, t!("Özel komut"), move |w, cx| edit_command(scene, None, w, cx)))
            .child(button("menu-separator", p, t!("Ayırıcı ekle"), move |_, cx| {
                let prefs = &cx.global::<Settings>().menu;
                let layout = prefs.layouts.get(scene).cloned().unwrap_or_default();
                let mut keys: Vec<_> = catalog(scene, false, &layout, prefs).into_iter().map(|(id, _)| id).collect();
                let id = unique("#", |id| keys.iter().any(|k| k == id));
                keys.insert(1.min(keys.len()), id);
                change(scene, cx, |l| l.order = keys);
            }))
            .child(button("menu-export", p, t!("JSON kopyala"), move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(json.clone()))))
            .child(button("menu-import", p, t!("İçe aktar"), move |w, cx| import(scene, w, cx)))
            .child(button("menu-reset", p, t!("Sıfırla"), move |w, cx| {
                prompt::show(title, Some(t!("Bu menüdeki özel komutlar ve düzen silinsin mi?").into()), None,
                    vec![Button::new(t!("Sıfırla"), Kind::Danger, move |_, _, cx| {
                        settings::update(cx, |s| { s.menu.layouts.remove(scene); });
                        Ok(())
                    }), Button::cancel()], w, cx);
            })));
        panel = panel.child(div().text_xs().text_color(p.text_secondary).child(t!("Önizleme tüm olası komutları gösterir. Uygulama komutları ilk sağ tıklamadan sonra listelenir.")));
        panel = panel.child(h_flex().px_2().gap_2().items_center()
            .child(switch_track("menu-visible-only", p, visible_only, move |_, cx| {
                cx.global_mut::<Editor>().visible_only = !visible_only;
                cx.refresh_windows();
            }))
            .child(div().text_sm().child(t!("Yalnızca görünür komutları göster"))));
        let mut empty = true;
        for (quick, heading) in [(true, t!("Hızlı işlemler")), (false, t!("Menü komutları"))] {
            let entries = filtered_entries(s, scene, quick, &layout, &query, visible_only);
            let items = rows(p, s, scene, quick, &layout, &entries);
            if items.is_empty() { continue; }
            empty = false;
            panel = panel.child(div().pt_2().text_sm().font_weight(FontWeight::SEMIBOLD).child(heading))
                .child(v_flex().children(items));
        }
        if empty { panel = panel.child(div().text_sm().text_color(p.text_secondary).child(t!("Komut yok"))); }
        vec![panel.into_any_element()]
    }, cx)
}

#[cfg(test)]
mod tests {
    use super::{builtins, catalog, label, parse_layout, scenes, MenuCommand, MenuLayout, MenuPlace};
    use super::{default_place, default_position, effective_place, filtered_entries, set_visible};
    use crate::settings::{MenuPrefs, Settings};

    #[test]
    fn visibility_round_trips_explicit_and_inherited_positions() {
        use MenuPlace::*;
        for place in [None, Some(Main), Some(More), Some(Shift)] {
            let mut layout = MenuLayout::default();
            if let Some(value) = place { layout.places.insert("quick.copy".into(), value); }
            let original = layout.clone();
            set_visible(&mut layout, "quick.copy", false, Main, Main);
            assert_eq!(layout.places["quick.copy"], Hidden);
            let mut saved = parse_layout(&serde_json::to_string(&layout).unwrap()).unwrap();
            assert_eq!(toml::from_str::<MenuLayout>(&toml::to_string(&saved).unwrap()).unwrap(), layout);
            set_visible(&mut saved, "quick.copy", true, Main, Main);
            assert_eq!(saved, original);
        }
    }

    #[test]
    fn showing_legacy_hidden_commands_overrides_global_switches() {
        use MenuPlace::*;
        let mut s = Settings::default();
        s.menu.copy_path = false;
        s.menu.create_shortcut = false;
        s.menu_show_all = false;
        s.menu.shell_submenu = true;
        s.menu.hidden_commands.push("test".into());
        let mut layout = parse_layout(r#"{"order":[],"quick_order":[],"commands":{},"places":{"copy_path":"hidden"}}"#).unwrap();
        for (id, place) in [("copy_path", Main), ("shortcut", Shift), ("shell.test", More)] {
            assert_eq!(effective_place(&s, "file", &layout, id), Hidden);
            set_visible(&mut layout, id, true, default_place(&s, "file", id), default_position(&s, "file", id));
            assert_eq!(effective_place(&s, "file", &layout, id), place);
        }
    }

    #[test]
    fn visible_filter_keeps_shift_and_more_and_cleans_up_separators() {
        use MenuPlace::*;
        let mut s = Settings::default();
        s.menu.copy_path = false;
        s.menu.hidden_commands.push("test".into());
        let mut layout = MenuLayout::default();
        layout.order = ["#1", "open", "#2", "copy_path", "#3", "shell.test", "custom.1", "#4"].map(String::from).to_vec();
        layout.commands.insert("custom.1".into(), MenuCommand { name: "Demo".into(), program: "demo.exe".into(), args: vec![] });
        for (id, _) in catalog("file", false, &layout, &s.menu) {
            if !id.starts_with('#') && id != "copy_path" && id != "shell.test" { layout.places.insert(id, Hidden); }
        }
        assert!(filtered_entries(&s, "file", false, &layout, "", true).is_empty());
        layout.places.insert("open".into(), Shift);
        layout.places.insert("custom.1".into(), More);
        layout.places.insert("quick.copy".into(), Hidden);
        let ids = |quick, query, visible| filtered_entries(&s, "file", quick, &layout, query, visible)
            .into_iter().map(|(id, _)| id).collect::<Vec<_>>();
        assert_eq!(ids(false, "", true), ["open", "#2", "custom.1"]);
        assert_eq!(ids(false, "demo", true), ["custom.1"]);
        assert!(ids(true, "quick.copy", true).is_empty());
        assert_eq!(ids(true, "quick.copy", false), ["quick.copy"]);
        assert!(ids(false, "", false).starts_with(&layout.order));
    }

    #[test]
    fn every_scene_has_distinct_translated_commands() {
        for (scene, _) in scenes() {
            for quick in [true, false] {
                let keys = builtins(scene, quick).split_whitespace();
                let mut seen = std::collections::HashSet::new();
                for key in keys {
                    assert!(seen.insert(key));
                    assert!(key.starts_with('#') || !label(key).is_empty(), "{scene} {key}");
                }
            }
        }
    }

    #[test]
    fn old_settings_and_exported_layouts_round_trip() {
        let mut prefs: MenuPrefs = toml::from_str("copy_path = false").unwrap();
        assert!(prefs.layouts.is_empty());
        let layout = prefs.layouts.entry("folder".into()).or_default();
        layout.order = vec!["unknown".into(), "open".into()];
        layout.places.insert("shell.7-zip".into(), MenuPlace::More);
        layout.commands.insert("custom.1".into(), MenuCommand { name: "Demo".into(), program: "demo.exe".into(), args: vec!["{paths}".into()] });
        let exported = serde_json::to_string(layout).unwrap();
        assert_eq!(parse_layout(&exported).as_ref(), Some(&*layout));
        assert!(parse_layout("{}").is_none());
        assert!(parse_layout("invalid").is_none());
        let saved = toml::to_string(&prefs).unwrap();
        assert_eq!(toml::from_str::<MenuPrefs>(&saved).unwrap(), prefs);
        let layout: &MenuLayout = &prefs.layouts["folder"];
        let rows = catalog("folder", false, layout, &prefs);
        assert_eq!(rows[0].0, "unknown");
        assert_eq!(rows.iter().filter(|r| r.0 == "open").count(), 1);
        assert!(rows.iter().any(|r| r.0 == "terminal"));
        assert!(rows.iter().any(|r| r.0 == "shell.7-zip"));
    }
}
