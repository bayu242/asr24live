//! `state.json` — small JSON file the overlay HUD watches.
//!
//! Python writes `json.dumps(payload)` (compact, `", "` / `": "` separators,
//! key order state, kind, text, since) with no trailing newline.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::paths;
use crate::pyjson;

/// Snapshot of the daemon's current activity.
#[derive(Clone, Debug, PartialEq)]
pub struct DaemonState {
    pub state: String,
    pub kind: String,
    pub text: String,
    pub since: f64,
}

impl Default for DaemonState {
    fn default() -> Self {
        DaemonState {
            state: "idle".into(),
            kind: "".into(),
            text: "".into(),
            since: 0.0,
        }
    }
}

fn now_epoch() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

/// Write `state.json` (`{state, kind, text, since}`), creating the state dir.
/// I/O errors are swallowed, like Python's `except OSError: pass`.
pub fn set_state(state: &str, kind: &str, text: &str) {
    set_state_at(&paths::state_file(), state, kind, text, now_epoch());
}

/// Testable core of [`set_state`] with an explicit timestamp.
pub fn set_state_at(path: &Path, state: &str, kind: &str, text: &str, since: f64) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let payload = json!({
        "state": state,
        "kind": kind,
        "text": text,
        "since": since,
    });
    let _ = std::fs::write(path, pyjson::dumps(&payload));
}

/// Read `state.json`; missing/invalid → `idle` default.
pub fn read_state() -> DaemonState {
    read_state_from(&paths::state_file())
}

/// Testable reader of [`read_state`].
pub fn read_state_from(path: &Path) -> DaemonState {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    if let Ok(Value::Object(m)) = serde_json::from_str::<Value>(&text) {
        if m.contains_key("state") {
            return DaemonState {
                state: m
                    .get("state")
                    .and_then(Value::as_str)
                    .unwrap_or("idle")
                    .into(),
                kind: m.get("kind").and_then(Value::as_str).unwrap_or("").into(),
                text: m.get("text").and_then(Value::as_str).unwrap_or("").into(),
                since: m.get("since").and_then(Value::as_f64).unwrap_or(0.0),
            };
        }
    }
    DaemonState::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_is_byte_identical_to_python() {
        // Python: json.dumps({"state": "message", "kind": "ok",
        //                     "text": "hi, there", "since": 1765200000.5})
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("state.json");
        set_state_at(&p, "message", "ok", "hi, there", 1765200000.5);
        assert_eq!(
            std::fs::read_to_string(&p).unwrap(),
            r#"{"state": "message", "kind": "ok", "text": "hi, there", "since": 1765200000.5}"#
        );
    }

    #[test]
    fn roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("state.json");
        set_state_at(&p, "recording", "", "", 1765200000.0);
        let st = read_state_from(&p);
        assert_eq!(st.state, "recording");
        assert_eq!(st.kind, "");
        assert_eq!(st.since, 1765200000.0);
    }

    #[test]
    fn missing_or_invalid_gives_default() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            read_state_from(&dir.path().join("nope.json")),
            DaemonState::default()
        );
        let p = dir.path().join("bad.json");
        std::fs::write(&p, "garbage").unwrap();
        assert_eq!(read_state_from(&p), DaemonState::default());
        // Valid JSON object without "state" key → default (Python: `"state" in data`).
        std::fs::write(&p, r#"{"kind": "x"}"#).unwrap();
        assert_eq!(read_state_from(&p), DaemonState::default());
    }

    #[test]
    fn since_defaults_when_missing() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.json");
        std::fs::write(&p, r#"{"state": "idle"}"#).unwrap();
        let st = read_state_from(&p);
        assert_eq!(st.state, "idle");
        assert_eq!(st.since, 0.0);
    }
}
