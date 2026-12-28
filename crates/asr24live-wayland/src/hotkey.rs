//! Global hotkey backends (plan §5.2) — the portal listener (tier 1)
//! and the GNOME gsettings writer (tier 2).
//!
//! **Portal** — `org.freedesktop.portal.GlobalShortcuts` via ashpd:
//! one binding dialog when the daemon starts (and whenever Settings
//! asks for a rebind, decision §8 Q3), then silent `Activated` D-Bus
//! signals. The user's chosen trigger is reported back as the hotkey
//! label (pid file + "Running — press …" notification). Runs on its
//! own thread under `smol::block_on` — the same pattern as the tray
//! thread; no async runtime leaks into the daemon.
//!
//! Rebinding needs a **fresh session**: binding the already-bound
//! session just returns the current binding without any dialog. And a
//! dialog that closes *without* a key is treated as a dead hotkey —
//! the GNOME keybinding writer takes over (the keyless portal binding
//! stays live, so a key assigned later still fires `Activated`).
//!
//! xdg-desktop-portal ≥ 1.21 refuses GlobalShortcuts calls from a
//! host (unsandboxed) process until it registers an app id on the
//! same D-Bus connection (`org.freedesktop.host.portal.Registry`) —
//! "An app id is required" otherwise. The id must be backed by an
//! installed `asr24live.desktop`; when it is not (running a bare
//! checkout, an AppImage without desktop integration…), the portal
//! tier cannot work at all and we fall back to the gsettings writer
//! on GNOME instead of leaving the daemon keyless.
//!
//! **gsettings** — GNOME custom keybindings: write a
//! `custom-keybindings` entry that execs `asr24live toggle`, which
//! reaches the daemon through the control IPC (§5.2). Used as tier 2
//! on GNOME ≤46 (no GlobalShortcuts portal) and as the automatic
//! fallback when the portal refuses us. One-time list append; the
//! binding follows the configured hotkey spec (translated to GNOME's
//! accelerator format).

use std::collections::HashMap;
use std::process::Command;
use std::sync::mpsc;

use ashpd::desktop::global_shortcuts::{BindShortcutsOptions, GlobalShortcuts, NewShortcut};
use ashpd::desktop::CreateSessionOptions;
use ashpd::zbus;

use asr24live_core::Command as Control;

/// Our single portal shortcut id (the desktop binds one key to it).
pub const SHORTCUT_ID: &str = "dictation";

/// The app id registered with the host portal Registry — it must be
/// backed by an installed `asr24live.desktop` (the packages ship one).
const APP_ID: &str = "asr24live";

/// How the portal tier actually landed — the daemon's watcher words
/// the notification and the pid-file label from it.
#[derive(Debug, Clone)]
pub enum Bound {
    /// The binding-dialog path (tier 1 proper); the label is the
    /// trigger the user picked.
    Portal(String),
    /// The portal was refused and a GNOME custom keybinding was
    /// written instead; the label is the configured hotkey spec.
    Gsettings(String),
}

/// Start the portal listener on a new thread. `spec` is the configured
/// hotkey (the gsettings fallback's accelerator). `presses` receives
/// one `()` per activation (the toggle event); `ctl` carries rebind
/// requests; `quit` ends the thread when the daemon stops (restarts
/// must not leak a binding per run — the IPC's `ctl` clone lives for
/// the whole process, so the daemon needs its own handle to drop);
/// `ready` carries how the tier landed once known, or `Err(reason)`
/// when neither the portal nor the fallback could bind — the caller
/// then degrades to the CLI tier.
pub fn portal(
    spec: String,
    presses: mpsc::Sender<()>,
    ctl: async_channel::Receiver<Control>,
    quit: async_channel::Receiver<()>,
    ready: mpsc::Sender<Result<Bound, String>>,
) -> std::thread::JoinHandle<()> {
    std::thread::Builder::new()
        .name("asr24live-hotkey-portal".into())
        .spawn(move || {
            smol::block_on(async move {
                if let Err(e) = portal_loop(&spec, &presses, &ctl, &quit, &ready).await {
                    let _ = ready.send(Err(e));
                }
            });
        })
        .expect("spawn portal hotkey thread")
}

async fn portal_loop(
    spec: &str,
    presses: &mpsc::Sender<()>,
    ctl: &async_channel::Receiver<Control>,
    quit: &async_channel::Receiver<()>,
    ready: &mpsc::Sender<Result<Bound, String>>,
) -> Result<(), String> {
    // One connection carries the registration *and* the portal calls:
    // the Registry binds the app id to the caller's connection
    // (binding it on a second connection is the classic way this
    // fails — see CopyQ's workaround for the same trap).
    let conn = zbus::Connection::session()
        .await
        .map_err(|e| format!("session bus: {e}"))?;
    if !sandboxed() {
        if let Err(e) = register_app_id(&conn).await {
            // Older portals (< 1.20) lack the Registry interface
            // entirely and never required an app id — do not give up
            // here.
            eprintln!("asr24live hotkey: app-id registration: {e}");
        }
    }

    let portal = GlobalShortcuts::with_connection(conn)
        .await
        .map_err(|e| format!("GlobalShortcuts portal: {e}"))?;
    let mut session = match portal.create_session(CreateSessionOptions::default()).await {
        Ok(session) => session,
        Err(e) => return fallback(spec, format!("portal session: {e}"), ctl, quit, ready).await,
    };

    // The initial binding dialog is user-paced; what comes back decides
    // the tier's shape. `gsettings` tracks whether our GNOME fallback
    // keybinding is active (it must go again when the portal takes the
    // key back, so only one key toggles).
    let mut gsettings = false;
    match bind(&portal, &session).await {
        Ok(bound) => match trigger_of(&bound) {
            Some(label) => {
                let _ = ready.send(Ok(Bound::Portal(label)));
            }
            None => {
                // Bound, but with no key: the dialog was closed without
                // picking one and nothing would ever fire. Write the
                // GNOME keybinding so the configured spec works right
                // away — the keyless portal binding stays live, so
                // assigning a key later (Rebind, or the desktop's own
                // shortcut settings) still sends Activated, which the
                // loop below hears.
                write_fallback_binding(spec, &mut gsettings, ready);
            }
        },
        Err(e) => return fallback(spec, e, ctl, quit, ready).await,
    }

    let activated = portal
        .receive_activated()
        .await
        .map_err(|e| format!("Activated signal: {e}"))?;

    use futures_util::FutureExt as _;
    use futures_util::StreamExt as _;
    let activated = activated.fuse();
    futures_lite::pin!(activated);
    loop {
        futures_util::select! {
            // One () per activation = one toggle (press-press UX).
            ev = activated.next() => match ev {
                Some(a) if a.shortcut_id() == SHORTCUT_ID => {
                    let _ = presses.send(());
                }
                Some(_) => {}
                None => return Err("the GlobalShortcuts stream ended".into()),
            },
            // Settings ▸ "Rebind in desktop settings…" (§8 Q3).
            cmd = ctl.recv().fuse() => match cmd {
                Ok(Control::Rebind) => {
                    // Binding the already-bound session just returns
                    // the current binding — no dialog. Only a fresh
                    // session re-opens the desktop's binding dialog.
                    let _ = session.close().await;
                    session = match portal
                        .create_session(CreateSessionOptions::default())
                        .await
                    {
                        Ok(session) => session,
                        Err(e) => {
                            note(&format!("rebind: portal session: {e}"));
                            write_fallback_binding(spec, &mut gsettings, ready);
                            continue;
                        }
                    };
                    match bind(&portal, &session).await {
                        Ok(bound) => match trigger_of(&bound) {
                            Some(label) => {
                                // The portal owns the key again — drop
                                // the fallback keybinding if we wrote
                                // one, so exactly one key toggles.
                                if gsettings {
                                    let _ = remove_gsettings_binding();
                                    gsettings = false;
                                }
                                let _ = ready.send(Ok(Bound::Portal(label)));
                            }
                            None => {
                                note("rebind: the dialog closed without a key");
                                write_fallback_binding(spec, &mut gsettings, ready);
                            }
                        },
                        Err(e) => {
                            note(&format!("rebind: BindShortcuts: {e}"));
                            write_fallback_binding(spec, &mut gsettings, ready);
                        },
                    }
                }
                // Toggles arrive on the daemon's event channel, not
                // here — ignore anything else.
                Ok(_) => {}
                Err(_) => return Ok(()), // daemon went away
            },
            // The daemon stopped (restart or app quit).
            _ = quit.recv().fuse() => return Ok(()),
        }
    }
}

/// The shortcut's trigger as the portal reports it — `None` when the
/// binding carries no key (the dialog was closed without picking one),
/// which would leave the daemon keyless.
fn trigger_of(bound: &ashpd::desktop::global_shortcuts::BindShortcuts) -> Option<String> {
    bound
        .shortcuts()
        .iter()
        .find(|s| s.id() == SHORTCUT_ID)
        .map(|s| s.trigger_description().to_string())
        .filter(|t| !t.trim().is_empty())
}

/// Make sure *some* hotkey exists after a keyless or failed (re)bind:
/// write the GNOME custom keybinding for the configured spec (once) and
/// report it through `ready` — the daemon's watcher refreshes the pid
/// file's label and notifies from there.
fn write_fallback_binding(
    spec: &str,
    written: &mut bool,
    ready: &mpsc::Sender<Result<Bound, String>>,
) {
    if *written || !gsettings_available() {
        // Nowhere to fall back to — the keyless portal binding is all
        // there is; the user can still assign a key in the desktop's
        // own shortcut settings.
        return;
    }
    match ensure_gsettings_binding(spec) {
        Ok(label) => {
            *written = true;
            let _ = ready.send(Ok(Bound::Gsettings(label)));
        }
        Err(e) => note(&format!("GNOME keybinding fallback failed: {e}")),
    }
}

/// Append one line to daemon.log from this thread (the daemon's
/// `log_line` is private to its crate; rebinds need a paper trail —
/// the first bug hunt was blind without them).
fn note(msg: &str) {
    use std::io::Write as _;
    let _ = asr24live_core::ensure_state_dir();
    let line = format!(
        "{} {msg}\n",
        chrono::Local::now().format("%Y-%m-%dT%H:%M:%S")
    );
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(asr24live_core::paths::daemon_log())
    {
        let _ = f.write_all(line.as_bytes());
    }
}

/// Register our app id for the host-portal Registry (xdg-desktop-portal
/// ≥ 1.21 requirement — see the module docs). Best-effort by design;
/// callers log the error and try the portal anyway.
async fn register_app_id(conn: &zbus::Connection) -> Result<(), String> {
    let registry = zbus::Proxy::new(
        conn,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.host.portal.Registry",
    )
    .await
    .map_err(|e| e.to_string())?;
    let options: HashMap<&str, zbus::Variant> = HashMap::new();
    registry
        .call::<_, _, ()>("Register", &(APP_ID, options))
        .await
        .map_err(|e| e.to_string())
}

/// A sandbox (Flatpak/Snap) provides its app id to the portal by
/// itself — the host Registry is not for us there.
fn sandboxed() -> bool {
    std::env::var_os("FLATPAK_ID").is_some()
        || std::env::var_os("SNAP").is_some()
        || std::path::Path::new("/.flatpak-info").exists()
}

/// The portal refused us — most often because no `asr24live.desktop`
/// is installed to back the app id (a bare checkout, an AppImage
/// without desktop integration), or the user dismissed the binding
/// dialog. On GNOME the custom-keybinding writer needs none of that:
/// write one (tier 2) and keep serving `Rebind` by rewriting it.
async fn fallback(
    spec: &str,
    reason: String,
    ctl: &async_channel::Receiver<Control>,
    quit: &async_channel::Receiver<()>,
    ready: &mpsc::Sender<Result<Bound, String>>,
) -> Result<(), String> {
    if !gsettings_available() {
        return Err(format!(
            "{reason} — no GNOME keybindings here either; bind \
             `asr24live toggle` to a key in your desktop settings"
        ));
    }
    let label = ensure_gsettings_binding(spec)
        .map_err(|e| format!("{reason}; the GNOME keybinding fallback failed: {e}"))?;
    let _ = ready.send(Ok(Bound::Gsettings(label)));

    use futures_util::FutureExt as _;
    loop {
        futures_util::select! {
            cmd = ctl.recv().fuse() => match cmd {
                // No portal session exists on this path — a rebind can
                // only rewrite the keybinding with the configured spec.
                Ok(Control::Rebind) => {
                    if let Err(e) = ensure_gsettings_binding(spec) {
                        note(&format!("gsettings rebind: {e}"));
                    }
                }
                Ok(_) => {}
                Err(_) => return Ok(()), // daemon went away
            },
            _ = quit.recv().fuse() => return Ok(()),
        }
    }
}

/// Bind (or re-bind) our shortcut — this is the call that shows the
/// desktop's binding dialog.
async fn bind(
    portal: &GlobalShortcuts,
    session: &ashpd::desktop::Session<GlobalShortcuts>,
) -> Result<ashpd::desktop::global_shortcuts::BindShortcuts, String> {
    let request = portal
        .bind_shortcuts(
            session,
            &[NewShortcut::new(SHORTCUT_ID, "Toggle asr24live dictation")],
            // No parent window: the daemon has none on Wayland, and the
            // portal only uses it for dialog positioning.
            None,
            BindShortcutsOptions::default(),
        )
        .await
        .map_err(|e| format!("BindShortcuts: {e}"))?;
    request
        .response()
        .map_err(|e| format!("BindShortcuts response: {e}"))
}

// --- gsettings writer (tier 2 — GNOME ≤46) -------------------------------

/// The relocatable-schema path our custom keybinding occupies.
const GS_PATH: &str = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/asr24live/";
/// The parent schema — **list operations only**: its `custom-keybindings`
/// key holds the array of per-binding paths.
const GS_SCHEMA: &str = "org.gnome.settings-daemon.plugins.media-keys";
const GS_KEY: &str = "custom-keybindings";
/// The per-binding schema — **relocatable**: each entry's
/// `name`/`command`/`binding` live here, addressed as `schema:{path}`.
/// Writing them through the parent schema fails on every glib with
/// "Schema … is not relocatable (path must not be specified)" — the
/// bug that left the fallback keybinding dead (an empty entry in
/// GNOME's Custom Shortcuts list).
const GS_ENTRY_SCHEMA: &str = "org.gnome.settings-daemon.plugins.media-keys.custom-keybinding";

/// `gsettings` present and the schema installed (GNOME-family box).
pub fn gsettings_available() -> bool {
    Command::new("gsettings")
        .args(["get", GS_SCHEMA, GS_KEY])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Ensure the custom keybinding exists (one-time), pointing at
/// `<current exe> toggle`, using `spec` as the accelerator. Returns
/// the human label for the pid file / notification.
pub fn ensure_gsettings_binding(spec: &str) -> Result<String, String> {
    // The command the keybinding runs. Prefer the AppImage file
    // ($APPIMAGE, set by its runtime) — `current_exe()` inside an
    // AppImage is the ephemeral /tmp/.mount_… path, which is random
    // per launch and gone once the app quits.
    let exe = std::env::var("APPIMAGE")
        .ok()
        .filter(|p| !p.is_empty())
        .or_else(|| {
            std::env::current_exe()
                .ok()
                .map(|p| p.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| "asr24live".into());

    let list = gsettings(&["get", GS_SCHEMA, GS_KEY])?;
    if !list.contains("asr24live") {
        // Append our path to the existing list. `get` prints a Python-
        // style array; build the same shape with `pyarray`-style logic.
        let entries: Vec<String> = list
            .trim()
            .trim_start_matches('[')
            .trim_end_matches(']')
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.trim_matches('\'').to_string())
            .collect();
        let mut entries = entries;
        entries.push(GS_PATH.to_string());
        let joined = entries
            .iter()
            .map(|e| format!("'{e}'"))
            .collect::<Vec<_>>()
            .join(", ");
        gsettings(&["set", GS_SCHEMA, GS_KEY, &format!("[{joined}]")])?;
    }

    gsettings(&[
        "set",
        &format!("{GS_ENTRY_SCHEMA}:{GS_PATH}"),
        "name",
        "asr24live dictation",
    ])?;
    gsettings(&[
        "set",
        &format!("{GS_ENTRY_SCHEMA}:{GS_PATH}"),
        "command",
        &format!("{exe} toggle"),
    ])?;
    gsettings(&[
        "set",
        &format!("{GS_ENTRY_SCHEMA}:{GS_PATH}"),
        "binding",
        &to_gnome_accel(spec),
    ])?;
    Ok(spec.to_string())
}

/// Remove our custom-keybindings entry again — the portal binding took
/// the key back, and two live keys would double-toggle. Any other
/// entries in the user's list stay.
fn remove_gsettings_binding() -> Result<(), String> {
    let list = gsettings(&["get", GS_SCHEMA, GS_KEY])?;
    if !list.contains(GS_PATH) {
        return Ok(());
    }
    let entries: Vec<String> = list
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.trim_matches('\'').to_string())
        .filter(|e| e != GS_PATH)
        .collect();
    let joined = entries
        .iter()
        .map(|e| format!("'{e}'"))
        .collect::<Vec<_>>()
        .join(", ");
    gsettings(&["set", GS_SCHEMA, GS_KEY, &format!("[{joined}]")]).map(|_| ())
}

fn gsettings(args: &[&str]) -> Result<String, String> {
    let out = Command::new("gsettings")
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("gsettings: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(format!(
            "gsettings {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

/// `ctrl+shift+space` → GNOME's `<Primary><Shift>space` (modifier
/// names translate; the key itself keeps its case — "Return", "F5").
fn to_gnome_accel(spec: &str) -> String {
    let mut accel = String::new();
    let mut key = String::new();
    for part in spec.split('+') {
        let part = part.trim();
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => accel.push_str("<Primary>"),
            "shift" => accel.push_str("<Shift>"),
            "alt" => accel.push_str("<Alt>"),
            "super" | "meta" => accel.push_str("<Super>"),
            "" => {}
            _ => key = part.to_string(),
        }
    }
    format!("{accel}{key}")
}

#[cfg(test)]
mod tests {
    use super::to_gnome_accel;

    #[test]
    fn specs_translate_to_gnome_accelerators() {
        assert_eq!(to_gnome_accel("ctrl+shift+space"), "<Primary><Shift>space");
        assert_eq!(to_gnome_accel("alt+f5"), "<Alt>f5");
        assert_eq!(to_gnome_accel("super+Return"), "<Super>Return");
        assert_eq!(to_gnome_accel("ctrl+shift+space "), "<Primary><Shift>space");
    }
}
