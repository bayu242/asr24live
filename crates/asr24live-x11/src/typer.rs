//! XTest typing into the focused window — port of Python `x11input.py`'s
//! `Typer` class (and its `_keysym_for` helper).
//!
//! Characters missing from the current layout (e.g. `é` on a US layout) are
//! typed by temporarily mapping them onto an unused keycode — the xdotool
//! trick Python implemented via `_type_via_scratch`:
//!
//! 1. `ChangeKeyboardMapping` puts the keysym on the scratch keycode,
//! 2. XTest fakes a press+release of that keycode,
//! 3. the mapping row is cleared again (all `NoSymbol`).
//!
//! Everything is queued in order on one connection, so the server applies
//! map → type → unmap atomically with respect to the fake events (Python
//! relied on the same request ordering behind `dpy.flush()`).

use std::time::Duration;

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt as _, Keycode, Keysym};
use x11rb::protocol::xtest::ConnectionExt as _;

use crate::hotkey::primary_keycode_from;
use crate::Error;

/// Per-character delay between fake key events
/// (Python `type_text(text, delay=0.012)`; `sleep(12 ms)` after each char).
const CHAR_DELAY: Duration = Duration::from_millis(12);

/// `X.h` event codes for fake key input.
const KEY_PRESS: u8 = 2;
const KEY_RELEASE: u8 = 3;

/// XK_Return / XK_Tab (keysymdef.h) — Python's `_keysym_for` specials.
const XK_RETURN: Keysym = 0xff0d;
const XK_TAB: Keysym = 0xff09;

/// XK_Shift_L — the key the Typer presses around shifted characters.
const XK_SHIFT_L: Keysym = 0xffe1;

/// Types text into the focused window via XTest fake key events.
pub struct Typer<'a, C: Connection> {
    conn: &'a C,
    /// Keyboard mapping fetched once at construction, flat (keycode-min,
    /// `keysyms_per_keycode`) — Python's `_keymap_codes` cache.
    min_keycode: Keycode,
    keysyms_per_keycode: usize,
    mapping: Vec<Keysym>,
    shift_keycode: Keycode,
    /// Unused keycode temporarily remapped for exotic characters.
    scratch: Keycode,
}

impl<'a, C: Connection> Typer<'a, C> {
    /// Fetch the keyboard mapping and locate Shift + the scratch keycode
    /// (Python `Typer.__init__`).
    pub fn new(conn: &'a C) -> Result<Self, Error> {
        let setup = conn.setup();
        let min = setup.min_keycode;
        let count = setup.max_keycode - min + 1;
        let reply = conn.get_keyboard_mapping(min, count)?.reply()?;
        let kpc = reply.keysyms_per_keycode as usize;

        // Python: dpy.keysym_to_keycode(XK.string_to_keysym("Shift_L"))
        let shift_keycode = if kpc == 0 {
            0
        } else {
            primary_keycode_from(min, kpc, &reply.keysyms, XK_SHIFT_L).unwrap_or(0)
        };

        // Python Typer._find_scratch: first keycode whose row is entirely
        // NoSymbol; fallback = max_keycode.
        let scratch = if kpc == 0 {
            setup.max_keycode
        } else {
            reply
                .keysyms
                .chunks(kpc)
                .position(|row| row.iter().all(|&s| s == 0))
                .map(|i| min + i as u8)
                .unwrap_or(setup.max_keycode)
        };

        Ok(Typer {
            conn,
            min_keycode: min,
            keysyms_per_keycode: kpc,
            mapping: reply.keysyms,
            shift_keycode,
            scratch,
        })
    }

    /// Type `text` with the default 12 ms inter-key delay.
    pub fn type_text(&self, text: &str) -> Result<(), Error> {
        self.type_text_with_delay(text, CHAR_DELAY)
    }

    /// Type `text`, sleeping `delay` after every character (Python
    /// `type_text(text, delay)`; a zero delay disables the pacing).
    pub fn type_text_with_delay(&self, text: &str, delay: Duration) -> Result<(), Error> {
        for ch in text.chars() {
            self.type_char(ch)?;
            if !delay.is_zero() {
                std::thread::sleep(delay);
            }
        }
        Ok(())
    }

    /// Type a single character (Python `Typer._type_char`). Characters
    /// with no keysym representation are skipped, like Python's
    /// `if keysym is None: return`.
    pub fn type_char(&self, ch: char) -> Result<(), Error> {
        let Some(keysym) = keysym_for_char(ch) else {
            return Ok(());
        };

        let Some(keycode) = self.primary(keysym) else {
            return self.type_via_scratch(keysym);
        };
        let Some(shift) = self.level_of(keycode, keysym) else {
            // The key exists but produces something else → scratch.
            return self.type_via_scratch(keysym);
        };

        if shift && self.shift_keycode != 0 {
            self.fake_input(KEY_PRESS, self.shift_keycode)?;
        }
        self.fake_input(KEY_PRESS, keycode)?;
        self.fake_input(KEY_RELEASE, keycode)?;
        if shift && self.shift_keycode != 0 {
            self.fake_input(KEY_RELEASE, self.shift_keycode)?;
        }
        self.conn.flush()?;
        Ok(())
    }

    /// The primary keycode bound to `keysym` on this layout, from the
    /// mapping cached at construction (same rule as
    /// [`crate::hotkey::primary_keycode`]).
    fn primary(&self, keysym: Keysym) -> Option<Keycode> {
        if self.keysyms_per_keycode == 0 {
            return None;
        }
        primary_keycode_from(
            self.min_keycode,
            self.keysyms_per_keycode,
            &self.mapping,
            keysym,
        )
    }

    /// Python's column check in `_type_char`: does `keycode` produce
    /// `keysym` unshifted (`Some(false)`) or shifted (`Some(true)`)? A key
    /// that produces something else is `None` → scratch path.
    fn level_of(&self, keycode: Keycode, keysym: Keysym) -> Option<bool> {
        if keycode < self.min_keycode {
            return None;
        }
        let start = (keycode - self.min_keycode) as usize * self.keysyms_per_keycode;
        let row = self.mapping.get(start..start + self.keysyms_per_keycode)?;
        level_of(row, keysym)
    }

    /// Temporarily map `keysym` onto the scratch keycode, type it, then
    /// clear the row (Python `Typer._type_via_scratch`).
    fn type_via_scratch(&self, keysym: Keysym) -> Result<(), Error> {
        let mut row = vec![0u32; self.keysyms_per_keycode];
        row[0] = keysym;
        self.conn
            .change_keyboard_mapping(1, self.scratch, self.keysyms_per_keycode as u8, &row)?;

        self.fake_input(KEY_PRESS, self.scratch)?;
        self.fake_input(KEY_RELEASE, self.scratch)?;

        let cleared = vec![0u32; self.keysyms_per_keycode];
        self.conn.change_keyboard_mapping(
            1,
            self.scratch,
            self.keysyms_per_keycode as u8,
            &cleared,
        )?;
        self.conn.flush()?;
        Ok(())
    }

    /// Queue one XTest fake key event. Parameter values mirror python-xlib's
    /// `fake_input(type, detail)` defaults: `time=CurrentTime`, `root=NONE`,
    /// `x=y=0`, and zeros in the device-id slot (what the Python app sends).
    fn fake_input(&self, kind: u8, detail: Keycode) -> Result<(), Error> {
        self.conn.xtest_fake_input(kind, detail, 0, 0, 0, 0, 0)?;
        Ok(())
    }

    /// The scratch keycode (exposed for tests/diagnostics).
    pub fn scratch_keycode(&self) -> Keycode {
        self.scratch
    }
}

/// Does `row` (one keycode's keysym columns) produce `keysym` unshifted
/// (`Some(false)`) or shifted (`Some(true)`)? `None` = never.
fn level_of(row: &[Keysym], keysym: Keysym) -> Option<bool> {
    if row.first().copied().unwrap_or(0) == keysym {
        return Some(false);
    }
    if row.get(1).copied().unwrap_or(0) == keysym {
        return Some(true);
    }
    None
}

/// Python `_keysym_for`: the keysym a character should be typed as.
pub fn keysym_for_char(ch: char) -> Option<Keysym> {
    if ch == '\n' {
        return Some(XK_RETURN);
    }
    if ch == '\t' {
        return Some(XK_TAB);
    }
    let o = ch as u32;
    if (0x20..=0x7e).contains(&o) || (0xa0..=0xff).contains(&o) {
        return Some(o);
    }
    if o > 0xff {
        return Some(0x0100_0000 + o); // Unicode keysym
    }
    None // other control characters: skip
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keysym_for_char_ranges() {
        assert_eq!(keysym_for_char('\n'), Some(XK_RETURN));
        assert_eq!(keysym_for_char('\t'), Some(XK_TAB));
        assert_eq!(keysym_for_char(' '), Some(0x20));
        assert_eq!(keysym_for_char('~'), Some(0x7e));
        assert_eq!(keysym_for_char('é'), Some(0xe9)); // Latin-1 range
        assert_eq!(keysym_for_char('€'), Some(0x0100_0000 + 0x20ac)); // Unicode
                                                                      // Other control characters are skipped (Python returns None).
        assert_eq!(keysym_for_char('\x07'), None);
        assert_eq!(keysym_for_char('\x7f'), None);
        assert_eq!(keysym_for_char('\u{80}'), None); // C1 controls aren't Latin-1 printables
    }

    #[test]
    fn level_check_matches_python_columns() {
        // A US-style row: unshifted 'h', shifted 'H'.
        let row = [0x68u32, 0x48, 0, 0];
        assert_eq!(level_of(&row, 0x68), Some(false)); // no shift
        assert_eq!(level_of(&row, 0x48), Some(true)); // shift
        assert_eq!(level_of(&row, 0x49), None); // other key → scratch
                                                // A one-column row: index 1 is out of range → treated as NoSymbol
                                                // (python-xlib raises IndexError → NoSymbol).
        assert_eq!(level_of(&[0x61], 0x61), Some(false));
        assert_eq!(level_of(&[0x61], 0x41), None);
        // Empty row: Python IndexError → NoSymbol for both columns.
        assert_eq!(level_of(&[], 0x61), None);
    }

    /// The scratch row Python builds: `(keysym,) + (0,) * (kpc - 1)`.
    #[test]
    fn scratch_row_shape() {
        let kpc = 4;
        let mut row = vec![0u32; kpc];
        row[0] = 0xe9;
        assert_eq!(row, vec![0xe9, 0, 0, 0]);
    }
}
