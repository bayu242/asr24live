//! Session probes — what the live desktop can actually do (plan §4.1).
//!
//! Everything here **fails soft**: a probe that cannot run reads as
//! "absent" and lands in [`ProbeResults::notes`], never an error — plan
//! policy 4 ("never crash because a display server is missing").
//!
//! The probes are capability checks, not distro guesses:
//!
//! - **Wayland** — `wayland-client` connects via `$WAYLAND_DISPLAY` and
//!   reads the global registry once: the interface names decide
//!   layer-shell (`zwlr_layer_shell_v1`) and virtual-keyboard
//!   (`zwp_virtual_keyboard_manager_v1`) availability.
//! - **X server** — `x11rb::connect(None)` (parses `$DISPLAY`). On a
//!   Wayland session a positive result *is* XWayland.
//! - **Portals** — the `version` property of each portal interface on
//!   `org.freedesktop.portal.Desktop` over the session bus: a portal that
//!   does not answer does not exist. `RemoteDesktop` ≥ v2 carries
//!   `ConnectToEIS` (libei).
//! - **`ydotool`** — a PATH scan, no subprocess. Phase 3 will extend this
//!   with a daemon-socket check.
//!
//! Selection itself is pure and lives in [`crate::plan`] so it can be
//! unit-tested against faked [`ProbeResults`] — no display required.

use std::env;

use wayland_client::{
    protocol::wl_registry::{self, WlRegistry},
    Connection, Dispatch, QueueHandle,
};

/// Which display-server world we are in (plan §4.1, priority order).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionKind {
    /// A Wayland socket answered — native path preferred, XWayland still
    /// probed for the fallbacks.
    Wayland,
    /// Only an X server answered (classic X11 session — Mint/Ubuntu, or a
    /// Wayland session whose socket we cannot reach).
    X11,
    /// Neither answered: no hotkey, no overlay, clipboard/log only.
    Headless,
}

/// Everything the probes learned about the session. All fields are data —
/// `BackendPlan::select` turns them into decisions without touching the
/// system again.
#[derive(Clone, Debug)]
pub struct ProbeResults {
    /// Result of the §4.1 priority resolution.
    pub session: SessionKind,
    /// `$WAYLAND_DISPLAY`, as found (reporting only).
    pub wayland_display: Option<String>,
    /// Interface names from the Wayland global registry, sorted and
    /// deduplicated; `None` when no Wayland connection could be made.
    pub wayland_globals: Option<Vec<String>>,
    /// `$DISPLAY`, as found (reporting only).
    pub x11_display: Option<String>,
    /// An X server answered. On a Wayland session this means XWayland.
    pub x11_reachable: bool,
    /// `$XDG_CURRENT_DESKTOP` (reporting + the GNOME defaults, plan §5.3).
    pub desktop: Option<String>,
    /// `GlobalShortcuts` portal interface version, if it answered.
    pub portal_global_shortcuts_version: Option<u32>,
    /// `RemoteDesktop` portal interface version, if it answered.
    pub portal_remote_desktop_version: Option<u32>,
    /// `ydotool` found in `PATH` (client only — daemon not probed yet).
    pub ydotool: bool,
    /// Detection anomalies worth surfacing in `doctor` ("set but
    /// unreachable", "no session bus", …).
    pub notes: Vec<String>,
}

impl ProbeResults {
    /// Registry advertises a given interface (false when there is no
    /// Wayland connection at all).
    pub fn has_global(&self, interface: &str) -> bool {
        self.wayland_globals
            .as_ref()
            .is_some_and(|globals| globals.iter().any(|g| g == interface))
    }

    /// `zwlr_layer_shell_v1` advertised — overlay tier 1 (plan §5.4).
    pub fn layer_shell(&self) -> bool {
        self.has_global("zwlr_layer_shell_v1")
    }

    /// `zwp_virtual_keyboard_manager_v1` advertised — injection tier 2
    /// (plan §5.3).
    pub fn virtual_keyboard(&self) -> bool {
        self.has_global("zwp_virtual_keyboard_manager_v1")
    }

    /// `GlobalShortcuts` portal answered — hotkey tier 1 (plan §5.2).
    pub fn global_shortcuts_portal(&self) -> bool {
        self.portal_global_shortcuts_version.is_some()
    }

    /// `RemoteDesktop` ≥ v2 — the `ConnectToEIS` option (libei) exists,
    /// injection tier 1 (plan §5.3).
    pub fn remote_desktop_eis(&self) -> bool {
        self.portal_remote_desktop_version.is_some_and(|v| v >= 2)
    }

    /// GNOME-family desktop: `XDG_CURRENT_DESKTOP` containing `GNOME`
    /// (covers `GNOME`, `ubuntu:GNOME`, …). Drives the GNOME defaults —
    /// clipboard injection (decision §8 Q2) and the gsettings hotkey
    /// fallback for ≤46 (plan §5.2 tier 2).
    pub fn is_gnome(&self) -> bool {
        self.desktop.as_deref().is_some_and(|d| d.contains("GNOME"))
    }
}

/// Probe the live session (plan §4.1). Never fails — degraded sessions
/// return [`SessionKind::Headless`] results with notes explaining why.
pub fn probe_system() -> ProbeResults {
    let mut notes = Vec::new();

    let wayland_display = env_nonempty("WAYLAND_DISPLAY");
    let (wayland_globals, wayland_error) = probe_wayland();
    if wayland_display.is_some() && wayland_globals.is_none() {
        notes.push(format!(
            "WAYLAND_DISPLAY is set but no Wayland connection could be made ({wayland_error})"
        ));
    }

    let x11_display = env_nonempty("DISPLAY");
    let x11_reachable = probe_x11();

    let session = match (&wayland_globals, x11_reachable) {
        (Some(_), _) => SessionKind::Wayland,
        (None, true) => SessionKind::X11,
        (None, false) => {
            notes.push(
                "no display server answered (neither Wayland socket nor X server) — \
                 headless mode: no hotkey, no overlay"
                    .to_string(),
            );
            SessionKind::Headless
        }
    };

    let (portal_global_shortcuts_version, portal_remote_desktop_version, portal_notes) =
        probe_portals();
    notes.extend(portal_notes);

    ProbeResults {
        session,
        wayland_display,
        wayland_globals,
        x11_display,
        x11_reachable,
        desktop: env_nonempty("XDG_CURRENT_DESKTOP"),
        portal_global_shortcuts_version,
        portal_remote_desktop_version,
        ydotool: find_in_path("ydotool"),
        notes,
    }
}

fn env_nonempty(key: &str) -> Option<String> {
    env::var(key).ok().filter(|v| !v.is_empty())
}

/// Connect via `$WAYLAND_DISPLAY` and read the global registry once.
/// `None` = no Wayland to talk to (with the failure text for the note).
fn probe_wayland() -> (Option<Vec<String>>, String) {
    let conn = match Connection::connect_to_env() {
        Ok(conn) => conn,
        Err(e) => return (None, e.to_string()),
    };
    (Some(registry_globals(&conn)), String::new())
}

/// One roundtrip with a registry-only queue: collect the advertised
/// interface names, sorted and deduplicated. A roundtrip failure yields
/// whatever arrived — the connection existed, which is what session
/// detection needs.
fn registry_globals(conn: &Connection) -> Vec<String> {
    /// Registry event state: just the interface names.
    #[derive(Default)]
    struct Globals(Vec<String>);

    impl Dispatch<WlRegistry, ()> for Globals {
        fn event(
            state: &mut Self,
            _registry: &WlRegistry,
            event: wl_registry::Event,
            _data: &(),
            _conn: &Connection,
            _qhandle: &QueueHandle<Self>,
        ) {
            if let wl_registry::Event::Global { interface, .. } = event {
                state.0.push(interface);
            }
        }
    }

    let display = conn.display();
    let mut queue = conn.new_event_queue::<Globals>();
    display.get_registry(&queue.handle(), ());
    let mut state = Globals::default();
    let _ = queue.roundtrip(&mut state);

    state.0.sort();
    state.0.dedup();
    state.0
}

fn probe_x11() -> bool {
    x11rb::connect(None).is_ok()
}

/// Read the `version` property of the two portal interfaces we care
/// about. A portal that does not answer (not implemented by the active
/// `xdg-desktop-portal` backend, or no bus at all) reads as absent.
fn probe_portals() -> (Option<u32>, Option<u32>, Vec<String>) {
    const PORTAL_DEST: &str = "org.freedesktop.portal.Desktop";
    const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";

    let bus = match zbus::blocking::Connection::session() {
        Ok(bus) => bus,
        Err(e) => {
            return (
                None,
                None,
                vec![format!("no session D-Bus for portal probes ({e})")],
            );
        }
    };

    let shortcuts = portal_version(
        &bus,
        PORTAL_DEST,
        PORTAL_PATH,
        "org.freedesktop.portal.GlobalShortcuts",
    );
    let remote = portal_version(
        &bus,
        PORTAL_DEST,
        PORTAL_PATH,
        "org.freedesktop.portal.RemoteDesktop",
    );
    (shortcuts, remote, Vec::new())
}

fn portal_version(
    bus: &zbus::blocking::Connection,
    destination: &str,
    path: &str,
    interface: &str,
) -> Option<u32> {
    let proxy = zbus::blocking::Proxy::new(bus, destination, path, interface).ok()?;
    proxy.get_property::<u32>("version").ok()
}

/// PATH scan for an executable — no subprocess. `ydotool`'s daemon socket
/// is deliberately not probed yet; that check arrives with the injection
/// backend itself (Phase 3).
fn find_in_path(bin: &str) -> bool {
    #[cfg(unix)]
    fn is_executable(path: &std::path::Path) -> bool {
        use std::os::unix::fs::PermissionsExt;
        path.is_file()
            && std::fs::metadata(path)
                .map(|m| m.permissions().mode() & 0o111 != 0)
                .unwrap_or(false)
    }
    #[cfg(not(unix))]
    fn is_executable(path: &std::path::Path) -> bool {
        path.is_file()
    }

    env::var_os("PATH")
        .map(|paths| env::split_paths(&paths).any(|dir| is_executable(&dir.join(bin))))
        .unwrap_or(false)
}
