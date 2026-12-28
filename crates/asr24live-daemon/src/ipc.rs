//! The control channel server (plan §5.2, decision §8 Q4) — **D-Bus
//! primary, control-socket fallback**, always running while the daemon
//! loop is up.
//!
//! `asr24live toggle` (compositor keybindings, the gsettings tier's
//! custom binding) reaches the daemon through either transport; the
//! GUI's "Rebind in desktop settings…" button sends `Rebind` the same
//! way. The socket (`~/.local/state/asr24live/control.sock`, one
//! command line in / one line out) exists for sessions without a bus.
//!
//! Both threads swallow their own failures — the hotkey itself never
//! depends on IPC being reachable (policy 4), and `doctor` reports
//! what is up.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::mpsc;
use std::time::Duration;

use asr24live_core::{control_socket, Command};

/// How long one socket command may take end-to-end.
const SOCKET_TIMEOUT: Duration = Duration::from_secs(3);

/// Serve both transports on their own threads. `presses` gets one `()`
/// per toggle; `ctl` carries rebind requests (forwarded to the portal
/// hotkey thread when that tier is active).
pub(crate) fn spawn(presses: mpsc::Sender<()>, ctl: async_channel::Sender<Command>) {
    // --- socket: always tried, even headless.
    {
        let (presses, ctl) = (presses.clone(), ctl.clone());
        std::thread::Builder::new()
            .name("asr24live-ipc-socket".into())
            .spawn(move || socket_loop(presses, ctl))
            .expect("spawn ipc socket thread");
    }

    // --- D-Bus: primary transport (§8 Q4).
    std::thread::Builder::new()
        .name("asr24live-ipc-dbus".into())
        .spawn(move || dbus_loop(presses, ctl))
        .expect("spawn ipc dbus thread");
}

fn socket_loop(presses: mpsc::Sender<()>, ctl: async_channel::Sender<Command>) {
    let path = control_socket();
    // A stale socket from a killed run blocks the bind.
    let _ = std::fs::remove_file(&path);
    let listener = match UnixListener::bind(&path) {
        Ok(l) => l,
        Err(e) => {
            eprintln!(
                "asr24live ipc: no control socket at {}: {e}",
                path.display()
            );
            return;
        }
    };
    // The socket dies with the daemon (next run rebinds).
    while let Ok((stream, _)) = listener.accept() {
        let _ = stream.set_read_timeout(Some(SOCKET_TIMEOUT));
        let _ = stream.set_write_timeout(Some(SOCKET_TIMEOUT));
        serve_socket(stream, &presses, &ctl);
    }
}

fn serve_socket(
    mut stream: UnixStream,
    presses: &mpsc::Sender<()>,
    ctl: &async_channel::Sender<Command>,
) {
    let mut line = String::new();
    if BufReader::new(&mut stream).read_line(&mut line).is_err() {
        return;
    }
    let reply = match Command::parse(&line) {
        Some(Command::Toggle) => match presses.send(()) {
            Ok(()) => "ok".to_string(),
            Err(_) => "err daemon is shutting down".to_string(),
        },
        Some(Command::Rebind) => match ctl.send_blocking(Command::Rebind) {
            Ok(()) => "ok".to_string(),
            Err(_) => "err no hotkey backend to rebind".to_string(),
        },
        None => "err unknown command (expected toggle or rebind)".to_string(),
    };
    let _ = stream.write_all(reply.as_bytes());
    let _ = stream.write_all(b"\n");
    let _ = stream.flush();
}

// --- D-Bus ----------------------------------------------------------------

/// The interface the bus exposes: `Toggle()` / `Rebind()`.
struct Control {
    presses: mpsc::Sender<()>,
    ctl: async_channel::Sender<Command>,
}

#[allow(non_snake_case)]
// D-Bus members are conventionally Capitalized.
// The name must be a literal here (macro limitation); it duplicates
// `asr24live_core::control::DBUS_IFACE`.
#[zbus::interface(name = "io.github.bayu242.asr24live.Control")]
impl Control {
    /// Toggle recording — the hotkey equivalent.
    fn Toggle(&self) {
        let _ = self.presses.send(());
    }

    /// Re-open the portal binding dialog (Settings ▸ rebind).
    fn Rebind(&self) {
        let _ = self.ctl.send_blocking(Command::Rebind);
    }
}

fn dbus_loop(presses: mpsc::Sender<()>, ctl: async_channel::Sender<Command>) {
    let conn = zbus::blocking::connection::Builder::session()
        .and_then(|b| b.name(asr24live_core::control::DBUS_NAME))
        .and_then(|b| b.serve_at(asr24live_core::control::DBUS_PATH, Control { presses, ctl }))
        .and_then(|b| b.build());
    let conn = match conn {
        Ok(conn) => conn,
        Err(e) => {
            // No bus / name taken (another daemon?) — the socket path
            // still works; doctor explains.
            eprintln!("asr24live ipc: no D-Bus control service: {e}");
            return;
        }
    };
    // The blocking connection serves requests on its own executor;
    // holding it keeps the name for the daemon's lifetime.
    loop {
        std::thread::sleep(Duration::from_secs(3600));
        let _ = &conn;
    }
}
