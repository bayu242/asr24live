//! Overlay smoke test — `cargo run -p asr24live-wayland --example pill-smoke`
//!
//! Spawns the XWayland override-redirect pill (or the layer-shell one
//! with `LAYER_SHELL_SMOKE=1`) for two seconds, then exits. With no
//! live daemon (`daemon.pid`) the pill stays fully transparent — the
//! point is exercising the surface plumbing (visual/colormap/override-
//! redirect/input shape/loop) without touching state. With
//! `ASR24LIVE_OVERLAY_SMOKE_STATE=recording` a fake pid file + state
//! make a visible REC pill for the two seconds (cleaned up after).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use asr24live_core::{set_state, write_pidfile, PidInfo};

static CLEANUP: OnceLock<()> = OnceLock::new();

fn main() {
    let visible = std::env::var_os("ASR24LIVE_OVERLAY_SMOKE_STATE").is_some();
    if visible {
        // Fake a live daemon so `current_pill` produces something.
        write_pidfile(&PidInfo {
            pid: std::process::id() as i64,
            started: String::new(),
            hotkey: "smoke".into(),
            source: "smoke".into(),
        })
        .expect("pid file");
        set_state("recording", "", "");
        let _ = CLEANUP.set(());
    }

    let kind = if std::env::var_os("LAYER_SHELL_SMOKE").is_some() {
        asr24live_wayland::OverlayKind::LayerShell
    } else {
        asr24live_wayland::OverlayKind::XWayland
    };

    let enabled = Arc::new(AtomicBool::new(true));
    let stop = Arc::new(AtomicBool::new(false));
    println!("smoke: spawning the {kind:?} pill for 2 s …");
    let mut handle = asr24live_wayland::spawn_overlay(kind, true);
    // Hold the flags the way `spawn_overlay`'s caller (the GUI) does.
    let _ = (&enabled, &stop);
    std::thread::sleep(Duration::from_secs(2));
    handle.set_enabled(true); // exercises the settings-toggle path
    handle.stop();
    println!("smoke: done");

    if CLEANUP.get().is_some() {
        let _ = std::fs::remove_file(asr24live_core::paths::pid_file());
        set_state("idle", "", "");
        let _ = Ordering::Relaxed; // silence unused import when visible
    }
}
