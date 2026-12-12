//! `daemon.pid` — who the daemon is, and is it still alive.

use std::path::Path;

use serde::Deserialize;

use crate::paths;
use crate::pyjson;

/// Contents of the pid file (Python writes all four keys).
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct PidInfo {
    pub pid: i64,
    pub started: String,
    pub hotkey: String,
    pub source: String,
}

/// Write the pid file: `{"pid": 123, "started": "...", ...}` (compact,
/// `", "` separators, no trailing newline — matches Python `json.dumps`).
pub fn write_pidfile(info: &PidInfo) -> std::io::Result<()> {
    write_pidfile_to(&paths::pid_file(), info)
}

/// Testable writer for [`write_pidfile`].
pub fn write_pidfile_to(path: &Path, info: &PidInfo) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let payload = serde_json::json!({
        "pid": info.pid,
        "started": info.started,
        "hotkey": info.hotkey,
        "source": info.source,
    });
    std::fs::write(path, pyjson::dumps(&payload))
}

/// Read the pid file; missing/invalid/not-an-object/no-int-pid → None
/// (Python: `isinstance(info, dict) and isinstance(info.get("pid"), int)`).
pub fn read_pidfile() -> Option<PidInfo> {
    read_pidfile_from(&paths::pid_file())
}

/// Testable reader for [`read_pidfile`].
pub fn read_pidfile_from(path: &Path) -> Option<PidInfo> {
    let text = std::fs::read_to_string(path).ok()?;
    // A float pid (e.g. 123.0) must be rejected like Python's isinstance(int).
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
        if !v.is_object() {
            return None;
        }
        if v.get("pid")
            .map(|p| !p.is_u64() && !p.is_i64())
            .unwrap_or(true)
        {
            return None;
        }
    }
    serde_json::from_str::<PidInfo>(&text).ok()
}

/// Is `pid` running? With `require_asr`, its cmdline must mention asr24live
/// (guards against pid reuse) — same rules as Python `pid_alive`.
pub fn pid_alive(pid: i64, require_asr: bool) -> bool {
    if pid <= 0 {
        return false;
    }
    let proc_dir = format!("/proc/{pid}");
    if !std::path::Path::new(&proc_dir).exists() {
        return false;
    }
    if !require_asr {
        return true;
    }
    match std::fs::read(format!("{proc_dir}/cmdline")) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).contains("asr24live"),
        Err(_) => false,
    }
}

/// Pid from the pid file if that process is a live asr24live daemon.
pub fn current_pid() -> Option<i64> {
    let info = read_pidfile()?;
    pid_alive(info.pid, true).then_some(info.pid)
}

/// Best-effort removal of the pid file (Python `_cleanup_pidfile`).
pub fn cleanup_pidfile() {
    let _ = std::fs::remove_file(paths::pid_file());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info() -> PidInfo {
        PidInfo {
            pid: 123,
            started: "2026-12-08T14:45:01".into(),
            hotkey: "ctrl+shift+space".into(),
            source: "alsa_input.x".into(),
        }
    }

    #[test]
    fn write_is_byte_identical_to_python() {
        // Python: json.dumps(dict(pid=123, started=..., hotkey=..., source=...))
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("daemon.pid");
        write_pidfile_to(&p, &info()).unwrap();
        assert_eq!(
            std::fs::read_to_string(&p).unwrap(),
            r#"{"pid": 123, "started": "2026-12-08T14:45:01", "hotkey": "ctrl+shift+space", "source": "alsa_input.x"}"#
        );
    }

    #[test]
    fn roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("daemon.pid");
        write_pidfile_to(&p, &info()).unwrap();
        assert_eq!(read_pidfile_from(&p), Some(info()));
    }

    #[test]
    fn rejects_bad_files() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("daemon.pid");
        assert_eq!(read_pidfile_from(&p), None); // missing
        std::fs::write(&p, "nope").unwrap();
        assert_eq!(read_pidfile_from(&p), None); // invalid json
        std::fs::write(&p, "[1,2]").unwrap();
        assert_eq!(read_pidfile_from(&p), None); // not an object
        std::fs::write(&p, r#"{"pid": "123"}"#).unwrap();
        assert_eq!(read_pidfile_from(&p), None); // string pid
        std::fs::write(&p, r#"{"pid": 123.5}"#).unwrap();
        assert_eq!(read_pidfile_from(&p), None); // float pid
        std::fs::write(&p, r#"{"hotkey": "x"}"#).unwrap();
        assert_eq!(read_pidfile_from(&p), None); // no pid key
    }

    #[test]
    fn alive_rules() {
        assert!(!pid_alive(0, false));
        assert!(!pid_alive(-5, false));
        assert!(!pid_alive(999_999_999, false)); // no such /proc entry
                                                 // This test process: alive without the asr24live cmdline check…
        let me = std::process::id() as i64;
        assert!(pid_alive(me, false));
        // …and with it (our binary path contains "asr24live").
        assert!(pid_alive(me, true));
    }

    #[test]
    fn current_pid_none_without_file() {
        // No pid file in a pristine environment → None (does not touch the
        // real state dir beyond a read that fails).
        if !paths::pid_file().exists() {
            assert_eq!(current_pid(), None);
        }
    }
}
