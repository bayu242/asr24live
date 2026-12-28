//! The control channel — how the outside world reaches a running
//! daemon (Wayland plan §5.2, decision §8 Q4): **D-Bus primary, control
//! socket fallback**.
//!
//! - `asr24live toggle` (compositor keybindings, the gsettings writer's
//!   custom keybinding, the CLI tier's documented binding) goes through
//!   D-Bus when a session bus is up, else through the socket below.
//! - `Rebind` re-opens the GlobalShortcuts portal binding dialog
//!   (Settings → "Rebind in desktop settings…", Phase 2).
//!
//! The socket lives next to the pid file in the state dir and speaks
//! one command per connection: a line in, a line out. The daemon owns
//! it; the client side here is shared by the CLI, the gsettings
//! binding's command and the GUI's rebind button.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

use crate::paths;

/// One command line in / one line out; `err …` carries the reason.
pub const TIMEOUT: Duration = Duration::from_secs(3);

/// The commands the daemon understands (socket wire format is the
/// lowercase name, one per line).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// Toggle recording (the hotkey equivalent).
    Toggle,
    /// Re-run the portal hotkey binding dialog (Phase 2 rebind UX).
    Rebind,
}

impl Command {
    pub fn as_str(&self) -> &'static str {
        match self {
            Command::Toggle => "toggle",
            Command::Rebind => "rebind",
        }
    }

    /// Parse a wire line (shared by the daemon's socket server and
    /// tests).
    pub fn parse(line: &str) -> Option<Command> {
        match line.trim() {
            "toggle" => Some(Command::Toggle),
            "rebind" => Some(Command::Rebind),
            _ => None,
        }
    }
}

/// `~/.local/state/asr24live/control.sock` (next to `daemon.pid`).
pub fn control_socket() -> PathBuf {
    paths::state_dir().join("control.sock")
}

// --- D-Bus transport (decision §8 Q4: primary, socket is fallback) --------

/// The daemon's well-known bus name (reverse of the project site).
pub const DBUS_NAME: &str = "io.github.bayu242.asr24live";
pub const DBUS_PATH: &str = "/io/github/bayu242/asr24live";
pub const DBUS_IFACE: &str = "io.github.bayu242.asr24live.Control";

/// Is a system-tray host (StatusNotifierWatcher) on the session bus?
/// GNOME only has one with an AppIndicator-style extension. The tray
/// spawn checks this so it can decline instead of registering an icon
/// that no host will ever show — which would strand the app behind an
/// invisible tray when the window closes.
pub fn sni_watcher_present() -> bool {
    let Ok(conn) = zbus::blocking::Connection::session() else {
        return false;
    };
    let Ok(proxy) = zbus::blocking::Proxy::new(
        &conn,
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
    ) else {
        return false;
    };
    proxy
        .call::<_, _, bool>("NameHasOwner", &("org.kde.StatusNotifierWatcher"))
        .unwrap_or(false)
}

/// Send one command to the running daemon: **D-Bus primary, control
/// socket fallback** (§8 Q4). `Err` is user-facing ("is the app
/// running?").
pub fn send(command: Command) -> Result<(), String> {
    if let Ok(bus) = zbus::blocking::Connection::session() {
        if let Ok(proxy) = zbus::blocking::Proxy::new(&bus, DBUS_NAME, DBUS_PATH, DBUS_IFACE) {
            let method = match command {
                Command::Toggle => "Toggle",
                Command::Rebind => "Rebind",
            };
            if proxy.call_method::<_, ()>(method, &()).is_ok() {
                return Ok(());
            }
        }
    }
    send_command(command)
        .map_err(|_| "asr24live is not running (start the app, then try again)".to_string())
}

/// Send one command over the control socket. `Ok(())` means the daemon
/// acknowledged; the string on `Err` is user-facing (no daemon, socket
/// stale, daemon refused).
pub fn send_command(command: Command) -> Result<(), String> {
    let path = control_socket();
    let mut stream = UnixStream::connect(&path)
        .map_err(|e| format!("no daemon control socket at {}: {e}", path.display()))?;
    let _ = stream.set_read_timeout(Some(TIMEOUT));
    let _ = stream.set_write_timeout(Some(TIMEOUT));

    stream
        .write_all(command.as_str().as_bytes())
        .and_then(|_| stream.write_all(b"\n"))
        .and_then(|_| stream.flush())
        .map_err(|e| format!("control write failed: {e}"))?;

    let mut line = String::new();
    BufReader::new(stream)
        .read_line(&mut line)
        .map_err(|e| format!("control read failed: {e}"))?;
    match line.trim() {
        "ok" => Ok(()),
        other => Err(other.trim_start_matches("err ").to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_round_trip_through_the_wire_names() {
        for cmd in [Command::Toggle, Command::Rebind] {
            assert_eq!(Command::parse(cmd.as_str()), Some(cmd));
        }
        assert_eq!(Command::parse("toggle \n"), Some(Command::Toggle));
        assert_eq!(Command::parse("explode"), None);
        assert_eq!(Command::parse(""), None);
    }
}
