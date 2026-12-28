//! asr24live-daemon — the push-to-talk service (Phase 4 of the
//! migration; reworked in Phase 10 to run in-process).
//!
//! Rust port of Python `asr24live/daemon.py`: global hotkey → record →
//! transcribe → type into the focused window. Since Phase 10 the app is
//! a single process (GUI + tray + service + HUD), so this crate is a
//! library the GUI drives on a worker thread:
//!
//! - [`service`] — the control layer: [`service::Service::start`] /
//!   `stop` / restart semantics over a shared stop flag, replacing the
//!   old `asr24live start/stop` command layer (double-fork, `READY`
//!   pipe, SIGTERM).
//! - [`run`] — the event loop itself: x11rb hotkey grab, the
//!   record/stop state machine, XTest typing, pid file + `state.json`
//!   writes, and the `finally` cleanup.
//!
//! Deviations from the Python behaviour (all in the migration plan's
//! spirit — no subprocesses, no temp files):
//!
//! - Capture happens in-process ([`asr24live_audio::Capture`]), so the
//!   `recording started (captureN.raw)` log line loses its filename
//!   (there is no file) and the `captureN` index with it.
//! - The model is loaded once and reused ([`asr24live_transcribe::Transcriber`])
//!   instead of spawning `transcribe-cli` per utterance.
//! - The HUD is a window of the same process, not a spawned
//!   `<binary> hud` child (Phase 10), and shutdown comes from
//!   [`service::Service::stop`] instead of SIGTERM.

mod ipc;
mod run;
mod service;

pub use service::{current_settings, Service};

use std::fmt;

/// Errors that abort service startup or the event loop. `Display` is
/// the message `Service::start` reports as `failed to start: ERROR {e}`
/// — Python's `str(exc)` wording, verbatim.
#[derive(Debug)]
pub enum Error {
    /// X11 problem: bad hotkey spec, grab conflict, connection failure.
    X11(asr24live_x11::Error),
    /// Anything else: pid file I/O, …
    Msg(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::X11(e) => write!(f, "{e}"),
            Error::Msg(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::X11(e) => Some(e),
            Error::Msg(_) => None,
        }
    }
}

impl From<asr24live_x11::Error> for Error {
    fn from(e: asr24live_x11::Error) -> Self {
        Error::X11(e)
    }
}

impl From<x11rb::errors::ConnectError> for Error {
    fn from(e: x11rb::errors::ConnectError) -> Self {
        Error::X11(asr24live_x11::Error::from(e))
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Msg(e.to_string())
    }
}

/// Python `str(exc)` of a panic payload (the start handshake reports
/// it as `failed to start: ERROR {exc}`).
pub(crate) fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "unknown panic".to_string()
    }
}

/// Python `s[:n]` — truncate by code points.
pub(crate) fn chars(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}
