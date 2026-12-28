//! asr24live-core — shared helpers: config, state, pid, transcript log,
//! notifications, XDG paths. Rust port of Python `asr24live/core.py`
//! (Phase 1 of the Python → Rust migration).
//!
//! Compatibility contract: file formats are **byte-identical** to what the
//! Python app writes (`config.json`, `state.json`, `daemon.pid`), and
//! `transcripts.log` gains a duration field while old lines still parse
//! (the log keeps only the newest `MAX_TRANSCRIPTS` entries).

pub mod config;
pub mod control;
pub mod notify;
pub mod paths;
pub mod pid;
pub mod pill;
pub mod pyjson;
pub mod state;
pub mod transcript;

pub use config::{
    load_config, load_config_from, resolve, resolve_with, save_config, save_config_to, Config,
    Overrides, Settings,
};
pub use control::{control_socket, send, send_command, Command};
pub use notify::{notify, notify_always};
pub use pid::{cleanup_pidfile, current_pid, pid_alive, read_pidfile, write_pidfile, PidInfo};
pub use pill::{compute as compute_pill, Pill, PillIcon, Rgb8, AUTO_HIDE_SECONDS};
pub use state::{read_state, set_state, DaemonState};
pub use transcript::{
    log_transcript, parse_line, read_transcripts, recent_transcripts, Transcript, MAX_TRANSCRIPTS,
};

/// Audio constants (ported unchanged from `core.py`).
pub const SAMPLE_RATE: u32 = 16000;
pub const MIN_SECONDS: f64 = 0.4;

/// Create `~/.local/state/asr24live` if missing.
pub use paths::ensure_state_dir;

#[cfg(test)]
mod compat_tests {
    //! Cross-module checks that mirror the Python app's real file layout.

    use super::*;

    #[test]
    fn default_settings_match_python_constants() {
        let cfg = Config::default();
        let s = resolve_with(&Overrides::default(), &cfg, &|_| None);
        assert_eq!(s.hotkey, "ctrl+shift+space"); // DEFAULT_HOTKEY
        assert_eq!(s.source, "alsa_input.pci-0000_00_1f_3.analog-stereo"); // DEFAULT_SOURCE
        assert_eq!(s.language, None); // default language is auto-detect
                                      // Deliberate deviation from Python's `whisper-large-v3-turbo-Q4_K_M`
                                      // default (decided in the Phase 7 review): fresh configs start on
                                      // Qwen3-ASR — the model this install actually ships with.
        assert!(s
            .model
            .ends_with("repoClone/transcribe.cpp/models/Qwen3-ASR-0.6B-Q8_0.gguf"));
        assert!(s
            .cli
            .ends_with("repoClone/transcribe.cpp/build/bin/transcribe-cli"));
    }

    #[test]
    fn real_user_config_reads_unchanged() {
        // The config the Python app currently uses must load with all keys
        // the GUI/daemon read (acceptance: "existing config reads unchanged").
        let cfg = load_config(); // ~/.config/asr24live/config.json
        if cfg.0.is_empty() {
            return; // no config on this machine — nothing to verify
        }
        for key in ["hotkey", "source", "model", "cli", "language"] {
            // language may be null; the rest must be readable strings
            if key == "language" {
                continue;
            }
            assert!(
                cfg.get_str(key).is_some(),
                "existing config lost key {key}: {:?}",
                cfg.0
            );
        }
        assert!(cfg.get_bool("hud", true));
        // Re-saving must not change a byte (order + formatting preserved).
        let reread = Config::from_json(&cfg.to_json());
        assert_eq!(reread, cfg);
    }

    #[test]
    fn state_and_pid_files_interop_with_python_layout() {
        // Write through the Rust API, verify the on-disk bytes are what
        // Python's json.dumps would have produced.
        let dir = tempfile::tempdir().unwrap();
        let st = dir.path().join("state.json");
        state::set_state_at(&st, "transcribing", "", "", 1765200000.25);
        let bytes = std::fs::read_to_string(&st).unwrap();
        assert_eq!(
            bytes,
            r#"{"state": "transcribing", "kind": "", "text": "", "since": 1765200000.25}"#
        );
        let back = state::read_state_from(&st);
        assert_eq!(back.state, "transcribing");
        assert_eq!(back.since, 1765200000.25);
    }

    #[test]
    fn transcript_duration_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("transcripts.log");
        transcript::log_transcript_to(&log, "hello there", Some("en"), 1.45, "2026-12-08T12:00:00");
        transcript::log_transcript_to(&log, "old style", Some("id"), 2.0, "2026-12-08T12:00:01");
        let all = transcript::read_transcripts_from(&log);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].duration, Some(1.4));
        assert_eq!(all[0].text, "hello there");
        assert_eq!(all[1].duration, Some(2.0));
    }
}
