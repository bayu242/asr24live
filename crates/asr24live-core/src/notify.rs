//! Desktop notifications via D-Bus (replaces the `notify-send` subprocess).
//!
//! Gated by the `notifications` setting in config.json — by default the
//! overlay HUD shows status instead of toasts (same policy as Python
//! `core.notify`). Fire-and-forget: any D-Bus error is swallowed.

use notify_rust::{Hint, Notification, Urgency};

use crate::config::load_config;

/// Send a desktop notification if the user enabled them.
/// No-op when disabled (the default) or when no notification daemon runs.
pub fn notify(title: &str, body: &str) {
    if !load_config().get_bool("notifications", false) {
        return;
    }
    notify_always(title, body);
}

/// Send regardless of the config gate (used by tests/CLI flags).
pub fn notify_always(title: &str, body: &str) {
    let _ = Notification::new()
        .appname("asr24live")
        .summary(title)
        .body(body)
        .hint(Hint::SuppressSound(true)) // Python: -h boolean:suppress-sound:true
        .urgency(Urgency::Normal) // Python: -u normal
        .show();
}

#[cfg(test)]
mod tests {
    use crate::config::Config;

    #[test]
    fn gate_defaults_to_disabled() {
        // Python: load_config().get("notifications", False) → default off.
        let cfg = Config::default();
        assert!(!cfg.get_bool("notifications", false));
    }

    #[test]
    fn gate_reads_config() {
        let on = Config::from_json(r#"{"notifications": true}"#);
        assert!(on.get_bool("notifications", false));
        let off = Config::from_json(r#"{"notifications": false}"#);
        assert!(!off.get_bool("notifications", false));
    }

    // `notify_always` itself is not asserted: it needs a running D-Bus
    // notification daemon and must never fail the build in CI.
}
