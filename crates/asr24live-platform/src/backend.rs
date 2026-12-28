//! Runtime backend contracts (plan §4) — the seam the daemon and GUI
//! will route through as Phases 2–4 land.
//!
//! Phase 0 defines the shapes only, each modelled on the call site it
//! abstracts:
//!
//! - [`HotkeyBackend`] — the daemon loop's `wait_readable` +
//!   `drain_keypresses` pair (`asr24live-daemon/src/run.rs:162–177`);
//!   today's `XGrabKey` code adapts to it, the portal listener
//!   implements it in Phase 2.
//! - [`InjectorBackend`] — `Typer::type_text` (`run.rs:263`); XTest
//!   today, libei/vkbd/clipboard in Phase 3.
//! - [`OverlayBackend`] — the HUD show/hide + hint pump
//!   (`asr24live-gui/src/lib.rs:428–491`); EWMH today, layer-shell and
//!   the XWayland override-redirect pill in Phase 4.
//!
//! Deliberately minimal: nothing speculative — the shapes grow with the
//! real implementations, not ahead of them.

use std::fmt;

/// A hotkey firing. The UX is toggle (press, speak, press again), so a
/// single variant covers both worlds: an X11 `KeyPress` maps here, and
/// so does a portal `Activated` D-Bus signal (Phase 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HotkeyEvent {
    /// The hotkey was pressed — toggle recording.
    Activated,
}

/// Errors from any backend. One flat type on purpose: the daemon and
/// GUI already surface backend failures as text (`failed to start: …`).
#[derive(Clone, Debug)]
pub struct BackendError(pub String);

impl fmt::Display for BackendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for BackendError {}

/// Global-hotkey source. Implementations block in [`next_event`] until
/// the hotkey fires; the daemon's poll-timeout cadence (250 ms today)
/// stays an implementation detail inside the backend.
pub trait HotkeyBackend {
    fn next_event(&mut self) -> Result<HotkeyEvent, BackendError>;
}

/// Text-into-the-focused-window source. Unicode is the whole corpus —
/// the X11 scratch-keycode trick's test set carries over (Phase 3 exit).
pub trait InjectorBackend {
    fn type_text(&mut self, text: &str) -> Result<(), BackendError>;
}

/// The recording pill. `show` maps the surface on, `hide` maps it off —
/// winit must own the map decision on the X11 path (`gui/src/hud.rs:6–8`),
/// which is why this is an explicit pair and not a window-mode poke.
pub trait OverlayBackend {
    fn show(&mut self) -> Result<(), BackendError>;
    fn hide(&mut self);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backend_error_displays_its_message() {
        assert_eq!(
            BackendError("portal gone".into()).to_string(),
            "portal gone"
        );
    }
}
