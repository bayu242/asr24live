//! The download manager — direct Hugging Face `resolve` URLs with
//! `reqwest` (rustls), a `.part` file + HTTP `Range` resume, a progress
//! channel to the GUI and a Cancel flag (plan: *`.part` file + HTTP
//! Range resume, progress → GUI via channel, Cancel aborts cleanly*).
//!
//! Blocking I/O on purpose: the caller runs this on a worker thread
//! (`std::thread` from the GUI), so there is no async runtime to
//! service an async client — `reqwest::blocking` brings its own.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_channel::Sender;

/// One update from the download thread. The GUI bridges these into iced
/// messages; `Done` / `Failed` / `Cancelled` are terminal.
#[derive(Debug, Clone)]
pub enum Event {
    Progress { done: u64, total: u64 },
    Done(PathBuf),
    Failed(String),
    Cancelled,
}

/// Handle to a running download — `cancel()` keeps the `.part` file so
/// the next attempt resumes.
#[derive(Debug, Clone)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// Spawn the download of `url` into `dest` (the `.part` sidecar is used
/// while in flight). `expected` is the catalog's `size_bytes`, used when
/// the server sends no `Content-Length`.
pub fn start(url: &str, dest: PathBuf, expected: u64, tx: Sender<Event>) -> Cancel {
    let flag = Arc::new(AtomicBool::new(false));
    let thread_flag = Arc::clone(&flag);
    let url = url.to_string();
    std::thread::spawn(move || {
        let cancel = Cancel(thread_flag);
        let event = match download(&url, &dest, expected, &cancel, &tx) {
            Ok(Some(path)) => Event::Done(path),
            Ok(None) => Event::Cancelled,
            Err(e) => Event::Failed(e),
        };
        let _ = tx.send_blocking(event);
    });
    Cancel(flag)
}

/// `Ok(Some(dest))` finished · `Ok(None)` cancelled (`.part` kept) ·
/// `Err` failed (`.part` kept — the next attempt resumes).
fn download(
    url: &str,
    dest: &Path,
    expected: u64,
    cancel: &Cancel,
    tx: &Sender<Event>,
) -> Result<Option<PathBuf>, String> {
    if cancel.is_cancelled() {
        return Ok(None);
    }
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    // A finished file from an earlier run is already "downloaded".
    if dest.is_file() {
        return Ok(Some(dest.to_path_buf()));
    }

    let part = crate::store::part_path(dest);
    let client = reqwest::blocking::Client::builder()
        .user_agent(concat!("asr24live/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;

    let mut offset = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    let mut resp = None;
    for _ in 0..2 {
        // `Accept-Encoding: identity` — a transparently gzipped body
        // would corrupt byte ranges.
        let mut req = client
            .get(url)
            .header(reqwest::header::ACCEPT_ENCODING, "identity");
        if offset > 0 {
            req = req.header(reqwest::header::RANGE, format!("bytes={offset}-"));
        }
        let r = req.send().map_err(|e| e.to_string())?;
        let status = r.status().as_u16();
        match status {
            // Resumed — the server sends only the remaining bytes.
            206 => {
                resp = Some(r);
                break;
            }
            // Full body: either a fresh download or a server that
            // ignored the Range header — restart the `.part` from zero.
            200 => {
                offset = 0;
                resp = Some(r);
                break;
            }
            // Stale `.part` (already complete, or past EOF): drop it
            // and retry once from scratch.
            416 => {
                let _ = std::fs::remove_file(&part);
                offset = 0;
            }
            _ => return Err(format!("download failed: HTTP {status}")),
        }
    }
    let mut resp = resp.ok_or_else(|| "download failed: no response".to_string())?;

    // Total bytes once complete: the partial response's Content-Length
    // covers only what is left, so add what we already hold.
    let total = match resp.content_length() {
        Some(n) if offset > 0 => offset + n,
        Some(n) => n,
        None if expected > 0 => expected.max(offset),
        None => 0,
    };

    let mut file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(offset == 0)
        .append(offset > 0)
        .open(&part)
        .map_err(|e| format!("{}: {e}", part.display()))?;

    let mut done = offset;
    let mut last_progress = Instant::now()
        .checked_sub(Duration::from_secs(1))
        .unwrap_or_else(Instant::now);
    // The blocking `Response` implements `io::Read` — reading in slices
    // gives us the per-chunk hook for progress + Cancel.
    let mut buf = vec![0u8; 64 * 1024];
    use std::io::Read;
    loop {
        if cancel.is_cancelled() {
            let _ = file.flush();
            return Ok(None); // `.part` kept → resume later
        }
        let n = match resp.read(&mut buf) {
            Ok(0) => break, // clean end of body
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => {
                let _ = file.flush();
                return Err(format!("download interrupted: {e}"));
            }
        };
        file.write_all(&buf[..n])
            .map_err(|e| format!("{}: {e}", part.display()))?;
        done += n as u64;
        // Throttled to ~10 updates/s (and one final push) so the GUI is
        // not re-rendering per 64 KiB chunk.
        if last_progress.elapsed() >= Duration::from_millis(100) || (total > 0 && done >= total) {
            let _ = tx.send_blocking(Event::Progress {
                done,
                total: if total > 0 { total } else { expected },
            });
            last_progress = Instant::now();
        }
    }
    file.flush().map_err(|e| e.to_string())?;
    drop(file);

    if total > 0 && done < total {
        // Short body (CDN hiccup) — keep the `.part`, fail clearly.
        return Err(format!("download incomplete: {done} of {total} bytes"));
    }
    std::fs::rename(&part, dest).map_err(|e| format!("{}: {e}", e))?;
    Ok(Some(dest.to_path_buf()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cancel before the first byte: `Ok(None)`, `.part` kept for the
    /// next resume, nothing promoted. Runs fully offline.
    #[test]
    fn cancel_keeps_the_part_and_never_promotes() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("m.gguf");
        let part = crate::store::part_path(&dest);
        std::fs::write(&part, b"half").unwrap();

        let cancel = Cancel(Arc::new(AtomicBool::new(true)));
        assert!(cancel.is_cancelled());
        let (tx, _rx) = async_channel::unbounded();
        let out = download("http://127.0.0.1:1/never", &dest, 4, &cancel, &tx).unwrap();
        assert_eq!(out, None, "cancelled");
        assert!(part.exists(), ".part kept for resume");
        assert!(!dest.exists(), "never promoted");
    }

    #[test]
    fn finished_file_short_circuits() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("m.gguf");
        std::fs::write(&dest, b"already").unwrap();
        let (tx, _rx) = async_channel::unbounded();
        let cancel = Cancel(Arc::new(AtomicBool::new(false)));
        let out = download("http://127.0.0.1:1/x", &dest, 7, &cancel, &tx).unwrap();
        assert_eq!(out, Some(dest));
    }

    #[test]
    fn start_delivers_a_terminal_event() {
        // A URL that cannot connect → Failed arrives on the channel.
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("m.gguf");
        let (tx, rx) = async_channel::unbounded();
        let _cancel = start("http://127.0.0.1:1/nope", dest, 1, tx);
        let event = rx.recv_blocking().expect("event");
        assert!(matches!(event, Event::Failed(_)), "got {event:?}");
    }

    #[test]
    fn part_path_lives_next_to_the_dest() {
        assert_eq!(
            crate::store::part_path(Path::new("/a/b.gguf")),
            PathBuf::from("/a/b.gguf.part")
        );
    }

    /// Live: cancel mid-transfer, then resume to completion against the
    /// real Hugging Face CDN (Range + `.part` semantics end to end).
    ///
    /// `cargo test -p asr24live-models -- --ignored --nocapture`
    #[test]
    #[ignore = "needs network"]
    fn live_cancel_then_resume_completes() {
        use crate::catalog::load;
        // A small model so the whole test stays a few seconds.
        let v = load()
            .variants
            .iter()
            .find(|v| v.variant == "whisper-base")
            .unwrap();
        let expected = v.pick.size_bytes;
        let url = v.url();

        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join(&v.pick.filename);
        let part = crate::store::part_path(&dest);

        // 1) Start, cancel as soon as progress arrives.
        let (tx, rx) = async_channel::unbounded();
        let cancel = start(&url, dest.clone(), expected, tx);
        let first = rx.recv_blocking().expect("first event");
        let Event::Progress { done, total } = first else {
            panic!("expected progress, got {first:?}");
        };
        assert!(done > 0, "some bytes arrived");
        assert_eq!(total, expected, "total comes from the catalog size");
        cancel.cancel();
        loop {
            match rx.recv_blocking().expect("event") {
                Event::Progress { .. } => continue,
                Event::Cancelled => break,
                other => panic!("expected Cancelled, got {other:?}"),
            }
        }
        let held = std::fs::metadata(&part).expect(".part kept").len();
        assert!(held > 0 && held < expected, "partial: {held}/{expected}");
        assert!(!dest.exists(), "not promoted while in flight");

        // 2) Resume: a fresh start must pick up from the `.part`.
        let (tx, rx) = async_channel::unbounded();
        let _cancel = start(&url, dest.clone(), expected, tx);
        let mut resumed_from = None;
        loop {
            match rx.recv_blocking().expect("event") {
                Event::Progress { done, total } => {
                    assert_eq!(total, expected);
                    resumed_from.get_or_insert(done);
                }
                Event::Done(path) => {
                    assert_eq!(path, dest);
                    break;
                }
                other => panic!("expected Done, got {other:?}"),
            }
        }
        assert!(
            resumed_from.unwrap_or(0) >= held / 2,
            "resume started at {resumed_from:?}, .part held {held}"
        );
        let final_len = std::fs::metadata(&dest).unwrap().len();
        assert_eq!(final_len, expected, "full file after resume");
        assert!(!part.exists(), ".part consumed");
    }
}
