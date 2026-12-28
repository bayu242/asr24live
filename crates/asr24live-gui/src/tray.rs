//! System tray (ksni StatusNotifierItem) — Python's `QSystemTrayIcon`.
//!
//! ksni's **blocking** API runs the D-Bus service on its own thread (no
//! async runtime needed here); callbacks push [`TrayMsg`]s into an
//! `async_channel` that iced drains through a `stream::channel` Task,
//! and the GUI mutates the tray back through `Handle::update` (never
//! from inside a callback — that self-deadlocks).

use ksni::blocking::{Handle, TrayMethods};
use ksni::menu::{MenuItem, StandardItem};
use ksni::{Icon, Status, Tray};

/// What the tray asks the GUI to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayMsg {
    Open,
    ToggleDaemon,
    Quit,
}

/// The tray object ksni serves over D-Bus. Public only because it
/// appears in [`TrayCtl`]'s handle type — construct it through
/// [`spawn`].
pub struct AsrTray {
    tx: async_channel::Sender<TrayMsg>,
    /// ARGB32 (network order) pixels of the Phase 6 icon.
    argb: Vec<u8>,
    daemon_running: bool,
    status: Status,
}

impl Tray for AsrTray {
    fn id(&self) -> String {
        // Stable across sessions — hosts key on it.
        "asr24live".into()
    }

    fn title(&self) -> String {
        "asr24live".into()
    }

    fn status(&self) -> Status {
        self.status
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        vec![Icon {
            width: 32,
            height: 32,
            data: self.argb.clone(),
        }]
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        // Left click opens the window (Python: Trigger → show_from_tray).
        let _ = self.tx.send_blocking(TrayMsg::Open);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let open = self.tx.clone();
        let toggle = self.tx.clone();
        let quit = self.tx.clone();
        vec![
            StandardItem {
                label: "Open asr24live".into(),
                activate: Box::new(move |_| {
                    let _ = open.send_blocking(TrayMsg::Open);
                }),
                ..Default::default()
            }
            .into(),
            // Flips with daemon state, refreshed like Python's 1 s timer
            // (the GUI pushes updates through `Handle::update`).
            StandardItem {
                label: if self.daemon_running {
                    "Stop daemon".to_string()
                } else {
                    "Start daemon".to_string()
                },
                activate: Box::new(move |_| {
                    let _ = toggle.send_blocking(TrayMsg::ToggleDaemon);
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Quit".into(),
                icon_name: "application-exit".into(),
                activate: Box::new(move |_| {
                    let _ = quit.send_blocking(TrayMsg::Quit);
                }),
                ..Default::default()
            }
            .into(),
        ]
    }
}

/// The live tray handle for outbound updates. The inbound receiver is
/// returned alongside and moved into the iced stream Task — there must
/// be only ONE receiver (async-channel delivers each message to a single
/// competing consumer).
pub struct TrayCtl {
    pub handle: Handle<AsrTray>,
}

/// Show/hide the icon (the `tray` config toggle): Python hid the
/// `QSystemTrayIcon` live — here the item goes `Passive`.
pub fn set_visible(handle: &Handle<AsrTray>, visible: bool) {
    let status = if visible {
        Status::Active
    } else {
        Status::Passive
    };
    let _ = handle.update(|tray: &mut AsrTray| tray.status = status);
}

/// Push the daemon-running state so the menu label flips
/// (`Start daemon` ↔ `Stop daemon`).
pub fn set_running(handle: &Handle<AsrTray>, running: bool) {
    let _ = handle.update(|tray: &mut AsrTray| tray.daemon_running = running);
}

/// Create the tray. Returns `None` when the session has no SNI host
/// (e.g. GNOME without AppIndicator) — the GUI still works window-only.
/// The receiver half goes to the iced stream Task.
pub fn spawn(
    daemon_running: bool,
    visible: bool,
) -> Option<(TrayCtl, async_channel::Receiver<TrayMsg>)> {
    // No tray host (GNOME without an AppIndicator-style extension):
    // decline — registering anyway would show nothing, and closing the
    // window would then strand the app behind an invisible tray (the
    // GUI falls back to window-only: close = quit).
    if !asr24live_core::control::sni_watcher_present() {
        return None;
    }
    let (tx, rx) = async_channel::unbounded::<TrayMsg>();
    let status = if visible {
        Status::Active
    } else {
        Status::Passive
    };

    let first = AsrTray {
        tx: tx.clone(),
        argb: icon_argb()?,
        daemon_running,
        status,
    };
    let handle = match first.spawn() {
        Ok(h) => h,
        Err(_) => {
            // A host is on the bus (checked above) but ksni raced it —
            // started before the desktop finished registering its
            // watcher. Treat a late-appearing host as success.
            let retry = AsrTray {
                tx,
                argb: icon_argb()?,
                daemon_running,
                status,
            };
            retry.assume_sni_available(true).spawn().ok()?
        }
    };
    Some((TrayCtl { handle }, rx))
}

/// The Phase 6 icon (`assets/icon-32.png`) as ARGB32 network-order
/// pixels — ksni ships raw pixels, not PNG (its `menu` icons are the
/// ones that take PNG bytes).
fn icon_argb() -> Option<Vec<u8>> {
    let icon =
        iced::window::icon::from_file_data(include_bytes!("../../../assets/icon-32.png"), None)
            .ok()?;
    let (rgba, size) = icon.into_raw();
    let expected = (size.width as usize) * (size.height as usize) * 4;
    if rgba.len() != expected {
        return None;
    }
    // RGBA → ARGB (ksni's own example rotates each pixel right by one).
    let mut argb = Vec::with_capacity(rgba.len());
    for px in rgba.chunks_exact(4) {
        let [r, g, b, a] = [px[0], px[1], px[2], px[3]];
        argb.extend_from_slice(&[a, r, g, b]);
    }
    Some(argb)
}
