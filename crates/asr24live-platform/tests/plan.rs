//! Backend-plan tier selection — the §5.2–§5.4 tier tables and §8
//! decisions, one test per row that matters. All faked: no display
//! server, no D-Bus, no filesystem — only [`ProbeResults`] snapshots and
//! env maps (plan Phase 0: "unit tests with faked envs/registries").

use asr24live_platform::plan::{BackendPlan, EnvOverrides, HotkeyKind, InjectKind, OverlayKind};
use asr24live_platform::session::{ProbeResults, SessionKind};

/// A results snapshot with every capability off — the "bare" session.
fn fake(session: SessionKind) -> ProbeResults {
    ProbeResults {
        session,
        wayland_display: None,
        wayland_globals: None,
        x11_display: None,
        x11_reachable: false,
        desktop: None,
        portal_global_shortcuts_version: None,
        portal_remote_desktop_version: None,
        ydotool: false,
        notes: Vec::new(),
    }
}

fn select(probes: &ProbeResults) -> BackendPlan {
    BackendPlan::select(probes, &EnvOverrides::default())
}

// --- hotkey tiers (plan §5.2) -------------------------------------------

#[test]
fn x11_session_keeps_existing_path() {
    let plan = select(&fake(SessionKind::X11));
    assert_eq!(plan.hotkey.backend, HotkeyKind::X11);
    assert!(!plan.hotkey.forced);
    assert_eq!(plan.inject.backend, InjectKind::X11);
    assert_eq!(plan.overlay.backend, OverlayKind::Ewmh);
}

#[test]
fn wayland_with_portal_picks_portal() {
    let mut probes = fake(SessionKind::Wayland);
    probes.portal_global_shortcuts_version = Some(3);
    let plan = select(&probes);
    assert_eq!(plan.hotkey.backend, HotkeyKind::Portal);
    assert!(plan.hotkey.reason.contains("GlobalShortcuts portal v3"));
}

#[test]
fn gnome_without_portal_gets_gsettings_tier() {
    let mut probes = fake(SessionKind::Wayland);
    probes.desktop = Some("ubuntu:GNOME".into());
    let plan = select(&probes);
    assert_eq!(plan.hotkey.backend, HotkeyKind::Gsettings);
}

#[test]
fn wayland_without_portal_or_gnome_gets_cli_tier() {
    let mut probes = fake(SessionKind::Wayland);
    probes.desktop = Some("sway".into());
    let plan = select(&probes);
    assert_eq!(plan.hotkey.backend, HotkeyKind::Cli);
}

#[test]
fn headless_disables_hotkey() {
    let plan = select(&fake(SessionKind::Headless));
    assert_eq!(plan.hotkey.backend, HotkeyKind::Disabled);
    assert_eq!(plan.overlay.backend, OverlayKind::Noop);
    assert_eq!(plan.inject.backend, InjectKind::Clipboard);
}

// --- injection tiers (plan §5.3, decision §8 Q2) -------------------------

#[test]
fn gnome_defaults_to_clipbox_even_when_libei_exists() {
    let mut probes = fake(SessionKind::Wayland);
    probes.desktop = Some("GNOME".into());
    probes.portal_remote_desktop_version = Some(2); // ConnectToEIS
    let plan = select(&probes);
    assert_eq!(plan.inject.backend, InjectKind::Clipboard);
    assert!(plan.inject.reason.contains("§8 Q2"));
    assert!(plan.inject.reason.contains("libei available"));
}

#[test]
fn non_gnome_with_eis_picks_libei() {
    let mut probes = fake(SessionKind::Wayland);
    probes.desktop = Some("KDE".into());
    probes.portal_remote_desktop_version = Some(2);
    let plan = select(&probes);
    assert_eq!(plan.inject.backend, InjectKind::Libei);
}

#[test]
fn remote_desktop_v1_is_not_eis_falls_to_vkbd() {
    let mut probes = fake(SessionKind::Wayland);
    probes.portal_remote_desktop_version = Some(1); // no ConnectToEIS
    probes.wayland_globals = Some(vec![
        "zwlr_layer_shell_v1".into(),
        "zwp_virtual_keyboard_manager_v1".into(),
    ]);
    let plan = select(&probes);
    assert_eq!(plan.inject.backend, InjectKind::Vkbd);
    assert!(!probes.remote_desktop_eis());
}

#[test]
fn ydotool_and_clipboard_floor() {
    let mut probes = fake(SessionKind::Wayland);
    probes.ydotool = true;
    assert_eq!(select(&probes).inject.backend, InjectKind::Ydotool);

    probes.ydotool = false;
    let plan = select(&probes);
    assert_eq!(plan.inject.backend, InjectKind::Clipboard);
    assert!(plan.inject.reason.contains("clipboard"));
}

// --- overlay tiers (plan §5.4) -------------------------------------------

#[test]
fn layer_shell_beats_xwayland_when_advertised() {
    let mut probes = fake(SessionKind::Wayland);
    probes.wayland_globals = Some(vec!["zwlr_layer_shell_v1".into()]);
    probes.x11_reachable = true;
    let plan = select(&probes);
    assert_eq!(plan.overlay.backend, OverlayKind::LayerShell);
}

#[test]
fn gnome_shape_falls_to_xwayland_pill() {
    let mut probes = fake(SessionKind::Wayland);
    probes.desktop = Some("GNOME".into());
    probes.x11_reachable = true;
    let plan = select(&probes);
    assert_eq!(plan.overlay.backend, OverlayKind::XWayland);
    assert!(plan.overlay.reason.contains("override-redirect"));
}

#[test]
fn wayland_without_either_gets_noop() {
    let plan = select(&fake(SessionKind::Wayland));
    assert_eq!(plan.overlay.backend, OverlayKind::Noop);
    assert!(plan.overlay.reason.contains("xwayland"));
}

// --- env overrides (plan §4.2) -------------------------------------------

#[test]
fn overrides_force_and_are_marked() {
    let probes = fake(SessionKind::X11);
    let env = EnvOverrides::from_map([
        ("ASR24LIVE_HOTKEY_BACKEND", "portal"),
        ("ASR24LIVE_INJECT_BACKEND", "CLIPBOARD"), // case-insensitive
        ("ASR24LIVE_OVERLAY_BACKEND", "noop"),
    ]);
    let plan = BackendPlan::select(&probes, &env);
    assert_eq!(plan.hotkey.backend, HotkeyKind::Portal);
    assert!(plan.hotkey.forced);
    assert_eq!(plan.inject.backend, InjectKind::Clipboard);
    assert!(plan.inject.forced);
    assert_eq!(plan.overlay.backend, OverlayKind::Noop);
    assert!(plan.overlay.forced);
}

#[test]
fn forced_x11_hotkey_on_wayland_carries_the_caveat() {
    let probes = fake(SessionKind::Wayland);
    let env = EnvOverrides::from_map([("ASR24LIVE_HOTKEY_BACKEND", "x11")]);
    let plan = BackendPlan::select(&probes, &env);
    assert_eq!(plan.hotkey.backend, HotkeyKind::X11);
    assert!(plan.hotkey.reason.contains("only sees keys"));
}

#[test]
fn forced_layershell_without_the_protocol_carries_the_caveat() {
    let probes = fake(SessionKind::Wayland); // no layer-shell advertised
    let env = EnvOverrides::from_map([("ASR24LIVE_OVERLAY_BACKEND", "layershell")]);
    let plan = BackendPlan::select(&probes, &env);
    assert_eq!(plan.overlay.backend, OverlayKind::LayerShell);
    assert!(plan.overlay.reason.contains("does not advertise"));
}

#[test]
fn invalid_override_value_falls_back_to_auto_with_a_warning() {
    let probes = fake(SessionKind::X11);
    let env = EnvOverrides::from_map([("ASR24LIVE_HOTKEY_BACKEND", "portl")]);
    assert!(env.warnings.len() == 1);
    assert!(env.warnings[0].contains("ASR24LIVE_HOTKEY_BACKEND"));
    let plan = BackendPlan::select(&probes, &env);
    assert_eq!(plan.hotkey.backend, HotkeyKind::X11); // auto result
    assert!(plan.notes.iter().any(|n| n.contains("portl")));
}

#[test]
fn unrelated_env_keys_are_ignored() {
    let env = EnvOverrides::from_map([("SOME_OTHER_VAR", "x11")]);
    assert!(env.warnings.is_empty());
}

// --- doctor report (plan §4.2) -------------------------------------------

#[test]
fn report_names_the_session_decisions_and_hints() {
    let mut probes = fake(SessionKind::Wayland);
    probes.wayland_display = Some("wayland-0".into());
    probes.desktop = Some("ubuntu:GNOME".into());
    probes.portal_global_shortcuts_version = Some(3);
    probes.portal_remote_desktop_version = Some(2);
    probes.x11_reachable = true;
    let plan = select(&probes);

    let text = asr24live_platform::report::report(&probes, &plan);
    assert!(text.contains("Session     : wayland (WAYLAND_DISPLAY=\"wayland-0\")"));
    assert!(text.contains("zwlr_layer_shell_v1=no"));
    assert!(text.contains("GlobalShortcuts=v3"));
    assert!(text.contains("(ConnectToEIS)"));
    assert!(text.contains("Hotkey      : Portal (auto)"));
    assert!(text.contains("Injection   : Clipboard (auto)"));
    assert!(text.contains("Overlay     : XWayland (auto)"));
}

#[test]
fn report_suggests_the_cli_binding_when_no_portal() {
    let mut probes = fake(SessionKind::Wayland);
    probes.desktop = Some("sway".into());
    probes.wayland_globals = Some(vec!["zwlr_layer_shell_v1".into()]);
    let plan = select(&probes);
    let text = asr24live_platform::report::report(&probes, &plan);
    assert!(text.contains("asr24live toggle"));
    assert!(text.contains("Hints"));
}

#[test]
fn headless_report_explains_itself() {
    let probes = fake(SessionKind::Headless);
    let plan = select(&probes);
    let text = asr24live_platform::report::report(&probes, &plan);
    assert!(text.contains("headless"));
    assert!(text.contains("Disabled (auto)"));
    assert!(text.contains("Noop (auto)"));
}
