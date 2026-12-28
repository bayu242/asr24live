//! Injection tier 1 — libei/EIS via the XDG RemoteDesktop portal
//! (plan §5.3; `ashpd` + `reis`).
//!
//! Reaches GNOME 47+ and KDE Plasma 6+ where nothing else types. The
//! portal session needs one consent ("allow input emulation"); we cache
//! the portal's restore token in the state dir so subsequent runs are
//! silent until the user revokes it (wdotool's flow, `PersistMode::
//! ExplicitlyRevoked`).
//!
//! Threads (wdotool's shape — reis's event stream blocks, so it owns a
//! thread; typing runs on the caller's thread through shared state):
//!
//! - **dispatcher** — `EiConvertEventIterator::next()` answers pings,
//!   binds seats (keyboard first — KWin drops a keyboard bound in the
//!   same call as pointers, KDE bug 520464), tracks the keyboard
//!   device + its server keymap, and flags readiness.
//! - **caller** — `type_text` resolves chars to keycodes in the
//!   *server's* keymap (EIS owns the keymap; a sender can only emit
//!   keycodes that exist there — chars the layout lacks are skipped
//!   and reported), then `start_emulating → key events → frame →
//!   stop_emulating → flush` per character.
//!
//! Unicode note: bounded by the server layout (unlike vkbd, which
//! uploads its own keymap) — that is why libei is not the wlroots
//! default and why the fallback chain continues to vkbd (§5.3).

use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ashpd::desktop::remote_desktop::{
    ConnectToEISOptions, DeviceType, RemoteDesktop, SelectDevicesOptions, StartOptions,
};
use ashpd::desktop::{CreateSessionOptions, PersistMode};
use reis::ei;
use reis::event::{self as rev, DeviceCapability, EiEvent};
// reis re-exports its enumflags2 — one source of truth for the
// capability flag type.
use reis::enumflags2::BitFlags;
use xkbcommon::xkb;

use crate::Error;

/// Handshake name (shows up in EIS logs / device listings).
const APP_NAME: &str = "asr24live";

/// How long `open` waits for the first usable keyboard (the portal
/// dialog can take a while on a cold desktop — wdotool ships 15 s).
const READY_TIMEOUT: Duration = Duration::from_secs(15);

/// Inter-key cadence — matches the XTest typer.
const KEY_DELAY: Duration = Duration::from_millis(12);

/// The portal restore-token cache (`~/.local/state/asr24live/`).
fn token_file() -> std::path::PathBuf {
    asr24live_core::paths::state_dir().join("portal-eis-token")
}

/// The live EIS session. Clone-free handle; both threads share the
/// [`State`] behind it.
pub struct Libei {
    state: Arc<Mutex<State>>,
}

struct State {
    connection: rev::Connection,
    keyboard: Option<rev::Device>,
    keymap: Option<SafeKeymap>,
    /// The server hung up (Disconnected or stream end).
    dead: bool,
    /// A keyboard device reached the Resumed state (typing on a paused
    /// device is a protocol violation).
    resumed: bool,
    /// Client sequence counter for emulating bursts.
    sequence: u32,
}

// xkb_keymap is documented thread-safe for read-only use (wdotool ships
// the same wrapper); we only ever read it, behind the State mutex.
struct SafeKeymap(xkb::Keymap);
unsafe impl Send for SafeKeymap {}
unsafe impl Sync for SafeKeymap {}

impl Libei {
    /// Portal session → EIS handshake → dispatcher thread → wait for a
    /// usable keyboard. `Err` carries the reason (portal missing,
    /// consent denied, timeout) so the facade can fall back.
    pub fn open() -> Result<Libei, Error> {
        // The portal part runs here (ashpd under smol); the result — an
        // `ei::Context`, which *is* Send — moves into the dispatcher.
        // The converted event stream is NOT Send (reis keeps
        // `dyn FnOnce` callbacks in its converter), so the handshake
        // and the iterator both live and die on that thread.
        let context = open_context().map_err(Error::Open)?;
        let (state_tx, state_rx) = std::sync::mpsc::channel::<Result<Arc<Mutex<State>>, String>>();

        std::thread::Builder::new()
            .name("asr24live-libei".into())
            .spawn(move || {
                // The handshake and the iterator both live and die on
                // this thread (the converted stream is !Send).
                let (connection, iterator) = match context
                    .handshake_blocking(APP_NAME, ei::handshake::ContextType::Sender)
                {
                    Ok(pair) => pair,
                    Err(e) => {
                        let _ = state_tx.send(Err(format!("EI handshake failed: {e}")));
                        return;
                    }
                };
                let _ = connection.flush();
                let state = Arc::new(Mutex::new(State {
                    connection,
                    keyboard: None,
                    keymap: None,
                    dead: false,
                    resumed: false,
                    sequence: 0,
                }));
                if state_tx.send(Ok(Arc::clone(&state))).is_err() {
                    return; // caller gave up
                }

                // Dispatcher: `EiConvertEventIterator` is a blocking
                // Iterator (handshake_blocking) — a for-loop is the
                // whole loop; it also answers pings (reis replies
                // inside the converter) and keeps devices tracked.
                for item in iterator {
                    match item {
                        Ok(event) => {
                            let mut st = lock(&state);
                            handle_event(&mut st, &event);
                        }
                        Err(e) => {
                            eprintln!("asr24live libei: stream error: {e}");
                            lock(&state).dead = true;
                            break;
                        }
                    }
                }
                lock(&state).dead = true;
            })
            .map_err(|e| Error::Open(format!("spawn: {e}")))?;

        // The handshake result (fast — no user interaction here).
        let state = state_rx
            .recv()
            .map_err(|_| Error::Open("the libei thread exited".into()))?
            .map_err(Error::Open)?;

        // Wait for readiness: keyboard + keymap + Resumed, or death.
        let deadline = Instant::now() + READY_TIMEOUT;
        loop {
            let (ready, dead) = {
                let st = lock(&state);
                (
                    st.keyboard.is_some() && st.keymap.is_some() && st.resumed,
                    st.dead,
                )
            };
            if dead {
                return Err(Error::Open(
                    "the EIS server disconnected (consent denied?)".into(),
                ));
            }
            if ready {
                return Ok(Libei { state });
            }
            if Instant::now() > deadline {
                return Err(Error::Open(
                    "timed out waiting for an EIS keyboard — was the portal consent dialog \
                     dismissed? (GNOME: Settings ▸ Sharing; KDE: check the remote-desktop prompt)"
                        .into(),
                ));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Type `text` through the server keymap. Chars the layout cannot
    /// produce are skipped; if *nothing* could be typed that is an
    /// error (the facade should not report success silently).
    pub fn type_text(&mut self, text: &str) -> Result<(), Error> {
        // One locked scope gathers everything that needs the shared
        // state; the key events themselves run lock-free afterwards.
        let (device, serial, seq, plan, shift_kc, missing, dead) = {
            let mut st = lock(&self.state);
            if st.dead {
                return Err(Error::Failed("the EIS session died".into()));
            }
            let Some(device) = st.keyboard.clone() else {
                return Err(Error::Failed("no EIS keyboard device".into()));
            };
            let Some(keymap) = st.keymap.as_ref() else {
                return Err(Error::Failed("no keymap received from EIS".into()));
            };

            // Resolve every char; Unicode beyond the server layout is
            // skipped (module docs) — an empty plan means nothing types.
            let mut plan = Vec::with_capacity(text.chars().count());
            let mut missing = 0usize;
            for ch in text.chars() {
                let sym = xkb::Keysym::from_char(ch);
                match find_keysym(&keymap.0, sym) {
                    Some(hit) => plan.push(hit),
                    None => missing += 1,
                }
            }
            let shift_kc = find_keysym(&keymap.0, xkb::Keysym::from(xkb::keysyms::KEY_Shift_L))
                .map(|(kc, _)| kc);
            let serial = st.connection.serial();
            st.sequence = st.sequence.wrapping_add(1);
            (device, serial, st.sequence, plan, shift_kc, missing, false)
        };
        if dead || plan.is_empty() {
            return Err(Error::Failed(
                "none of the text is producible with the server's keyboard layout".into(),
            ));
        }

        let kb = device.interface::<ei::Keyboard>();
        let Some(kb) = kb else {
            return Err(Error::Failed(
                "the keyboard device lost its ei_keyboard interface".into(),
            ));
        };
        let dev = device.device();
        let started = Instant::now();
        dev.start_emulating(serial, seq);
        for (keycode, needs_shift) in plan {
            if needs_shift {
                if let Some(kc) = shift_kc {
                    kb.key(kc, ei::keyboard::KeyState::Press);
                }
            }
            kb.key(keycode, ei::keyboard::KeyState::Press);
            kb.key(keycode, ei::keyboard::KeyState::Released);
            if needs_shift {
                if let Some(kc) = shift_kc {
                    kb.key(kc, ei::keyboard::KeyState::Released);
                }
            }
            // The whole character goes inside one frame.
            dev.frame(serial, started.elapsed().as_micros() as u64);
            let _ = lock(&self.state).connection.flush();
            std::thread::sleep(KEY_DELAY);
        }
        dev.stop_emulating(serial);
        lock(&self.state)
            .connection
            .flush()
            .map_err(|e| Error::Failed(format!("EI flush failed: {e}")))?;
        if missing > 0 {
            // Partial delivery: report it, but the typed part stands.
            return Err(Error::Failed(format!(
                "{missing} character(s) skipped — not in the server keyboard layout"
            )));
        }
        Ok(())
    }
}

/// Handle one event on the dispatcher (device/seat tracking).
fn handle_event(st: &mut State, event: &EiEvent) {
    match event {
        EiEvent::SeatAdded(ev) => {
            // Keyboard first, then the full set — KWin (Plasma 6.6)
            // drops a keyboard bound together with pointers
            // (KDE bug 520464; wdotool does the same two-stage bind).
            ev.seat.bind_capabilities(DeviceCapability::Keyboard.into());
            let _ = st.connection.flush();
            let caps: BitFlags<DeviceCapability> = DeviceCapability::Keyboard
                | DeviceCapability::Pointer
                | DeviceCapability::PointerAbsolute
                | DeviceCapability::Button
                | DeviceCapability::Scroll;
            ev.seat.bind_capabilities(caps);
            let _ = st.connection.flush();
        }
        EiEvent::DeviceAdded(ev) => {
            let device = &ev.device;
            if device.has_capability(DeviceCapability::Keyboard) {
                st.keyboard = Some(device.clone());
                if let Some(km) = device.keymap() {
                    match load_keymap(km) {
                        Ok(keymap) => st.keymap = Some(SafeKeymap(keymap)),
                        Err(e) => eprintln!("asr24live libei: keymap load failed: {e}"),
                    }
                }
            }
        }
        EiEvent::DeviceRemoved(ev) => {
            if st.keyboard.as_ref() == Some(&ev.device) {
                st.keyboard = None;
            }
        }
        EiEvent::DeviceResumed(ev) => {
            if st.keyboard.as_ref() == Some(&ev.device) {
                st.resumed = true;
            }
        }
        EiEvent::Disconnected(ev) => {
            eprintln!(
                "asr24live libei: EIS disconnected: {:?} ({:?})",
                ev.reason, ev.explanation
            );
            st.dead = true;
        }
        _ => {}
    }
}

/// Load the server's keymap (an fd + size on the keyboard device).
fn load_keymap(km: &rev::Keymap) -> Result<xkb::Keymap, String> {
    let fd = km
        .fd
        .try_clone()
        .map_err(|e| format!("keymap fd clone: {e}"))?;
    let ctx = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
    // SAFETY: new_from_fd reads `km.size` bytes from `fd`; the fd is a
    // read-only memfd of exactly that size, owned for the call.
    let keymap = unsafe {
        xkb::Keymap::new_from_fd(
            &ctx,
            fd,
            km.size as usize,
            xkb::KEYMAP_FORMAT_TEXT_V1,
            xkb::KEYMAP_COMPILE_NO_FLAGS,
        )
    }
    .map_err(|e| format!("keymap parse: {e}"))?
    .ok_or_else(|| "keymap parse returned null".to_string())?;
    Ok(keymap)
}

/// Find the (evdev) keycode producing `target` at level 0/1 — level 1
/// needs Shift. Mirrors wdotool's scan.
fn find_keysym(keymap: &xkb::Keymap, target: xkb::Keysym) -> Option<(u32, bool)> {
    for keycode in keymap.min_keycode().raw()..=keymap.max_keycode().raw() {
        for level in 0..=1 {
            let syms = keymap.key_get_syms_by_level(xkb::Keycode::new(keycode), 0, level);
            if syms.contains(&target) {
                // evdev keycodes are xkb keycodes minus 8.
                return Some((keycode.saturating_sub(8), level == 1));
            }
        }
    }
    None
}

/// Open the EI context: `LIBEI_SOCKET` (tests) or the RemoteDesktop
/// portal with the restore-token cache.
fn open_context() -> Result<ei::Context, String> {
    if let Ok(Some(context)) = ei::Context::connect_to_env() {
        return Ok(context);
    }

    smol::block_on(async {
        let remote = RemoteDesktop::new()
            .await
            .map_err(|e| format!("portal: {e}"))?;
        let session = remote
            .create_session(CreateSessionOptions::default())
            .await
            .map_err(|e| format!("portal session: {e}"))?;

        // Cached token first; on failure retry once without it (a new
        // consent dialog), then persist whatever token comes back.
        let cached = std::fs::read_to_string(token_file())
            .ok()
            .filter(|t| !t.trim().is_empty());
        let selected = match session_flow(&remote, &session, cached.as_deref()).await {
            Ok(selected) => selected,
            Err(first) if cached.is_some() => {
                // Stale token — force the dialog with one retry.
                match session_flow(&remote, &session, None).await {
                    Ok(selected) => selected,
                    Err(second) => {
                        return Err(format!(
                            "RemoteDesktop consent failed: {first}; retry: {second}"
                        ))
                    }
                }
            }
            Err(only) => return Err(format!("RemoteDesktop consent failed: {only}")),
        };
        if let Some(token) = selected.restore_token() {
            let _ = std::fs::write(token_file(), token);
        }

        let fd = remote
            .connect_to_eis(&session, ConnectToEISOptions::default())
            .await
            .map_err(|e| format!("ConnectToEIS: {e}"))?;
        ei::Context::new(UnixStream::from(fd)).map_err(|e| format!("EI context: {e}"))
    })
}

/// select_devices + start — the consent dialog lands on `select_devices`
/// (with the restore token attached when we have one); `start`'s
/// response carries the granted devices and the fresh token.
async fn session_flow(
    remote: &RemoteDesktop,
    session: &ashpd::desktop::Session<RemoteDesktop>,
    token: Option<&str>,
) -> Result<ashpd::desktop::remote_desktop::SelectedDevices, String> {
    let opts = SelectDevicesOptions::default()
        .set_devices(DeviceType::KEYBOARD)
        .set_persist_mode(PersistMode::ExplicitlyRevoked)
        .set_restore_token(token);
    remote
        .select_devices(session, opts)
        .await
        .map_err(|e| e.to_string())?;
    let request = remote
        .start(session, None, StartOptions::default())
        .await
        .map_err(|e| e.to_string())?;
    request.response().map_err(|e| e.to_string())
}

fn lock(state: &Arc<Mutex<State>>) -> std::sync::MutexGuard<'_, State> {
    state.lock().unwrap_or_else(|p| p.into_inner())
}
