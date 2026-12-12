//! The service control layer the GUI drives (Phase 10): start, stop
//! and restart of the in-process hotkey loop. This replaces the old
//! `asr24live start/stop` command layer (double-fork + `READY` pipe +
//! signals) — the app is a single process now, so the loop is a thread
//! and shutdown is a shared flag.
//!
//! All methods block (start waits for the grab handshake, stop joins
//! the thread), so the GUI always calls them from `smol::unblock`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use asr24live_core::{load_config, resolve, Overrides, Settings};
use asr24live_transcribe::Token;

use crate::run;

/// How long [`Service::start`] waits for the grab handshake. Setup is
/// connect + grab (milliseconds); the generous cap only guards a wedged
/// X server (Python's `start` allowed 90 s for its subprocess).
const SETUP_TIMEOUT: Duration = Duration::from_secs(10);

/// State shared with the service thread.
pub(crate) struct Shared {
    /// Cleared by [`Service::stop`]; the loop checks it every ≤ 250 ms.
    pub running: AtomicBool,
    /// The in-flight transcription, for cancel-on-stop (Python's
    /// `cancel=lambda: not running`).
    pub tokens: Mutex<Option<Arc<Token>>>,
}

/// One live loop: its shared flags plus the join handle.
struct Running {
    shared: Arc<Shared>,
    join: std::thread::JoinHandle<()>,
}

/// The push-to-talk service — at most one loop at a time. Cheap to
/// clone; every method blocks, so call it via `smol::unblock`.
#[derive(Clone, Default)]
pub struct Service {
    inner: Arc<Mutex<Option<Running>>>,
}

impl Service {
    pub fn new() -> Self {
        Self::default()
    }

    /// Stop the loop and wait for the thread to release the hotkey
    /// grab (≤ ~250 ms while idle; mid-transcription the cancel token
    /// shortens the wait). No-op when nothing is running.
    pub fn stop(&self) {
        stop_locked(&mut self.lock());
    }

    /// Start the loop with the current config (stopping a previous run
    /// first — restart semantics). Blocks until the hotkey is grabbed:
    /// `Ok(hotkey label)` or `Err("failed to start: ERROR …")` — the
    /// exact wording Python's `asr24live start` printed, which the GUI
    /// shows in its dialog.
    pub fn start(&self) -> Result<String, String> {
        let settings = current_settings();
        let mut slot = self.lock();
        stop_locked(&mut slot);

        let shared = Arc::new(Shared {
            running: AtomicBool::new(true),
            tokens: Mutex::new(None),
        });
        let (tx, rx) = mpsc::channel();
        let thread_shared = Arc::clone(&shared);
        let join = std::thread::Builder::new()
            .name("asr24live-daemon".into())
            .spawn(move || run::run(settings, thread_shared, tx))
            .map_err(|e| format!("failed to start: ERROR {e}"))?;

        match rx.recv_timeout(SETUP_TIMEOUT) {
            Ok(Ok(label)) => {
                *slot = Some(Running { shared, join });
                Ok(label)
            }
            Ok(Err(e)) => {
                // Setup failed — the thread has already returned (its
                // connection drop released any grab); reap it.
                let _ = join.join();
                Err(format!("failed to start: ERROR {e}"))
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // Wedged setup (pathological X server): keep the handle
                // so a later `stop` can still cancel it, but report.
                *slot = Some(Running { shared, join });
                Err("failed to start: no response from daemon".to_string())
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                // Died without reporting = panic during setup.
                let msg = match join.join() {
                    Err(payload) => crate::panic_message(payload),
                    Ok(()) => "daemon exited during setup".to_string(),
                };
                Err(format!("failed to start: ERROR {msg}"))
            }
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Running>> {
        // The lock is only ever held for short, non-poisoning sections
        // (flag stores + join); a panic in one caller must not brick
        // start/stop for the rest of the app's life.
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }
}

/// Take the running loop down: flag off, cancel transcription, join.
fn stop_locked(slot: &mut Option<Running>) {
    let Some(running) = slot.take() else {
        return;
    };
    running.shared.running.store(false, Ordering::SeqCst);
    let tokens = running
        .shared
        .tokens
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .take();
    if let Some(token) = tokens {
        token.cancel();
    }
    let _ = running.join.join();
}

/// The settings the service runs with: config file + `ASR_*` env, no
/// CLI overrides anymore (the GUI writes the config directly).
pub fn current_settings() -> Settings {
    resolve(
        &Overrides {
            cli: None,
            model: None,
            source: None,
            language: None,
            hotkey: None,
        },
        &load_config(),
    )
}
