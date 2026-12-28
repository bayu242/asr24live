//! `asr24live doctor` output — one screen that answers "what am I running
//! on, what did you pick, and why" (plan §4.2). Pure: renders from
//! [`ProbeResults`] + [`BackendPlan`], so the text is snapshot-testable.

use crate::plan::{BackendPlan, HotkeyKind, InjectKind, OverlayKind};
use crate::session::{ProbeResults, SessionKind};

/// Render the doctor report. Order mirrors the plan's probe table (§4.1):
/// session first, then capabilities, then the per-subsystem decisions,
/// then hints and notes.
pub fn report(probes: &ProbeResults, plan: &BackendPlan) -> String {
    let mut out = String::new();
    out.push_str("asr24live doctor — Wayland support (docs/wayland-support-plan.md)\n\n");

    // --- session ----------------------------------------------------

    let session_line = match probes.session {
        SessionKind::Wayland => format!(
            "wayland (WAYLAND_DISPLAY={})",
            quote(&probes.wayland_display.clone().unwrap_or_default())
        ),
        SessionKind::X11 => format!(
            "x11 (DISPLAY={})",
            quote(&probes.x11_display.clone().unwrap_or_default())
        ),
        SessionKind::Headless => "headless (no display server)".to_string(),
    };
    push_kv(&mut out, "Session", &session_line);
    push_kv(
        &mut out,
        "Desktop",
        probes.desktop.as_deref().unwrap_or("unknown"),
    );

    // --- capabilities -------------------------------------------------

    if probes.session == SessionKind::Wayland {
        push_kv(
            &mut out,
            "Wayland",
            &format!(
                "connected — zwlr_layer_shell_v1={}, zwp_virtual_keyboard_manager_v1={}",
                yes_no(probes.layer_shell()),
                yes_no(probes.virtual_keyboard())
            ),
        );
        push_kv(
            &mut out,
            "X server",
            &match probes.x11_reachable {
                true => "reachable — XWayland usable for the overlay fallback".to_string(),
                false => "not reachable".to_string(),
            },
        );
    } else if probes.session == SessionKind::X11 {
        push_kv(&mut out, "X server", "reachable (session display)");
    }

    let portals = match (
        probes.portal_global_shortcuts_version,
        probes.portal_remote_desktop_version,
    ) {
        (None, None) => "none answered (is xdg-desktop-portal installed?)".to_string(),
        _ => format!(
            "GlobalShortcuts={}, RemoteDesktop={}{}",
            version_or_no(probes.portal_global_shortcuts_version),
            version_or_no(probes.portal_remote_desktop_version),
            if probes.remote_desktop_eis() {
                " (ConnectToEIS)"
            } else {
                ""
            }
        ),
    };
    push_kv(&mut out, "Portals", &portals);
    push_kv(
        &mut out,
        "ydotool",
        if probes.ydotool {
            "found in PATH (daemon not probed yet)"
        } else {
            "not found in PATH"
        },
    );

    // --- decisions -----------------------------------------------------

    out.push('\n');
    push_choice(
        &mut out,
        "Hotkey",
        &format!("{:?}", plan.hotkey.backend),
        &plan.hotkey,
    );
    push_choice(
        &mut out,
        "Injection",
        &format!("{:?}", plan.inject.backend),
        &plan.inject,
    );
    push_choice(
        &mut out,
        "Overlay",
        &format!("{:?}", plan.overlay.backend),
        &plan.overlay,
    );

    // --- hints ----------------------------------------------------------

    let hints = hints(probes, plan);
    if !hints.is_empty() {
        out.push('\n');
        push_list(&mut out, "Hints", &hints);
    }

    // --- notes ----------------------------------------------------------

    let mut notes = probes.notes.clone();
    notes.extend(plan.notes.iter().cloned());
    if !notes.is_empty() {
        out.push('\n');
        push_list(&mut out, "Notes", &notes);
    }

    out
}

/// Follow-up actions worth suggesting, derived from the decisions — the
/// same guidance `doctor` should grow in Phases 2–4 as backends land.
fn hints(probes: &ProbeResults, plan: &BackendPlan) -> Vec<String> {
    let mut hints = Vec::new();
    match plan.hotkey.backend {
        HotkeyKind::Cli => hints.push(
            "bind a compositor keybinding to `asr24live toggle` (sway: bindsym … exec asr24live \
             toggle; KDE: Custom Shortcuts; the command itself arrives in Phase 2)"
                .to_string(),
        ),
        HotkeyKind::Gsettings => hints.push(
            "first run will offer to write the GNOME custom keybinding (Phase 2)".to_string(),
        ),
        _ => {}
    }
    match plan.inject.backend {
        InjectKind::Ydotool => hints.push(
            "ydotool needs its user daemon running and your user in the `input` group \
             (systemctl --user enable --now ydotool.service; sudo gpasswd -a \"$USER\" input)"
                .to_string(),
        ),
        InjectKind::Clipboard if probes.session == SessionKind::Wayland && !probes.is_gnome() => {
            hints.push(
                "this compositor offers no typing path — transcripts go to the clipboard; \
                 installing wtype/ydotool enables typing"
                    .to_string(),
            );
        }
        _ => {}
    }
    match plan.overlay.backend {
        OverlayKind::Noop if probes.session == SessionKind::Wayland => hints
            .push("install your distro's xwayland package to get the recording pill".to_string()),
        _ => {}
    }
    hints
}

fn push_kv(out: &mut String, key: &str, value: &str) {
    out.push_str(&format!("{key:<12}: {value}\n"));
}

fn push_choice<T>(out: &mut String, key: &str, backend: &str, choice: &crate::plan::Choice<T>) {
    let source = if choice.forced { "env" } else { "auto" };
    push_kv(
        out,
        key,
        &format!("{backend} ({source}) — {}", choice.reason),
    );
}

fn push_list(out: &mut String, key: &str, items: &[String]) {
    push_kv(out, key, "");
    for item in items {
        out.push_str(&format!("  - {item}\n"));
    }
}

fn yes_no(v: bool) -> &'static str {
    if v {
        "yes"
    } else {
        "no"
    }
}

fn version_or_no(v: Option<u32>) -> String {
    match v {
        Some(v) => format!("v{v}"),
        None => "no".to_string(),
    }
}

fn quote(s: &str) -> String {
    format!("\"{s}\"")
}
