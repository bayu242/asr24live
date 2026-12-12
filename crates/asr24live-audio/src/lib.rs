//! asr24live-audio — microphone capture and source enumeration via libpulse.
//!
//! Rust port of the Python app's two subprocess helpers:
//!
//! - `parec --device=… --format=s16le --rate=16000 --channels=1 --latency=50ms`
//!   → [`Capture`]: an in-process `pa_simple` record stream read on a thread
//!   in 50 ms chunks (the old `--latency=50ms`), yielding 16 kHz mono i16.
//! - `pactl list short sources` → [`list_sources`]: context introspection
//!   formatted byte-identically to pactl's short output (asserted by the
//!   `list_matches_pactl` test against the real binary).
//!
//! Deliberate deviations from the Python behaviour (all approved by the
//! migration plan — "no external parec/pactl processes at runtime"):
//!
//! - **No `parec not found (install pulseaudio-utils…)` error** — there is no
//!   external binary to go missing. Stream-open failures surface as
//!   [`Error::Open`] carrying Python's most-seen wording
//!   `recording failed: {detail}` (what users saw when parec died on a bad
//!   device, e.g. a stale config `source` name).
//! - **No `pactl not found; cannot list sources`** — enumeration talks to the
//!   server directly. A connection failure is [`Error::Connect`]; the GUI
//!   degrades to an empty list exactly like Python's `list_mic_sources()`
//!   (`unwrap_or_default`) and keeps capture devices only
//!   ([`input_source_names`] drops the output/monitor entries), while
//!   [`list_sources`] keeps returning the
//!   error so the mic tests can compare against `pactl` (the
//!   `--list-sources` flag that printed it was removed in Phase 10).
//!
//! The pipeline hands callers raw i16 samples: the RMS silence gate runs on
//! `&[i16]` (Python parity, threshold in i16 units) and
//! `asr24live_transcribe::s16_to_f32` performs the dr_wav-exact conversion
//! for the model — same two-step flow as the old WAV file.

mod capture;
mod sources;

pub use capture::{record_seconds, Capture, Recording};
pub use sources::{input_source_names, is_input_name, list_sources, Source};

/// Failure of capture or source enumeration.
#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// The record stream could not be opened (bad device name, no server,
    /// permission problem…). `Display` keeps Python's most-seen wording:
    /// `recording failed: {detail}`.
    Open(String),
    /// Source enumeration could not connect to the PulseAudio server.
    /// `Display`: `cannot list sources: {detail}`.
    Connect(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Open(d) => write!(f, "recording failed: {d}"),
            Error::Connect(d) => write!(f, "cannot list sources: {d}"),
        }
    }
}

impl std::error::Error for Error {}

#[cfg(test)]
mod tests {
    use super::*;

    /// The user-visible strings callers (daemon, GUI) will display.
    #[test]
    fn error_wording_matches_python() {
        assert_eq!(
            Error::Open("No such entity".into()).to_string(),
            "recording failed: No such entity"
        );
        assert_eq!(
            Error::Connect("Connection refused".into()).to_string(),
            "cannot list sources: Connection refused"
        );
    }
}
