//! The 3-second mic test (Python `gui.MicTestThread`): record → silence
//! gate → transcribe, off the UI thread. Used by Home's quick button and
//! Settings' mic-test card.

use std::path::Path;

use asr24live_audio::record_seconds;
use asr24live_transcribe::{is_silent, Transcriber};

/// What a finished mic test has to report.
#[derive(Debug, Clone, PartialEq)]
pub enum MicOutcome {
    /// Transcribed speech: the text plus wall-clock seconds (first run
    /// includes model load — Python showed `ok — {took:.1f}s`).
    Ok { text: String, took: f64 },
    /// Recorded fine, but nothing to transcribe — Python's
    /// `no speech` / `(no speech detected)`.
    NoSpeech,
    /// Any failure — the message goes straight into the result box.
    Failed(String),
}

/// Run the whole test: 3 s capture from `source` (empty = default),
/// silence gate, then transcription with `model`/`language`.
///
/// Blocking — run on a worker, never in `update()`.
pub fn run(source: &str, model: &Path, language: Option<&str>) -> MicOutcome {
    let src = if source.trim().is_empty() {
        None
    } else {
        Some(source.trim())
    };

    let recording = match record_seconds(src, 3.0) {
        Ok(r) => r,
        Err(e) => return MicOutcome::Failed(e.to_string()),
    };
    if let Some(err) = &recording.error {
        return MicOutcome::Failed(format!("recording failed: {err}"));
    }
    if is_silent(&recording.samples) {
        return MicOutcome::Failed("silence — mic captured no audio".to_string());
    }

    let mut transcriber = Transcriber::new();
    match transcriber.transcribe_s16(&recording.samples, model, language, None) {
        Ok(outcome) => {
            if outcome.text.trim().is_empty() {
                MicOutcome::NoSpeech
            } else {
                MicOutcome::Ok {
                    text: outcome.text,
                    took: outcome.took,
                }
            }
        }
        Err(e) => MicOutcome::Failed(e.to_string()),
    }
}
