//! One preview for both the sidebar and Settings (discussion #2411).
mod plan;

use std::{path::PathBuf, sync::{Arc, atomic::{AtomicBool, Ordering}}, time::Duration};
use gpui_kit::{*, component::{h_flex, v_flex}};
use rf_win::jumplists::quick_access;
use crate::{settings::{self, Settings}, settings_view::button, t, theme::Palette};
use plan::Preview;

pub fn open(window: &mut Window, cx: &mut App) {
    let display_id = window.display(cx).map(|d| d.id());
    let options = WindowOptions {
        display_id,
        window_bounds: Some(WindowBounds::centered(display_id, size(px(720.), px(640.)), cx)),
        window_min_size: Some(size(px(480.), px(360.))),
        ..Default::default()
    };
    let _ = cx.open_window(options, |window, cx| {
        window.set_window_title(t!("Sabitlenen klasörleri içe aktar"));
        cx.new(|cx| {
            let mut view = Import::default();
            view.load(None, cx);
            view
        })
    });
}

#[derive(Default)]
struct Import {
    original: Option<Vec<PathBuf>>,
    destination: Option<Vec<PathBuf>>,
    preview: Preview,
    manual: Option<Vec<PathBuf>>,
    replace: bool,
    confirming: bool,
    busy: bool,
    saving: bool,
    done: bool,
    final_order: Option<bool>,
    cancel: Option<FocusHandle>,
    focus_cancel: bool,
    cancelled: Arc<AtomicBool>,
    message: String,
}

impl Drop for Import {
    fn drop(&mut self) { self.cancelled.store(true, Ordering::Relaxed); }
}

fn inspect(original: Option<Vec<PathBuf>>, manual: Option<Vec<PathBuf>>, cancelled: Arc<AtomicBool>) -> Option<Preview> {
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let stopped = || cancelled.load(Ordering::Relaxed) || std::time::Instant::now() >= deadline;
    if stopped() { return None }
    let source = match manual { Some(paths) => paths, None => quick_access::read()? };
    let current = match original {
        Some(paths) => paths,
        None => rf_win::KnownFolder::PINNED_DEFAULTS.into_iter().map(|k| k.unverified_path()).collect::<Option<Vec<_>>>()?,
    };
    if current.len() > quick_access::LIMIT || source.len() > quick_access::LIMIT { return None }
    let result = Preview::inspect(current, source, |path| {
        if stopped() { None } else { quick_access::identity(path) }
    });
    (!stopped()).then_some(result)
}

impl Import {
    fn load(&mut self, manual: Option<Vec<PathBuf>>, cx: &mut Context<Self>) {
        self.original = cx.global::<Settings>().pinned.clone();
        self.manual = manual.clone();
        self.final_order = None;
        self.preview = Preview::default();
        self.replace = false;
        self.confirming = false;
        self.busy = true;
        self.message = t!("Klasörler okunuyor…").into();
        let has_local_list = self.original.is_some();
        let cancelled = self.cancelled.clone();
        let work = cx.background_spawn(async move {
            let destination = crate::settings_merge::pins_for_review(&settings::path()?, has_local_list).ok()?;
            let preview = inspect(destination.clone(), manual, cancelled)?;
            Some((destination, preview))
        });
        let timeout = cx.background_executor().timer(Duration::from_secs(12));
        cx.spawn(async move |this, cx| {
            let result = match futures::future::select(work, timeout).await {
                futures::future::Either::Left((result, _)) => result,
                _ => None,
            };
            let _ = this.update(cx, |v, cx| {
                v.busy = false;
                v.message = match result {
                    None => t!("Tüm sabitlenenler okunamadı. Yeniden deneyin veya klasörleri elle seçin.").into(),
                    Some((_, p)) if p.rows.is_empty() => t!("Sabitlenmiş klasör bulunamadı.").into(),
                    Some((destination, p)) => {
                        v.destination = destination;
                        v.preview = p;
                        if v.destination == v.original { String::new() } else {
                            t!("Sabitlenenler değişti. Kaydedilen son listeyi gözden geçirin.").into()
                        }
                    }
                };
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    fn choose(&mut self, cx: &mut Context<Self>) {
        self.busy = true;
        cx.notify();
        let (tx, rx) = futures::channel::oneshot::channel();
        rf_win::sta::run(move |owner| {
            let _ = tx.send(rf_win::dialogs::pick(owner, t!("Klasör seç…"), rf_win::dialogs::Pick::Folder));
        });
        cx.spawn(async move |this, cx| {
            let path = rx.await.ok().flatten();
            let _ = this.update(cx, |v, cx| {
                v.busy = false;
                if let Some(path) = path {
                    let mut paths = v.manual.clone().unwrap_or_default();
                    paths.push(path);
                    v.load(Some(paths), cx);
                }
                cx.notify();
            });
        }).detach();
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.done { return }
        let order = cx.global::<Settings>().preserve_pin_order;
        if self.final_order.is_some_and(|o| o != order) { return self.fail(cx) }
        let plan = self.preview.plan(self.replace, order);
        if !plan.enabled { return }
        if self.replace && !self.confirming {
            self.final_order = Some(order);
            self.confirming = true;
            self.focus_cancel = true;
            cx.notify();
            return;
        }
        self.busy = true;
        self.message = t!("Klasörler okunuyor…").into();
        cx.notify();
        let old = self.original.clone();
        let manual = self.manual.clone();
        let mut reviewed = self.preview.clone();
        for row in &mut reviewed.rows { row.selected = row.eligible(); }
        let destination = self.destination.clone();
        let expected = destination.clone();
        let cancelled = self.cancelled.clone();
        let work = cx.background_spawn(async move { inspect(expected, manual, cancelled) == Some(reviewed) });
        let timeout = cx.background_executor().timer(Duration::from_secs(12));
        cx.spawn(async move |this, cx| {
            let valid = matches!(futures::future::select(work, timeout).await, futures::future::Either::Left((true, _)));
            let ready = this.update(cx, |v, cx| {
                let s = cx.global::<Settings>();
                if !valid || s.pinned != old || s.preserve_pin_order != order {
                    v.fail(cx);
                    return false;
                }
                v.saving = true;
                cx.notify();
                true
            });
            if ready.ok() != Some(true) { return }
            let reserved = settings::next_pin_epoch();
            let next = plan.paths.clone();
            let before = old.clone();
            let saved = cx.background_spawn(async move { settings::import_pins(before, destination, &next, reserved) }).await;
            let mut applied = false;
            if let Some(epoch) = saved {
                applied = cx.update_global::<Settings, _>(|s, _| {
                    if s.pin_epoch >= epoch || s.pinned != old { return false }
                    s.pinned = Some(plan.paths);
                    s.pin_epoch = epoch;
                    true
                });
                cx.update(|cx| cx.refresh_windows());
            }
            let _ = this.update(cx, |v, cx| {
                if !applied { return v.fail(cx) }
                v.final_order = Some(order);
                v.done = true;
                v.busy = false;
                v.saving = false;
                v.message.clear();
                cx.notify();
            });
        }).detach();
    }

    fn fail(&mut self, cx: &mut Context<Self>) {
        self.final_order = None;
        self.preview = Preview::default();
        self.busy = false;
        self.saving = false;
        self.confirming = false;
        self.message = t!("Klasörler değişti veya kayıt başarısız oldu. Yenileyip tekrar gözden geçirin.").into();
        cx.notify();
    }
}

impl Render for Import {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window);
        let order = self.final_order.unwrap_or(cx.global::<Settings>().preserve_pin_order);
        let cancel = self.cancel.get_or_insert_with(|| cx.focus_handle().tab_stop(true)).clone();
        if std::mem::take(&mut self.focus_cancel) { window.focus(&cancel, cx); }
        let plan = self.preview.plan(self.replace, order);
        let view = cx.entity().downgrade();
        let action = |id: &'static str, label: &'static str, run: fn(&mut Self, &mut Context<Self>)| {
            let weak = view.clone();
            button(id, &p, label, move |_, cx| { let _ = weak.update(cx, run); })
        };
        let mut body = v_flex().id("pin-review").flex_1().min_h_0().overflow_y_scroll().gap_2()
            .child(if self.manual.is_some() { t!("Elle seçim") } else { t!("Dosya Gezgini · Hızlı erişim") })
            .child(self.message.clone());
        if !self.busy && !self.done && !self.confirming {
            body = body.child(h_flex().gap_2()
                .child(action("retry", t!("Gezgini yeniden dene"), |v,cx| v.load(None,cx)))
                .child(action("manual", t!("Klasör seç…"), Self::choose)));
            if !self.preview.rows.is_empty() {
                body = body.child(h_flex().gap_2()
                    .child(action("all", t!("Tümünü seç"), |v,cx| {
                        for row in &mut v.preview.rows { row.selected = row.eligible(); }
                        cx.notify();
                    }))
                    .child(action("none", t!("Seçimi kaldır"), |v,cx| {
                        for row in &mut v.preview.rows { row.selected = false; }
                        cx.notify();
                    })));
                for (i,row) in self.preview.rows.iter().enumerate() {
                    let reason = if row.duplicate { t!("Yinelenen") } else if !row.eligible() {
                        t!("Erişilemeyen veya güvenli olmayan konum")
                    } else if row.existing.is_some() { t!("Zaten sabitlenmiş") } else { "" };
                    let label = format!("{}  ·  {}  {}", row.path.file_name().unwrap_or_default().to_string_lossy(), row.path.display(), reason);
                    let check = div().id(("pin-choice", i)).role(Role::CheckBox).aria_label(label.clone())
                        .aria_toggled(row.selected.into()).child(format!("{} {label}", if row.selected { "☑" } else { "☐" }));
                    body = body.child(if row.eligible() {
                        check.tab_index(0).cursor_pointer().on_click(cx.listener(move |v,_,_,cx| {
                            let Some(r) = v.preview.rows.get_mut(i) else { return };
                            r.selected = !r.selected;
                            cx.notify();
                        }))
                    } else { check.text_color(p.text_secondary) });
                }
                body = body.child(t!("Rusty Files içinde sabitlediğiniz mevcut klasörlere ne olsun?"));
                for (replace,label) in [(false,t!("Mevcut sabitlenenlere ekle")), (true,t!("Mevcut sabitlenenleri değiştir"))] {
                    let checked = replace == self.replace;
                    body = body.child(div().id(label).tab_index(0).role(Role::RadioButton).aria_label(label)
                        .aria_toggled(checked.into()).cursor_pointer().child(format!("{} {label}", if checked { "◉" } else { "○" }))
                        .on_click(cx.listener(move |v,_,_,cx| { v.replace = replace; cx.notify(); })));
                }
                body = body.child(div().id("order").tab_index(0).role(Role::CheckBox).aria_toggled(order.into())
                    .child(format!("{} {}", if order { "☑" } else { "☐" }, t!("Kaynak sırasını koru")))
                    .on_click(move |_,_,cx| settings::update(cx, |s| s.preserve_pin_order = !order)));
            }
        }
        if !self.preview.rows.is_empty() && !self.busy {
            body = body.child(format!("{} {} · {} {} · {} {} · {} {} · {} {}", t!("Eklenen"), plan.added,
                t!("Korunan"), plan.paths.len()-plan.added, t!("Kaldırılan"), plan.removed.len(),
                t!("Atlanan"), plan.skipped, t!("Başarısız"), plan.failed));
            if self.replace && !self.done {
                body = body.child(div().text_color(p.danger).child(format!("{} {}. {}", t!("Kaldırılacak kısayol sayısı"),
                    plan.removed.len(), t!("Yalnızca Rusty Files kısayolları değişir. Klasörler ve Gezginde sabitlenenler korunur."))));
                for path in plan.removed { body = body.child(format!("− {}", path.display())); }
            }
            let old: std::collections::HashSet<_> = self.preview.current.iter().collect();
            for path in plan.paths { body = body.child(format!("{} {}", if old.contains(&path) { "=" } else { "+" }, path.display())); }
        }
        let mut footer = h_flex().gap_2();
        if !self.saving {
            footer = footer.child(div().id("cancel").track_focus(&cancel).role(Role::Button).px_4().py_2()
                .cursor_pointer().bg(p.hover).child(if self.done { t!("Kapat") } else { t!("İptal") })
                .on_click(|_,w,_| w.remove_window()));
        }
        if !self.done && !self.busy && plan.enabled {
            let label = if self.confirming { t!("Sabitlenenleri değiştir") } else if self.replace { t!("Kaldırılacakları incele…") } else { t!("Klasörleri ekle") };
            if self.confirming { footer = footer.child(div().flex_1()); }
            footer = footer.child(action(if self.confirming { "replace" } else { "review" }, label, Self::submit));
        }
        v_flex().size_full().p_4().gap_3().bg(p.card_bg).text_color(p.text).text_sm().child(body).child(footer)
    }
}
