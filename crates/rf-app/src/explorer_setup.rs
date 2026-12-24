//! The optional file-manager preset. Individual settings stay independent (discussion 1729).

use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;

use gpui::*;
use rf_ui::{FluentBuilder as _, h_flex, v_flex};

use crate::settings_view::button;
use crate::settings::{self, Settings};
use crate::theme::Palette;
use crate::t;

use crate::settings::ExplorerSetupChanges as Changes;

    pub(crate) fn undo_for_uninstall() -> Changes {
        let Some((mut settings, file)) = Settings::load_followed() else { return Changes::default() };
        let before = settings.explorer_setup_changes;
        if !before.is_empty() {
            let (mut changes, _) = change_windows(before, true);
            settings.run_in_background = changes.set_background(settings.run_in_background, true);
            settings.explorer_setup_changes = changes;
            Settings::follow_file(file);
            settings.save();
        }
        before
    }

#[derive(Default)]
struct State {
    busy: bool,
    report: Option<Report>,
}

impl Global for State {}

struct Report {
    undo: bool,
    folder_failed: bool,
    startup_failed: bool,
    background_skipped: bool,
}

impl Report {
    fn text(&self) -> String {
        let failed = [
            (self.folder_failed, t!("Klasörler rustyfiles'ta açılsın")),
            (self.startup_failed, t!("Windows ile başlat")),
            (self.background_skipped, t!("Arka planda çalış")),
        ];
        if failed.iter().any(|(failed, _)| *failed) {
            let names = failed.iter().filter_map(|(failed, name)| failed.then_some(*name)).collect::<Vec<_>>().join(", ");
            return t!("Değiştirilemeyen ayarlar: {settings}").replace("{settings}", &names);
        }
        if self.undo { t!("Bu kurulumun yaptığı değişiklikler geri alındı.").into() } else { t!("Dosya yöneticisi kurulumu tamamlandı.").into() }
    }
}

pub(crate) fn busy(cx: &App) -> bool {
    cx.try_global::<State>().is_some_and(|s| s.busy)
}

fn begin(cx: &mut App) -> bool {
    if busy(cx) {
        return false;
    }
    cx.set_global(State { busy: true, report: None });
    cx.refresh_windows();
    true
}

fn exe() -> std::io::Result<PathBuf> {
    std::env::current_exe().map(|e| rf_win::package::launch_path(&e))
}

fn refresh_registrations() {
    crate::DEFAULT_FM.store(rf_win::default_fm::is_enabled(rf_win::default_fm::CLASSES), Relaxed);
    crate::suggest::read_slow_facts();
}

#[derive(Clone, Copy)]
pub(crate) enum Registration {
    Folders,
    TakeOver,
    Startup,
}

impl Registration {
    fn set(self, on: bool) -> anyhow::Result<()> {
        let classes = rf_win::default_fm::CLASSES;
        match self {
            Self::Startup => Ok(rf_win::dialogs::set_start_with_windows(&exe()?, on)?),
            Self::Folders if !on => rf_win::default_fm::disable(classes),
            Self::Folders | Self::TakeOver => {
                let exe = exe()?;
                let path = exe.to_string_lossy();
                rf_win::default_fm::enable(&path, classes)?;
                if matches!(self, Self::TakeOver) {
                    rf_win::default_fm::take_over_folders(&path, classes)?;
                }
                Ok(())
            }
        }
    }

    fn relinquish(self, changes: &mut Changes) {
        match self {
            Self::Folders | Self::TakeOver => changes.folders = 0,
            Self::Startup => changes.startup = false,
        }
    }
}

// A later explicit switch takes ownership of that setting, even if it is switched off and back on.
pub(crate) fn set_registration(which: Registration, on: bool, cx: &mut App) {
    if !begin(cx) {
        return;
    }
    cx.spawn(async move |cx| {
        let changed = cx.background_executor().spawn(async move {
            let result = which.set(on);
            if let Err(e) = &result {
                log::warn!("file manager integration: {e:#}");
            }
            refresh_registrations();
            result.is_ok()
        }).await;
        let _ = cx.update(|cx| {
            cx.set_global(State::default());
            if !matches!(which, Registration::Startup) {
                crate::shell::keylayer::file_manager_changed(crate::DEFAULT_FM.load(Relaxed), cx);
            }
            let before = cx.global::<Settings>().explorer_setup_changes;
            let mut after = before;
            if changed {
                which.relinquish(&mut after);
            }
            if before != after {
                settings::update(cx, |s| s.explorer_setup_changes = after);
            } else {
                cx.refresh_windows();
            }
        });
    }).detach();
}

fn change_windows(mut changes: Changes, undo: bool) -> (Changes, Report) {
    let (folders, startup) = match exe() {
        Ok(exe) => {
            let folders = if !undo || changes.folders != 0 {
                let (owned, result) = rf_win::default_fm::quick_setup(&exe.to_string_lossy(), rf_win::default_fm::CLASSES, changes.folders, undo);
                changes.folders = owned;
                result
            } else { Ok(()) };
            let startup = if !undo || changes.startup {
                let (owned, result) = rf_win::dialogs::quick_setup_start_with_windows(&exe, changes.startup, undo);
                changes.startup = owned;
                result
            } else { Ok(()) };
            refresh_registrations();
            (folders, startup)
        }
        Err(e) => {
            log::warn!("file manager setup executable: {e}");
            (Err(anyhow::anyhow!("executable unavailable")), Err(anyhow::anyhow!("executable unavailable")))
        }
    };
    if let Err(e) = &folders {
        log::warn!("file manager setup folders: {e:#}");
    }
    if let Err(e) = &startup {
        log::warn!("file manager setup startup: {e:#}");
    }
    (changes, Report { undo, folder_failed: folders.is_err(), startup_failed: startup.is_err(), background_skipped: false })
}

fn change(undo: bool, cx: &mut App) {
    if !begin(cx) {
        return;
    }
    let s = cx.global::<Settings>();
    let before = s.explorer_setup_changes;
    let background = s.run_in_background;
    cx.spawn(async move |cx| {
        let (mut changes, mut report) = cx.background_executor().spawn(async move { change_windows(before, undo) }).await;
        let _ = cx.update(|cx| {
            crate::shell::keylayer::file_manager_changed(crate::DEFAULT_FM.load(Relaxed), cx);
            let current = cx.global::<Settings>();
            let on = current.run_in_background;
            changes.background = current.explorer_setup_changes.background;
            // A settings import can finish while the registry work is running. It wins over the preset.
            report.background_skipped = on != background;
            let target = if report.background_skipped { on } else { changes.set_background(on, undo) };
            let needs_save = on != target || current.explorer_setup_changes != changes;
            cx.set_global(State { busy: false, report: Some(report) });
            if needs_save {
                settings::update(cx, |s| {
                    s.explorer_setup_changes = changes;
                    s.run_in_background = target;
                });
            } else {
                cx.refresh_windows();
            }
        });
    }).detach();
}

fn confirm(window: &mut Window, cx: &mut App) {
    let message = format!("{}\n\n• {}\n• {}\n• {}\n\n{}", t!("Bu kurulum yalnızca bu Windows kullanıcısı için şu seçenekleri açar:"),
        t!("Klasörler rustyfiles'ta açılsın"), t!("Arka planda çalış"), t!("Windows ile başlat"),
        t!("Masaüstü, görev çubuğu ve Başlat değişmez. Windows başlangıcı geciktirebilir veya engelleyebilir. Ayarlar › Uygulamalar › Başlangıç'tan kontrol edebilirsiniz."));
    let answer = crate::prompt::pick_rich(t!("Dosya Gezgini yerine rustyfiles kullan"), message, None,
        vec![(t!("Uygula").into(), crate::prompt::Kind::Primary), (t!("İptal").into(), crate::prompt::Kind::Normal)], window, cx);
    cx.spawn(async move |cx| {
        if answer.await == Ok(0) {
            let _ = cx.update(|cx| change(false, cx));
        }
    }).detach();
}

pub(crate) fn row(p: &Palette, cx: &App) -> AnyElement {
    let state = cx.try_global::<State>();
    let owned = cx.global::<Settings>().explorer_setup_changes;
    let mut row = v_flex().gap_1().py_2()
        .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(t!("Dosya Gezgini yerine rustyfiles kullan")))
        .child(div().text_xs().text_color(p.text_secondary).child(t!("Klasörleri ve Win+E'yi rustyfiles ile açar, pencere kapanınca çalışır ve oturum açınca başlar.")));
    if busy(cx) {
        return row.child(div().text_xs().child(t!("Ayarlar değiştiriliyor…"))).into_any_element();
    }
    let mut controls = h_flex().gap_2().flex_wrap().child(button("explorer-setup-apply", p, t!("Kurulumu başlat"), confirm));
    if !owned.is_empty() {
        controls = controls.child(button("explorer-setup-undo", p, t!("Kurulumu geri al"), |_, cx| change(true, cx)));
    }
    row = row.child(controls);
    if let Some(report) = state.and_then(|s| s.report.as_ref()) {
        row = row.child(div().text_xs().text_color(p.text_secondary).child(report.text()));
        if !report.undo && report.folder_failed {
            row = row.child(div().text_xs().text_color(p.text_secondary).child(t!("Klasörleri başka bir program açıyorsa, Ayarlar › Gelişmiş › Windows bütünleşmesi bölümünde seçiminizi onaylayın.")));
        }
    }
    row.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::Changes;

    #[test]
    fn preset_does_not_undo_background_that_was_already_on() {
        let mut changes = Changes::default();
        let on = changes.set_background(true, false);
        assert!(changes.set_background(on, true));
    }

    #[test]
    fn rerunning_preset_does_not_forget_background_it_enabled() {
        let mut changes = Changes::default();
        let on = changes.set_background(false, false);
        let on = changes.set_background(on, false);
        assert!(!changes.set_background(on, true));
        assert!(!changes.set_background(false, true));
    }
}
