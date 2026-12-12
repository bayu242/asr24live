//! asr24live-x11 — X11 hotkey grabbing and typing into the focused window.
//!
//! Rust port of Python `asr24live/x11input.py` (Phase 4 of the migration),
//! replacing `python-xlib` with `x11rb`:
//!
//! - [`hotkey`] — `XGrabKey` on the root window so the hotkey is consumed
//!   globally (other apps never see it), with CapsLock/NumLock grab variants
//!   and retries that ride out transient conflicts (Python `grab_hotkey`).
//! - [`typer`] — XTest fake key events type the transcript into whatever
//!   window has focus; characters missing from the current layout are typed
//!   by temporarily mapping them onto an unused keycode (xdotool-style,
//!   Python `Typer._type_via_scratch`).
//!
//! Requires an X11 session (Linux Mint default) — same scope as before: no
//! Wayland (migration plan risk 7).
//!
//! The HUD window helpers (work area, overlay hints, map state) live in
//! [`hud`] — Phase 5 delivered them; click-through itself came from
//! iced/winit's input-shape support rather than raw SHAPE calls here.

pub mod hotkey;
pub mod hud;
pub mod typer;

pub use hotkey::{
    drain_keypresses, grab, parse_hotkey, parse_spec, primary_keycode, resolve_keycode,
    ungrab, wait_readable, Hotkey, ParsedSpec, LOCK_VARIANTS,
};
pub use typer::{keysym_for_char, Typer};

use std::fmt;

/// Errors surfaced by this crate. [`Display`] reproduces the exact wording
/// Python raised (`ValueError`/`RuntimeError` messages appear verbatim in
/// `asr24live start`'s `failed to start: ERROR …` line).
#[derive(Debug)]
pub enum Error {
    /// Python `ValueError` from parsing the hotkey spec.
    Spec(String),
    /// Python `RuntimeError`: the hotkey is grabbed by another application.
    Grab {
        label: String,
        /// Error-class name, e.g. `BadAccess` (Python:
        /// `type(last_error).__name__`).
        kind: String,
    },
    /// X11 transport/protocol failure (connect, replies, I/O).
    X11(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Spec(msg) => f.write_str(msg),
            Error::Grab { label, kind } => write!(
                f,
                "hotkey {} is already grabbed by another application ({kind})",
                py_str(label)
            ),
            Error::X11(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for Error {}

impl From<x11rb::errors::ConnectError> for Error {
    fn from(e: x11rb::errors::ConnectError) -> Self {
        Error::X11(e.to_string())
    }
}

impl From<x11rb::errors::ConnectionError> for Error {
    fn from(e: x11rb::errors::ConnectionError) -> Self {
        Error::X11(e.to_string())
    }
}

impl From<x11rb::errors::ReplyError> for Error {
    fn from(e: x11rb::errors::ReplyError) -> Self {
        Error::X11(e.to_string())
    }
}

/// Python `repr()` for the strings that appear inside error messages
/// (`{spec!r}` etc.): single quotes with `\` and `'` escaped. Hotkey specs
/// are ASCII, so Python's unicode repr rules never diverge here.
///
/// Public: the daemon reproduces Python's `started (pid …) — hotkey
/// '{hotkey}'` line with the same quoting.
pub fn py_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            _ => out.push(c),
        }
    }
    out.push('\'');
    out
}

#[cfg(test)]
mod tests {
    use super::py_str;

    /// Python `repr("ctrl+shift+space")` → `'ctrl+shift+space'`.
    #[test]
    fn py_str_uses_single_quotes() {
        assert_eq!(py_str("ctrl+shift+space"), "'ctrl+shift+space'");
        assert_eq!(py_str("it's"), "'it\\'s'");
        assert_eq!(py_str("a\\b"), "'a\\\\b'");
        assert_eq!(py_str(""), "''");
    }
}
