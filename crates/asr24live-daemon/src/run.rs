//! The daemon event loop — port of Python `daemon.py::_run` /
//! `_toggle`, running as a thread inside the GUI process (Phase 10).
//!
//! Startup order matches Python: connect → parse hotkey → grab →
//! `Typer` → pid file → ready handshake (what [`crate::Service::start`]
//! waits for) → notification → `state.json = idle` → log line; then the
//! hotkey loop. The `finally` block (capture close, ungrab, pid file,
//! `idle`, `Stopped` notification, log line) runs on every loop exit.
//!
//! What changed versus the standalone daemon (Phase 10, single
//! process):
//!
//! - No double-fork / `READY` pipe / `asr24live start` — the GUI calls
//!   [`crate::Service::start`] on a worker thread and gets the setup
//!   result over a channel instead.
//! - No `ctrlc` handlers — shutdown is [`crate::Service::stop`] (the
//!   shared `running` flag plus the transcription cancel token).
//! - No HUD spawn: the HUD is a window of the same process now.
//! - The pid file holds *this* process's pid, so the GUI's status pill
//!   reads it exactly as before.

use std::os::fd::AsRawFd as _;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::sync::mpsc;
use std::time::Duration;

use asr24live_audio::Capture;
use asr24live_core::paths;
use asr24live_core::{
    cleanup_pidfile, ensure_state_dir, notify, set_state, write_pidfile, PidInfo, Settings,
    MIN_SECONDS,
};
use asr24live_transcribe::{is_silent, Transcriber};
use asr24live_x11::{drain_keypresses, grab, parse_hotkey, ungrab, wait_readable, Typer};
use chrono::Local;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::Window;

use crate::service::Shared;
use crate::{chars, Error};

/// Daemon-loop poll interval (Python: `select.select(..., 0.25)`).
const POLL_MS: i32 = 250;

/// Pause before typing so the hotkey's key-release settles (Python:
/// `time.sleep(0.15)` before `typer.type_text`).
const PRE_TYPE_DELAY: Duration = Duration::from_millis(150);

/// Run the daemon loop on this thread. `ready` carries the setup
/// result — `Ok(hotkey label)` once the grab and pid file are in place,
/// `Err(message)` on any setup failure — and is dropped right after,
/// which is also how a vanished caller (GUI gave up waiting) is felt.
///
/// Setup failures return *before* the try-block equivalent: dropping
/// `conn` closes the X connection, which releases any grab, and no pid
/// file was written yet — the caller owns nothing to clean up.
pub(crate) fn run(settings: Settings, shared: Arc<Shared>, ready: mpsc::Sender<Result<String, String>>) {
    // Any early `return` here drops `conn` → the connection closes →
    // X releases the grab (same effect as the old process exiting).
    macro_rules! fail {
        ($err:expr) => {{
            let _ = ready.send(Err(($err).to_string()));
            return;
        }};
    }

    let (conn, screen_num) = match x11rb::connect(None) {
        Ok(v) => v,
        Err(e) => fail!(Error::from(e)),
    };
    let root = conn.setup().roots[screen_num].root;
    let xfd = conn.stream().as_raw_fd();
    let hotkey = match parse_hotkey(&conn, &settings.hotkey) {
        Ok(h) => h,
        Err(e) => fail!(e),
    };
    if let Err(e) = grab(&conn, root, &hotkey) {
        fail!(e);
    }
    let typer = match Typer::new(&conn) {
        Ok(t) => t,
        Err(e) => fail!(e),
    };

    // Pid file last: the GUI's status pill flips to Running only once
    // everything up to the grab is genuinely in place (the old flow
    // wrote it before `run`, and cleaned it on every error path — here
    // a failure simply drops `conn` before anything was written).
    if let Err(e) = write_pidfile(&pid_info(&settings)) {
        fail!(e);
    }
    if ready.send(Ok(hotkey.label.clone())).is_err() {
        // The caller stopped waiting (timeout) — shut down cleanly.
        cleanup_pidfile();
        set_state("idle", "", "");
        log_line("daemon stopped (caller gone)");
        return;
    }

    notify(
        "asr24live",
        &format!("Running — press {} to record", hotkey.label),
    );
    set_state("idle", "", "");
    log_line(&format!(
        "daemon started, hotkey={}, mic={}",
        hotkey.label, settings.source
    ));

    let mut daemon = Daemon {
        settings: &settings,
        conn: &conn,
        root,
        xfd,
        hotkey,
        typer,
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

/// One daemon: connection + hotkey + typer + capture state.
struct Daemon<'a, C: Connection> {
    settings: &'a Settings,
    conn: &'a C,
    root: Window,
    /// The X connection's fd, polled with a 250 ms timeout (captured
    /// before the daemon borrows the connection, so `C` needn't be
    /// `AsRawFd`).
    xfd: std::os::fd::RawFd,
    /// The grabbed hotkey — kept so `shutdown` can release the same
    /// keycode/mask combination the grab used.
    hotkey: asr24live_x11::Hotkey,
    typer: Typer<'a, C>,
    /// The stop flag + cancel token shared with `Service`.
    shared: &'a Shared,
    transcriber: Transcriber,
    /// The in-flight recording (`None` = idle, Python `state["rec"]`).
    rec: Option<Capture>,
}

impl<C: Connection> Daemon<'_, C> {
    /// The hotkey loop: wait up to 250 ms for X events, then toggle once
    /// per queued `KeyPress` (Python `select` + `drain_events`).
    ///
    /// Buffered events are drained before polling (Python polled first,
    /// which could add up to 250 ms of latency for events X11rb had
    /// already read from the socket — same events, lower latency).
    fn event_loop(&mut self) -> Result<(), Error> {
        let xfd = self.xfd;
        while self.shared.running.load(Ordering::SeqCst) {
            let presses = drain_keypresses(self.conn)?;
            if presses == 0 && !wait_readable(xfd, POLL_MS)? {
                continue;
            }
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
                if head.is_empty() { "transcribed" } else { &head },
            );
            // Let the hotkey release settle, then drop any presses that
            // arrived while we were transcribing (Python does both).
            std::thread::sleep(PRE_TYPE_DELAY);
            let _ = drain_keypresses(self.conn);
            if let Err(e) = self.typer.type_text(&text) {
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

    /// Python's `finally`: drop any recording, release the grab.
    fn shutdown(&mut self) {
        if let Some(capture) = self.rec.take() {
            capture.stop(); // closes the stream; samples are discarded
        }
        ungrab(self.conn, self.root, &self.hotkey);
    }
}

/// `{"pid": …, "started": …, "hotkey": …, "source": …}` — the same
/// shape the old `cmd_start` wrote (the GUI's status pill reads it).
fn pid_info(settings: &Settings) -> PidInfo {
    PidInfo {
        pid: std::process::id() as i64,
        // `time.strftime("%Y-%m-%dT%H:%M:%S")` (Python `now_stamp`).
        started: Local::now().format("%Y-%m-%dT%H:%M:%S").to_string(),
        hotkey: settings.hotkey.clone(),
        source: settings.source.clone(),
    }
}

/// Python `_log_line`: append `{%Y-%m-%dT%H:%M:%S} {msg}` to
/// `daemon.log`.
fn log_line(msg: &str) {
    let _ = ensure_state_dir();
    let line = format!("{} {msg}\n", Local::now().format("%Y-%m-%dT%H:%M:%S"));
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(paths::daemon_log())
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
