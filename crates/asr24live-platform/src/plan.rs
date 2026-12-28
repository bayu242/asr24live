//! Backend plan — pure tier selection from probe results + env overrides
//! (plan §4.2, §5.2–§5.4, §8 decisions).
//!
//! No I/O here: [`BackendPlan::select`] takes a [`ProbeResults`] snapshot
//! and the parsed [`EnvOverrides`] and decides, per subsystem, which
//! backend the daemon/GUI should use and *why*. Everything is data, so
//! the tier tables in the plan doc map 1:1 onto unit tests with faked
//! results — no display server needed.
//!
//! Selection rules (auto mode), in short:
//!
//! | subsystem | X11 session | Wayland session |
//! |---|---|---|
//! | hotkey | `XGrabKey` | portal → gsettings (GNOME) → CLI toggle |
//! | injection | XTest | GNOME: clipboard (§8 Q2); else libei → vkbd → ydotool → clipboard |
//! | overlay | EWMH | layer-shell → XWayland pill → noop |
//!
//! Env overrides (`ASR24LIVE_*_BACKEND`, plan §4.2) win over everything;
//! invalid values fall back to auto with a warning note, and forced
//! choices that the session cannot honour keep the forced value plus a
//! caveat in the reason (the caller decides whether to trust them).

use std::env;

use crate::session::{ProbeResults, SessionKind};

/// Hotkey backend, resolved. The env override (§4.2) offers
/// `auto|portal|x11|cli|disabled`; `Gsettings` is reachable only through
/// auto-selection on GNOME ≤46 (decision §8 Q3 — no in-Settings rebind).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HotkeyKind {
    /// `XGrabKey` — X11 sessions only (`asr24live-x11::hotkey`).
    X11,
    /// `GlobalShortcuts` portal via D-Bus (Phase 2).
    Portal,
    /// GNOME ≤46: a gsettings custom keybinding execs `asr24live toggle`
    /// (Phase 2).
    Gsettings,
    /// Documented compositor keybinding running `asr24live toggle`
    /// (Phase 2 adds the command).
    Cli,
    Disabled,
}

/// Text-injection backend, resolved (plan §5.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InjectKind {
    /// XTest fake input (`asr24live-x11::typer`) — X11 sessions only.
    X11,
    /// libei/EIS through the `RemoteDesktop` portal (`ashpd` + `reis`,
    /// Phase 3).
    Libei,
    /// `zwp_virtual_keyboard_v1` in-process (Phase 3).
    Vkbd,
    /// `ydotool`/uinput client (Phase 3).
    Ydotool,
    /// Transcript on the clipboard + notification (Phase 3).
    Clipboard,
}

/// Overlay backend, resolved (plan §5.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayKind {
    /// The existing EWMH/iced toplevel path — X11 sessions only.
    Ewmh,
    /// `wlr-layer-shell` surface via `iced_layershell` (Phase 4).
    LayerShell,
    /// XWayland override-redirect pill (Phase 4; GNOME).
    XWayland,
    /// No pill — tray + notifications still show the state.
    Noop,
}

/// One subsystem's decision: the backend, whether an env override forced
/// it, and a human-readable reason for `doctor`.
#[derive(Clone, Debug)]
pub struct Choice<T> {
    pub backend: T,
    /// `true` when an `ASR24LIVE_*_BACKEND` override chose this.
    pub forced: bool,
    /// Why — quoted verbatim in the `doctor` line.
    pub reason: String,
}

impl<T> Choice<T> {
    fn auto(backend: T, reason: impl Into<String>) -> Self {
        Choice {
            backend,
            forced: false,
            reason: reason.into(),
        }
    }

    fn forced(backend: T, env_var: &str, value: &str, caveat: Option<&str>) -> Self {
        let mut reason = format!("forced by {env_var}={value}");
        if let Some(caveat) = caveat {
            reason.push_str("; caveat: ");
            reason.push_str(caveat);
        }
        Choice {
            backend,
            forced: true,
            reason,
        }
    }
}

/// The complete startup decision (plan §4). Phases 2–4 route the daemon
/// and GUI through this instead of their hardcoded X11 paths.
#[derive(Clone, Debug)]
pub struct BackendPlan {
    pub hotkey: Choice<HotkeyKind>,
    pub inject: Choice<InjectKind>,
    pub overlay: Choice<OverlayKind>,
    /// Override warnings (invalid values) to surface in `doctor`.
    pub notes: Vec<String>,
}

impl BackendPlan {
    /// Resolve all three subsystems. Pure; see the module docs for the
    /// tier tables.
    pub fn select(probes: &ProbeResults, env: &EnvOverrides) -> BackendPlan {
        BackendPlan {
            hotkey: select_hotkey(probes, env),
            inject: select_inject(probes, env),
            overlay: select_overlay(probes, env),
            notes: env.warnings.clone(),
        }
    }
}

// --- env overrides (plan §4.2) ------------------------------------------

/// Parsed `ASR24LIVE_*_BACKEND` overrides. Unknown values read as `auto`
/// and push a warning (fono behaviour — fall through, warn in the log).
#[derive(Clone, Debug, Default)]
pub struct EnvOverrides {
    pub hotkey: HotkeyOverride,
    pub inject: InjectOverride,
    pub overlay: OverlayOverride,
    /// One line per unrecognised value.
    pub warnings: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HotkeyOverride {
    #[default]
    Auto,
    Portal,
    X11,
    Cli,
    Disabled,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InjectOverride {
    #[default]
    Auto,
    Libei,
    Vkbd,
    Ydotool,
    Clipboard,
    X11,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OverlayOverride {
    #[default]
    Auto,
    LayerShell,
    XWayland,
    Noop,
}

impl EnvOverrides {
    /// Parse from key/value pairs (env or tests). Only the three
    /// documented variables are considered; values are case-insensitive.
    pub fn from_map<K: AsRef<str>, V: AsRef<str>>(
        pairs: impl IntoIterator<Item = (K, V)>,
    ) -> EnvOverrides {
        let mut overrides = EnvOverrides::default();
        for (key, value) in pairs {
            let (key, raw) = (key.as_ref(), value.as_ref());
            let value = raw.to_ascii_lowercase();
            match key {
                "ASR24LIVE_HOTKEY_BACKEND" => match value.as_str() {
                    "auto" => {}
                    "portal" => overrides.hotkey = HotkeyOverride::Portal,
                    "x11" => overrides.hotkey = HotkeyOverride::X11,
                    "cli" => overrides.hotkey = HotkeyOverride::Cli,
                    "disabled" => overrides.hotkey = HotkeyOverride::Disabled,
                    _ => overrides.warnings.push(format!(
                        "{key}={raw:?} is not one of auto|portal|x11|cli|disabled — using auto"
                    )),
                },
                "ASR24LIVE_INJECT_BACKEND" => match value.as_str() {
                    "auto" => {}
                    "libei" => overrides.inject = InjectOverride::Libei,
                    "vkbd" => overrides.inject = InjectOverride::Vkbd,
                    "ydotool" => overrides.inject = InjectOverride::Ydotool,
                    "clipboard" => overrides.inject = InjectOverride::Clipboard,
                    "x11" => overrides.inject = InjectOverride::X11,
                    _ => overrides.warnings.push(format!(
                        "{key}={raw:?} is not one of auto|libei|vkbd|ydotool|clipboard|x11 — \
                         using auto"
                    )),
                },
                "ASR24LIVE_OVERLAY_BACKEND" => match value.as_str() {
                    "auto" => {}
                    "layershell" => overrides.overlay = OverlayOverride::LayerShell,
                    "xwayland" => overrides.overlay = OverlayOverride::XWayland,
                    "noop" => overrides.overlay = OverlayOverride::Noop,
                    _ => overrides.warnings.push(format!(
                        "{key}={raw:?} is not one of auto|layershell|xwayland|noop — using auto"
                    )),
                },
                _ => {}
            }
        }
        overrides
    }

    /// Parse from the real environment.
    pub fn from_env() -> EnvOverrides {
        EnvOverrides::from_map(env::vars())
    }
}

// --- selection -----------------------------------------------------------

fn select_hotkey(probes: &ProbeResults, env: &EnvOverrides) -> Choice<HotkeyKind> {
    use HotkeyOverride as O;

    match env.hotkey {
        O::Portal => Choice::forced(
            HotkeyKind::Portal,
            "ASR24LIVE_HOTKEY_BACKEND",
            "portal",
            None,
        ),
        O::X11 => {
            let caveat = (probes.session == SessionKind::Wayland).then_some(
                "an X11 grab through XWayland only sees keys typed while an \
                 XWayland window has focus (plan §3)",
            );
            Choice::forced(HotkeyKind::X11, "ASR24LIVE_HOTKEY_BACKEND", "x11", caveat)
        }
        O::Cli => Choice::forced(HotkeyKind::Cli, "ASR24LIVE_HOTKEY_BACKEND", "cli", None),
        O::Disabled => Choice::forced(
            HotkeyKind::Disabled,
            "ASR24LIVE_HOTKEY_BACKEND",
            "disabled",
            None,
        ),
        O::Auto => match probes.session {
            SessionKind::X11 => {
                Choice::auto(HotkeyKind::X11, "X11 session — XGrabKey (existing path)")
            }
            SessionKind::Wayland => {
                if probes.global_shortcuts_portal() {
                    Choice::auto(
                        HotkeyKind::Portal,
                        format!(
                            "GlobalShortcuts portal v{} answered (plan §5.2 tier 1)",
                            probes.portal_global_shortcuts_version.unwrap_or(0)
                        ),
                    )
                } else if probes.is_gnome() {
                    Choice::auto(
                        HotkeyKind::Gsettings,
                        "GNOME without the GlobalShortcuts portal (≤46) — gsettings \
                         custom keybinding execs `asr24live toggle` (plan §5.2 tier 2)",
                    )
                } else {
                    Choice::auto(
                        HotkeyKind::Cli,
                        "no GlobalShortcuts portal on this compositor — documented \
                         keybinding runs `asr24live toggle` (plan §5.2 tier 3)",
                    )
                }
            }
            SessionKind::Headless => {
                Choice::auto(HotkeyKind::Disabled, "no display server (headless)")
            }
        },
    }
}

fn select_inject(probes: &ProbeResults, env: &EnvOverrides) -> Choice<InjectKind> {
    use InjectOverride as O;

    match env.inject {
        O::Libei => Choice::forced(InjectKind::Libei, "ASR24LIVE_INJECT_BACKEND", "libei", None),
        O::Vkbd => Choice::forced(InjectKind::Vkbd, "ASR24LIVE_INJECT_BACKEND", "vkbd", None),
        O::Ydotool => Choice::forced(
            InjectKind::Ydotool,
            "ASR24LIVE_INJECT_BACKEND",
            "ydotool",
            None,
        ),
        O::Clipboard => Choice::forced(
            InjectKind::Clipboard,
            "ASR24LIVE_INJECT_BACKEND",
            "clipboard",
            None,
        ),
        O::X11 => {
            let caveat = (probes.session == SessionKind::Wayland)
                .then_some("XTest only reaches XWayland windows (plan §5.3)");
            Choice::forced(InjectKind::X11, "ASR24LIVE_INJECT_BACKEND", "x11", caveat)
        }
        O::Auto => match probes.session {
            SessionKind::X11 => Choice::auto(
                InjectKind::X11,
                "X11 session — XTest fake input (existing path)",
            ),
            SessionKind::Wayland => {
                if probes.is_gnome() {
                    // Decision §8 Q2: clipboard default on GNOME; libei is
                    // an opt-in setting, not an auto pick.
                    let libei = if probes.remote_desktop_eis() {
                        " (libei available as the opt-in typing setting)"
                    } else {
                        ""
                    };
                    Choice::auto(
                        InjectKind::Clipboard,
                        format!(
                            "GNOME default — the libei consent prompt is heavy for \
                             dictation (§8 Q2){libei}"
                        ),
                    )
                } else if probes.remote_desktop_eis() {
                    Choice::auto(
                        InjectKind::Libei,
                        format!(
                            "RemoteDesktop portal v{} with ConnectToEIS (plan §5.3 tier 1)",
                            probes.portal_remote_desktop_version.unwrap_or(0)
                        ),
                    )
                } else if probes.virtual_keyboard() {
                    Choice::auto(
                        InjectKind::Vkbd,
                        "zwp_virtual_keyboard_manager_v1 advertised — silent typing \
                         (plan §5.3 tier 2)",
                    )
                } else if probes.ydotool {
                    Choice::auto(
                        InjectKind::Ydotool,
                        "no portal/virtual-keyboard path; ydotool found in PATH \
                         (plan §5.3 tier 3 — needs its user daemon + `input` group)",
                    )
                } else {
                    Choice::auto(
                        InjectKind::Clipboard,
                        "no typing path on this compositor — transcript goes to the \
                         clipboard with a notification (plan §5.3 tier 4)",
                    )
                }
            }
            SessionKind::Headless => Choice::auto(
                InjectKind::Clipboard,
                "no display server — clipboard/log only",
            ),
        },
    }
}

fn select_overlay(probes: &ProbeResults, env: &EnvOverrides) -> Choice<OverlayKind> {
    use OverlayOverride as O;

    match env.overlay {
        O::LayerShell => {
            let caveat = (!probes.layer_shell() && probes.session == SessionKind::Wayland)
                .then_some("this compositor does not advertise zwlr_layer_shell_v1");
            Choice::forced(
                OverlayKind::LayerShell,
                "ASR24LIVE_OVERLAY_BACKEND",
                "layershell",
                caveat,
            )
        }
        O::XWayland => {
            let caveat = (!probes.x11_reachable && probes.session == SessionKind::Wayland)
                .then_some("no X server reachable — there is no XWayland to draw on");
            Choice::forced(
                OverlayKind::XWayland,
                "ASR24LIVE_OVERLAY_BACKEND",
                "xwayland",
                caveat,
            )
        }
        O::Noop => Choice::forced(OverlayKind::Noop, "ASR24LIVE_OVERLAY_BACKEND", "noop", None),
        O::Auto => match probes.session {
            SessionKind::X11 => Choice::auto(
                OverlayKind::Ewmh,
                "X11 session — existing EWMH toplevel path",
            ),
            SessionKind::Wayland => {
                if probes.layer_shell() {
                    Choice::auto(
                        OverlayKind::LayerShell,
                        "zwlr_layer_shell_v1 advertised — anchored top-right, \
                         click-through, no focus steal (plan §5.4 tier 1)",
                    )
                } else if probes.x11_reachable {
                    Choice::auto(
                        OverlayKind::XWayland,
                        "no zwlr_layer_shell_v1 (GNOME-style compositor); XWayland \
                         reachable — override-redirect pill (plan §5.4 tier 2)",
                    )
                } else {
                    Choice::auto(
                        OverlayKind::Noop,
                        "neither layer-shell nor XWayland — no pill; state stays \
                         visible via tray + notifications (install xwayland?)",
                    )
                }
            }
            SessionKind::Headless => {
                Choice::auto(OverlayKind::Noop, "no display server (headless)")
            }
        },
    }
}
