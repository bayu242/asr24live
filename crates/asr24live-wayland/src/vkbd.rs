//! Injection tier 2 — `zwp_virtual_keyboard_v1`, the wtype protocol
//! (plan §5.3).
//!
//! Works on wlroots-family compositors (sway, Hyprland, river, labwc,
//! niri, Wayfire) and is fully silent — no dialogs, no daemon. Unicode
//! is solved the wtype way: instead of hunting keycodes in the active
//! layout (the X11 scratch-keycode dance), we upload our **own
//! minimal keymap** where every character we are about to type has its
//! own key, then press those keys:
//!
//! 1. unique chars → keysyms (`xkbcommon::utf32_to_keysym`, with
//!    `\n`/`\t` → Return/Tab like wrtype),
//! 2. a keymap string: `<K1> = 9; … key <K1> { [keysym] };` with
//!    standard `types`/`compat` includes (the compositor compiles it
//!    with its own xkbcommon),
//! 3. the keymap goes over a memfd, then each char is a
//!    press/release on its key.
//!
//! The protocol object has no events, so there is no dispatch loop —
//! open, type, flush. One connection per process; the keymap is
//! rebuilt whenever a text contains a char we have not mapped yet
//! (stable keycodes keep the rebuilds rare).

use std::collections::HashMap;
use std::os::fd::AsFd as _;
use std::time::Duration;

use wayland_client::{
    globals::{registry_queue_init, GlobalListContents},
    protocol::{wl_registry, wl_seat},
    Connection, Dispatch, QueueHandle,
};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::{
    zwp_virtual_keyboard_manager_v1, zwp_virtual_keyboard_v1,
};
use xkbcommon::xkb;

use crate::Error;

/// Press→release gap — the XTest typer's 12 ms cadence.
const KEY_DELAY: Duration = Duration::from_millis(12);

/// First keycode of our private range (Linux keycodes start at 8;
/// 255+ never collides with real evdev codes in practice — wtype and
/// wrtype both allocate from the top of the evdev space).
const FIRST_KEYCODE: u32 = 255;

/// Dispatch state for the one-shot setup roundtrip (the vkbd protocol
/// has no events, so everything after setup is plain requests).
#[derive(Default)]
struct Globals {
    seat: Option<wl_seat::WlSeat>,
    vkbd_manager: Option<zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1>,
}

/// The open virtual keyboard.
pub struct Vkbd {
    conn: Connection,
    vkbd: zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
    /// keysym → keycode, grows across `type_text` calls.
    mapped: HashMap<xkb::Keysym, u32>,
    next_keycode: u32,
}

impl Vkbd {
    /// Connect, grab a seat, create the virtual keyboard. Fails when
    /// the compositor has no `zwp_virtual_keyboard_manager_v1` (GNOME,
    /// some others) or there is no Wayland session.
    pub fn open() -> Result<Vkbd, Error> {
        let conn = Connection::connect_to_env()
            .map_err(|e| Error::Open(format!("no Wayland session: {e}")))?;

        let (globals, mut queue) = registry_queue_init::<Globals>(&conn)
            .map_err(|e| Error::Open(format!("Wayland registry: {e}")))?;
        let qh = queue.handle();

        let mut state = Globals::default();
        for global in globals.contents().clone_list() {
            // First of each wins (single-keyboard typing does not care
            // which seat); version 1 suffices for both protocols.
            match global.interface.as_str() {
                "wl_seat" if state.seat.is_none() => {
                    if let Ok(seat) = globals.bind(&qh, 1..=1, ()) {
                        state.seat = Some(seat);
                    }
                }
                "zwp_virtual_keyboard_manager_v1" if state.vkbd_manager.is_none() => {
                    if let Ok(manager) = globals.bind(&qh, 1..=1, ()) {
                        state.vkbd_manager = Some(manager);
                    }
                }
                _ => {}
            }
        }
        queue
            .roundtrip(&mut state)
            .map_err(|e| Error::Open(format!("Wayland roundtrip failed: {e}")))?;

        let Some(seat) = state.seat else {
            return Err(Error::Open("no wl_seat in the registry".into()));
        };
        let Some(manager) = state.vkbd_manager else {
            return Err(Error::Open(
                "the compositor does not support zwp_virtual_keyboard_manager_v1 \
                 (GNOME-style) — falling back"
                    .into(),
            ));
        };
        let vkbd = manager.create_virtual_keyboard(&seat, &qh, ());
        let _ = conn.flush();

        Ok(Vkbd {
            conn,
            vkbd,
            mapped: HashMap::new(),
            next_keycode: FIRST_KEYCODE,
        })
    }

    /// Type `text`: (re)build the keymap so every char has a key,
    /// upload it, then press/release each char's key.
    pub fn type_text(&mut self, text: &str) -> Result<(), Error> {
        if text.is_empty() {
            return Ok(());
        }

        // 1. keysyms for every char, mapping new ones onto fresh keys.
        let mut plan: Vec<(xkb::Keysym, u32)> = Vec::with_capacity(text.len());
        let mut fresh = false;
        for ch in text.chars() {
            let keysym = keysym_for(ch);
            let keycode = match self.mapped.get(&keysym) {
                Some(&kc) => kc,
                None => {
                    let kc = self.next_keycode;
                    self.next_keycode += 1;
                    self.mapped.insert(keysym, kc);
                    fresh = true;
                    kc
                }
            };
            plan.push((keysym, keycode));
        }

        // 2. Upload the (possibly extended) keymap.
        if fresh {
            let keymap = build_keymap(&self.mapped);
            upload_keymap(&self.vkbd, &keymap)?;
        }

        // 3. Press/release each key with the XTest cadence. The
        // protocol's `key(time, key, state)` takes milliseconds and
        // 0/1 for released/pressed.
        let mut time = 0u32;
        for (_, keycode) in &plan {
            time = time.wrapping_add(KEY_DELAY.as_millis() as u32);
            self.vkbd.key(time, *keycode, 1);
            let _ = self.flush();
            std::thread::sleep(KEY_DELAY);
            time = time.wrapping_add(KEY_DELAY.as_millis() as u32);
            self.vkbd.key(time, *keycode, 0);
            let _ = self.flush();
            std::thread::sleep(KEY_DELAY);
        }
        self.flush()
    }

    fn flush(&self) -> Result<(), Error> {
        // The vkbd object carries no events, so a plain socket flush
        // is all the dispatching this backend ever needs.
        self.conn
            .flush()
            .map_err(|e| Error::Failed(format!("Wayland flush failed: {e}")))
    }
}

// The dispatch impls the setup roundtrip needs. The vkbd protocol has
// no events and we never touch the seat, so all of these are no-ops —
// `registry_queue_init` drives the registry itself.

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Globals {
    fn event(
        _state: &mut Self,
        _registry: &wl_registry::WlRegistry,
        _event: wl_registry::Event,
        _data: &GlobalListContents,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for Globals {
    fn event(
        _state: &mut Self,
        _seat: &wl_seat::WlSeat,
        _event: wl_seat::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1, ()> for Globals {
    fn event(
        _state: &mut Self,
        _proxy: &zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1,
        _event: zwp_virtual_keyboard_manager_v1::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1, ()> for Globals {
    fn event(
        _state: &mut Self,
        _vkbd: &zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
        _event: zwp_virtual_keyboard_v1::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

/// `\n`/`\t` → Return/Tab (wrtype's remap); everything else through
/// xkbcommon's Unicode mapping (Latin-1 chars land on their classic
/// keysyms, the rest on 0x01000000|cp).
fn keysym_for(ch: char) -> xkb::Keysym {
    match ch {
        '\n' => xkb::Keysym::from(xkb::keysyms::KEY_Return),
        '\t' => xkb::Keysym::from(xkb::keysyms::KEY_Tab),
        _ => xkb::utf32_to_keysym(ch as u32),
    }
}

/// The keymap text (wrtype's layout): our keycodes at the top of the
/// evdev range, one keysym per key, standard types/compat includes.
fn build_keymap(mapped: &HashMap<xkb::Keysym, u32>) -> String {
    let mut keycodes = String::new();
    let mut symbols = String::new();
    for (&keysym, &keycode) in mapped {
        let name = xkb::keysym_get_name(keysym);
        keycodes.push_str(&format!("<K{keycode}> = {keycode};\n"));
        symbols.push_str(&format!("key <K{keycode}> {{[{name}]}};\n"));
    }
    let max = mapped.values().copied().max().unwrap_or(FIRST_KEYCODE);
    format!(
        "xkb_keymap {{\n\
         xkb_keycodes \"asr24live\" {{\n\
         minimum = {FIRST_KEYCODE};\n\
         maximum = {max};\n\
         {keycodes}\
         }};\n\
         xkb_types \"asr24live\" {{ include \"complete\" }};\n\
         xkb_compatibility \"asr24live\" {{ include \"complete\" }};\n\
         xkb_symbols \"asr24live\" {{\n\
         {symbols}\
         }};\n\
         }};\n"
    )
}

/// Write the keymap into a memfd and hand it to the compositor
/// (format `XKB_V1` = keymap_format_xkb_v1 = 1).
fn upload_keymap(
    vkbd: &zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
    keymap: &str,
) -> Result<(), Error> {
    use std::io::{Seek as _, Write as _};

    let size = keymap.len();
    let fd = rustix::fs::memfd_create(c"asr24live-keymap", rustix::fs::MemfdFlags::CLOEXEC)
        .map_err(|e| Error::Failed(format!("memfd_create: {e}")))?;
    let mut file = std::fs::File::from(fd);
    file.write_all(keymap.as_bytes())
        .and_then(|_| file.flush())
        .map_err(|e| Error::Failed(format!("keymap write: {e}")))?;
    // The compositor mmaps from offset 0 — rewind before sending.
    file.rewind()
        .map_err(|e| Error::Failed(format!("keymap seek: {e}")))?;

    vkbd.keymap(1, file.as_fd(), size as u32);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keymap_text_has_our_keys_and_standard_includes() {
        let mut mapped = HashMap::new();
        mapped.insert(xkb::Keysym::from(0x61), 255); // 'a'
        mapped.insert(xkb::Keysym::from(0x1001e9e), 256); // ẞ
        let keymap = build_keymap(&mapped);
        assert!(keymap.contains("minimum = 255;"));
        assert!(keymap.contains("maximum = 256;"));
        assert!(keymap.contains("<K255> = 255;"));
        assert!(keymap.contains("key <K255> {[a]};"));
        // U+1E9E's canonical xkb name is U1E9E.
        assert!(keymap.contains("key <K256> {[U1E9E]};"));
        assert!(keymap.contains("include \"complete\""));
    }

    #[test]
    fn special_chars_map_to_return_and_tab() {
        assert_eq!(keysym_for('\n').raw(), xkb::keysyms::KEY_Return);
        assert_eq!(keysym_for('\t').raw(), xkb::keysyms::KEY_Tab);
    }
}
