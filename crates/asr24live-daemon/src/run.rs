//! The daemon event loop — port of Python `daemon.py::_run` /
//! `_toggle`, running as a thread inside the GUI process (Phase 10),
//! routed through the backend plan since the Wayland port (plan §5).
//!
//! Startup order matches Python: **connect/resolve the hotkey tier →
//! injector → pid file → ready handshake → notification →
//! `state.json = idle` → log line**; then the toggle loop. The
//! `finally` block (capture close, ungrab, pid file, `idle`,
//! `Stopped` notification, log line) runs on every loop exit.
//!
//! Wayland plan routing (§5.2–§5.3):
//!
//! - The hotkey comes from [`HotkeySource`] — the existing X11
//!   `XGrabKey` path on X11 sessions, or a channel that merges portal
//!   `Activated` signals, the gsettings binding's `asr24live toggle`,
//!   IPC toggles and the CLI tier's documented binding on Wayland.
//! - The transcript goes out through [`Injector`] — the existing XTest
//!   typer on X11, or the `asr24live-wayland` facade (libei / virtual
//!   keyboard / ydotool / clipboard, §5.3) on Wayland.
//! - The control IPC (§8 Q4: D-Bus primary + socket fallback, always
//!   up) feeds the same toggle channel, so external toggles work on
//!   every tier — X11 included.
//! - The portal tier reports readiness immediately (the daemon is
//!   functional via `asr24live toggle` while the desktop's binding
//!   dialog is open); a watcher thread updates the pid file's hotkey
//!   label and notifies once the user binds (or explains why not).
//!
//! Deviations carried from Phase 10: no double-fork / `READY` pipe;
//! shutdown is the shared `running` flag plus the cancel token; the
//! pid file holds *this* process's pid.

use std::os::fd::AsRawFd as _;
use std::sync::atomic::Ordering;
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use asr24live_audio::Capture;
use asr24live_core::{
    cleanup_pidfile, notify, set_state, write_pidfile, Command as Control, PidInfo, Settings,
    MIN_SECONDS,
};
use asr24live_platform::{probe_system, BackendPlan, EnvOverrides, HotkeyKind, InjectKind};
use asr24live_transcribe::{is_silent, Transcriber};
use asr24live_wayland::hotkey::Bound;
use asr24live_x11::{drain_keypresses, grab, parse_hotkey, ungrab, wait_readable, Typer};
use chrono::Local;
use x11rb::connection::Connection as _;
use x11rb::protocol::xproto::Window;
use x11rb::rust_connection::RustConnection;

use crate::service::Shared;
use crate::{chars, ipc, Error};

/// Daemon-loop poll interval (Python: `select.select(..., 0.25)`).
const POLL_MS: i32 = 250;

/// Pause before typing so the hotkey's key-release settles (Python:
/// `time.sleep(0.15)` before `typer.type_text`).
const PRE_TYPE_DELAY: Duration = Duration::from_millis(150);

/// Run the daemon loop on this thread. `ready` carries the setup
/// result — `Ok(hotkey label)` once the tier + injector and pid file
/// are in place, `Err(message)` on any setup failure — and is dropped
/// right after, which is also how a vanished caller is felt.
pub(crate) fn run(
    settings: Settings,
    shared: Arc<Shared>,
    ready: mpsc::Sender<Result<String, String>>,
) {
    // Any early `return` must undo what it set up (the X11 tier drops
    // its connection → the grab releases; nothing else owns anything
    // until the pid file, which every early return precedes).
    macro_rules! fail {
        ($err:expr) => {{
            let _ = ready.send(Err(($err).to_string()));
            return;
        }};
    }

    // ---- Backend plan (§4): one probe at startup, everything follows.
    let probes = probe_system();
    let plan = BackendPlan::select(&probes, &EnvOverrides::from_env());
    log_line(&format!(
        "backend plan: hotkey={:?}{}, inject={:?}{}, overlay={:?}{}",
        plan.hotkey.backend,
        if plan.hotkey.forced { " (env)" } else { "" },
        plan.inject.backend,
        if plan.inject.forced { " (env)" } else { "" },
        plan.overlay.backend,
        if plan.overlay.forced { " (env)" } else { "" },
    ));
    for note in &plan.notes {
        log_line(note);
    }

    // ---- Control IPC (§8 Q4): always up, every tier.
    let (press_tx, press_rx) = mpsc::channel::<()>();
    let (ctl_tx, ctl_rx) = async_channel::unbounded::<Control>();
    ipc::spawn(press_tx.clone(), ctl_tx);

    // ---- Hotkey tier (§5.2) + injector (§5.3).
    let mut injector: Option<Injector> = None;
    let mut portal_quit: Option<async_channel::Sender<()>> = None;
    let (source, label) = match plan.hotkey.backend {
        HotkeyKind::X11 => {
            // Existing path, verbatim: connect → parse → grab → typer.
            // The connection is process-lifetime (Box::leak) so the
            // typer can borrow it for the loop's whole life.
            let (conn, screen_num) = match x11rb::connect(None) {
                Ok(v) => v,
                Err(e) => fail!(Error::from(e)),
            };
            let conn: &'static RustConnection = Box::leak(Box::new(conn));
            let root = conn.setup().roots[screen_num].root;
            let xfd = conn.stream().as_raw_fd();
            let hotkey = match parse_hotkey(conn, &settings.hotkey) {
                Ok(h) => h,
                Err(e) => fail!(e),
            };
            if let Err(e) = grab(conn, root, &hotkey) {
                fail!(e);
            }
            let typer = match Typer::new(conn) {
                Ok(t) => t,
                Err(e) => fail!(e),
            };
            injector = Some(Injector::X11(typer));
            let label = hotkey.label.clone();
            (
                HotkeySource::X11 {
                    conn,
                    root,
                    hotkey,
                    xfd,
                    rx: press_rx,
                },
                label,
            )
        }
        HotkeyKind::Portal => {
            // Ready immediately: the daemon is genuinely usable via
            // `asr24live toggle` while the desktop's binding dialog is
            // up; the watcher thread (below) swaps the label in once
            // bound.
            let (quit_tx, quit_rx) = async_channel::unbounded::<()>();
            let (bind_tx, bind_rx) = mpsc::channel::<Result<Bound, String>>();
            asr24live_wayland::hotkey::portal(
                settings.hotkey.clone(),
                press_tx,
                ctl_rx,
                quit_rx,
                bind_tx,
            );
            portal_quit = Some(quit_tx);
            std::thread::Builder::new()
                .name("asr24live-portal-watch".into())
                .spawn({
                    let settings = settings.clone();
                    move || watch_portal_bind(bind_rx, &settings)
                })
                .expect("spawn portal watcher");
            (
                HotkeySource::Channel(press_rx),
                "asr24live toggle (bind the key in desktop settings)".to_string(),
            )
        }
        HotkeyKind::Gsettings => {
            // Tier 2 (GNOME ≤46): write the custom keybinding once; it
            // execs `asr24live toggle` through the IPC above.
            let label = match asr24live_wayland::hotkey::ensure_gsettings_binding(&settings.hotkey)
            {
                Ok(label) => label,
                Err(e) => {
                    log_line(&format!("gsettings binding failed: {e} — CLI tier"));
                    notify(
                        "asr24live",
                        &format!(
                            "Could not write the GNOME keybinding ({e}). \
                             Bind `asr24live toggle` in your desktop settings."
                        ),
                    );
                    "asr24live toggle".to_string()
                }
            };
            (HotkeySource::Channel(press_rx), label)
        }
        HotkeyKind::Cli | HotkeyKind::Disabled => {
            if plan.hotkey.backend == HotkeyKind::Cli {
                notify(
                    "asr24live",
                    "No portal on this desktop — bind `asr24live toggle` to a key \
                     in your compositor settings",
                );
            }
            (
                HotkeySource::Channel(press_rx),
                if plan.hotkey.backend == HotkeyKind::Cli {
                    "asr24live toggle".to_string()
                } else {
                    "disabled".to_string()
                },
            )
        }
    };

    // Wayland injector (or forced-X11-on-Wayland, which has no X server
    // to reach — treat as the clipboard floor, §5.3).
    let injector = match injector {
        Some(injector) => injector,
        None => {
            let requested = match plan.inject.backend {
                InjectKind::Libei => asr24live_wayland::typer::Requested::Libei,
                InjectKind::Vkbd => asr24live_wayland::typer::Requested::Vkbd,
                InjectKind::Ydotool => asr24live_wayland::typer::Requested::Ydotool,
                // The §8 Q2 opt-in: where the plan chose the clipboard
                // floor on a Wayland session, "Type instead of copy"
                // prefers libei — its fallback chain lands back on the
                // clipboard (with notes in daemon.log) if consent is
                // denied or the portal is missing.
                InjectKind::Clipboard
                    if settings.typed
                        && probes.session == asr24live_platform::SessionKind::Wayland =>
                {
                    log_line("typed setting: preferring libei over the clipboard floor (§8 Q2)");
                    asr24live_wayland::typer::Requested::Libei
                }
                InjectKind::Clipboard | InjectKind::X11 => {
                    if plan.inject.backend == InjectKind::X11 {
                        log_line("XTest forced on a Wayland session — using the clipboard floor");
                    }
                    asr24live_wayland::typer::Requested::Clipboard
                }
            };
            let (typer, notes) = asr24live_wayland::Typer::open(requested);
            for note in notes {
                log_line(&format!("injector fallback: {note}"));
            }
            log_line(&format!("injection backend: {}", typer.active()));
            Injector::Wayland(typer)
        }
    };

    // Pid file last: the GUI's status pill flips to Running only once
    // everything up to the tier is genuinely in place.
    if let Err(e) = write_pidfile(&pid_info(&settings, &label)) {
        fail!(e);
    }
    if ready.send(Ok(label.clone())).is_err() {
        // The caller stopped waiting (timeout) — shut down cleanly.
        cleanup_pidfile();
        set_state("idle", "", "");
        log_line("daemon stopped (caller gone)");
        return;
    }

    notify("asr24live", &format!("Running — press {label} to record"));
    set_state("idle", "", "");
    log_line(&format!(
        "daemon started, hotkey={}, mic={}",
        label, settings.source
    ));

    let mut daemon = Daemon {
        settings: &settings,
        source,
        injector,
        portal_quit,
        shared: &shared,
        transcriber: Transcriber::new(),
        rec: None,
    };

    // try { loop } finally { … } (Python `_run`).
    let result = daemon.event_loop();
    daemon.shutdown();
    cleanup_pidfile();
    set_state("idle", "", "");
    notify("asr24live", "Stopped");
    log_line("daemon stopped");
    if let Err(e) = result {
        log_line(&format!("daemon loop error: {e}"));
    }
}

/// Every portal (re)bind outcome — the initial binding dialog plus
/// each Settings ▸ Rebind — refreshes the pid file's hotkey label (the
/// GUI's Home hint chip reads it) and says so. Blocks until the portal
/// thread exits with the daemon (the channel's sender lives there), so
/// a long-open dialog simply parks here until the user acts. A refusal
/// degrades to the gsettings fallback or the CLI tier instructions.
fn watch_portal_bind(
    bind_rx: mpsc::Receiver<Result<asr24live_wayland::hotkey::Bound, String>>,
    settings: &Settings,
) {
    while let Ok(result) = bind_rx.recv() {
        match result {
            Ok(Bound::Portal(label)) => {
                log_line(&format!("portal hotkey bound: {label}"));
                let _ = write_pidfile(&pid_info(settings, &label));
                notify(
                    "asr24live",
                    &format!("Global hotkey set to {label} — press it to record"),
                );
            }
            Ok(Bound::Gsettings(label)) => {
                log_line(&format!(
                    "portal binding not usable — GNOME custom keybinding written instead ({label})"
                ));
                let _ = write_pidfile(&pid_info(settings, &label));
                notify(
                    "asr24live",
                    &format!("Global hotkey set to {label} — press it to record"),
                );
            }
            Err(e) => {
                log_line(&format!("portal hotkey bind failed: {e}"));
                notify(
                    "asr24live",
                    &format!(
                        "Could not bind the global shortcut ({e}). \
                         Use `asr24live toggle` from a desktop keybinding instead."
                    ),
                );
            }
        }
    }
}

/// Where toggle events come from (§5.2).
enum HotkeySource {
    /// X11 `XGrabKey` — the existing path. The channel is polled too:
    /// IPC toggles work on every tier.
    X11 {
        conn: &'static RustConnection,
        root: Window,
        hotkey: asr24live_x11::Hotkey,
        xfd: std::os::fd::RawFd,
        rx: mpsc::Receiver<()>,
    },
    /// Portal / gsettings / CLI tiers: hotkey presses and IPC toggles
    /// all arrive as channel events.
    Channel(mpsc::Receiver<()>),
}

impl HotkeySource {
    /// Wait up to one poll window for toggles; returns how many are
    /// queued (Python `select` + `drain_events`, now tier-agnostic).
    fn wait(&mut self) -> Result<usize, Error> {
        match self {
            HotkeySource::X11 { conn, xfd, rx, .. } => {
                let mut presses = drain_keypresses(*conn)?;
                if presses == 0 {
                    if !wait_readable(*xfd, POLL_MS)? {
                        // Poll miss: check IPC toggles before looping.
                        while rx.try_recv().is_ok() {
                            presses += 1;
                        }
                        return Ok(presses);
                    }
                    presses = drain_keypresses(*conn)?;
                }
                while rx.try_recv().is_ok() {
                    presses += 1;
                }
                Ok(presses)
            }
            HotkeySource::Channel(rx) => {
                match rx.recv_timeout(Duration::from_millis(POLL_MS as u64)) {
                    Ok(()) => {
                        let mut presses = 1;
                        while rx.try_recv().is_ok() {
                            presses += 1;
                        }
                        Ok(presses)
                    }
                    Err(_) => Ok(0), // timeout (loop continues) or sender gone
                }
            }
        }
    }

    /// Drop buffered presses after a transcription (Python drains the
    /// queue before typing so the just-spoken hotkey press is not
    /// double-counted).
    fn drain(&mut self) {
        match self {
            HotkeySource::X11 { conn, rx, .. } => {
                let _ = drain_keypresses(*conn);
                while rx.try_recv().is_ok() {}
            }
            HotkeySource::Channel(rx) => while rx.try_recv().is_ok() {},
        }
    }
}

/// Where transcripts go (§5.3).
enum Injector {
    /// XTest fake input (`asr24live-x11`) — X11 sessions.
    X11(Typer<'static, RustConnection>),
    /// The Wayland facade: libei / virtual-keyboard / ydotool /
    /// clipboard, opened per the plan with its fallback chain.
    Wayland(asr24live_wayland::Typer),
}

impl Injector {
    fn type_text(&mut self, text: &str) -> Result<(), String> {
        match self {
            Injector::X11(typer) => typer.type_text(text).map_err(|e| e.to_string()),
            Injector::Wayland(typer) => typer.type_text(text).map_err(|e| e.to_string()),
        }
    }
}

/// One daemon: hotkey source + injector + capture state.
struct Daemon<'a> {
    settings: &'a Settings,
    source: HotkeySource,
    injector: Injector,
    /// Dropped on shutdown: tells the portal thread to stop (restarts
    /// must not leak a binding per run).
    portal_quit: Option<async_channel::Sender<()>>,
    /// The stop flag + cancel token shared with `Service`.
    shared: &'a Shared,
    transcriber: Transcriber,
    /// The in-flight recording (`None` = idle, Python `state["rec"]`).
    rec: Option<Capture>,
}

impl Daemon<'_> {
    /// The toggle loop: wait up to 250 ms, then toggle once per queued
    /// press (Python `select` + `drain_events`).
    fn event_loop(&mut self) -> Result<(), Error> {
        while self.shared.running.load(Ordering::SeqCst) {
            let presses = self.source.wait()?;
            for _ in 0..presses {
                if !self.shared.running.load(Ordering::SeqCst) {
                    break;
                }
                self.toggle();
            }
        }
        Ok(())
    }

    /// Python `_toggle`: press → start capturing; press again → stop,
    /// gate (too short / silence), transcribe, log, type into focus.
    fn toggle(&mut self) {
        if self.rec.is_none() {
            self.start_recording();
            return;
        }

        // --- stop and transcribe
        let capture = self.rec.take().expect("recording checked above");
        let recording = capture.stop();
        let duration = recording.duration_secs();
        set_state("transcribing", "", "");

        if duration < MIN_SECONDS {
            set_state("message", "warn", &format!("too short ({duration:.1}s)"));
            notify(
                "asr24live",
                &format!("Too short ({duration:.1}s) — discarded"),
            );
            log_line(&format!("capture too short ({duration:.1}s)"));
            return;
        }
        if is_silent(&recording.samples) {
            set_state("message", "warn", "silence — discarded");
            notify("asr24live", "Silence — nothing captured");
            log_line(&format!("silent capture ({duration:.1}s) — discarded"));
            return;
        }

        notify(
            "asr24live",
            &format!("Recorded {duration:.1}s — transcribing…"),
        );
        let token = Arc::new(asr24live_transcribe::Token::new());
        *lock(&self.shared.tokens) = Some(Arc::clone(&token));
        let outcome = self.transcriber.transcribe_s16(
            &recording.samples,
            &self.settings.model,
            self.settings.language.as_deref(),
            Some(&token),
        );
        *lock(&self.shared.tokens) = None;
        // Python checks `running` before inspecting the result: a stop
        // during transcription cancels it and nothing is typed.
        if !self.shared.running.load(Ordering::SeqCst) {
            return;
        }
        let outcome = match outcome {
            Ok(o) => o,
            Err(e) => {
                set_state("message", "error", "transcription failed");
                notify(
                    "asr24live",
                    &format!("Transcription failed: {}", chars(&e.to_string(), 120)),
                );
                log_line(&format!("transcribe failed: {e}"));
                return;
            }
        };

        let text = outcome.text;
        let lang = logged_lang(outcome.lang.as_deref(), self.settings.language.as_deref());
        asr24live_core::log_transcript(&text, lang, duration);
        log_line(&format!(
            "transcribed {duration:.1}s -> {:.1}s [{}] {}",
            outcome.took,
            // Python f-string: `None` prints as the word "None".
            lang.unwrap_or("None"),
            flat(&text).chars().take(120).collect::<String>()
        ));

        if !text.trim().is_empty() && text.chars().any(|c| c.is_alphanumeric()) {
            let flat = flat(&text);
            let head = chars(&flat, 60);
            set_state(
                "message",
                "ok",
                if head.is_empty() {
                    "transcribed"
                } else {
                    &head
                },
            );
            // Let the hotkey release settle, then drop any presses that
            // arrived while we were transcribing (Python does both).
            std::thread::sleep(PRE_TYPE_DELAY);
            self.source.drain();
            if let Err(e) = self.injector.type_text(&text) {
                notify("asr24live", &format!("Could not type text: {e}"));
                log_line(&format!("type failed: {e}"));
            }
            notify(
                "asr24live",
                &if text.chars().count() > 400 {
                    format!("{}…", chars(&text, 400))
                } else {
                    text.clone()
                },
            );
        } else {
            set_state("message", "warn", "no speech detected");
            notify("asr24live", "(no speech detected)");
        }
    }

    /// Python `_start_recording`: a device failure is reported (notify +
    /// log) and the next press retries — it never aborts the loop.
    fn start_recording(&mut self) {
        match Capture::start(Some(&self.settings.source)) {
            Ok(capture) => {
                self.rec = Some(capture);
                log_line("recording started");
                set_state("recording", "", "");
                notify("asr24live", "● Recording — press the hotkey to stop");
            }
            Err(e) => {
                notify("asr24live", &e.to_string());
                log_line(&e.to_string());
            }
        }
    }

    /// Python's `finally`: drop any recording, release the grab, end
    /// the portal thread.
    fn shutdown(&mut self) {
        if let Some(capture) = self.rec.take() {
            capture.stop(); // closes the stream; samples are discarded
        }
        self.portal_quit = None; // drops the handle → portal thread exits
        if let HotkeySource::X11 {
            conn, root, hotkey, ..
        } = &self.source
        {
            ungrab(conn, *root, hotkey);
        }
    }
}

/// `{"pid": …, "started": …, "hotkey": …, "source": …}` — the same
/// shape the old `cmd_start` wrote (the GUI's status pill reads it).
fn pid_info(settings: &Settings, hotkey: &str) -> PidInfo {
    PidInfo {
        pid: std::process::id() as i64,
        // `time.strftime("%Y-%m-%dT%H:%M:%S")` (Python `now_stamp`).
        started: Local::now().format("%Y-%m-%dT%H:%M:%S").to_string(),
        hotkey: hotkey.to_string(),
        source: settings.source.clone(),
    }
}

/// Python `_log_line`: append `{%Y-%m-%dT%H:%M:%S} {msg}` to
/// `daemon.log`.
fn log_line(msg: &str) {
    let _ = asr24live_core::ensure_state_dir();
    let line = format!("{} {msg}\n", Local::now().format("%Y-%m-%dT%H:%M:%S"));
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(asr24live_core::paths::daemon_log())
    {
        use std::io::Write as _;
        let _ = f.write_all(line.as_bytes());
    }
}

/// Lock that tolerates a poisoned mutex: the service thread must never
/// panic the GUI (Python's handler couldn't either).
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// Python `' '.join(text.split())` — collapse all whitespace runs.
fn flat(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What the logs record as the transcript's language: the model's
/// detection when it reported one, else the configured hint (a hint
/// suppresses LID, so `Outcome.lang` is `None` even though the language
/// is known by construction), else `None` → `?` in `transcripts.log` and
/// `None` in `daemon.log`. Empty strings count as unknown.
fn logged_lang<'a>(detected: Option<&'a str>, hint: Option<&'a str>) -> Option<&'a str> {
    detected.or(hint).filter(|l| !l.is_empty())
}

#[cfg(test)]
mod tests {
    use super::logged_lang;

    #[test]
    fn detected_language_wins() {
        assert_eq!(logged_lang(Some("id"), Some("en")), Some("id"));
        assert_eq!(logged_lang(Some("ms"), None), Some("ms"));
    }

    #[test]
    fn hint_fills_in_when_detection_is_absent() {
        // The qwen + `language=id` case: hint suppresses LID → None from
        // the model, but the configured hint still gives the log `[id]`.
        assert_eq!(logged_lang(None, Some("id")), Some("id"));
    }

    #[test]
    fn unknown_stays_unknown() {
        assert_eq!(logged_lang(None, None), None);
        // Empty hint behaves like no hint (CLI parity: `if language:`).
        assert_eq!(logged_lang(None, Some("")), None);
        assert_eq!(logged_lang(Some(""), Some("")), None);
    }
}
