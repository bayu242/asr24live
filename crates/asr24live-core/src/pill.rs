//! The pill view-model — a direct port of Python `hud.py::refresh`,
//! lifted into core (from the GUI crate) so every overlay renderer
//! shares one state machine: the iced HUD window on X11, the
//! layer-shell pill and the XWayland override-redirect pill on Wayland
//! (Wayland plan §5.4).
//!
//! Pure functions over `state.json`'s snapshot: which pill to show (or
//! none), with which skin, status line, icon and colours. Colours are
//! plain `Rgb8` — toolkit-neutral; each renderer converts to its own
//! colour type.

use crate::DaemonState;

/// A message pill vanishes this long after its `since` timestamp
/// (Python `AUTO_HIDE_SECONDS`).
pub const AUTO_HIDE_SECONDS: f64 = 3.5;

/// Toolkit-neutral sRGB colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb8 {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

const fn rgb(r: u8, g: u8, b: u8) -> Rgb8 {
    Rgb8 { r, g, b }
}

/// The leading glyph kinds (renderers draw them as shapes or glyphs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PillIcon {
    /// `●` — recording (blinks) or transcribing.
    Dot,
    /// `✓` — success message.
    Check,
    /// `⚠` — warning message.
    Warn,
    /// `✖` — error message.
    Cross,
}

/// What the HUD should display right now. `None` = hide the pill
/// (idle, or a message that outlived [`AUTO_HIDE_SECONDS`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Pill {
    /// `true` = black active pill, `false` = white message pill
    /// (Python's `_DARK` / `_LIGHT` skins).
    pub dark: bool,
    /// The status line (e.g. `REC 00:12.3`).
    pub status: String,
    /// The leading glyph kind.
    pub icon: PillIcon,
    /// Colour of the icon (the dot blinks red while recording).
    pub icon_color: Rgb8,
    /// Bold status text (Python bolds only the REC line).
    pub bold: bool,
}

// Python's constants, verbatim.
const BLINK_ON: Rgb8 = rgb(0xff, 0x00, 0x34);
const BLINK_OFF: Rgb8 = rgb(0x73, 0x00, 0x1a);
const TRANSCRIBING_DOT: Rgb8 = rgb(0xfa, 0xea, 0x4e);
const ERROR_COLOR: Rgb8 = rgb(0xff, 0x00, 0x34);
const BLACK: Rgb8 = rgb(0x00, 0x00, 0x00);

/// Decide what to show for a `state.json` snapshot at `now_epoch`
/// (seconds since the Unix epoch), with the 550 ms blink phase
/// `blink_on`.
pub fn compute(state: &DaemonState, now_epoch: f64, blink_on: bool) -> Option<Pill> {
    let since = state.since;
    let elapsed = (now_epoch - since).max(0.0);

    match state.state.as_str() {
        "recording" => Some(Pill {
            dark: true,
            // Python: f"REC {int(e // 60):02d}:{e % 60:04.1f}"
            status: format!("REC {:02}:{:04.1}", (elapsed / 60.0) as u64, elapsed % 60.0),
            icon: PillIcon::Dot,
            icon_color: if blink_on { BLINK_ON } else { BLINK_OFF },
            bold: true,
        }),
        "transcribing" => Some(Pill {
            dark: true,
            // Python: f"transcribing… {e:4.1f}s"
            status: format!("transcribing… {elapsed:4.1}s"),
            icon: PillIcon::Dot,
            icon_color: TRANSCRIBING_DOT,
            bold: false,
        }),
        "message" => {
            if elapsed > AUTO_HIDE_SECONDS {
                return None;
            }
            let kind = if state.kind.is_empty() {
                "ok"
            } else {
                state.kind.as_str()
            };
            // Status only — never the transcript text. The ok-case used
            // to pour the transcript's head into the pill and stretched
            // the bar to the canvas edge; the transcript itself lands
            // in the notification, the typed output and the log. The
            // short fixed warnings stay (they are status, not content).
            Some(Pill {
                dark: false,
                status: match kind {
                    "ok" => "transcribed".to_string(),
                    _ => truncate(state.text.trim(), 34),
                },
                icon: match kind {
                    "warn" => PillIcon::Warn,
                    "error" => PillIcon::Cross,
                    _ => PillIcon::Check,
                },
                icon_color: match kind {
                    "error" => ERROR_COLOR,
                    _ => BLACK,
                },
                bold: false,
            })
        }
        _ => None, // idle (and anything unknown) hides the pill
    }
}

/// Python `text if len(text) <= 34 else text[:33] + "…"` (by code points).
fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max - 1).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(state: &str, kind: &str, text: &str, since: f64) -> DaemonState {
        DaemonState {
            state: state.into(),
            kind: kind.into(),
            text: text.into(),
            since,
        }
    }

    #[test]
    fn idle_hides_the_pill() {
        assert!(compute(&state("idle", "", "", 100.0), 100.5, true).is_none());
        assert!(
            compute(&state("whatever", "", "", 100.0), 100.5, true).is_none(),
            "unknown states hide like Python's else-branch"
        );
    }

    #[test]
    fn recording_formats_like_python() {
        let p = compute(&state("recording", "", "", 0.0), 12.34, true).unwrap();
        assert_eq!(p.status, "REC 00:12.3");
        assert!(p.dark && p.bold);
        assert_eq!(p.icon, PillIcon::Dot);
        assert_eq!(p.icon_color, BLINK_ON);

        // Past a minute, and the blink phase flips the dot colour.
        let p = compute(&state("recording", "", "", 0.0), 65.4, false).unwrap();
        assert_eq!(p.status, "REC 01:05.4");
        assert_eq!(p.icon_color, BLINK_OFF);

        // Sub-10 seconds keeps Python's zero padding: "03.2".
        let p = compute(&state("recording", "", "", 0.0), 3.2, true).unwrap();
        assert_eq!(p.status, "REC 00:03.2");
    }

    #[test]
    fn recording_elapsed_never_goes_negative() {
        let p = compute(&state("recording", "", "", 100.0), 50.0, true).unwrap();
        assert_eq!(p.status, "REC 00:00.0");
    }

    #[test]
    fn transcribing_skin() {
        let p = compute(&state("transcribing", "", "", 0.0), 2.0, true).unwrap();
        assert!(p.dark && !p.bold);
        assert_eq!(p.status, "transcribing…  2.0s");
        assert_eq!(p.icon_color, TRANSCRIBING_DOT);
    }

    #[test]
    fn message_ok_is_status_only_warnings_stay() {
        // The ok-case never shows the transcript text (it stretched the
        // pill to the canvas edge); the short fixed warnings keep their
        // message — they are status, not content.
        let long = "x".repeat(40);
        let p = compute(&state("message", "ok", &long, 0.0), 0.1, true).unwrap();
        assert_eq!(p.status, "transcribed");
        assert!(!p.dark);
        assert_eq!(p.icon, PillIcon::Check);

        let p = compute(
            &state("message", "warn", "too short (0.2s)", 0.0),
            0.1,
            true,
        )
        .unwrap();
        assert_eq!(p.status, "too short (0.2s)");
        assert_eq!(p.icon, PillIcon::Warn);

        let p = compute(&state("message", "error", "failed", 0.0), 0.1, true).unwrap();
        assert_eq!(p.status, "failed");
        assert_eq!(p.icon, PillIcon::Cross);
        assert_eq!(p.icon_color, ERROR_COLOR);
    }

    #[test]
    fn message_auto_hides_after_three_and_a_half_seconds() {
        assert!(compute(&state("message", "ok", "hi", 0.0), 3.0, true).is_some());
        assert!(compute(&state("message", "ok", "hi", 0.0), 4.0, true).is_none());
    }
}
