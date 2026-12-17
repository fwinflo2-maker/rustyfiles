//! The Metadata page of a file's Properties: everything a file says about itself and about where it came
//! from (its NTFS facts, the Zone.Identifier "downloaded from" stream, and what `rf_convert::metadata` reads inside it: EXIF and GPS,
//! XMP, IPTC, text chunks, a PDF's document info, an Office document's properties, audio tags), the items that give away a person,
//! a place or a device marked in orange, and a button that removes it all in one click (see `rf_win::meta::remove` for how the
//! original is kept safe: a checked copy takes its place, and the original goes to the Recycle Bin).
//!
//! Reading and removing run off the interface thread. [`remove_paths`] is also the file menu's "Remove metadata", for a selection.

use crate::t;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use gpui_kit::assets::IconName as L;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_core::format;
use rf_win::meta::{FileMeta, Item, Note, Removed, Section};

use crate::properties_view::card;
use crate::theme::{self, Palette};

const GREEN: u32 = 0x30D158;

/// The orange of a privacy-sensitive row (the palette has no warning colour): readable on both the dark and the light card.
fn amber(p: &Palette) -> Hsla {
    rgb(if p.dark { 0xFFB340 } else { 0x9D5D00 }).into()
}

enum State {
    Loading,
    Ready(Arc<FileMeta>),
    Failed(String),
}

pub struct MetaPanel {
    path: PathBuf,
    /// The Properties window may not change the file (`Lock::Shared`, `Lock::ReadOnly`): shown, never changed.
    locked: bool,
    state: State,
    busy: bool,
    /// The last removal's outcome: (it went well, what to say).
    message: Option<(bool, String)>,
    _task: Option<Task<()>>,
}

impl MetaPanel {
    pub fn new(path: PathBuf, locked: bool, cx: &mut Context<Self>) -> Self {
        let mut this = Self { path, locked, state: State::Loading, busy: false, message: None, _task: None };
        this.load(cx);
        this
    }

    /// Reads the file's metadata again (after a removal, or on "Refresh").
    pub fn load(&mut self, cx: &mut Context<Self>) {
        self.state = State::Loading;
        let path = self.path.clone();
        self._task = Some(cx.spawn(async move |this, cx| {
            let got = cx.background_spawn(async move { rf_win::meta::read(&path).map_err(|e| format!("{e:#}")) }).await;
            let _ = this.update(cx, |v, cx| {
                v.state = match got {
                    Ok(m) => State::Ready(Arc::new(m)),
                    Err(e) => State::Failed(e),
                };
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn remove(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.locked {
            return;
        }
        self.busy = true;
        self.message = None;
        let me = cx.entity().downgrade();
        remove_paths(
            vec![self.path.clone()],
            cx,
            Some(Box::new(move |results: Vec<(PathBuf, Result<Removed, String>)>, cx: &mut App| {
                let _ = me.update(cx, |v, cx| {
                    v.busy = false;
                    v.message = results.into_iter().next().map(|(_, r)| match r {
                        Ok(done) => (true, done_text(&done).to_string()),
                        Err(e) => (false, crate::i18n::td(&e)),
                    });
                    v.load(cx);
                });
            })),
        );
        cx.notify();
    }
}

/// What a removal did, in one sentence.
fn done_text(done: &Removed) -> &'static str {
    if done.rewritten {
        t!("Meta veriler kaldırıldı. Özgün dosya geri dönüşüm kutusunda.")
    } else if done.zone {
        t!("İndirme bilgisi kaldırıldı.")
    } else {
        t!("Kaldırılacak meta veri yok.")
    }
}

/// Called on the interface thread when [`remove_paths`] is over, with each file's outcome (cancelled files are not in it).
pub type Then = Box<dyn FnOnce(Vec<(PathBuf, Result<Removed, String>)>, &mut App)>;

/// Removes the metadata of `paths`, one file after another, as an operation of the Status Center (progress, Cancel). Folders in the
/// selection are passed over. The panes showing the files' folders and the Recycle Bin are read again once it is over.
pub fn remove_paths(paths: Vec<PathBuf>, cx: &mut App, then: Option<Then>) {
    if paths.is_empty() {
        return;
    }
    let what = if paths.len() == 1 { rf_core::history::display_name(&paths[0]) } else { crate::i18n::items(paths.len()) };
    let title = format!("{} {what}", t!("Meta veriler kaldırılıyor:"));
    let results: Arc<Mutex<Vec<(PathBuf, Result<Removed, String>)>>> = Arc::default();
    let touched = Arc::new(Mutex::new(rf_core::touched::Touched::default()));
    let (for_worker, for_done) = (results.clone(), results);
    let (touched_worker, touched_done) = (touched.clone(), touched);
    crate::status_center::start_with(
        cx,
        title,
        move |tracker| {
            let dirs: Vec<PathBuf> = paths.iter().filter_map(|p| p.parent().map(Path::to_path_buf)).collect();
            *touched_worker.lock().unwrap() = crate::status_center::within(&dirs);
            let n = paths.len() as u32;
            let mut failed: Vec<(String, String)> = Vec::new();
            for (i, path) in paths.iter().enumerate() {
                if tracker.cancel.load(std::sync::atomic::Ordering::Relaxed) {
                    return Ok(false);
                }
                let name = rf_core::history::display_name(path);
                (tracker.on_progress)(n, i as u32, Some(name.clone()));
                // (a folder in a mixed selection: nothing of its own to remove)
                if paths.len() > 1 && std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir()) {
                    continue;
                }
                // the Recycle Bin step reports to a tracker of its own: the card counts files, not the bin's one item
                let inner = Arc::new(rf_win::fileops::Tracker::new(Box::new(|_, _, _| {}), tracker.cancel.clone()));
                let r = rf_win::meta::remove(path, &inner).map_err(|e| format!("{e:#}"));
                if let Err(e) = &r {
                    log::warn!("remove metadata: {}: {e}", path.display());
                    failed.push((name, e.clone()));
                }
                for_worker.lock().unwrap().push((path.clone(), r));
            }
            (tracker.on_progress)(n, n, None);
            match failed.first() {
                Some((name, why)) if paths.len() == 1 => anyhow::bail!("{name}: {why}"),
                Some((name, why)) => anyhow::bail!(
                    "{}",
                    t!("{n} dosyanın meta verileri kaldırılamadı. İlki: {name}: {why}")
                        .replace("{n}", &failed.len().to_string())
                        .replace("{name}", name)
                        .replace("{why}", why)
                ),
                None => Ok(true),
            }
        },
        Some(Box::new(move |_, cx: &mut App| {
            let touched = std::mem::take(&mut *touched_done.lock().unwrap());
            crate::workspace::reread_touched(&touched, cx);
            crate::workspace::reload_bins(cx);
            let results = std::mem::take(&mut *for_done.lock().unwrap());
            if let Some(then) = then {
                then(results, cx);
            }
        })),
    );
}

/// A section's title on its card.
fn section_title(s: Section) -> &'static str {
    match s {
        Section::Exif => t!("Kamera ve çekim (EXIF)"),
        Section::Gps => t!("Konum (GPS)"),
        Section::Xmp => "XMP",
        Section::Iptc => "IPTC",
        Section::Comments => t!("Yorumlar ve metin"),
        Section::Document => t!("Belge bilgileri"),
        Section::Custom => t!("Özel özellikler"),
        Section::Tags => t!("Ses etiketleri"),
        Section::Other => t!("Diğer veriler"),
        Section::Kept => t!("Korunanlar"),
    }
}

/// The order of the cards: what gives most away first.
const ORDER: [Section; 9] =
    [Section::Gps, Section::Document, Section::Custom, Section::Exif, Section::Xmp, Section::Iptc, Section::Comments, Section::Tags, Section::Other];

fn zone_name(id: u32) -> String {
    let name = match id {
        0 => t!("Yerel bilgisayar"),
        1 => t!("Yerel ağ"),
        2 => t!("Güvenilen siteler"),
        3 => t!("İnternet"),
        4 => t!("Kısıtlı siteler"),
        _ => return id.to_string(),
    };
    format!("{id} ({name})")
}

/// Text with places a long value may wrap at (URLs, paths, long runs without a space): shown only, the copy button copies the value.
fn wrappable(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + s.len() / 8);
    let mut run = 0;
    for c in s.chars() {
        out.push(c);
        if c.is_whitespace() {
            run = 0;
        } else if matches!(c, '/' | '\\' | '&' | '?' | '=' | '_' | '-' | '.' | ',' | ';' | ':') {
            out.push('\u{200B}');
            run = 0;
        } else {
            run += 1;
            if run >= 32 {
                out.push('\u{200B}');
                run = 0;
            }
        }
    }
    out
}

fn attr_names(attrs: u32) -> String {
    let names: Vec<&str> = [
        (0x1, t!("Salt okunur")),
        (0x2, t!("Gizli")),
        (0x4, t!("Sistem")),
        (0x20, t!("Arşiv")),
        (0x400, t!("Bağlantı")),
        (0x40000 | 0x400000 | 0x1000, t!("Yalnızca çevrimiçi")),
    ]
    .into_iter()
    .filter(|(bit, _)| attrs & bit != 0)
    .map(|(_, n)| n)
    .collect();
    if names.is_empty() { "—".to_string() } else { names.join(", ") }
}

/// One row: the name (orange with a shield when it is privacy-sensitive), the value, and a copy button while the pointer is on it.
fn row(p: &Palette, id: String, key: String, value: String, sensitive: bool) -> AnyElement {
    let group = SharedString::from(format!("meta-row-{id}"));
    let copy = value.clone();
    let amber = amber(p);
    h_flex()
        .group(group.clone())
        .w_full()
        .gap_3()
        .items_start()
        .py(px(7.))
        .text_sm()
        .child(
            h_flex()
                .w(px(150.))
                .flex_shrink_0()
                .gap_1()
                .items_start()
                .when(sensitive, |d| {
                    d.child(
                        div()
                            .id(SharedString::from(format!("meta-row-{id}-mark")))
                            .pt(px(2.))
                            .flex_shrink_0()
                            .tooltip(|w, cx| gpui_kit::component::tooltip::Tooltip::new(t!("Gizlilik açısından hassas")).build(w, cx))
                            .child(Icon::new(L::ShieldAlert).size(px(13.)).text_color(amber)),
                    )
                })
                .child(div().flex_1().min_w_0().overflow_hidden().text_color(if sensitive { amber } else { p.text_secondary }).child(wrappable(&key))),
        )
        .child(div().flex_1().min_w_0().when(sensitive, |d| d.text_color(amber)).child(if value.is_empty() { "—".to_string() } else { wrappable(&value) }))
        .when(!copy.trim().is_empty(), |d| {
            d.child(
                div()
                    .id(SharedString::from(format!("meta-row-{id}-copy")))
                    .flex_shrink_0()
                    .p(px(3.))
                    .rounded(theme::RADIUS_SM)
                    .cursor_pointer()
                    .text_color(p.text_secondary)
                    .invisible()
                    .group_hover(group, |s| s.visible())
                    .hover(|s| s.bg(p.hover))
                    .tooltip(|w, cx| gpui_kit::component::tooltip::Tooltip::new(t!("Kopyala")).build(w, cx))
                    .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(copy.clone())))
                    .child(Icon::new(L::Copy).size(px(13.))),
            )
        })
        .into_any_element()
}

fn title(p: &Palette, text: String) -> AnyElement {
    div().pt_2().pb(px(2.)).text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.text_secondary).child(text).into_any_element()
}

fn line(p: &Palette, icon: L, color: Hsla, text: String) -> AnyElement {
    h_flex()
        .gap_2()
        .items_start()
        .py(px(5.))
        .text_sm()
        .child(div().pt(px(2.)).flex_shrink_0().child(Icon::new(icon).size(px(14.)).text_color(color)))
        .child(div().flex_1().min_w_0().text_color(p.text).child(text))
        .into_any_element()
}

fn note_text(n: &Note) -> String {
    match n {
        Note::PartlyRead => t!("Dosya büyük: yalnızca bir kısmı okundu.").to_string(),
        Note::Encrypted => t!("PDF şifreli: belge bilgileri kaldırılamaz.").to_string(),
        Note::Unreadable(why) => format!("{} {}", t!("Dosyanın içi okunamadı:"), crate::i18n::td(why)),
        Note::OlderRevisions => t!("Belge bilgilerinin eski sürümleri de dosyada; onlar da kaldırılır.").to_string(),
        Note::AuthorsInContent => t!("Yorumlarda ve izlenen değişikliklerde yazar adları belgenin içeriğidir: kalırlar.").to_string(),
        Note::MoreXmp(n) => format!("{} {n}", t!("Sayfaların ve resimlerin kendi XMP verileri de var; onlar da kaldırılır:")),
    }
}

impl MetaPanel {
    fn summary(&self, m: &FileMeta, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let green: Hsla = rgb(GREEN).into();
        let r = &m.embedded;
        let found = r.found();
        let count: usize = found.iter().map(|s| r.items(*s).len()).sum::<usize>() + m.zone.as_ref().map_or(0, |z| z.entries.len() + 1);
        let sensitive: usize = r.sections.iter().filter(|(s, _)| *s != Section::Kept).flat_map(|(_, i)| i).filter(|i| i.sensitive).count()
            + m.zone.as_ref().map_or(0, |z| z.entries.len());
        let can_clean = r.kind.is_some_and(|k| k.can_clean()) && !m.cloud_only && !r.notes.contains(&Note::Encrypted);
        let rewrites = can_clean && r.removable();
        let mut rows: Vec<AnyElement> = Vec::new();

        if count == 0 {
            rows.push(line(p, L::ShieldCheck, green, t!("Meta veri bulunamadı.").to_string()));
        } else {
            rows.push(line(p, L::Info, p.text_secondary, format!("{}: {count}", t!("Bulunan öğeler"))));
            if sensitive > 0 {
                rows.push(line(p, L::ShieldAlert, amber(p), format!("{}: {sensitive}", t!("Gizlilik açısından hassas"))));
                rows.push(div().pb_1().text_xs().text_color(p.text_secondary).child(t!("Turuncu satırlar bir kişiyi, bir yeri ya da bir cihazı ele verebilir.")).into_any_element());
            }
        }
        if let Some(k) = r.kind.filter(|k| !k.label().is_empty()) {
            rows.push(div().text_xs().text_color(p.text_secondary).child(format!("{}: {}", t!("Biçim"), k.label())).into_any_element());
        }

        // what the button does
        let mut gone: Vec<&str> = if rewrites { found.iter().map(|s| section_title(*s)).collect() } else { Vec::new() };
        if m.zone.is_some() {
            gone.push(t!("İndirme bilgisi"));
        }
        let mut says: Vec<String> = Vec::new();
        if !gone.is_empty() {
            says.push(format!("{}: {}", t!("Kaldırılacaklar"), gone.join(", ")));
        }
        let kept = r.items(Section::Kept);
        if rewrites && !kept.is_empty() {
            let names: Vec<String> = kept.iter().map(|i| crate::i18n::td(&i.key)).collect();
            says.push(format!("{}: {}", t!("Korunanlar"), names.join(", ")));
        }
        if rewrites {
            says.push(t!("Özgün dosya geri dönüşüm kutusuna gider; temizlenen kopya onun yerini alır.").to_string());
            says.push(t!("Değiştirilme zamanı temizleme zamanı olur.").to_string());
        } else if !can_clean && !m.cloud_only && !m.link {
            // a kind of file whose inside is not cleaned (or an encrypted PDF): say what the button can still do
            says.push(if m.zone.is_some() {
                t!("Bu dosya türünde yalnızca indirme bilgisi kaldırılabilir.").to_string()
            } else if !found.is_empty() {
                t!("Bu dosya türündeki meta veriler gösterilir ama kaldırılamaz.").to_string()
            } else {
                t!("Bu dosya türünde yalnızca indirme bilgisi kaldırılabilir; bu dosyada yok.").to_string()
            });
        }
        for s in says {
            rows.push(div().text_xs().text_color(p.text_secondary).child(s).into_any_element());
        }

        let removable = m.removable();
        let enabled = removable && !self.locked && !self.busy;
        let label = if self.busy { t!("Kaldırılıyor…") } else { t!("Meta verileri kaldır") };
        let button = h_flex()
            .id("meta-remove")
            .h(px(32.))
            .px_4()
            .gap_2()
            .items_center()
            .flex_shrink_0()
            .rounded(theme::RADIUS_SM)
            .text_sm()
            .when(enabled, |d| d.bg(p.accent).text_color(p.accent_text).cursor_pointer().hover(|s| s.opacity(0.9)).active(|s| s.opacity(0.8)))
            .when(!enabled, |d| d.bg(p.hover).text_color(p.text_tertiary))
            .child(Icon::new(L::Eraser).size(px(15.)))
            .child(label)
            .when(enabled, |d| d.on_click(cx.listener(|this, _, _, cx| this.remove(cx))));
        let refresh = h_flex()
            .id("meta-refresh")
            .gap_1p5()
            .items_center()
            .text_sm()
            .text_color(p.accent)
            .cursor_pointer()
            .hover(|s| s.opacity(0.8))
            .child(Icon::new(L::RefreshCw).size(px(14.)))
            .child(t!("Yenile"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.message = None;
                this.load(cx);
            }));
        let mut controls = v_flex().gap_2().py_2().child(h_flex().gap_4().items_center().flex_wrap().child(button).child(refresh));
        if self.locked && removable {
            controls = controls.child(div().text_xs().text_color(p.text_secondary).child(t!("Bu pencere kilitli: değişiklikler uygulanmaz")));
        }
        if let Some((ok, text)) = &self.message {
            controls = controls.child(line(p, if *ok { L::CircleCheck } else { L::TriangleAlert }, if *ok { green } else { p.danger }, text.clone()));
        }
        let mut top = v_flex().py_1().children(rows);
        top = top.child(controls);
        card(p, vec![top.into_any_element()])
    }
}

impl Render for MetaPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window);
        let m = match &self.state {
            State::Loading => {
                return v_flex().w_full().child(card(&p, vec![div().py_2().text_sm().text_color(p.text_secondary).child(t!("Yükleniyor…")).into_any_element()]));
            }
            State::Failed(e) => {
                let e = crate::i18n::td(e);
                return v_flex().w_full().child(card(&p, vec![line(&p, L::TriangleAlert, p.danger, e)]));
            }
            State::Ready(m) => m.clone(),
        };
        let mut cards: Vec<AnyElement> = vec![self.summary(&m, &p, cx)];

        // notes: a link, a cloud file, what the reader had to say
        let mut notes: Vec<String> = Vec::new();
        if m.link {
            notes.push(t!("Bu bir bağlantı: hedefi okunmaz ve değiştirilmez.").to_string());
        }
        if m.cloud_only {
            notes.push(t!("Dosya bu bilgisayarda değil (yalnızca çevrimiçi): indirilmesin diye içi okunmadı.").to_string());
        }
        notes.extend(m.embedded.notes.iter().map(note_text));
        if !notes.is_empty() {
            cards.push(card(&p, notes.into_iter().map(|n| line(&p, L::Info, p.text_secondary, n)).collect()));
        }

        // where it was downloaded from
        if let Some(z) = &m.zone {
            let mut rows = vec![title(&p, format!("{} (Zone.Identifier)", t!("İndirme bilgisi")))];
            if let Some(id) = z.zone_id {
                rows.push(row(&p, "zone-id".into(), t!("Güvenlik bölgesi").to_string(), zone_name(id), false));
            }
            for (i, (k, v)) in z.entries.iter().enumerate() {
                rows.push(row(&p, format!("zone-{i}"), k.clone(), v.clone(), true));
            }
            cards.push(card(&p, rows));
        }

        // what is inside, a card per section
        for s in ORDER {
            let items = m.embedded.items(s);
            if items.is_empty() {
                continue;
            }
            let mut rows = vec![title(&p, format!("{} ({})", section_title(s), items.len()))];
            rows.extend(items.iter().enumerate().map(|(i, it): (usize, &Item)| row(&p, format!("{s:?}-{i}"), crate::i18n::td(&it.key), it.value.clone(), it.sensitive)));
            cards.push(card(&p, rows));
        }
        let kept = m.embedded.items(Section::Kept);
        if !kept.is_empty() {
            let mut rows = vec![title(&p, section_title(Section::Kept).to_string())];
            rows.extend(kept.iter().enumerate().map(|(i, it)| row(&p, format!("kept-{i}"), crate::i18n::td(&it.key), it.value.clone(), false)));
            rows.push(div().py_1().text_xs().text_color(p.text_secondary).child(t!("Resmin aynı görünmesi için korunur.")).into_any_element());
            cards.push(card(&p, rows));
        }

        // the file system's own facts
        let mut fs = vec![
            title(&p, t!("Dosya sistemi").to_string()),
            row(&p, "fs-path".into(), t!("Yol").to_string(), self.path.display().to_string(), false),
            row(&p, "fs-size".into(), t!("Boyut").to_string(), format!("{} ({} B)", format::size(m.size), m.size), false),
        ];
        for (id, k, ms) in [("fs-c", t!("Oluşturulma"), m.created_ms), ("fs-m", t!("Değiştirilme"), m.modified_ms), ("fs-a", t!("Erişim"), m.accessed_ms)] {
            if ms > 0 {
                fs.push(row(&p, id.into(), k.to_string(), format::datetime_full(ms), false));
            }
        }
        fs.push(row(&p, "fs-attrs".into(), t!("Öznitelikler").to_string(), attr_names(m.attrs), false));
        if !m.streams.is_empty() {
            let list: Vec<String> = m.streams.iter().map(|(n, len)| format!("{n} ({})", format::size(*len))).collect();
            let zone_only = m.streams.iter().all(|(n, _)| n.eq_ignore_ascii_case("Zone.Identifier"));
            fs.push(row(&p, "fs-streams".into(), t!("Akışlar").to_string(), list.join(", "), !zone_only));
        }
        cards.push(card(&p, fs));

        v_flex().w_full().gap_4().children(cards)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn long_values_get_places_to_wrap_and_short_ones_do_not() {
        assert_eq!(super::wrappable("Canon EOS"), "Canon EOS");
        assert_eq!(super::wrappable("a/b"), "a/\u{200B}b");
        let long = "x".repeat(70);
        assert_eq!(super::wrappable(&long).matches('\u{200B}').count(), 2);
    }

    #[test]
    fn zones_are_named() {
        assert!(super::zone_name(3).starts_with("3 ("));
        assert_eq!(super::zone_name(9), "9");
    }
}
