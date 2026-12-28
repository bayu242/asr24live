//! Overlay-HUD window helpers — the X half of Phase 5.
//!
//! iced/winit already provides what it can: a transparent, undecorated,
//! always-on-top window (`window::Settings`) and the click-through input
//! region (`window::enable_mouse_passthrough` → winit's
//! `set_cursor_hittest(false)` → XFixes empty input shape — the SHAPE
//! approach from the migration plan, delivered by the toolkit). This
//! module owns what the toolkit does not:
//!
//! - [`work_area`] — the panel-aware work area Python read from
//!   `QApplication.availableGeometry` (`_NET_WORKAREA`, full screen as
//!   fallback);
//! - [`window_position`] — Python's `_place` arithmetic:
//!   `work.right() - width - 14`, `work.top() + 10`;
//! - [`make_untouchable`] — never take focus (`WM_HINTS input=False` +
//!   `_NET_WM_STATE_NOT_FOCUSABLE`), stay out of the taskbar
//!   (`SKIP_TASKBAR` — Python's `Qt.Tool`) and sit above other windows
//!   (`ABOVE`, belt-and-braces behind iced's `Level::AlwaysOnTop`);
//! - [`configure_position`] / [`is_mapped`] — re-place the window on
//!   every show (Python's `_place`) and let tests observe map state.
//!
//! Note: show/hide itself must go through `iced::window::set_mode` —
//! winit's X11 backend unmaps any window its visibility state marks
//! hidden, so mapping behind its back does not stick (verified live).

use x11rb::connection::Connection;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ClientMessageEvent, ConfigureWindowAux, ConnectionExt as _, EventMask,
    MapState, PropMode, Window,
};
use x11rb::wrapper::ConnectionExt as _;

use crate::Error;

/// Distance from the work-area right edge (Python: `_place` used 14 px).
const MARGIN_RIGHT: i32 = 14;
/// Distance from the work-area top edge (Python: 10 px).
const MARGIN_TOP: i32 = 10;

/// The usable screen rectangle (panels excluded), in X pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkArea {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl WorkArea {
    pub fn right(&self) -> i32 {
        self.x + self.width as i32
    }

    pub fn top(&self) -> i32 {
        self.y
    }
}

/// The primary screen's usable rectangle, in X pixels.
///
/// Python used `QApplication.primaryScreen().availableGeometry()` — the
/// *primary* monitor minus panel struts. On X11 that is approximated as
/// the RandR primary monitor clipped to `_NET_WORKAREA` (which already
/// has all struts removed); each piece degrades gracefully when the
/// other is unavailable.
pub fn work_area<C: Connection>(conn: &C, screen_num: usize) -> WorkArea {
    let screen = &conn.setup().roots[screen_num];
    let full = WorkArea {
        x: 0,
        y: 0,
        width: screen.width_in_pixels as u32,
        height: screen.height_in_pixels as u32,
    };

    let primary = primary_monitor(conn, screen_num);
    let work = net_workarea(conn, screen_num);

    match (primary, work) {
        (Some(p), Some(w)) => intersect(&p, &w).unwrap_or(p),
        (Some(p), None) => p,
        (None, Some(w)) => w,
        (None, None) => full,
    }
}

/// The primary monitor's rectangle (RandR `get_monitors`, first monitor
/// as the fallback when none is flagged primary — Qt's rule too).
fn primary_monitor<C: Connection>(conn: &C, screen_num: usize) -> Option<WorkArea> {
    let root = conn.setup().roots[screen_num].root;
    let reply = conn.randr_get_monitors(root, true).ok()?.reply().ok()?;
    let monitors = &reply.monitors;
    let chosen = monitors
        .iter()
        .find(|m| m.primary)
        .or_else(|| monitors.first())?;
    Some(WorkArea {
        x: chosen.x as i32,
        y: chosen.y as i32,
        width: chosen.width as u32,
        height: chosen.height as u32,
    })
}

/// `_NET_WORKAREA` (first desktop): the strut-adjusted virtual desktop
/// rectangle Python's panels would be subtracted from.
fn net_workarea<C: Connection>(conn: &C, screen_num: usize) -> Option<WorkArea> {
    let root = conn.setup().roots[screen_num].root;
    let atom = conn
        .intern_atom(false, b"_NET_WORKAREA")
        .ok()?
        .reply()
        .ok()?
        .atom;
    let cookie = conn
        .get_property(false, root, atom, AtomEnum::ATOM, 0, 8)
        .ok()?;
    let prop = cookie.reply().ok()?;
    let mut words = prop.value32()?;
    let (x, y, w, h) = (words.next()?, words.next()?, words.next()?, words.next()?);
    (w > 0 && h > 0).then_some(WorkArea {
        x: x as i32,
        y: y as i32,
        width: w,
        height: h,
    })
}

/// Overlapping rectangle of two areas (`None` when disjoint).
fn intersect(a: &WorkArea, b: &WorkArea) -> Option<WorkArea> {
    let x = a.x.max(b.x);
    let y = a.y.max(b.y);
    let right = (a.x + a.width as i32).min(b.x + b.width as i32);
    let bottom = (a.y + a.height as i32).min(b.y + b.height as i32);
    (right > x && bottom > y).then_some(WorkArea {
        x,
        y,
        width: (right - x) as u32,
        height: (bottom - y) as u32,
    })
}

/// Top-left position for the HUD window: snug against the work area's
/// top-right corner (Python `Hud._place`).
pub fn window_position(area: &WorkArea, window_width: u32) -> (i32, i32) {
    (
        area.right() - window_width as i32 - MARGIN_RIGHT,
        area.top() + MARGIN_TOP,
    )
}

/// Mark the window as an overlay that must never disturb the session:
///
/// - `WM_HINTS` with `InputHint` + `input = False` — the window manager
///   must not give it the keyboard focus (Python:
///   `Qt.WindowDoesNotAcceptFocus`); set directly, works even before the
///   window is mapped;
/// - `_NET_WM_STATE` += `SKIP_TASKBAR` (Python `Qt.Tool`),
///   `NOT_FOCUSABLE` and `ABOVE` — sent as ClientMessages, which window
///   managers only honour for windows they already manage. Use
///   [`net_wm_state_has`] to confirm they landed.
pub fn make_untouchable<C: Connection>(
    conn: &C,
    win: Window,
    screen_num: usize,
) -> Result<(), Error> {
    let root = conn.setup().roots[screen_num].root;

    // ICCCM WM_HINTS: flags=InputHint(1), input=False, rest zeroed.
    const INPUT_HINT: u32 = 1;
    let hints = [INPUT_HINT, 0, 0, 0, 0, 0, 0, 0, 0];
    conn.change_property32(
        PropMode::REPLACE,
        win,
        AtomEnum::WM_HINTS,
        AtomEnum::WM_HINTS,
        &hints,
    )?;

    let state = intern(conn, b"_NET_WM_STATE")?;
    let skip_taskbar = intern(conn, b"_NET_WM_STATE_SKIP_TASKBAR")?;
    let not_focusable = intern(conn, b"_NET_WM_STATE_NOT_FOCUSABLE")?;
    let above = intern(conn, b"_NET_WM_STATE_ABOVE")?;

    // Two ClientMessages: each carries at most two state atoms. The
    // event's `window` field names the *client* window; the message is
    // addressed to the root (EWMH `_NET_WM_STATE` protocol).
    send_net_wm_state(conn, root, win, state, skip_taskbar, not_focusable)?;
    send_net_wm_state(conn, root, win, state, above, x11rb::NONE)?;
    Ok(())
}

/// Whether `win`'s `_NET_WM_STATE` contains `atom` — how callers confirm
/// the window manager processed the [`make_untouchable`] messages.
pub fn net_wm_state_has<C: Connection>(conn: &C, win: Window, atom: Atom) -> Result<bool, Error> {
    let state = intern(conn, b"_NET_WM_STATE")?;
    let cookie = conn.get_property(false, win, state, AtomEnum::ATOM, 0, 16)?;
    let prop = cookie.reply()?;
    Ok(prop
        .value32()
        .map(|mut v| v.any(|a| a == atom))
        .unwrap_or(false))
}

/// `map_window` + move — Python `QWidget.show()` (which also called
/// `_place()` first, hence the coordinates).
pub fn configure_position<C: Connection>(
    conn: &C,
    win: Window,
    x: i32,
    y: i32,
) -> Result<(), Error> {
    conn.configure_window(win, &ConfigureWindowAux::new().x(x).y(y))?;
    conn.flush()?;
    Ok(())
}

/// Whether the window is currently mapped (`MapState::VIEWABLE`).
pub fn is_mapped<C: Connection>(conn: &C, win: Window) -> Result<bool, Error> {
    let attrs = conn.get_window_attributes(win)?.reply()?;
    Ok(attrs.map_state == MapState::VIEWABLE)
}

fn intern<C: Connection>(conn: &C, name: &[u8]) -> Result<Atom, Error> {
    Ok(conn.intern_atom(false, name)?.reply()?.atom)
}

/// Send the EWMH `_NET_WM_STATE` ClientMessage (action ADD = 1, source
/// application = 1) for up to two state atoms.
fn send_net_wm_state<C: Connection>(
    conn: &C,
    root: Window,
    win: Window,
    state_atom: Atom,
    prop_a: Atom,
    prop_b: Atom,
) -> Result<(), Error> {
    const ADD: u32 = 1;
    const SOURCE_APPLICATION: u32 = 1;
    let event = ClientMessageEvent::new(
        32,
        win,        // the window the states apply to …
        state_atom, // … under the `_NET_WM_STATE` message type
        [ADD, prop_a, prop_b, SOURCE_APPLICATION, 0],
    );
    conn.send_event(
        false,
        root,
        EventMask::SUBSTRUCTURE_NOTIFY | EventMask::SUBSTRUCTURE_REDIRECT,
        event,
    )?;
    conn.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Python `_place`: `ag.right() - self.width() - 14`, `ag.top() + 10`.
    #[test]
    fn position_matches_python_place() {
        let area = WorkArea {
            x: 0,
            y: 27,
            width: 1920,
            height: 1053,
        };
        assert_eq!(window_position(&area, 420), (1920 - 420 - 14, 27 + 10));
        // Offset work areas (panel at the top-left) stay correct.
        let area = WorkArea {
            x: 100,
            y: 40,
            width: 800,
            height: 600,
        };
        assert_eq!(window_position(&area, 300), (100 + 800 - 300 - 14, 50));
    }

    #[test]
    fn work_area_edges() {
        let a = WorkArea {
            x: 10,
            y: 20,
            width: 100,
            height: 50,
        };
        assert_eq!(a.right(), 110);
        assert_eq!(a.top(), 20);
    }
}
