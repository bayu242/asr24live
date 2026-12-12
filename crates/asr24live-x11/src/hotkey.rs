//! Global hotkey grabbing — port of Python `x11input.py`'s grab helpers.
//!
//! `parse_spec` + [`resolve_keycode`] together replace Python
//! `parse_hotkey(spec, dpy)`; [`grab`] replaces `grab_hotkey` (three
//! attempts, each grabbing the four CapsLock/NumLock variants of the
//! combination, ungrabbing everything and sleeping 400 ms between attempts);
//! [`drain_keypresses`] + [`wait_readable`] replace the daemon loop's
//! `select()` + `drain_events()` pair.
//!
//! Parity notes:
//!
//! - Modifier aliases and the error strings are Python's, verbatim
//!   (`unknown modifier 'foo' in hotkey 'ctrl+foo+space'`).
//! - Key names resolve through the keysymdef table the same way
//!   `XK.string_to_keysym` does: exact name first, then Python's
//!   capitalize-first fallback (`return` → `Return`, `f5` → `F5`).
//! - The keycode for a keysym is the *primary* one python-xlib picks:
//!   lowest (column index, keycode) pair — not simply the first keycode
//!   that contains the keysym.
//! - Grab errors are retried like Python (any error, 3 attempts, 400 ms
//!   apart); the final failure reports the error-class name (`BadAccess`),
//!   matching `type(last_error).__name__`.

use std::os::fd::{BorrowedFd, RawFd};
use std::time::Duration;

use nix::poll::{poll, PollFd, PollFlags};
use x11rb::connection::Connection;
use x11rb::errors::ReplyError;
use x11rb::protocol::xproto::{ConnectionExt as _, GrabMode, Keycode, Keysym, ModMask, Window};
use x11rb::protocol::{ErrorKind, Event};

use crate::Error;

/// Modifier names accepted in a hotkey spec → X11 modifier mask
/// (Python's `MODIFIERS` dict, same spelling, same aliases). Values are the
/// raw `X.h` bits: Shift=1<<0, Lock=1<<1, Control=1<<2, Mod1..5=1<<3..1<<7.
pub const MODIFIERS: &[(&str, u16)] = &[
    ("ctrl", 1 << 2),
    ("control", 1 << 2),
    ("shift", 1 << 0),
    ("alt", 1 << 3),
    ("mod1", 1 << 3),
    ("mod3", 1 << 5),
    ("super", 1 << 6),
    ("meta", 1 << 6),
    ("win", 1 << 6),
    ("mod4", 1 << 6),
    ("mod5", 1 << 7),
];

/// CapsLock / NumLock variants of the grab, so the hotkey works either way
/// (Python `_LOCK_VARIANTS`: `(0, LockMask, Mod2Mask, LockMask|Mod2Mask)`).
pub const LOCK_VARIANTS: [u16; 4] = [0, 1 << 1, 1 << 4, (1 << 1) | (1 << 4)];

/// Three attempts, 400 ms apart (Python `grab_hotkey(retries=3)`).
const GRAB_RETRIES: u32 = 3;
const GRAB_RETRY_DELAY: Duration = Duration::from_millis(400);

/// A parsed hotkey spec: keysym + modifier mask (before keycode binding).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedSpec {
    pub keysym: Keysym,
    pub mask: u16,
    /// The spec as written — Python passes the original string through as
    /// the label used in messages.
    pub label: String,
}

/// A hotkey bound to this keyboard: keycode + modifier mask + label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hotkey {
    pub keycode: Keycode,
    pub mask: u16,
    pub label: String,
}

/// Parse `'ctrl+shift+space'` into `(keysym, modifier mask, label)`.
///
/// Pure: keycode resolution happens in [`resolve_keycode`] (Python's
/// `parse_hotkey` did both, needing a display).
pub fn parse_spec(spec: &str) -> Result<ParsedSpec, Error> {
    let parts: Vec<String> = spec
        .split('+')
        .map(|p| p.trim().to_lowercase())
        .filter(|p| !p.is_empty())
        .collect();
    if parts.len() < 2 {
        return Err(Error::Spec(format!(
            "hotkey must be like 'ctrl+shift+space', got {}",
            crate::py_str(spec)
        )));
    }
    let (key_name, mod_names) = parts.split_last().expect("len checked above");

    let mut mask = 0u16;
    for name in mod_names {
        match MODIFIERS.iter().find(|(n, _)| n == name) {
            Some((_, m)) => mask |= m,
            None => {
                return Err(Error::Spec(format!(
                    "unknown modifier {} in hotkey {}",
                    crate::py_str(name),
                    crate::py_str(spec)
                )))
            }
        }
    }

    let keysym = keysym_for_name(key_name).ok_or_else(|| {
        Error::Spec(format!(
            "unknown key {} in hotkey {}",
            crate::py_str(key_name),
            crate::py_str(spec)
        ))
    })?;

    Ok(ParsedSpec {
        keysym,
        mask,
        label: spec.to_string(),
    })
}

/// `XK.string_to_keysym(name)` parity: exact keysymdef name, then Python's
/// capitalize-first retry for lowercased input (`return` → `Return`).
fn keysym_for_name(name: &str) -> Option<Keysym> {
    if let Some(r) = x11_keysymdef::lookup_by_name(name) {
        return Some(r.keysym);
    }
    let mut chars = name.chars();
    let first = chars.next()?.to_uppercase().collect::<String>();
    let rest: String = chars.collect();
    x11_keysymdef::lookup_by_name(&format!("{first}{rest}")).map(|r| r.keysym)
}

/// Bind a parsed spec to this keyboard's keycode.
///
/// Returns [`Error::Spec`] with Python's `key … not present on this
/// keyboard layout` when no key produces the keysym.
pub fn resolve_keycode<C: Connection>(conn: &C, spec: &ParsedSpec) -> Result<Hotkey, Error> {
    let keycode = primary_keycode(conn, spec.keysym)?.ok_or_else(|| {
        Error::Spec(format!(
            "key {} not present on this keyboard layout",
            crate::py_str(&key_name_of(spec))
        ))
    })?;
    Ok(Hotkey {
        keycode,
        mask: spec.mask,
        label: spec.label.clone(),
    })
}

/// The key name as the user wrote it (last `+` segment, lowercased) — used
/// only to reproduce Python's error message.
fn key_name_of(spec: &ParsedSpec) -> String {
    spec.label
        .split('+')
        .map(|p| p.trim().to_lowercase())
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .pop()
        .unwrap_or_default()
}

/// Parse + bind in one step (Python `parse_hotkey(spec, dpy)`).
pub fn parse_hotkey<C: Connection>(conn: &C, spec: &str) -> Result<Hotkey, Error> {
    resolve_keycode(conn, &parse_spec(spec)?)
}

/// The primary keycode bound to `keysym`: lowest (column index, keycode)
/// among all bindings — python-xlib's `_keymap_syms[keysym][0][1]`.
pub fn primary_keycode<C: Connection>(conn: &C, keysym: Keysym) -> Result<Option<Keycode>, Error> {
    let setup = conn.setup();
    let min = setup.min_keycode;
    let count = setup.max_keycode - min + 1;
    let reply = conn.get_keyboard_mapping(min, count)?.reply()?;
    Ok(primary_keycode_from(
        min,
        reply.keysyms_per_keycode as usize,
        &reply.keysyms,
        keysym,
    ))
}

/// Pure core of [`primary_keycode`] over a flattened keyboard-mapping table
/// (`rows` = keycodes from `min_keycode`, `kpc` keysyms each).
pub(crate) fn primary_keycode_from(
    min_keycode: Keycode,
    kpc: usize,
    keysyms: &[Keysym],
    keysym: Keysym,
) -> Option<Keycode> {
    if kpc == 0 {
        return None;
    }
    let mut best: Option<(usize, Keycode)> = None;
    for (i, row) in keysyms.chunks(kpc).enumerate() {
        let keycode = min_keycode.checked_add(i as u8)?;
        for (index, sym) in row.iter().enumerate() {
            // Python skips NoSymbol when building the reverse map.
            if *sym == keysym && *sym != 0 {
                let candidate = (index, keycode);
                if best.is_none_or(|b| candidate < b) {
                    best = Some(candidate);
                }
            }
        }
    }
    best.map(|(_, keycode)| keycode)
}

/// Passively grab the hotkey on the root window (consumed globally).
///
/// Python's `grab_hotkey` needed a custom error handler because
/// `BadAccess` arrives asynchronously; x11rb's `VoidCookie::check()`
/// reports it synchronously, so each of the four lock variants is checked
/// in turn. Any error → ungrab whatever landed, sleep 400 ms, retry (3
/// attempts), then fail with Python's message and the error-class name.
pub fn grab<C: Connection>(conn: &C, root: Window, hk: &Hotkey) -> Result<(), Error> {
    let mut last_kind = String::from("unknown error");
    for _ in 0..GRAB_RETRIES {
        match grab_once(conn, root, hk) {
            Ok(()) => {
                conn.flush()?;
                return Ok(());
            }
            Err(kind) => {
                last_kind = kind;
                // Release anything that did land, then retry.
                for extra in LOCK_VARIANTS {
                    let _ = conn.ungrab_key(hk.keycode, root, ModMask::from(hk.mask | extra));
                }
                conn.flush()?;
                std::thread::sleep(GRAB_RETRY_DELAY);
            }
        }
    }
    Err(Error::Grab {
        label: hk.label.clone(),
        kind: last_kind,
    })
}

/// One attempt: grab all four lock variants, checking each request.
/// `Err(kind)` carries the error-class name (`BadAccess`, …) the way
/// Python's `type(last_error).__name__` did.
fn grab_once<C: Connection>(conn: &C, root: Window, hk: &Hotkey) -> Result<(), String> {
    for extra in LOCK_VARIANTS {
        let outcome = match conn.grab_key(
            false, // owner_events=False
            root,  // grab_window = the window grabbed on
            ModMask::from(hk.mask | extra),
            hk.keycode,
            GrabMode::ASYNC,
            GrabMode::ASYNC,
        ) {
            Ok(cookie) => match cookie.check() {
                Ok(()) => Ok(()),
                Err(e) => Err(error_class_name(&e)),
            },
            Err(e) => Err(format!("{e:?}")),
        };
        outcome?;
    }
    Ok(())
}

/// The error-class name Python's `type(last_error).__name__` produced:
/// python-xlib classes are the protocol's `Bad*` names, while x11rb's
/// `ErrorKind` uses the short wire names (`Access`, `Window`, …) — so
/// translate the core errors and pass extension/unknown kinds through.
fn error_class_name(err: &ReplyError) -> String {
    let ReplyError::X11Error(x) = err else {
        return format!("{err:?}");
    };
    let name = match x.error_kind {
        ErrorKind::Access => "BadAccess",
        ErrorKind::Alloc => "BadAlloc",
        ErrorKind::Atom => "BadAtom",
        // python-xlib names the Colormap error class `BadColor`.
        ErrorKind::Colormap => "BadColor",
        ErrorKind::Cursor => "BadCursor",
        ErrorKind::Drawable => "BadDrawable",
        ErrorKind::Font => "BadFont",
        ErrorKind::GContext => "BadGC",
        ErrorKind::IDChoice => "BadIDChoice",
        ErrorKind::Implementation => "BadImplementation",
        ErrorKind::Length => "BadLength",
        ErrorKind::Match => "BadMatch",
        ErrorKind::Name => "BadName",
        ErrorKind::Pixmap => "BadPixmap",
        ErrorKind::Request => "BadRequest",
        ErrorKind::Value => "BadValue",
        ErrorKind::Window => "BadWindow",
        // python-xlib falls back to its base class `XError` for codes it
        // has no class for; extension kinds already carry their full name.
        ErrorKind::Unknown(_) => return "XError".to_string(),
        other => return format!("{other:?}"),
    };
    name.to_string()
}

/// Release all lock-variant grabs of the hotkey (Python `ungrab_hotkey`).
pub fn ungrab<C: Connection>(conn: &C, root: Window, hk: &Hotkey) {
    for extra in LOCK_VARIANTS {
        let _ = conn.ungrab_key(hk.keycode, root, ModMask::from(hk.mask | extra));
    }
    let _ = conn.flush();
}

/// Pull every pending X event off the connection; return how many
/// `KeyPress` events there were (other event types are discarded — Python's
/// `drain_events` returned only KeyPress events).
pub fn drain_keypresses<C: Connection>(conn: &C) -> Result<usize, Error> {
    let mut presses = 0;
    while let Some(ev) = conn.poll_for_event()? {
        if matches!(ev, Event::KeyPress(_)) {
            presses += 1;
        }
    }
    Ok(presses)
}

/// Block until the X connection's fd is readable or `timeout_ms` elapses.
/// (Python: `select.select([dpy.fileno()], [], [], 0.25)`.)
pub fn wait_readable(fd: RawFd, timeout_ms: i32) -> Result<bool, Error> {
    // Safety: `fd` is the X connection's descriptor; it stays open for the
    // duration of the poll (the connection outlives every call site).
    let borrowed = unsafe { BorrowedFd::borrow_raw(fd) };
    let mut fds = [PollFd::new(borrowed, PollFlags::POLLIN)];
    // `PollTimeout` converts from u16 (milliseconds); our callers pass
    // 250 ms (daemon loop) and ≤ 15 s (start handshake) — clamp anyway.
    let timeout = timeout_ms.clamp(0, u16::MAX as i32) as u16;
    match poll(&mut fds, timeout) {
        Ok(n) => Ok(n > 0),
        Err(nix::errno::Errno::EINTR) => Ok(false), // signal (Ctrl-C) → wake up
        Err(e) => Err(Error::X11(e.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CTRL: u16 = 1 << 2; // ControlMask
    const SHIFT: u16 = 1 << 0; // ShiftMask

    // ------------------------------------------------------- spec parsing

    #[test]
    fn parses_ctrl_shift_space() {
        let spec = parse_spec("ctrl+shift+space").unwrap();
        assert_eq!(spec.keysym, 0x0020); // XK_space
        assert_eq!(spec.mask, CTRL | SHIFT);
        assert_eq!(spec.label, "ctrl+shift+space");
    }

    #[test]
    fn modifier_aliases_match_python() {
        // Python MODIFIERS: ctrl/control, alt/mod1, super/meta/win/mod4,
        // mod3, mod5, shift.
        let cases: &[(&str, u16)] = &[
            ("control+x", 1 << 2),
            ("alt+x", 1 << 3),
            ("mod1+x", 1 << 3),
            ("super+x", 1 << 6),
            ("meta+x", 1 << 6),
            ("win+x", 1 << 6),
            ("mod4+x", 1 << 6),
            ("mod3+x", 1 << 5),
            ("mod5+x", 1 << 7),
            ("shift+x", 1 << 0),
        ];
        for (spec, mask) in cases {
            assert_eq!(parse_spec(spec).unwrap().mask, *mask, "{spec}");
        }
    }

    #[test]
    fn spec_is_case_and_space_insensitive() {
        // Python: `p.strip().lower()` per segment.
        let spec = parse_spec(" CTRL + Shift + Space ").unwrap();
        assert_eq!(spec.mask, CTRL | SHIFT);
        assert_eq!(spec.keysym, 0x0020);
    }

    #[test]
    fn key_names_resolve_like_xk_string_to_keysym() {
        // Values captured from Python's XK.string_to_keysym (see plan).
        let cases: &[(&str, u32)] = &[
            ("space", 0x0020),
            ("return", 0xff0d), // lowercase → capitalize-first fallback
            ("Return", 0xff0d),
            ("tab", 0xff09),
            ("escape", 0xff1b),
            ("f5", 0xffc2),
            ("F5", 0xffc2),
            ("F13", 0xffca),
            ("a", 0x0061),
            // Specs are lowercased before lookup (Python `p.strip().lower()`),
            // so "A" resolves exactly like "a" — XK_a, not XK_A.
            ("A", 0x0061),
            ("equal", 0x003d),
            ("eacute", 0x00e9),
        ];
        for (name, keysym) in cases {
            assert_eq!(
                parse_spec(&format!("ctrl+{name}")).unwrap().keysym,
                *keysym,
                "key {name}"
            );
        }
        // Python returns NoSymbol → `unknown key …`:
        // "meta_l" lowercases and the capitalize-first retry yields
        // "Meta_l" — neither is a keysymdef name (verified against
        // XK.string_to_keysym: 0x0), so the spec fails in Python too.
        for bad in ["-", "é", "Meta_L"] {
            let err = parse_spec(&format!("ctrl+{bad}")).unwrap_err();
            assert_eq!(
                err.to_string(),
                format!(
                    "unknown key '{}' in hotkey 'ctrl+{}'",
                    bad.to_lowercase(),
                    bad
                )
            );
        }
    }

    #[test]
    fn error_messages_match_python_verbatim() {
        assert_eq!(
            parse_spec("ctrl").unwrap_err().to_string(),
            "hotkey must be like 'ctrl+shift+space', got 'ctrl'"
        );
        assert_eq!(
            parse_spec("ctrl+foo+space").unwrap_err().to_string(),
            "unknown modifier 'foo' in hotkey 'ctrl+foo+space'"
        );
        assert_eq!(
            parse_spec("hyper+space").unwrap_err().to_string(),
            "unknown modifier 'hyper' in hotkey 'hyper+space'"
        );
        assert_eq!(
            parse_spec("ctrl+zzz").unwrap_err().to_string(),
            "unknown key 'zzz' in hotkey 'ctrl+zzz'"
        );
        // Empty segments are dropped (`ctrl++space` → two parts).
        assert_eq!(
            parse_spec("ctrl++").unwrap_err().to_string(),
            "hotkey must be like 'ctrl+shift+space', got 'ctrl++'"
        );
    }

    // -------------------------------------------------- keycode selection

    #[test]
    fn primary_keycode_prefers_lowest_column_then_lowest_keycode() {
        // python-xlib: `_keymap_syms[sym].sort()` on (index, keycode).
        // Flattened table: keycode 10+i, kpc=4 columns each.
        let min = 10u8;
        let kpc = 4;
        let mut keysyms = vec![0u32; 41 * kpc];
        // keycode 20: 'A' at column 1; keycode 30: 'A' at column 0.
        keysyms[(20 - min) as usize * kpc + 1] = 0x41;
        keysyms[(30 - min) as usize * kpc] = 0x41;
        // Column 0 beats the lower keycode at column 1.
        assert_eq!(primary_keycode_from(min, kpc, &keysyms, 0x41), Some(30));
        // Same column → lowest keycode wins.
        keysyms[(15 - min) as usize * kpc] = 0x41;
        assert_eq!(primary_keycode_from(min, kpc, &keysyms, 0x41), Some(15));
        // NoSymbol (0) is never a binding even if searched for.
        assert_eq!(primary_keycode_from(min, kpc, &keysyms, 0), None);
        assert_eq!(primary_keycode_from(min, kpc, &keysyms, 0x9999), None);
        // kpc=0 guard.
        assert_eq!(primary_keycode_from(min, 0, &[], 0x41), None);
    }

    // ------------------------------------------------------- lock variants

    #[test]
    fn lock_variants_match_python() {
        // Python: (0, X.LockMask, X.Mod2Mask, X.LockMask | X.Mod2Mask)
        assert_eq!(
            LOCK_VARIANTS,
            [0, 1 << 1, 1 << 4, (1 << 1) | (1 << 4)]
        );
        // …and the values agree with x11rb's ModMask constants.
        assert_eq!(LOCK_VARIANTS[1], u16::from(ModMask::LOCK));
        assert_eq!(LOCK_VARIANTS[2], u16::from(ModMask::M2));
    }

    // ---------------------------------------------------------- keysyms
}
