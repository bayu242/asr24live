//! Injection tier 3 — the `ydotool`/uinput client (plan §5.3).
//!
//! Universal but setup-heavy: the user-level `ydotool` daemon must be
//! running and the user in the `input` group — `asr24live doctor`
//! explains both; we never install or start services ourselves
//! (decision §8 Q5). This backend is just a subprocess call, so there
//! is nothing to open; availability is checked per use.

use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use crate::Error;

/// Inter-key delay — mirrors the XTest typer's 12 ms cadence so the
/// two backends type at the same speed.
const KEY_DELAY_MS: &str = "12";

/// A hung child would hang the daemon loop — 10 s is the hard cap.
const TIMEOUT: Duration = Duration::from_secs(10);

/// `ydotool` in PATH (the daemon probed this once; re-checked here so
/// a late install starts working without a restart).
pub fn available() -> bool {
    Command::new("ydotool")
        .arg("--help")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|_| true)
}

/// Type `text` via `ydotool type`.
pub fn type_text(text: &str) -> Result<(), Error> {
    let mut cmd = Command::new("ydotool");
    cmd.arg("type")
        .arg("--key-delay")
        .arg(KEY_DELAY_MS)
        .arg("--")
        .arg(text)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let output =
        run_with_timeout(&mut cmd, TIMEOUT).map_err(|e| Error::Open(format!("ydotool: {e}")))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(Error::Failed(format!(
            "ydotool type failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )))
    }
}

/// `Command::output` with a deadline: poll `try_wait`, kill past the
/// limit, then reap with the pipes collected.
fn run_with_timeout(cmd: &mut Command, limit: Duration) -> std::io::Result<Output> {
    let mut child = cmd.spawn()?;
    let deadline = Instant::now() + limit;
    loop {
        if child.try_wait()?.is_some() {
            break;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    child.wait_with_output()
}
