//! A tab pulled out of its strip becomes a window that follows the pointer, and can be put into another window's strip, as in
//! browsers. Linux with Wayland: the compositor moves the window (`Window::start_window_drag`), which is the only way there, since
//! no program may know where its windows are on the screen.

use super::*;
use gpui::WindowDragEvent;

/// How far past the strip the pointer goes before the tab comes off.
const TEAR_MARGIN: f32 = 24.;

/// The tab goes from its strip after this long at the latest, should the new window's frames not come (it is covered, say).
const TEAR_WAIT_MS: u64 = 500;

/// The tab a running window drag holds.
pub(super) struct TornTab {
    location: Location,
    /// Where along the tab it is held and how long the tab is, on a strip or (`column`) in a column of tabs.
    column: bool,
    grab: f32,
    len: f32,
    /// The point of a window of its own that stays under the pointer: on the tab.
    grip: Point<Pixels>,
    bounds: Bounds<Pixels>,
    /// The window following the pointer; none while the tab is in a strip (or its window is still to be made).
    floating: Option<AnyWindowHandle>,
    docked: Option<(AnyWindowHandle, Entity<FolderView>)>,
    /// The strip the tab is still shown in while its window is on the way: without it nothing would be under the pointer until then.
    leaving: Option<(AnyWindowHandle, Entity<FolderView>)>,
}

impl Global for TornTab {}

fn strip_h() -> f32 {
    f32::from(theme::titlebar_h())
}

fn workspace_of(handle: AnyWindowHandle, cx: &App) -> Option<Entity<Workspace>> {
    cx.try_global::<OpenWorkspaces>()?.0.iter().find(|(h, _)| *h == handle)?.1.upgrade()
}

/// Makes the window that follows the pointer, once no window is borrowed. The tab goes from its strip when that window is on the screen.
fn float_torn_tab(cx: &mut App) {
    cx.defer(|cx| {
        let Some(torn) = cx.try_global::<TornTab>().filter(|t| t.floating.is_none() && t.docked.is_none()) else { return };
        let (location, grip, bounds, leaving) = (torn.location.clone(), torn.grip, torn.bounds, torn.leaving.clone());
        let Some((handle, _)) = crate::open_main_window_dragged(location, WindowBounds::Windowed(bounds), cx) else {
            // (the tab is still in its strip: nothing is lost)
            log::warn!("tab tear-off: no window could be made for the tab");
            return;
        };
        cx.global_mut::<TornTab>().floating = Some(handle);
        let gone = leaving.clone();
        let _ = handle.update(cx, |_, window, _| {
            window.attach_to_window_drag(grip);
            // the first frame is handed over after the first callback; the second comes when the compositor has shown it
            window.on_next_frame(move |window, _| window.on_next_frame(move |_, cx| tab_has_left(gone, cx)));
        });
        cx.spawn(async move |cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(TEAR_WAIT_MS)).await;
            let _ = cx.update(|cx| tab_has_left(leaving, cx));
        })
        .detach();
    });
}

/// The torn tab's window is there: the tab goes from the strip it came from, and the tabs behind it close the gap. Called twice (see
/// `float_torn_tab`), the second time for nothing.
fn tab_has_left(leaving: Option<(AnyWindowHandle, Entity<FolderView>)>, cx: &mut App) {
    let Some((handle, view)) = leaving else { return };
    cx.defer(move |cx| {
        if cx.try_global::<TornTab>().is_some_and(|t| t.leaving.as_ref().is_some_and(|(_, v)| *v == view)) {
            cx.global_mut::<TornTab>().leaving = None;
        }
        let Some(ws) = workspace_of(handle, cx) else { return };
        let _ = handle.update(cx, |_, window, cx| ws.update(cx, |ws, cx| ws.drop_torn_tab(view, window, cx)));
    });
}

/// The button is up: the tab stays where it is, in a strip or in its own window.
fn window_drag_ended(cx: &mut App) {
    if !cx.has_global::<TornTab>() {
        return;
    }
    let torn = cx.remove_global::<TornTab>();
    // (no window could be made: the tab stays in the strip it was to leave)
    let docked = torn.docked.or(torn.leaving.filter(|_| torn.floating.is_none()));
    if let Some((handle, _)) = docked {
        let ws = workspace_of(handle, cx);
        let _ = handle.update(cx, |_, window, cx| {
            window.activate_window();
            if let Some(ws) = ws {
                ws.update(cx, |ws, cx| {
                    ws.end_tab_slide(cx);
                    ws.focus_active(window, cx);
                });
            }
        });
    }
}

impl Workspace {
    /// Where the strip ends downwards, or the column to the right, as laid out: a window with its own frame has its shadow around
    /// it, so the tabs are not at the titlebar's height from the window's corner.
    fn tab_strip_end(&self, column: bool) -> (f32, Option<f32>) {
        let b = self.tab_scroll.bounds();
        (f32::from(b.bottom()), column.then(|| f32::from(b.right())))
    }

    /// Takes tab `ix` off into a window drag, if the pointer has left the strip and the system can do that.
    pub(super) fn tear_off_tab(&mut self, ix: usize, pointer: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !cfg!(target_os = "linux") || self.picker.is_some() || cx.has_global::<TornTab>() {
            return false;
        }
        let Some(slide) = self.tab_slide.as_ref() else { return false };
        let (column, grab) = (slide.column, slide.grab);
        let size = window.viewport_size();
        let (bottom, right) = self.tab_strip_end(column);
        if !crate::tab_slide::left_strip(
            (f32::from(pointer.x), f32::from(pointer.y)),
            (f32::from(size.width), f32::from(size.height)),
            bottom,
            right,
            TEAR_MARGIN,
        ) {
            return false;
        }
        let lens = self.tab_slide_lens(column);
        let Some((view, len)) = self.tabs.get(ix).map(|t| t.left.clone()).zip(lens.get(ix).copied()) else { return false };
        let location = view.read(cx).location().clone();
        if !window.start_window_drag(cx, window_drag_ended) {
            return false;
        }
        // the compositor has the pointer now: no release comes to this window
        cx.stop_active_drag(window);
        TAB_DRAGGED.store(-1, std::sync::atomic::Ordering::Relaxed);
        let first_tab = f32::from(rf_ui::tokens::caption::START) + TITLEBAR_LEAD + 4.;
        let grip = if column { point(px(40.), px(strip_h() + VTAB_ROW_H * 1.5)) } else { point(px(first_tab + grab), px(strip_h() * 0.5)) };
        // a window's only tab takes the window with it
        let alone = self.tabs.len() <= 1;
        let me = window.window_handle();
        cx.set_global(TornTab {
            location,
            column,
            grab,
            len,
            grip,
            bounds: window.bounds(),
            floating: alone.then_some(me),
            docked: None,
            leaving: (!alone).then_some((me, view)),
        });
        if alone {
            self.tab_slide = None;
            window.attach_to_window_drag(grip);
        } else {
            // (the drag is the compositor's now: nothing else ends the slide)
            if let Some(slide) = self.tab_slide.as_mut() {
                slide.external = true;
            }
            float_torn_tab(cx);
        }
        cx.notify();
        true
    }

    /// A window drag passes over this window: its tab goes into the strip while it is over it, and comes off again when it leaves.
    pub(super) fn window_drag_event(&mut self, event: WindowDragEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.picker.is_some() || !cx.has_global::<TornTab>() {
            return;
        }
        let me = window.window_handle();
        // the dragged window can hear of the drag before it is hung on the pointer: it must not take its own tab in
        // (and while its own window is on the way the tab is nowhere to be put)
        if cx.global::<TornTab>().floating == Some(me) || cx.global::<TornTab>().leaving.is_some() {
            return;
        }
        let docked = cx.global::<TornTab>().docked.clone();
        let here = docked.as_ref().filter(|(h, _)| *h == me).map(|(_, v)| v.clone());
        match event {
            WindowDragEvent::Moved(at) => {
                let pos = (f32::from(at.x), f32::from(at.y));
                let (bottom, right) = self.tab_strip_end(self.tab_column_w(cx).is_some());
                match here {
                    Some(view) => {
                        let size = window.viewport_size();
                        let size = (f32::from(size.width), f32::from(size.height));
                        if crate::tab_slide::left_strip(pos, size, bottom, right, TEAR_MARGIN) {
                            self.undock_tab(view, window, cx);
                        } else {
                            self.follow_docked_tab(view, at, window, cx);
                        }
                    }
                    None if docked.is_none() && crate::tab_slide::over_strip(pos, bottom, right) => self.dock_tab(at, window, cx),
                    None => {}
                }
            }
            WindowDragEvent::Left => {
                if let Some(view) = here {
                    self.undock_tab(view, window, cx);
                }
            }
            WindowDragEvent::Dropped(_) => {
                if here.is_some() {
                    self.end_tab_slide(cx);
                }
            }
        }
    }

    /// The held tab comes into this strip where the pointer is, and the window that carried it goes.
    fn dock_tab(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let torn = cx.global::<TornTab>();
        let (location, len) = (torn.location.clone(), if torn.column { None } else { Some(torn.len) });
        let mut widths = self.tab_widths.clone();
        let before = self.tabs.len();
        // (a second tab on the same folder is still the tab that was dragged)
        self.asked_new_tab = true;
        self.open_tab(location, window, cx);
        if self.tabs.len() <= before {
            return;
        }
        self.tab_anim = None;
        self.tab_slide = None;
        self.move_tab(self.active, before, window, cx);
        // Its width is known only once the strip is drawn: until then it is as wide as it was, so that this very frame has the tab
        // under the pointer and the others on their way to make room, as if it had been dragged here from the strip's end.
        widths.push(len.or(widths.last().copied()).unwrap_or(TAB_MIN_W));
        self.tab_widths = widths;
        // (`open_tab` left it in front, and `move_tab` keeps the front tab in front)
        let view = self.tabs[self.active].left.clone();
        self.follow_docked_tab(view.clone(), at, window, cx);
        let torn = cx.global_mut::<TornTab>();
        torn.docked = Some((window.window_handle(), view));
        if let Some(floating) = torn.floating.take() {
            let ws = workspace_of(floating, cx);
            cx.defer(move |cx| {
                let _ = floating.update(cx, |_, window, cx| {
                    if let Some(ws) = ws {
                        ws.update(cx, |ws, cx| {
                            ws.save_session(window, cx);
                            Self::release_preview_host(window);
                        });
                    }
                    window.remove_window();
                });
            });
        }
        cx.notify();
    }

    /// The docked tab slides with the pointer, as one dragged within its own strip does.
    fn follow_docked_tab(&mut self, view: Entity<FolderView>, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if self.tab_slide.is_none() {
            let column = self.tab_column_w(cx).is_some();
            let lens = self.tab_slide_lens(column);
            let Some(ix) = self.tabs.iter().position(|t| t.left == view).filter(|_| lens.len() == self.tabs.len()) else { return };
            let torn = cx.global::<TornTab>();
            // held where it was held before; between a strip and a column by its middle
            let grab = if torn.column == column { torn.grab.min(lens[ix]) } else { lens[ix] / 2. };
            let gap = if column { 4. } else { f32::from(rems(0.25).to_pixels(window.rem_size())) };
            let scroll = self.tab_scroll.offset();
            let strip = self.tab_scroll.bounds();
            let (origin, scroll0) = if column {
                (f32::from(strip.top() + scroll.y), f32::from(scroll.y))
            } else {
                (f32::from(strip.left() + scroll.x) + gap, f32::from(scroll.x))
            };
            self.tab_slide =
                Some(TabSlide { view, home: ix, column, grab, origin, scroll0, gap, offset: 0., shift: Default::default(), settle: None, external: true, _escape: None });
        }
        self.drag_tab_to(at, window, cx);
    }

    fn undock_tab(&mut self, view: Entity<FolderView>, window: &mut Window, cx: &mut Context<Self>) {
        let torn = cx.global_mut::<TornTab>();
        torn.docked = None;
        torn.leaving = Some((window.window_handle(), view));
        float_torn_tab(cx);
    }

    /// Takes the torn tab out of this strip, the tabs behind it gliding into the gap.
    fn drop_torn_tab(&mut self, view: Entity<FolderView>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self.tabs.iter().position(|t| t.left == view) else { return };
        let column = self.tab_column_w(cx).is_some();
        let gap = if column { 4. } else { f32::from(rems(0.25).to_pixels(window.rem_size())) };
        let shifts = crate::tab_slide::gap_shifts(&self.tab_slide_lens(column), gap, ix);
        self.release_tab(ix, window, cx);
        let shift = shifts.into_iter().filter_map(|(i, d)| Some((self.tabs.get(i)?.left.entity_id(), (d, tab_slide_serial())))).collect();
        self.tab_slide = Some(TabSlide { view, home: ix, column, grab: 0., origin: 0., scroll0: 0., gap, offset: 0., shift, settle: None, external: true, _escape: None });
        self.end_tab_slide(cx);
    }
}
