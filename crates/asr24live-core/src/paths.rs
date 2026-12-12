//! XDG paths — mirrors the Python module constants in `core.py`.
//!
//! Python hardcoded `~/.config` and `~/.local/state`; `dirs` reads the XDG
//! env vars with the same fallbacks, so default paths are byte-identical
//! (`~/.config/asr24live/config.json`, `~/.local/state/asr24live/…`) while
//! honoring `XDG_*_HOME` when set (per the migration plan).

use std::fs;
use std::io;
use std::path::PathBuf;

/// `~/.config/asr24live`
pub fn config_dir() -> PathBuf {
    dirs::config_dir()
        .expect("cannot determine config directory (no home?)")
        .join("asr24live")
}

/// `~/.config/asr24live/config.json`
pub fn config_file() -> PathBuf {
    config_dir().join("config.json")
}

/// `~/.local/state/asr24live`
pub fn state_dir() -> PathBuf {
    dirs::state_dir()
        .expect("cannot determine state directory (no home?)")
        .join("asr24live")
}

/// `~/.local/state/asr24live/daemon.pid`
pub fn pid_file() -> PathBuf {
    state_dir().join("daemon.pid")
}

/// `~/.local/state/asr24live/daemon.log`
pub fn daemon_log() -> PathBuf {
    state_dir().join("daemon.log")
}

/// `~/.local/state/asr24live/transcripts.log`
pub fn transcript_log() -> PathBuf {
    state_dir().join("transcripts.log")
}

/// `~/.local/state/asr24live/state.json`
pub fn state_file() -> PathBuf {
    state_dir().join("state.json")
}

/// `~/.local/share/asr24live/models` (XDG data dir; models are created here).
pub fn models_dir() -> PathBuf {
    dirs::data_dir()
        .expect("cannot determine data directory (no home?)")
        .join("asr24live")
        .join("models")
}

/// Create the state dir if missing (Python `ensure_state_dir`).
pub fn ensure_state_dir() -> io::Result<()> {
    fs::create_dir_all(state_dir())
}

/// Create the models dir on demand (Phase 8 downloads land here).
pub fn ensure_models_dir() -> io::Result<()> {
    fs::create_dir_all(models_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Assert suffixes only: the test environment may set XDG_*_HOME.

    #[test]
    fn config_paths() {
        assert!(config_file().ends_with("asr24live/config.json"));
        assert!(config_dir().ends_with("asr24live"));
    }

    #[test]
    fn state_paths() {
        assert!(pid_file().ends_with("asr24live/daemon.pid"));
        assert!(daemon_log().ends_with("asr24live/daemon.log"));
        assert!(transcript_log().ends_with("asr24live/transcripts.log"));
        assert!(state_file().ends_with("asr24live/state.json"));
    }

    #[test]
    fn models_path_is_xdg_data() {
        assert!(models_dir().ends_with("asr24live/models"));
    }

    #[test]
    fn default_state_dir_matches_python() {
        // On an unmodified system Python's STATE_DIR is ~/.local/state/asr24live.
        if std::env::var_os("XDG_STATE_HOME").is_none() {
            let home = dirs::home_dir().expect("home dir");
            assert_eq!(state_dir(), home.join(".local/state/asr24live"));
        }
    }
}
