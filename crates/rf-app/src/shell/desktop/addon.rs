//! The desktop item menu for add-ons (discussion 5618). A file window lends
//! its popup machinery only. Its location and selection are never consulted.
use std::{path::PathBuf, rc::Rc, sync::mpsc::Sender};
use futures::{StreamExt, channel::{mpsc, oneshot}};
use gpui::*;
use rf_core::desktop::items::Origin;
use rf_ui::IconName as L;
use rf_win::{addon_menu::Request, ctxmenu::{self, ShellTarget}};
use crate::{ctx_menu, fluent_menu::{self, Item, Menu, MenuIcon, MenuView, Pending, Quick, Sub}, settings::Settings, t};
use super::{menu_plan::{self, ItemCmd, ItemCtx, Kind, Row}, menus};

pub(crate) fn listen(primary: bool, cx: &mut App) {
    // A separate test/portable copy must never claim the installed copy's endpoint.
    let name = match std::env::var("RUSTYFILES_MENU_CHANNEL") {
        Ok(n) if !n.is_empty() && n.len() <= 64 && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') => n,
        Err(_) if primary && std::env::var_os("RUSTYFILES_CONFIG_DIR").is_none() && std::env::var_os("RUSTYFILES_INSTANCE").is_none() => "default".into(),
        _ => return,
    };
    let (tx, mut rx) = mpsc::unbounded();
    rf_win::addon_menu::serve(name, move |r| { let _ = tx.unbounded_send(r); });
    cx.spawn(async move |cx| {
        while let Some(r) = rx.next().await {
            cx.update(|cx| {
                if !present(&r, cx) { let _ = r.reply.send(b'F'); }
            });
        }
    }).detach();
}

struct TrayOwner(WindowId);
impl Global for TrayOwner {}

pub(crate) fn has_tray_owner(cx: &App) -> bool {
    cx.try_global::<TrayOwner>().is_some_and(|id| cx.windows().iter().any(|w| w.window_id() == id.0))
}

fn present(r: &Request, cx: &mut App) -> bool {
    let prefs = &cx.global::<Settings>().menu;
    if prefs.always_classic || (r.item.shift && prefs.shift_classic) || fluent_menu::in_window_menus() || fluent_menu::is_open(cx) { return false }
    let (work, x, y) = rf_win::look::win::menu_point(r.item.x, r.item.y);
    let Some(display) = cx.displays().into_iter().find(|d| {
        let p = d.visible_bounds().origin;
        (f32::from(p.x) - work[0]).abs() < 2. && (f32::from(p.y) - work[1]).abs() < 2.
    }) else { return false };
    if !r.current() || r.reply.send(b'A').is_err() { return false }
    // With only the tray running, lend the menu a hidden owner for the
    // lifetime of this request. Opening a browser would steal the user's focus.
    let owner = match crate::workspace::main_windows(cx).into_iter().next() {
        Some(w) => w,
        None => {
            let opts = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(point(px(x), px(y)), size(px(16.), px(16.))))),
                display_id: Some(display.id()), kind: WindowKind::PopUp, titlebar: None,
                show: false, focus: false, ..Default::default()
            };
            let Ok(w) = cx.open_window_sync(opts, |_, cx| cx.new(|_| gpui::EmptyView)) else { return false };
            cx.set_global(TrayOwner(w.window_id()));
            cx.spawn(async move |cx| {
                loop {
                    cx.background_executor().timer(std::time::Duration::from_millis(150)).await;
                    if !cx.update(|cx| fluent_menu::is_open_for(w.window_id(), cx)) { break }
                }
                let _ = w.update(cx, |_, window, _| window.remove_window());
            }).detach();
            w.into()
        }
    };
    let shown = owner.update(cx, |_, w, cx| {
        let menu = make_menu(r, cx);
        let tx = r.reply.clone();
        // The worker returns only the first answer. An action runs before this
        // completion signal, so a caller-owned command wins over dismissal.
        let done = Rc::new(move || { let _ = tx.send(b'-'); });
        fluent_menu::show_external(menu, point(px(x), px(y)), display.visible_bounds(), display.id(), done, w, cx)
    }).ok().flatten();
    let Some(view) = shown else { return false };
    log::debug!("add-on item menu opened");
    load(view.downgrade(), r.item.path.clone(), (r.item.x, r.item.y), cx);
    true
}

// Only the caller can rename inline or restore attributes of an item it manages.
// Dropping the last reply sender without a choice means dismissal, never fallback.
fn choice(reply: &Sender<u8>, code: u8) -> impl Fn(&mut Window, &mut App) + use<> {
    let tx = reply.clone();
    move |_, _| { let _ = tx.send(code); }
}

fn make_menu(r: &Request, cx: &App) -> Menu {
    let paths = vec![r.item.path.clone()];
    let kinds = [Kind::File { origin: Origin::User, dir: r.item.dir }];
    let prefs = &cx.global::<Settings>().menu;
    let ctx = ItemCtx { compress: prefs.compress, ..Default::default() };
    let q = menu_plan::item_quick(&kinds, ctx);
    let share = paths.clone();
    let quick = vec![
        Quick::new(L::Scissors, t!("Kes  (Ctrl+X)"), q.cut, choice(&r.reply, b'X')).key('t'),
        Quick::new(L::Copy, t!("Kopyala  (Ctrl+C)"), q.copy, choice(&r.reply, b'C')).key('c'),
        Quick::new(L::TextCursorInput, t!("Yeniden adlandır  (F2)"), q.rename, choice(&r.reply, b'R')).key('m'),
        Quick::new(L::Share2, t!("Paylaş"), true, move |w, cx| crate::share::open(crate::look::window::hwnd_of(w), share.clone(), cx)),
        Quick::new(L::Trash, t!("Sil  (Del)"), q.delete, choice(&r.reply, b'D')).key('d'),
    ];
    let items = menu_plan::item_menu(&kinds, ctx).into_iter().filter_map(|row| Some(match row {
        Row::Sep => Item::Separator,
        Row::More => Item::Sub { hint: None, mnemonic: None, label: t!("Diğer seçenekleri göster").into(),
            icon: MenuIcon::Lucide(L::Ellipsis), items: Sub::Pending { key: "more", fallback: None }, click: None },
        Row::Cmd(cmd, enabled) => {
            match cmd {
                ItemCmd::Open if !prefs.open => return None,
                ItemCmd::Properties if !prefs.properties => return None,
                ItemCmd::CopyPath if !prefs.copy_path => return None,
                ItemCmd::CreateShortcut if !prefs.create_shortcut => return None,
                _ => {}
            }
            let path = r.item.path.clone();
            let dir = r.item.dir;
            let tx = r.reply.clone();
            menus::item_row(cmd, &paths, cx, move |_, cx| {
                let p = path.clone();
                match cmd {
                    ItemCmd::Open if dir => { crate::open_main_window_in_front(Some(rf_core::Location::Path(p)), cx); }
                    ItemCmd::Open => { let _ = tx.send(b'O'); }
                    ItemCmd::OpenLocation => rf_win::sta::run(move |_| {
                        let target = ctxmenu::open_location(&p);
                        crate::dock::actions::run_rustyfiles(crate::dock::actions::show_in_folder_args(&target));
                    }),
                    ItemCmd::OpenWith => rf_win::sta::run(move |owner| { let _ = rf_win::shell::open_with_dialog(owner, &p); }),
                    ItemCmd::Properties => rf_win::sta::run(move |_| { let _ = rf_win::shell::properties(&p); }),
                    ItemCmd::CreateShortcut => ctx_menu::create_shortcuts(vec![p]),
                    ItemCmd::CopyPath => cx.write_to_clipboard(ClipboardItem::new_string(p.display().to_string())),
                    ItemCmd::Compress | ItemCmd::PinToDock | ItemCmd::EmptyBin => {}
                }
            }).enabled(enabled)
        }
    })).collect();
    Menu { quick, items }
}

// Match the file pane's extension preferences and the desktop's command filtering.
// A stalled shell extension never holds up the first paint.
fn load(view: WeakEntity<MenuView>, path: PathBuf, at: (i32, i32), cx: &mut App) {
    let (tx, rx) = oneshot::channel();
    let names = ctx_menu::variable_names(std::slice::from_ref(&path), path.parent().unwrap_or(&path));
    rf_win::sta::run_menu(move |owner| {
        let packages = ctx_menu::packaged_commands(rf_win::pkgverbs::for_items(std::slice::from_ref(&path), false));
        let result = ctxmenu::build(owner, &ShellTarget::One(path), false).ok();
        if let Err((Some((id, _)), _)) = tx.send((result, packages)) { ctxmenu::release(id); }
    });
    cx.spawn(async move |cx| {
        let Ok((result, packages)) = rx.await else { return };
        cx.update(move |cx| {
            let Some(view) = view.upgrade().filter(|v| fluent_menu::is_showing(v, cx)) else {
                if let Some((id, _)) = result { rf_win::sta::run_menu(move |_| ctxmenu::release(id)); }
                return;
            };
            let classic = if let Some((session, mut shell)) = result {
                shell.retain(|it| !menus::HIDDEN_VERBS.contains(&it.verb.to_ascii_lowercase().as_str()));
                // Keep the session until the last callback (including a deferred click) is gone.
                struct Session(u64);
                impl Drop for Session {
                    fn drop(&mut self) {
                        let id = self.0;
                        rf_win::sta::run_menu(move |_| ctxmenu::release(id));
                    }
                }
                let guard = Session(session);
                let invoke = Rc::new(move |id, _: &mut App| {
                    let _keep = &guard;
                    rf_win::sta::run_menu(move |owner| {
                        if let Err(e) = ctxmenu::invoke(owner, session, id, at) { log::warn!("add-on shell command: {e:#}"); }
                    });
                });
                let rows = menus::shell_rows(&menus::tidy(shell), cx, invoke);
                Pending::Ready(Rc::new(rows))
            } else { Pending::Failed };
            let prefs = &cx.global::<Settings>().menu;
            let more = ctx_menu::with_packaged(packages, classic, prefs, &names);
            let inline = !prefs.shell_submenu;
            view.update(cx, |m, cx| {
                m.set_pending("more", more, cx);
                if inline { m.inline_pending("more", cx); }
            });
        });
    }).detach();
}
