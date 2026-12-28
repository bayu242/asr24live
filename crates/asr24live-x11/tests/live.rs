//! Phase 4 live tests — require a running X11 session.
//!
//! Without a display every test skips with a reason (same policy as the
//! audio crate's mic test). What they cover:
//!
//! - the grab-conflict path: a second client holds the hotkey, so our
//!   grab must fail after three retries with Python's exact
//!   `RuntimeError` wording and the `BadAccess` class name;
//! - the Typer end-to-end: fake-key events land on a window we own, in
//!   the right order, with Shift pressed around shifted characters and
//!   the scratch keycode used only for characters the layout lacks.

use std::time::{Duration, Instant};

use asr24live_x11::{grab, parse_hotkey, primary_keycode, ungrab, wait_readable, Typer};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    ChangeWindowAttributesAux, ConnectionExt as _, CreateWindowAux, EventMask,
    GetKeyboardMappingReply, InputFocus, WindowClass,
};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::{COPY_DEPTH_FROM_PARENT, CURRENT_TIME};

type X = (RustConnection, usize);

/// Wait until the window manager has mapped the window (MapNotify). The
/// WM maps asynchronously via MapRequest, and `SetInputFocus` fails with
/// BadMatch until the window is viewable.
fn wait_mapped(conn: &RustConnection, win: u32) -> bool {
    use std::os::fd::AsRawFd as _;
    let fd = conn.stream().as_raw_fd();
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        while let Ok(Some(ev)) = conn.poll_for_event() {
            if matches!(ev, Event::MapNotify(m) if m.window == win) {
                return true;
            }
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return false;
        }
        let _ = wait_readable(fd, remaining.as_millis().min(i32::MAX as u128) as i32);
    }
}

fn connect() -> Option<X> {
    // These are the **X11-session** live tests: XGrabKey semantics and
    // XTest delivery are only guaranteed against a real X server.
    // Under Wayland, XWayland answers the connect but neither behaves
    // like the X11 path we ship (XTest events are not even delivered
    // to XWayland windows on Mutter — the Wayland plan's §3 trap, the
    // very reason XTest is not a Wayland tier). Skip; the Wayland
    // tiers have their own tests in `asr24live-wayland`.
    if std::env::var_os("WAYLAND_DISPLAY").is_some()
        || std::env::var("XDG_SESSION_TYPE").as_deref() == Ok("wayland")
    {
        eprintln!("SKIP: Wayland session — these are the X11-session live tests");
        return None;
    }
    match x11rb::connect(None) {
        Ok(c) => Some(c),
        Err(e) => {
            eprintln!("SKIP: no X server ({e})");
            None
        }
    }
}

/// A hotkey no WM or the app itself is likely to hold (the daemon's
/// default `ctrl+shift+space` stays free for the smoke test).
const TEST_HOTKEY: &str = "ctrl+shift+F11";

#[test]
fn grab_conflict_message_matches_python() {
    let Some((conn, screen)) = connect() else {
        return;
    };
    let root = conn.setup().roots[screen].root;
    let hk = parse_hotkey(&conn, TEST_HOTKEY).expect("hotkey parses");

    // Another client grabs first…
    let (conn2, screen2) = connect().expect("second connection");
    let root2 = conn2.setup().roots[screen2].root;
    if let Err(e) = grab(&conn2, root2, &hk) {
        eprintln!("SKIP: {TEST_HOTKEY} already held by another application: {e}");
        return;
    }

    // …so our grab must fail the way Python's `grab_hotkey` did:
    // three attempts (400 ms apart), then RuntimeError with the error
    // class name — verified against
    // `RuntimeError: hotkey 'ctrl+shift+F11' is already grabbed by
    // another application (BadAccess)`.
    let started = Instant::now();
    let err = grab(&conn, root, &hk).expect_err("second grab must fail");
    assert_eq!(
        err.to_string(),
        "hotkey 'ctrl+shift+F11' is already grabbed by another application (BadAccess)"
    );
    // Three attempts with two 400 ms sleeps between them.
    assert!(
        started.elapsed() >= Duration::from_millis(750),
        "retries must back off ({:?})",
        started.elapsed()
    );

    // Release the first client → the grab succeeds, and ungrabbing
    // leaves nothing behind (a third grab must work).
    ungrab(&conn2, root2, &hk);
    grab(&conn, root, &hk).expect("grab succeeds once released");
    ungrab(&conn, root, &hk);
}

#[test]
fn typer_types_into_a_focused_test_window() {
    let Some((conn, screen)) = connect() else {
        return;
    };
    let root = conn.setup().roots[screen].root;
    let white = conn.setup().roots[screen].white_pixel;

    // A small window of our own, focused, receiving KeyPress events.
    let win = conn.generate_id().expect("window id");
    conn.create_window(
        COPY_DEPTH_FROM_PARENT,
        win,
        root,
        0,
        0,
        320,
        120,
        0,
        WindowClass::INPUT_OUTPUT,
        0,
        &CreateWindowAux::new().background_pixel(white),
    )
    .expect("create window");
    conn.change_window_attributes(
        win,
        &ChangeWindowAttributesAux::new()
            .event_mask(EventMask::KEY_PRESS | EventMask::STRUCTURE_NOTIFY),
    )
    .expect("select");
    conn.map_window(win).expect("map");
    conn.flush().expect("flush");
    // The window manager maps asynchronously (MapRequest → MapWindow);
    // SetInputFocus needs the window viewable, so wait for MapNotify —
    // otherwise the request fails with BadMatch and focus never moves.
    if !wait_mapped(&conn, win) {
        eprintln!("SKIP: window never became viewable (no WM?)");
        let _ = conn.destroy_window(win);
        let _ = conn.flush();
        return;
    }

    let saved = conn
        .get_input_focus()
        .expect("get focus")
        .reply()
        .expect("focus reply");
    conn.set_input_focus(InputFocus::POINTER_ROOT, win, CURRENT_TIME)
        .expect("set focus");
    conn.flush().expect("flush");
    let now = conn
        .get_input_focus()
        .expect("get focus")
        .reply()
        .expect("focus reply");
    if now.focus != win {
        eprintln!("SKIP: window manager refused focus (focus={:?})", now.focus);
        let _ = conn.destroy_window(win);
        let _ = conn.flush();
        return;
    }

    // Type: 'H' and '!' need Shift, 'é' is absent from a US layout →
    // scratch keycode. Everything must arrive on OUR window, in order.
    let typer = Typer::new(&conn).expect("typer");
    let text = "Hi!é";
    typer.type_text(text).expect("type");
    std::thread::sleep(Duration::from_millis(500));

    let mut presses: Vec<u8> = Vec::new();
    while let Some(ev) = conn.poll_for_event().expect("poll") {
        if let Event::KeyPress(p) = ev {
            presses.push(p.detail);
        }
    }

    // Restore the session exactly as we found it.
    let _ = conn.set_input_focus(saved.revert_to, saved.focus, CURRENT_TIME);
    let _ = conn.destroy_window(win);
    let _ = conn.flush();

    let expected = expected_presses(&conn, text);
    assert_eq!(
        presses, expected,
        "XTest must deliver exactly the expected keycode sequence"
    );

    // If 'é' went through the scratch keycode, its mapping row must be
    // cleared again (Python's `_type_via_scratch` final step).
    if expected.last() == Some(&typer.scratch_keycode()) {
        let row = conn
            .get_keyboard_mapping(typer.scratch_keycode(), 1)
            .expect("mapping")
            .reply()
            .expect("mapping reply");
        assert!(
            row.keysyms.iter().all(|&s| s == 0),
            "scratch mapping must be cleared after typing: {:?}",
            row.keysyms
        );
    }
}

/// Independently re-derive the keycode sequence the Typer should emit for
/// `text`: unshifted hit → the key; shifted hit → Shift + key; no hit →
/// the scratch keycode. (Python `_type_char`'s decision table.)
fn expected_presses(conn: &RustConnection, text: &str) -> Vec<u8> {
    let setup = conn.setup();
    let min = setup.min_keycode;
    let count = setup.max_keycode - min + 1;
    let reply: GetKeyboardMappingReply = conn
        .get_keyboard_mapping(min, count)
        .expect("mapping")
        .reply()
        .expect("mapping reply");
    let kpc = reply.keysyms_per_keycode as usize;
    let row_of = |keycode: u8| -> Vec<u32> {
        let i = (keycode - min) as usize;
        reply
            .keysyms
            .get(i * kpc..(i + 1) * kpc)
            .unwrap_or(&[])
            .to_vec()
    };

    let shift = primary_keycode(conn, 0xffe1)
        .expect("keymap query")
        .unwrap_or(0); // Shift_L
    let scratch = reply
        .keysyms
        .chunks(kpc)
        .position(|row| row.iter().all(|&s| s == 0))
        .map(|i| min + i as u8)
        .unwrap_or(setup.max_keycode);

    let mut out = Vec::new();
    for ch in text.chars() {
        let keysym = asr24live_x11::keysym_for_char(ch).expect("keysym");
        let Some(keycode) = primary_keycode(conn, keysym).expect("keymap query") else {
            out.push(scratch);
            continue;
        };
        let row = row_of(keycode);
        if row.first().copied().unwrap_or(0) == keysym {
            out.push(keycode);
        } else if row.get(1).copied().unwrap_or(0) == keysym {
            out.push(shift);
            out.push(keycode);
        } else {
            out.push(scratch);
        }
    }
    out
}
