//! asr24live-platform — session detection and backend selection
//! (Wayland support plan §4, Phase 0 — `docs/wayland-support-plan.md`).
//!
//! One place answers "what display server are we on, and which backend
//! should each desktop-dependent subsystem use?":
//!
//! - [`session`] — probes the live session (plan §4.1): Wayland socket +
//!   global-registry scan, X-server reachability, XDG portals over
//!   D-Bus, `ydotool` in PATH. Every probe fails soft — a missing
//!   display server reads as absent, never an error (plan policy 4).
//! - [`plan`] — pure tier selection per plan §5.2–§5.4 from a
//!   [`session::ProbeResults`] snapshot plus the §4.2 env overrides
//!   (`ASR24LIVE_{HOTKEY,INJECT,OVERLAY}_BACKEND`). No I/O, so the tier
//!   tables unit-test against faked results.
//! - [`report`] — the `asr24live doctor` text.
//!
//! Phase 0 delivers detection + `doctor` only — no behaviour change. The
//! daemon and GUI keep their X11 paths until Phases 2–4 route them
//! through [`plan::BackendPlan`].
//!
//! ```
//! let probes = asr24live_platform::session::probe_system();
//! let env = asr24live_platform::plan::EnvOverrides::from_env();
//! let plan = asr24live_platform::plan::BackendPlan::select(&probes, &env);
//! print!("{}", asr24live_platform::report::report(&probes, &plan));
//! ```

pub mod backend;
pub mod plan;
pub mod report;
pub mod session;

pub use backend::{BackendError, HotkeyBackend, HotkeyEvent, InjectorBackend, OverlayBackend};
pub use plan::{BackendPlan, Choice, EnvOverrides, HotkeyKind, InjectKind, OverlayKind};
pub use session::{probe_system, ProbeResults, SessionKind};

/// Convenience for the CLI: probe the live session and render the full
/// `asr24live doctor` report (plan §4.2). Never fails — a degraded
/// session still produces a report explaining what is missing.
pub fn doctor_report() -> String {
    let probes = session::probe_system();
    let env = plan::EnvOverrides::from_env();
    let plan = BackendPlan::select(&probes, &env);
    report::report(&probes, &plan)
}
