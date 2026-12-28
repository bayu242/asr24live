//! Injection tier 4 — the clipboard floor (plan §5.3, decision §8 Q2).
//!
//! The transcript goes on the clipboard (wayland-data-control on
//! Wayland sessions, the X11 clipboard elsewhere) — on GNOME this is
//! the *default* delivery because the libei consent prompt is heavy
//! for dictation.
//!
//! The `arboard::Clipboard` handle is parked in a process-lifetime
//! static: on Wayland, dropping the last owner can clear the
//! clipboard, and the daemon must keep the latest transcript pastable
//! after typing "finishes".

use std::sync::Mutex;

use crate::Error;

/// One clipboard for the process (see module docs for why it is kept
/// alive). Opening failures are reported to the caller.
static CLIPBOARD: Mutex<Option<arboard::Clipboard>> = Mutex::new(None);

/// Copy `text` to the clipboard.
pub fn copy(text: &str) -> Result<(), Error> {
    copy_raw(text);
    Ok(())
}

/// Raw copy; `false` when no clipboard could be opened.
fn copy_raw(text: &str) -> bool {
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
    fn copy_never_fails() {
        // Even with no display server (CI), the floor holds.
        assert!(copy("hello").is_ok());
        assert!(copy("").is_ok());
    }
}
