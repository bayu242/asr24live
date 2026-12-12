//! The one subprocess the GUI still spawns: `xdg-open` for Open
//! transcripts. (Service control became an in-process thread in Phase
//! 10 — `asr24live start/stop` and its `CmdOutput` capture are gone.)

use std::io;
use std::process::{Command, Stdio};

/// Open the transcript log in the default handler (`xdg-open`).
pub fn open_transcripts(path: &std::path::Path) -> io::Result<()> {
    Command::new("xdg-open")
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
}
