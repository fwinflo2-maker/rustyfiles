//! Where a dock panel goes and how it animates. The pure part of `rf-win/src/dock/panel.rs`; Linux window operations come later.

use super::layout::{DockEdge, Rect, px};

/// The gap between an island's visible glass and the panel above it, logical px.
pub const GAP: f32 = 8.0;

/// Opening and closing take this long (eased).
pub const ANIM_MS: u32 = 120;
/// The panel rises this far (logical px) while it opens and sinks the same while it closes.
pub const RISE_PX: f32 = 6.0;

pub const FOREGROUND_GRACE_MS: u64 = 1_200;

/// Which edge of its island a panel lines up with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

/// A panel's name. Only one panel is open at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PanelId(pub &'static str);

impl PanelId {
    pub const START: PanelId = PanelId("start");
    pub const CONTROL_CENTRE: PanelId = PanelId("control-centre");
}

/// The rectangle of a panel above an island's visible glass.
pub fn place(glass: Rect, size: (f32, f32), scale: f32, side: Side, work: Rect) -> Rect {
    let w = px(size.0, scale).clamp(1, work.width().max(1));
    let room = (glass.top - px(GAP, scale) - work.top).max(1);
    let h = px(size.1, scale).clamp(1, room);
    let bottom = glass.top - px(GAP, scale);
    let top = (bottom - h).max(work.top);
    let wanted = match side {
        Side::Left => glass.left,
        Side::Right => glass.right - w,
    };
    let left = wanted.clamp(work.left, (work.right - w).max(work.left));
    Rect::from_xywh(left, top, w, h)
}

pub fn place_on_edge(glass: Rect, size: (f32, f32), scale: f32, side: Side, work: Rect, edge: DockEdge) -> Rect {
    match edge {
        DockEdge::Bottom => place(glass, size, scale, side, work),
        DockEdge::Right => {
            let right = (glass.left - px(GAP, scale)).min(work.right).max(work.left + 1);
            let w = px(size.0, scale).clamp(1, right - work.left);
            let h = px(size.1, scale).clamp(1, work.height().max(1));
            let wanted = match side {
                Side::Left => glass.top,
                Side::Right => glass.bottom - h,
            };
            let top = wanted.clamp(work.top, (work.bottom - h).max(work.top));
            Rect::from_xywh(right - w, top, w, h)
        }
    }
}

pub fn centred_in(rect: Rect, work: Rect) -> Rect {
    let w = rect.width();
    let left = (work.left + (work.width() - w) / 2).clamp(work.left, (work.right - w).max(work.left));
    Rect::from_xywh(left, rect.top, w, rect.height())
}

pub fn clear_of_islands(panel: Rect, others: &[Rect], scale: f32, work: Rect, edge: DockEdge) -> Rect {
    let gap = px(GAP, scale);
    match edge {
        DockEdge::Bottom => {
            let bottom = others
                .iter()
                .filter(|o| o.width() > 0 && o.height() > 0 && o.left < panel.right && o.right > panel.left)
                .map(|o| o.top - gap)
                .fold(panel.bottom, i32::min)
                .max(work.top + 1);
            let top = (bottom - panel.height()).max(work.top);
            Rect::from_xywh(panel.left, top, panel.width(), (bottom - top).max(1))
        }
        DockEdge::Right => {
            let right = others
                .iter()
                .filter(|o| o.width() > 0 && o.height() > 0 && o.top < panel.bottom && o.bottom > panel.top)
                .map(|o| o.left - gap)
                .fold(panel.right, i32::min)
                .max(work.left + 1);
            let left = (right - panel.width()).max(work.left);
            Rect::from_xywh(left, panel.top, (right - left).max(1), panel.height())
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toggle {
    Open,
    Close,
    Switch,
}

pub fn toggle(open: Option<PanelId>, asked: PanelId) -> Toggle {
    match open {
        None => Toggle::Open,
        Some(o) if o == asked => Toggle::Close,
        Some(_) => Toggle::Switch,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseCause {
    Escape,
    ClickOutside,
    ForegroundLost,
    FullScreen,
    Button,
    Chosen,
    LayoutChanged,
    WindowClose,
}

impl CloseCause {
    pub fn restores_foreground(self) -> bool {
        matches!(self, CloseCause::Escape | CloseCause::Button | CloseCause::WindowClose)
    }
}

pub fn lost_foreground(panel: isize, foreground: isize, been_front: bool, since_open_ms: u64) -> bool {
    if foreground == 0 || foreground == panel {
        return false;
    }
    been_front || since_open_ms >= FOREGROUND_GRACE_MS
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub opacity: f32,
    pub drop_px: f32,
    pub done: bool,
}

pub fn frame(elapsed_ms: u32, opening: bool, animate: bool) -> Frame {
    if !animate || elapsed_ms >= ANIM_MS {
        return Frame { opacity: if opening { 1.0 } else { 0.0 }, drop_px: if opening { 0.0 } else { RISE_PX }, done: true };
    }
    let e = super::spring::curve(elapsed_ms as f32 / ANIM_MS as f32);
    if opening {
        Frame { opacity: e, drop_px: RISE_PX * (1.0 - e), done: false }
    } else {
        Frame { opacity: 1.0 - e, drop_px: RISE_PX * e, done: false }
    }
}

// Safe Linux stand-ins for the pointer/window calls; the window layer replaces them in Task 2/6.
pub fn any_button_down() -> bool { false }
pub fn cursor() -> Option<(i32, i32)> { None }
pub fn exists(_hwnd: isize) -> bool { false }
pub fn menu_like_styles(style: u32, ex_style: u32) -> bool {
    const WS_POPUP: u32 = 0x8000_0000;
    const WS_CAPTION: u32 = 0x00C0_0000;
    const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
    const WS_EX_APPWINDOW: u32 = 0x0004_0000;
    style & WS_CAPTION != WS_CAPTION && (style & WS_POPUP != 0 || ex_style & WS_EX_TOOLWINDOW != 0) && ex_style & WS_EX_APPWINDOW == 0
}
pub fn is_menu_like(_hwnd: isize) -> bool { false }
pub fn is_left_click_menu(_hwnd: isize) -> bool { false }
pub fn in_menu_mode(_hwnd: isize) -> bool { false }
pub fn is_minimized(_panel: isize) -> bool { false }
pub fn outside_click(was_down: bool, down: bool, cursor: (i32, i32), panel: Rect, keep: Rect) -> bool {
    down && !was_down && !panel.contains(cursor.0, cursor.1) && !keep.contains(cursor.0, cursor.1)
}
pub fn restore_to(previous: isize, foreground_now: isize, panel: isize, previous_exists: bool) -> Option<isize> {
    if previous == 0 || previous == panel || !previous_exists {
        return None;
    }
    (foreground_now == panel || foreground_now == 0).then_some(previous)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrontIs { Other, PanelSlot, Island }
pub const PREVIOUS_HINT_MS: u64 = 2_000;
pub fn previous_on_open(front: isize, whose: FrontIs, hint: Option<(isize, u64)>) -> Option<isize> {
    if let Some((window, age_ms)) = hint
        && age_ms <= PREVIOUS_HINT_MS
    {
        return Some(window);
    }
    match whose {
        FrontIs::Other => Some(front),
        FrontIs::PanelSlot => None,
        FrontIs::Island => Some(0),
    }
}
pub fn insets_from(_window: Rect, _client_origin: (i32, i32), _client_size: (i32, i32)) -> [i32; 4] { [0; 4] }
pub fn outer_for_client(client: Rect, _insets: [i32; 4]) -> Rect { client }
pub fn frame_insets(_hwnd: isize) -> [i32; 4] { [0; 4] }
pub fn client_origin_in_window(_hwnd: isize) -> (i32, i32) { (0, 0) }
pub fn show_at(_hwnd: isize, _r: Rect) -> bool { false }
pub fn reposition(_hwnd: isize, _r: Rect) -> bool { false }
pub fn prepare_panel_window(_hwnd: isize) {}
pub fn give_back(_hwnd: isize) {}
pub fn hide(_hwnd: isize) {}
pub const MENU_FRONT_GRACE_MS: u64 = 700;
pub fn menu_orphaned(outside: bool, front_is_ours: bool, open_ms: u64) -> bool {
    !front_is_ours && (outside || open_ms >= MENU_FRONT_GRACE_MS)
}
pub const MENU_WAIT_MS: u64 = 1_500;

/// What one look at the panel's hold for a program's own menu decides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldStep {
    /// The program has not taken the foreground yet: the panel stays.
    Waiting,
    /// The program's menu has the foreground (this window): the panel stays.
    Held(isize),
    /// The menu was up and is gone: the panel closes with it.
    MenuDone,
    /// The hold is over: the panel's usual rules apply again.
    Over,
}

/// The panel's hold for a program's own menu, one look at a time (pure).
pub fn menu_hold(panel: isize, foreground: isize, held: isize, waited_ms: u64, seen_menu: bool, in_menu: bool, moved_to_menu: bool) -> HoldStep {
    if held == 0 {
        if foreground == 0 || foreground == panel {
            return if waited_ms < MENU_WAIT_MS { HoldStep::Waiting } else { HoldStep::Over };
        }
        return HoldStep::Held(foreground);
    }
    if foreground == 0 {
        return HoldStep::Held(held);
    }
    if foreground != held {
        return if moved_to_menu && foreground != panel { HoldStep::Held(foreground) } else { HoldStep::Over };
    }
    if seen_menu && !in_menu { HoldStep::MenuDone } else { HoldStep::Held(held) }
}
