//! asr24live-transcribe — in-process speech-to-text via [`transcribe_cpp`].
//!
//! Rust port of Python `core.run_transcribe`, which spawned `transcribe-cli`
//! on a temp WAV for every utterance. Here the model and session are loaded
//! once and reused (`Transcriber`), PCM goes straight to `Session::run`, and
//! cancellation uses the library's abort callback instead of `kill()`.
//!
//! Deliberate deviations from the Python behaviour (all improve on it):
//!
//! - **No `cli` check / subprocess** — the plan removes external
//!   `transcribe-cli` processes entirely; the `cli` config key remains for
//!   byte-identical config files but is unused here.
//! - **Empty transcripts return `""`** — the CLI prints the display
//!   placeholder `text: (empty)`, which Python's stdout parser picked up as
//!   the literal text `(empty)` (and then typed it into the focused field!).
//!   We return the model's real output; callers render `(no speech detected)`.
//! - **Cut-short statuses are errors** — the single-file CLI exits 1 on
//!   `OUTPUT_TRUNCATED`/`OUTPUT_REPETITION`, so Python's `run_transcribe`
//!   returned `rc != 0, text = None`. We map them to [`Error::Library`]
//!   (the partial transcript stays on the library error for debugging).
//! - **`took` only includes model load on the first call** — Python paid a
//!   fresh process + model load on *every* call; caching is the point of
//!   going in-process.
//!
//! Error strings keep the Python wording where callers display them:
//! `model not found: {path}` and `cancelled`.
//!
//! ```no_run
//! use asr24live_transcribe::Transcriber;
//!
//! let mut t = Transcriber::new();
//! let samples: Vec<i16> = Vec::new(); // captured audio @ 16 kHz mono
//! let outcome = t.transcribe_s16(&samples, std::path::Path::new("/path/to/model.gguf"), Some("en"), None)?;
//! println!("{} ({:?}) in {:.1}s", outcome.text, outcome.lang, outcome.took);
//! # Ok::<(), asr24live_transcribe::Error>(())
//! ```

use std::path::{Path, PathBuf};
use std::sync::Once;
use std::time::Instant;

use transcribe_cpp::{CancelToken, Model, RunOptions, Session};

mod pcm;
mod silence;

pub use pcm::{s16_to_f32, s16le_bytes_to_samples};
pub use silence::{is_silent, is_silent_with, SILENCE_THRESHOLD};
/// Re-exported so callers (daemon, GUI) can cancel a run from another
/// thread without depending on `transcribe-cpp` directly.
pub use transcribe_cpp::CancelToken as Token;

/// Result of one successful transcription.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    /// The transcript text (empty string when the model produced nothing —
    /// never the CLI's `(empty)` placeholder; see crate docs).
    pub text: String,
    /// Model-detected language, or `None` when a language hint was given
    /// (same field the CLI prints as `detected-language:`).
    pub lang: Option<String>,
    /// Wall-clock seconds for this call, including model load on the first
    /// call — mirrors Python's `took`.
    pub took: f64,
}

/// Failure of [`Transcriber::transcribe`], mirroring Python's `err` field.
#[derive(Debug)]
pub enum Error {
    /// Python checked `model.is_file()` before spawning; same wording.
    ModelNotFound(PathBuf),
    /// Cancelled via [`CancelToken`] (Python: `rc=130`, `err="cancelled"`).
    Cancelled,
    /// Model load / session / run failure (Python: CLI exit + stderr).
    Library(transcribe_cpp::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::ModelNotFound(p) => write!(f, "model not found: {}", p.display()),
            Error::Cancelled => f.write_str("cancelled"),
            Error::Library(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Library(e) => Some(e),
            _ => None,
        }
    }
}

/// In-process transcriber: loads the GGUF model once and reuses the session
/// across calls (the CLI itself reuses one session for multiple files).
///
/// `Send` but not `Sync` — one transcription at a time per instance, which is
/// exactly the daemon's usage. Not `Sync`: move it to a worker thread rather
/// than sharing it.
pub struct Transcriber {
    /// Path the cached model/session were loaded from (`None` = not loaded).
    loaded_from: Option<PathBuf>,
    model: Option<Model>,
    session: Option<Session>,
}

impl Default for Transcriber {
    fn default() -> Self {
        Self::new()
    }
}

impl Transcriber {
    /// Create a transcriber. Silences the native library's stderr output on
    /// first use (the in-process equivalent of Python always passing `-q`),
    /// so daemon.log keeps the same content Python produced.
    pub fn new() -> Self {
        static QUIET: Once = Once::new();
        QUIET.call_once(transcribe_cpp::disable_logging);
        Transcriber {
            loaded_from: None,
            model: None,
            session: None,
        }
    }

    /// Transcribe 16 kHz mono f32 PCM in `[-1, 1]` with the given GGUF model.
    ///
    /// - `language`: `None`/empty = autodetect (Python: no `-l` flag).
    /// - `cancel`: checked *before* the run (Python killed a just-spawned
    ///   process the same way) and polled by the library during the run for
    ///   families with `Feature::Cancellation` (whisper, qwen3-ASR — both
    ///   models shipped by this app).
    ///
    /// The model is (re)loaded when `model` differs from the previous call,
    /// so the GUI's *Use* button takes effect on the next transcription.
    pub fn transcribe(
        &mut self,
        pcm: &[f32],
        model: &Path,
        language: Option<&str>,
        cancel: Option<&CancelToken>,
    ) -> Result<Outcome, Error> {
        // Python checked is_file() before spawning (exact message kept).
        if !model.is_file() {
            return Err(Error::ModelNotFound(model.to_path_buf()));
        }
        // Python's poll loop checked cancel right after spawn: an already
        // cancelled token wins before any work happens.
        if cancel.is_some_and(|t| t.is_cancelled()) {
            return Err(Error::Cancelled);
        }

        // (Re)load on model change; drop the old session first so its Arc
        // releases the previous model cleanly.
        if self.loaded_from.as_deref() != Some(model) {
            self.session = None;
            self.model = None;
            let m = Model::load(model).map_err(Error::Library)?;
            let s = m.session().map_err(Error::Library)?;
            self.model = Some(m);
            self.session = Some(s);
            self.loaded_from = Some(model.to_path_buf());
        }
        let session = self
            .session
            .as_mut()
            .expect("session loaded or Model::load returned Err above");

        // Install or clear every call — a stale cancelled token would abort
        // the next run (Python built a fresh closure per call).
        match cancel {
            Some(t) => session.set_cancel_token(t),
            None => session.clear_cancel_token(),
        }

        // CLI parity: empty language hint = no hint (Python: `if language:`).
        let language = language.filter(|l| !l.is_empty());
        let opts = RunOptions {
            language: language.map(str::to_string),
            ..RunOptions::default() // == transcribe_run_params_init defaults
        };

        let started = Instant::now();
        let result = session.run(pcm, &opts);
        let took = started.elapsed().as_secs_f64();

        match result {
            Ok(t) => Ok(Outcome {
                text: t.text,
                lang: t.language,
                took,
            }),
            // Abort callback fired == our token (Python: kill → rc=130).
            Err(transcribe_cpp::Error::Aborted { .. }) => Err(Error::Cancelled),
            // Cut-short and everything else: the single-file CLI exits 1 and
            // Python returned text=None — same contract here.
            Err(e) => Err(Error::Library(e)),
        }
    }

    /// Convenience: i16 samples (raw capture) → [`s16_to_f32`] → [`transcribe`].
    pub fn transcribe_s16(
        &mut self,
        samples: &[i16],
        model: &Path,
        language: Option<&str>,
        cancel: Option<&CancelToken>,
    ) -> Result<Outcome, Error> {
        self.transcribe(&s16_to_f32(samples), model, language, cancel)
    }

    /// Drop the cached model and session (frees the mapped weights).
    pub fn unload(&mut self) {
        self.session = None;
        self.model = None;
        self.loaded_from = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    /// Python: `err = f"model not found: {model}"` — exact wording.
    #[test]
    fn missing_model_message_matches_python() {
        let mut t = Transcriber::new();
        let err = t
            .transcribe(&[0.0; 16], Path::new("/nonexistent/model.gguf"), None, None)
            .unwrap_err();
        assert!(matches!(err, Error::ModelNotFound(_)));
        assert_eq!(err.to_string(), "model not found: /nonexistent/model.gguf");
    }

    /// Python checked `is_file()` first: a directory is not a file.
    #[test]
    fn directory_is_not_a_model() {
        let dir = tempfile::tempdir().unwrap();
        let mut t = Transcriber::new();
        let err = t
            .transcribe(&[0.0; 16], dir.path(), None, None)
            .unwrap_err();
        assert!(matches!(err, Error::ModelNotFound(_)));
    }

    /// Python's poll loop killed a just-spawned process when the token was
    /// already cancelled → `rc=130, err="cancelled"`. Our pre-run check must
    /// fire *before* attempting to load (the fake file is not a valid GGUF —
    /// if we tried to load it we'd get `Error::Library` instead).
    #[test]
    fn pre_cancelled_token_wins_before_load() {
        let dir = tempfile::tempdir().unwrap();
        let fake = dir.path().join("fake.gguf");
        std::fs::File::create(&fake)
            .unwrap()
            .write_all(b"not a gguf")
            .unwrap();

        let token = CancelToken::new();
        token.cancel();
        let mut t = Transcriber::new();
        let err = t
            .transcribe(&[0.0; 16], &fake, None, Some(&token))
            .unwrap_err();
        assert!(matches!(err, Error::Cancelled));
        assert_eq!(err.to_string(), "cancelled"); // Python: err="cancelled"
        assert!(t.loaded_from.is_none(), "must not have loaded anything");
    }

    /// An empty language string behaves like None (Python: `if language:`).
    #[test]
    fn empty_language_is_treated_as_autodetect() {
        // Same filter the transcribe path applies to `language`.
        fn f(l: Option<&str>) -> Option<&str> {
            l.filter(|l| !l.is_empty())
        }
        assert_eq!(f(Some("")), None);
        assert_eq!(f(Some("en")), Some("en"));
        assert_eq!(f(None), None);
    }

    /// A fresh token is not cancelled; after cancel() it is.
    #[test]
    fn token_lifecycle() {
        let token = CancelToken::new();
        assert!(!token.is_cancelled());
        token.cancel();
        assert!(token.is_cancelled());
        token.reset();
        assert!(!token.is_cancelled());
    }

    /// Unloading forgets the path so the next call reloads.
    #[test]
    fn unload_clears_cache_state() {
        let mut t = Transcriber::new();
        t.loaded_from = Some(PathBuf::from("/x"));
        t.unload();
        assert!(t.loaded_from.is_none());
        assert!(t.model.is_none());
        assert!(t.session.is_none());
    }
}
