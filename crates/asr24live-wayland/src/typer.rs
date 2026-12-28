//! Text injection into the focused window — the Wayland tiers
//! (plan §5.3, decision §8 Q2).
//!
//! [`Typer`] is the facade the daemon drives: it opens the backend the
//! [`asr24live_platform`] plan picked and, per policy 4, falls back
//! **down** the tiers when one cannot start:
//!
//! 1. [`libei`] — EIS via the RemoteDesktop portal (`reis`; one
//!    consent, restore-token cached in the state dir). Opt-in on
//!    GNOME (Q2), automatic where nothing else types (KDE 6+).
//! 2. [`vkbd`] — `zwp_virtual_keyboard_v1` with a generated keymap
//!    (full Unicode, silent — the wtype approach).
//! 3. [`ydotool`] — the uinput client subprocess (needs its user
//!    daemon + the `input` group; doctor explains).
//! 4. [`clipboard`] — transcript on the clipboard + notification
//!    ("ready to paste"). Always available; the GNOME default (Q2).
//!
//! XTest stays in `asr24live-x11` for X11 sessions — the daemon keeps
//! both facades side by side.

use std::fmt;

use crate::{clipboard, hotkey, libei, vkbd, ydotool, Error};

/// Which backend a [`Typer`] actually drives (after fallbacks).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Active {
    Libei,
    Vkbd,
    Ydotool,
    Clipboard,
}

impl fmt::Display for Active {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Active::Libei => "libei",
            Active::Vkbd => "virtual-keyboard",
            Active::Ydotool => "ydotool",
            Active::Clipboard => "clipboard",
        })
    }
}

/// The requested first choice (from the plan) — mirrors
/// [`asr24live_platform::InjectKind`] without the X11 variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Requested {
    Libei,
    Vkbd,
    Ydotool,
    Clipboard,
}

impl Requested {
    /// Ordered fallback chain starting at this tier (plan §5.3 order).
    fn chain(self) -> &'static [Requested] {
        match self {
            Requested::Libei => &[
                Requested::Libei,
                Requested::Vkbd,
                Requested::Ydotool,
                Requested::Clipboard,
            ],
            Requested::Vkbd => &[Requested::Vkbd, Requested::Ydotool, Requested::Clipboard],
            Requested::Ydotool => &[Requested::Ydotool, Requested::Clipboard],
            // Clipboard is the floor; a failing clipboard init degrades
            // to notification-only inside `type_text`.
            Requested::Clipboard => &[Requested::Clipboard],
        }
    }
}

/// The injection facade. `type_text` blocks until the text was
/// delivered (or reported undeliverable) — the daemon loop is blocking.
pub enum Typer {
    Libei(libei::Libei),
    Vkbd(vkbd::Vkbd),
    Ydotool,
    Clipboard,
}

impl Typer {
    /// Open the requested backend, falling back down the chain. `Ok`
    /// always — the clipboard floor never fails to *open* (its errors
    /// surface per call, as notifications).
    pub fn open(requested: Requested) -> (Typer, Vec<String>) {
        let mut notes = Vec::new();
        for tier in requested.chain() {
            match tier {
                Requested::Libei => match libei::Libei::open() {
                    Ok(t) => return (Typer::Libei(t), notes),
                    Err(e) => notes.push(format!("libei: {e}")),
                },
                Requested::Vkbd => match vkbd::Vkbd::open() {
                    Ok(t) => return (Typer::Vkbd(t), notes),
                    Err(e) => notes.push(format!("virtual-keyboard: {e}")),
                },
                Requested::Ydotool => {
                    if ydotool::available() {
                        return (Typer::Ydotool, notes);
                    }
                    notes.push("ydotool: not found in PATH".into());
                }
                Requested::Clipboard => return (Typer::Clipboard, notes),
            }
        }
        (Typer::Clipboard, notes)
    }

    /// Which backend is live (doctor / logging).
    pub fn active(&self) -> Active {
        match self {
            Typer::Libei(_) => Active::Libei,
            Typer::Vkbd(_) => Active::Vkbd,
            Typer::Ydotool => Active::Ydotool,
            Typer::Clipboard => Active::Clipboard,
        }
    }

    /// Deliver `text` to whatever has keyboard focus (or the
    /// clipboard, with a notification saying so).
    pub fn type_text(&mut self, text: &str) -> Result<(), Error> {
        match self {
            Typer::Libei(t) => t.type_text(text),
            Typer::Vkbd(t) => t.type_text(text),
            Typer::Ydotool => ydotool::type_text(text),
            Typer::Clipboard => clipboard::copy_with_note(text),
        }
    }
}

// Re-exported for the daemon's gsettings tier decision (hotkey module
// owns the writer; kept out of this facade's surface).
pub use hotkey::portal as portal_hotkey;

#[cfg(test)]
mod tests {
    use super::Requested;

    #[test]
    fn fallback_chains_follow_the_plan_order() {
        use Requested::*;
        assert_eq!(Libei.chain(), &[Libei, Vkbd, Ydotool, Clipboard]);
        assert_eq!(Vkbd.chain(), &[Vkbd, Ydotool, Clipboard]);
        assert_eq!(Ydotool.chain(), &[Ydotool, Clipboard]);
        assert_eq!(Clipboard.chain(), &[Clipboard]);
    }
}
