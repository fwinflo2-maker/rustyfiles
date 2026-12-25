//! The island windows on Linux: X11 window properties (dock type, always on top, skip taskbar, placement, visibility and
//! struts) through a separate `x11rb` connection, plus the pure layer-shell placement helpers the Wayland window options use.
//! On Wayland the surface is a layer-shell surface made by the app; its window handle is 0 here and the calls are safe no-ops.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use anyhow::Context as _;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{AtomEnum, ConfigureWindowAux, ConnectionExt as _, PropMode, StackMode};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use super::layout::{DockEdge, Rect};

/// The band a monitor asks a window manager to keep free at its edges, device px from each screen edge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Struts {
    pub left: u32,
    pub right: u32,
    pub top: u32,
    pub bottom: u32,
}

/// The height of the bottom band a dock at `band_top` reserves on `monitor` (`0` when the band starts at or below the bottom).
pub fn bottom_strut_height(monitor: Rect, band_top: i32) -> u32 {
    (monitor.bottom - band_top).max(0) as u32
}

/// The bits of `gpui::layer_shell::Anchor` for a dock edge: the edge the dock stands on and the edge that places it along that
/// edge (top/left for the bottom dock; top/right for the right dock). Kept as bits so rf-linux does not depend on the UI crate.
pub fn layer_shell_anchor(edge: DockEdge) -> u32 {
    const TOP: u32 = 1;
    const BOTTOM: u32 = 2;
    const LEFT: u32 = 4;
    const RIGHT: u32 = 8;
    match edge {
        DockEdge::Bottom => BOTTOM | LEFT,
        DockEdge::Right => RIGHT | TOP,
    }
}

/// Margins in Wayland's CSS order (top, right, bottom, left) between the monitor's edges and `glass` on `edge`.
pub fn layer_shell_margins(glass: Rect, monitor: Rect, edge: DockEdge) -> (i32, i32, i32, i32) {
    match edge {
        DockEdge::Bottom => (0, 0, monitor.bottom - glass.bottom, glass.left - monitor.left),
        DockEdge::Right => (glass.top - monitor.top, monitor.right - glass.right, 0, 0),
    }
}

/// Extended style bits Windows adds to an island window; no meaning on Linux, kept for API parity.
pub const ISLAND_EX_ADD: u32 = 0;

pub fn island_ex_style(ex: u32) -> u32 {
    ex
}

pub fn island_reply(_msg: u32) -> Option<isize> {
    None
}

fn remembered_rects() -> std::sync::MutexGuard<'static, HashMap<isize, Rect>> {
    static RECTS: std::sync::OnceLock<Mutex<HashMap<isize, Rect>>> = std::sync::OnceLock::new();
    RECTS.get_or_init(|| Mutex::new(HashMap::new())).lock().unwrap_or_else(|p| p.into_inner())
}

pub fn remember(hwnd: isize, client: Rect) {
    remembered_rects().insert(hwnd, client);
}

pub fn remembered(hwnd: isize) -> Option<Rect> {
    remembered_rects().get(&hwnd).copied()
}

pub fn frameless_reply(_msg: u32, _frameless: bool) -> Option<isize> {
    None
}

fn x11_window(hwnd: isize) -> Option<u32> {
    (hwnd > 0 && hwnd <= u32::MAX as isize).then_some(hwnd as u32)
}

static X11: OnceLock<Mutex<Option<RustConnection>>> = OnceLock::new();

/// Runs `f` on the shared X11 connection (opened lazily on first use). A failed request drops the connection so the next call
/// reconnects instead of using a half-dead socket.
fn with_x11<T>(f: impl FnOnce(&RustConnection) -> anyhow::Result<T>) -> anyhow::Result<T> {
    if std::env::var_os("DISPLAY").is_none_or(|v| v.is_empty()) {
        anyhow::bail!("no X11 display");
    }
    let cell = X11.get_or_init(|| Mutex::new(None));
    let mut guard = cell.lock().unwrap_or_else(|p| p.into_inner());
    if guard.is_none() {
        let (conn, _) = x11rb::connect(None).context("cannot connect to the X11 display")?;
        *guard = Some(conn);
    }
    let result = {
        let conn = guard.as_ref().expect("just connected");
        f(conn)
    };
    if result.is_err() {
        *guard = None;
    }
    result
}

fn atom(conn: &RustConnection, name: &[u8]) -> anyhow::Result<u32> {
    let cookie = x11rb::protocol::xproto::intern_atom(conn, false, name).context("X11 intern_atom request")?;
    Ok(cookie.reply().context("X11 intern_atom reply")?.atom)
}

/// Writes the dock's current reservation to the X11 strut properties of `win` (zeros when no band is wanted).
fn apply_struts(conn: &RustConnection, win: u32) -> anyhow::Result<()> {
    let (want, edge) = super::system::reserved();
    let (strut, partial) = match (want, super::system::primary_monitor()) {
        (Some(thickness), Some(monitor)) if thickness > 0 => {
            let m = monitor.rect;
            let mut values = [0u32; 12];
            match edge {
                DockEdge::Bottom => {
                    let top = (m.bottom - thickness).max(m.top);
                    values[3] = bottom_strut_height(m, top).min(m.height().max(0) as u32);
                    values[10] = m.left.max(0) as u32;
                    values[11] = (m.right - 1).max(m.left).max(0) as u32;
                }
                DockEdge::Right => {
                    values[1] = thickness.max(0) as u32;
                    values[6] = m.top.max(0) as u32;
                    values[7] = (m.bottom - 1).max(m.top).max(0) as u32;
                }
            }
            (Struts { left: values[0], right: values[1], top: values[2], bottom: values[3] }, values)
        }
        _ => (Struts::default(), [0u32; 12]),
    };
    let partial_atom = atom(conn, b"_NET_WM_STRUT_PARTIAL")?;
    let strut_atom = atom(conn, b"_NET_WM_STRUT")?;
    conn.change_property32(PropMode::REPLACE, win, partial_atom, AtomEnum::CARDINAL, &partial).context("X11 _NET_WM_STRUT_PARTIAL")?;
    conn.change_property32(PropMode::REPLACE, win, strut_atom, AtomEnum::CARDINAL, &[strut.left, strut.right, strut.top, strut.bottom])
        .context("X11 _NET_WM_STRUT")?;
    Ok(())
}

pub fn make_island(hwnd: isize) -> anyhow::Result<()> {
    let Some(win) = x11_window(hwnd) else { return Ok(()) };
    with_x11(|conn| {
        let wm_type = atom(conn, b"_NET_WM_WINDOW_TYPE")?;
        let dock = atom(conn, b"_NET_WM_WINDOW_TYPE_DOCK")?;
        conn.change_property32(PropMode::REPLACE, win, wm_type, AtomEnum::ATOM, &[dock]).context("X11 _NET_WM_WINDOW_TYPE")?;
        let state = atom(conn, b"_NET_WM_STATE")?;
        let states = [atom(conn, b"_NET_WM_STATE_ABOVE")?, atom(conn, b"_NET_WM_STATE_SKIP_TASKBAR")?, atom(conn, b"_NET_WM_STATE_SKIP_PAGER")?];
        conn.change_property32(PropMode::REPLACE, win, state, AtomEnum::ATOM, &states).context("X11 _NET_WM_STATE")?;
        let net_name = atom(conn, b"_NET_WM_NAME")?;
        let utf8 = atom(conn, b"UTF8_STRING")?;
        conn.change_property8(PropMode::REPLACE, win, net_name, utf8, b"rustyfiles dock").context("X11 _NET_WM_NAME")?;
        conn.change_property8(PropMode::REPLACE, win, AtomEnum::WM_NAME, AtomEnum::STRING, b"rustyfiles dock").context("X11 WM_NAME")?;
        conn.change_property8(PropMode::REPLACE, win, AtomEnum::WM_CLASS, AtomEnum::STRING, b"rustyfiles\0RustyFiles\0").context("X11 WM_CLASS")?;
        let desktop = atom(conn, b"_NET_WM_DESKTOP")?;
        conn.change_property32(PropMode::REPLACE, win, desktop, AtomEnum::CARDINAL, &[0xFFFF_FFFF]).context("X11 _NET_WM_DESKTOP")?;
        conn.flush().context("X11 flush")?;
        Ok(())
    })
}

pub fn make_popup(hwnd: isize) -> anyhow::Result<()> {
    let _ = hwnd;
    Ok(())
}

pub fn make_click_through(hwnd: isize) -> anyhow::Result<()> {
    let _ = hwnd;
    Ok(())
}

pub fn place(hwnd: isize, r: Rect) -> bool {
    remember(hwnd, r);
    let Some(win) = x11_window(hwnd) else { return false };
    let result = with_x11(|conn| {
        let aux = ConfigureWindowAux {
            x: Some(r.left),
            y: Some(r.top),
            width: Some(r.width().max(1) as u32),
            height: Some(r.height().max(1) as u32),
            ..Default::default()
        };
        conn.configure_window(win, &aux).context("X11 ConfigureWindow")?;
        apply_struts(conn, win)?;
        conn.flush().context("X11 flush")?;
        Ok(())
    });
    match result {
        Ok(()) => true,
        Err(e) => {
            log::debug!("dock: cannot place X11 window {hwnd:#x}: {e:#}");
            false
        }
    }
}

pub fn raise(hwnd: isize) {
    let Some(win) = x11_window(hwnd) else { return };
    let _ = with_x11(|conn| {
        let aux = ConfigureWindowAux { stack_mode: Some(StackMode::ABOVE), ..Default::default() };
        conn.configure_window(win, &aux).context("X11 ConfigureWindow raise")?;
        conn.flush().context("X11 flush")?;
        Ok(())
    });
}

pub fn is_above(above: isize, below: isize) -> bool {
    let (Some(a), Some(b)) = (x11_window(above), x11_window(below)) else { return false };
    if a == b {
        return false;
    }
    with_x11(|conn| {
        let root = conn.setup().roots.first().context("X11 screen 0")?.root;
        let tree = conn.query_tree(root).context("X11 QueryTree")?.reply().context("X11 QueryTree reply")?;
        let pos = |w: u32| tree.children.iter().position(|&c| c == w);
        Ok(match (pos(a), pos(b)) {
            (Some(pa), Some(pb)) => pa > pb,
            _ => false,
        })
    })
    .unwrap_or(false)
}

pub fn set_visible(hwnd: isize, visible: bool) {
    let Some(win) = x11_window(hwnd) else { return };
    let result = with_x11(|conn| {
        if visible {
            conn.map_window(win).context("X11 MapWindow")?;
        } else {
            conn.unmap_window(win).context("X11 UnmapWindow")?;
        }
        conn.flush().context("X11 flush")?;
        Ok(())
    });
    if let Err(e) = result {
        log::debug!("dock: cannot {} X11 window {hwnd:#x}: {e:#}", if visible { "show" } else { "hide" });
    }
}

pub fn rect(hwnd: isize) -> Option<Rect> {
    remembered(hwnd)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dock::layout::DockEdge;

    #[test]
    fn the_band_height_follows_the_monitors_bottom_edge() {
        let monitor = Rect::new(0, 0, 1920, 1080);
        let glass = Rect::new(500, 1000, 900, 1060);
        assert_eq!(bottom_strut_height(monitor, glass.top), 80);
        assert_eq!(bottom_strut_height(monitor, 1080), 0);
        assert_eq!(bottom_strut_height(monitor, 1200), 0);
        assert_eq!(bottom_strut_height(monitor, 900), 180);
    }

    #[test]
    fn layer_shell_margins_are_css_order_around_the_monitor() {
        let monitor = Rect::new(0, 0, 1920, 1080);
        let glass = Rect::new(500, 1000, 900, 1060);
        assert_eq!(layer_shell_margins(glass, monitor, DockEdge::Bottom), (0, 0, 20, 500));
        let right = Rect::new(1700, 100, 1900, 800);
        assert_eq!(layer_shell_margins(right, monitor, DockEdge::Right), (100, 20, 0, 0));
    }

    #[test]
    fn the_layer_shell_anchor_names_the_docks_edge_and_its_along_edge() {
        // gpui::layer_shell::Anchor bits: TOP 1, BOTTOM 2, LEFT 4, RIGHT 8
        assert_eq!(layer_shell_anchor(DockEdge::Bottom), 2 | 4);
        assert_eq!(layer_shell_anchor(DockEdge::Right), 8 | 1);
    }

    #[test]
    fn the_remembered_rectangle_is_per_window() {
        remember(1, Rect::new(0, 0, 10, 10));
        remember(2, Rect::new(10, 10, 20, 20));
        assert_eq!(remembered(1), Some(Rect::new(0, 0, 10, 10)));
        assert_eq!(remembered(2), Some(Rect::new(10, 10, 20, 20)));
        assert_eq!(remembered(3), None);
    }
}
