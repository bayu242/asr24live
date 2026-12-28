//! asr24live-wayland — the Wayland backends (plan §5.2–§5.4,
//! `docs/wayland-support-plan.md`).
//!
//! One module per subsystem, mirroring `asr24live-x11`'s layout:
//!
//! - [`hotkey`] — tier 1: the XDG **GlobalShortcuts portal** listener
//!   (ashpd, one consent dialog at first bind, then silent
//!   `Activated` signals), plus the GNOME ≤46 **gsettings writer**
//!   fallback (tier 2).
//! - [`typer`] — text injection tiers: **libei/EIS** via the
//!   RemoteDesktop portal (`reis`), **`zwp_virtual_keyboard_v1`**
//!   (the wtype protocol, with a generated keymap so Unicode types
//!   without prompts), **ydotool** (uinput client subprocess) and the
//!   **clipboard** floor. [`typer::Typer`] is the facade the daemon
//!   drives; it opens the backend the plan picked and falls back down
//!   the tiers when one fails.
//! - [`overlay`] — the recording pill: tier 1 **wlr-layer-shell**
//!   surface (wlroots family + KDE; anchored top-right, click-through,
//!   no focus steal) and tier 2 **XWayland override-redirect** window
//!   (GNOME), both drawn by the shared [`pilldraw`] renderer so the
//!   two Wayland pills are pixel-identical by construction.
//!
//! Everything runs on plain threads with blocking APIs (the daemon has
//! no async runtime); the one async island — ashpd — is driven with
//! `smol::block_on` on its own thread, the same pattern as the tray.
//!
//! Fail-soft throughout: a backend that cannot start reports why and
//! the caller falls back (plan policy 4 — never crash because a
//! protocol is missing).

pub mod clipboard;
pub mod hotkey;
pub mod libei;
pub mod overlay;
pub mod pilldraw;
pub mod typer;
pub mod vkbd;
pub mod xwpill;
pub mod ydotool;

pub use overlay::{spawn_overlay, OverlayHandle, OverlayKind};
pub use typer::Typer;

/// Errors from these backends. Flat on purpose — the daemon surfaces
/// backend failures as text (`Could not type text: …`).
#[derive(Debug)]
pub enum Error {
    /// The backend could not be reached/started.
    Open(String),
    /// The backend was up but the operation failed.
    Failed(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Open(msg) => write!(f, "{msg}"),
            Error::Failed(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for Error {}
