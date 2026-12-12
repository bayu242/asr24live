//! Microphone capture — port of Python `core.open_capture` / `close_capture`
//! (the `parec` subprocess) as an in-process `pa_simple` record stream.
//!
//! Python spawned:
//! `parec --device=SRC --format=s16le --rate=16000 --channels=1 --latency=50ms`
//! writing s16le into a raw file. Here the same stream is opened on a thread
//! and read in chunks into memory — no process, no file.
//!
//! **`--latency=50ms` is replicated exactly, misparse and all**: `parec` is a
//! symlink to `pacat`, whose `--latency` is parsed with `atoi("50ms")` → **50
//! (bytes)**, so the Python app actually ran with `fragsize = tlength = 50`
//! bytes plus `PA_STREAM_ADJUST_LATENCY`. `pa_simple` sets that same flag
//! (verified in `src/pulse/simple.c`), so passing the identical
//! [`BufferAttr`] reproduces parec's buffering behaviour byte-for-byte.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use libpulse_binding as pulse;
use libpulse_simple_binding as psimple;
use pulse::def::BufferAttr;
use pulse::sample::{Format, Spec};
use pulse::stream::Direction;

use asr24live_core::SAMPLE_RATE;

use crate::Error;

/// parec's effective `--latency=50ms`: `atoi()` drops the suffix → 50 bytes.
const PAREC_LATENCY_BYTES: u32 = 50;

/// Read granularity: 50 ms of s16le mono @ 16 kHz (the latency the Python
/// flag *intended*) — bounds stop() latency to about one chunk.
const CHUNK_BYTES: usize = 1600; // 16000 Hz * 2 B * 0.05 s

/// The buffer attr parec/pacat built for the Python app's flags.
fn parec_buffer_attr() -> BufferAttr {
    BufferAttr {
        // pacat: maxlength/prebuf/minreq unset → (uint32_t)-1;
        // fragsize/tlength = the atoi("50ms") value.
        maxlength: u32::MAX,
        tlength: PAREC_LATENCY_BYTES,
        prebuf: u32::MAX,
        minreq: u32::MAX,
        fragsize: PAREC_LATENCY_BYTES,
    }
}

/// The stream spec parec built from `--format=s16le --rate=16000 --channels=1`.
fn capture_spec() -> Spec {
    Spec {
        format: Format::S16le,
        rate: SAMPLE_RATE,
        channels: 1,
    }
}

#[derive(Default)]
struct Shared {
    samples: Vec<i16>,
    error: Option<String>,
}

/// A running recording session. Read on a background thread; [`Capture::stop`]
/// (or dropping) signals it and joins.
pub struct Capture {
    stop: Arc<AtomicBool>,
    shared: Arc<Mutex<Shared>>,
    handle: Option<JoinHandle<()>>,
}

/// What [`Capture::stop`] yields: everything captured, plus an optional
/// device error (Python surfaced this as `recording device died: …`).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Recording {
    pub samples: Vec<i16>,
    pub error: Option<String>,
}

impl Recording {
    /// Seconds of audio captured (Python: `raw.stat().st_size / (RATE * 2)`).
    pub fn duration_secs(&self) -> f64 {
        self.samples.len() as f64 / SAMPLE_RATE as f64
    }
}

impl Capture {
    /// Start recording from `source` (`None` = the server's default source),
    /// 16 kHz mono s16le.
    ///
    /// Blocks until the stream is established, so device errors surface here
    /// (Python's `open_capture` did the same via parec's 0.25 s grace sleep —
    /// `pa_simple_new` is synchronous and reports failures directly).
    pub fn start(source: Option<&str>) -> Result<Capture, Error> {
        let (setup_tx, setup_rx) = mpsc::channel::<Result<(), String>>();
        let stop = Arc::new(AtomicBool::new(false));
        let shared = Arc::new(Mutex::new(Shared::default()));

        let stop_t = Arc::clone(&stop);
        let shared_t = Arc::clone(&shared);
        let source = source.map(str::to_owned);

        let handle = thread::Builder::new()
            .name("asr24live-capture".into())
            .spawn(move || {
                // Simple is created (and used, and dropped) on this thread —
                // the binding's `Simple` is !Send, and pa_simple's own
                // internal mainloop thread makes cross-thread use unnecessary.
                let stream = match psimple::Simple::new(
                    None,        // default server
                    "asr24live", // application name
                    Direction::Record,
                    source.as_deref(),   // None → default source
                    "asr24live capture", // stream description
                    &capture_spec(),
                    None, // default channel map
                    Some(&parec_buffer_attr()),
                ) {
                    Ok(s) => {
                        let _ = setup_tx.send(Ok(()));
                        s
                    }
                    Err(e) => {
                        let _ = setup_tx.send(Err(format!("{e}")));
                        return;
                    }
                };

                let mut buf = [0u8; CHUNK_BYTES];
                while !stop_t.load(Ordering::Relaxed) {
                    match stream.read(&mut buf) {
                        Ok(()) => {
                            let mut sh = shared_t.lock().unwrap_or_else(|p| p.into_inner());
                            extend_i16le(&mut sh.samples, &buf);
                        }
                        Err(e) => {
                            // Device/server died mid-capture (Python: the
                            // caller saw parec exit and read its stderr).
                            let mut sh = shared_t.lock().unwrap_or_else(|p| p.into_inner());
                            sh.error = Some(format!("{e}"));
                            break;
                        }
                    }
                }
                // stream dropped here → record stream closed
            })
            .map_err(|e| Error::Open(format!("cannot start capture thread: {e}")))?;

        match setup_rx.recv() {
            Ok(Ok(())) => Ok(Capture {
                stop,
                shared,
                handle: Some(handle),
            }),
            Ok(Err(e)) => {
                let _ = handle.join();
                Err(Error::Open(e))
            }
            Err(_) => {
                let _ = handle.join();
                Err(Error::Open("capture thread exited during setup".into()))
            }
        }
    }

    /// Signal the reader to stop, wait for it, and take everything captured.
    ///
    /// Waits for the in-flight chunk (≤ ~50 ms on a live server — record
    /// streams always deliver, silence included) before joining.
    pub fn stop(mut self) -> Recording {
        self.shutdown();
        let mut sh = self.shared.lock().unwrap_or_else(|p| p.into_inner());
        Recording {
            samples: std::mem::take(&mut sh.samples),
            error: sh.error.take(),
        }
    }

    fn shutdown(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for Capture {
    /// Dropping without [`Capture::stop`] still closes the stream (Python
    /// leaked parec until process exit in that case).
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Append little-endian s16 bytes as samples (trailing odd byte dropped).
fn extend_i16le(out: &mut Vec<i16>, bytes: &[u8]) {
    out.extend(
        bytes
            .chunks_exact(2)
            .map(|c| i16::from_le_bytes([c[0], c[1]])),
    );
}

/// Record for a fixed duration from `source` (`None` = default).
/// The shape of Python's mic test: open → `sleep(3.0)` → close.
pub fn record_seconds(source: Option<&str>, seconds: f64) -> Result<Recording, Error> {
    let capture = Capture::start(source)?;
    thread::sleep(Duration::from_secs_f64(seconds.max(0.0)));
    Ok(capture.stop())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn s16le_bytes_decode_little_endian() {
        let mut v = Vec::new();
        extend_i16le(&mut v, &[0x01, 0x00, 0xFF, 0xFF, 0x00, 0x80, 0x01]);
        assert_eq!(v, vec![1, -1, -32768]); // odd trailing byte dropped
        let mut empty = Vec::new();
        extend_i16le(&mut empty, &[]);
        assert!(empty.is_empty());
    }

    #[test]
    fn duration_matches_python_file_size_formula() {
        // Python: raw.stat().st_size / (SAMPLE_RATE * 2) — 3 s = 48000 samples.
        let r = Recording {
            samples: vec![0i16; 48_000],
            error: None,
        };
        assert_eq!(r.duration_secs(), 3.0);
        assert_eq!(Recording::default().duration_secs(), 0.0);
    }

    /// parec's `--latency=50ms` → `atoi` → 50 bytes; the playback-only
    /// fields stay at pacat's `(uint32_t)-1` defaults.
    #[test]
    fn buffer_attr_reproduces_parec_flags() {
        let a = parec_buffer_attr();
        assert_eq!(a.fragsize, 50);
        assert_eq!(a.tlength, 50);
        assert_eq!(a.maxlength, u32::MAX);
        assert_eq!(a.prebuf, u32::MAX);
        assert_eq!(a.minreq, u32::MAX);
    }

    /// `--format=s16le --rate=16000 --channels=1`.
    #[test]
    fn spec_matches_parec_flags() {
        let s = capture_spec();
        assert_eq!(s.format, Format::S16le);
        assert_eq!(s.rate, 16_000);
        assert_eq!(s.channels, 1);
        assert!(s.is_valid());
        // 50 ms of that spec = 1600 bytes — the chunk size must agree with
        // the intended latency.
        assert_eq!(CHUNK_BYTES, (SAMPLE_RATE as usize) * 2 / 20);
    }
}
