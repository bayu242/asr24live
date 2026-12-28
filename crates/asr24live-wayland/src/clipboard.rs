//! Injection tier 4 — the clipboard floor (plan §5.3, decision §8 Q2).
//!
//! The transcript goes on the clipboard (wayland-data-control on
//! Wayland sessions, the X11 clipboard elsewhere) with a notification
//! saying it is ready to paste — on GNOME this is the *default*
//! delivery because the libei consent prompt is heavy for dictation.
//!
//! The `arboard::Clipboard` handle is parked in a process-lifetime
//! static: on Wayland, dropping the last owner can clear the
//! clipboard, and the daemon must keep the latest transcript pastable
//! after typing "finishes".

use std::sync::Mutex;

use asr24live_core::notify;

use crate::Error;

/// One clipboard for the process (see module docs for why it is kept
/// alive). Opening failures fall through to notification-only.
static CLIPBOARD: Mutex<Option<arboard::Clipboard>> = Mutex::new(None);

/// Copy `text` and notify "ready to paste". Never returns an error the
/// daemon would surface — a missing clipboard degrades to the
/// notification below (policy 4).
pub fn copy_with_note(text: &str) -> Result<(), Error> {
    let copied = copy(text);
    if copied {
        notify(
            "asr24live",
            "Copied to the clipboard — paste it wherever you need it",
        );
    } else {
        // No clipboard at all (headless, no data-control): the
        // notification still carries the transcript (400-char cap, same
        // as the daemon's typed-path notification).
        let shown = if text.chars().count() > 400 {
            let mut s: String = text.chars().take(400).collect();
            s.push('…');
            s
        } else {
            text.to_string()
        };
        notify("asr24live", &shown);
    }
    Ok(())
}

/// Raw copy; `false` when no clipboard could be opened.
fn copy(text: &str) -> bool {
    let mut guard = CLIPBOARD.lock().unwrap_or_else(|p| p.into_inner());
    if guard.is_none() {
        *guard = arboard::Clipboard::new().ok();
    }
    match guard.as_mut() {
        Some(clip) => clip.set_text(text.to_string()).is_ok(),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_with_note_never_fails() {
        // Even with no display server (CI), the floor holds.
        assert!(copy_with_note("hello").is_ok());
        assert!(copy_with_note("").is_ok());
    }
}
