//! The pill view-model — a direct port of Python `hud.py::refresh`.
//!
//! Pure functions over `state.json`'s snapshot: which pill to show (or
//! none), with which skin, status line, icon and colours. The iced view
//! only paints what this module decides.

use asr24live_core::DaemonState;
use iced::Color;

/// A message pill vanishes this long after its `since` timestamp
/// (Python `AUTO_HIDE_SECONDS`).
pub const AUTO_HIDE_SECONDS: f64 = 3.5;

/// What the HUD should display right now. `None` = hide the window
/// (idle, or a message that outlived [`AUTO_HIDE_SECONDS`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Pill {
    /// `true` = black active pill, `false` = white message pill
    /// (Python's `_DARK` / `_LIGHT` skins).
    pub dark: bool,
    /// The status line (e.g. `REC 00:12.3`).
    pub status: String,
    /// The leading glyph (`●` or `✓`/`⚠`/`✖`).
    pub icon: &'static str,
    /// Colour of [`Pill::icon`] (the dot blinks red while recording).
    pub icon_color: Color,
    /// Bold status text (Python bolds only the REC line).
    pub bold: bool,
}

// Python's constants, verbatim.
const BLINK_ON: Color = rgb(0xff, 0x00, 0x34);
const BLINK_OFF: Color = rgb(0x73, 0x00, 0x1a);
const TRANSCRIBING_DOT: Color = rgb(0xfa, 0xea, 0x4e);
const ERROR_COLOR: Color = rgb(0xff, 0x00, 0x34);

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: 1.0,
    }
}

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
            icon: "●",
            icon_color: if blink_on { BLINK_ON } else { BLINK_OFF },
            bold: true,
        }),
        "transcribing" => Some(Pill {
            dark: true,
            // Python: f"transcribing… {e:4.1f}s"
            status: format!("transcribing… {elapsed:4.1}s"),
            icon: "●",
            icon_color: TRANSCRIBING_DOT,
            bold: false,
        }),
        "message" => {
            if elapsed > AUTO_HIDE_SECONDS {
                return None;
            }
            // Python: `text = (st.get("text") or "").strip()`
            let text = state.text.trim();
            let kind = if state.kind.is_empty() {
                "ok"
            } else {
                state.kind.as_str()
            };
            Some(Pill {
                dark: false,
                status: truncate(text, 34),
                icon: match kind {
                    "warn" => "⚠",
                    "error" => "✖",
                    _ => "✓",
                },
                icon_color: match kind {
                    "error" => ERROR_COLOR,
                    _ => Color::BLACK,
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
    use asr24live_core::DaemonState;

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
        // Python: f"REC {int(e // 60):02d}:{e % 60:04.1f}"
        let p = compute(&state("recording", "", "", 0.0), 12.34, true).unwrap();
        assert_eq!(p.status, "REC 00:12.3");
        assert!(p.dark && p.bold);
        assert_eq!(p.icon, "●");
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
        // `since` in the future (clock skew) clamps to zero, like
        // Python's `max(0.0, …)`.
        let p = compute(&state("recording", "", "", 100.0), 50.0, true).unwrap();
        assert_eq!(p.status, "REC 00:00.0");
    }

    #[test]
    fn transcribing_formats_like_python() {
        // Python: f"transcribing… {e:4.1f}s"
        let p = compute(&state("transcribing", "", "", 0.0), 0.3, true).unwrap();
        assert_eq!(p.status, "transcribing…  0.3s");
        assert!(p.dark && !p.bold);
        assert_eq!(p.icon_color, TRANSCRIBING_DOT);

        let p = compute(&state("transcribing", "", "", 0.0), 12.5, true).unwrap();
        assert_eq!(p.status, "transcribing… 12.5s");
    }

    #[test]
    fn message_shows_then_auto_hides() {
        let s = state("message", "ok", "Hello world", 100.0);
        let p = compute(&s, 101.0, true).unwrap();
        assert!(!p.dark && !p.bold);
        assert_eq!(p.status, "Hello world");
        assert_eq!(p.icon, "✓");
        assert_eq!(p.icon_color, Color::BLACK);

        // 3.5 s exactly still shows; past it the pill vanishes.
        assert!(compute(&s, 100.0 + AUTO_HIDE_SECONDS, true).is_some());
        assert!(
            compute(&s, 100.0 + AUTO_HIDE_SECONDS + 0.01, true).is_none(),
            "message must auto-hide after 3.5 s"
        );
    }

    #[test]
    fn message_kinds_pick_icon_and_colour() {
        let warn = compute(&state("message", "warn", "silence — discarded", 0.0), 0.1, true).unwrap();
        assert_eq!(warn.icon, "⚠");
        assert_eq!(warn.icon_color, Color::BLACK);

        let err = compute(&state("message", "error", "transcription failed", 0.0), 0.1, true).unwrap();
        assert_eq!(err.icon, "✖");
        assert_eq!(err.icon_color, ERROR_COLOR);

        // Python: `kind = st.get("kind") or "ok"` — an empty kind is ok.
        let empty = compute(&state("message", "", "text", 0.0), 0.1, true).unwrap();
        assert_eq!(empty.icon, "✓");
        // Unknown kinds fall back the same way `.get(kind, default)` did.
        let other = compute(&state("message", "weird", "text", 0.0), 0.1, true).unwrap();
        assert_eq!(other.icon, "✓");
        assert_eq!(other.icon_color, Color::BLACK);
    }

    #[test]
    fn long_messages_truncate_to_34_chars() {
        // Python: text if len(text) <= 34 else text[:33] + "…"
        let exactly34 = "x".repeat(34);
        let p = compute(&state("message", "ok", &exactly34, 0.0), 0.1, true).unwrap();
        assert_eq!(p.status.chars().count(), 34);

        let long = "y".repeat(50);
        let p = compute(&state("message", "ok", &long, 0.0), 0.1, true).unwrap();
        assert_eq!(p.status.chars().count(), 34); // 33 + "…"
        assert!(p.status.ends_with('…'));

        // Truncation counts code points, not bytes (CJK messages).
        let cjk = "你".repeat(40);
        let p = compute(&state("message", "ok", &cjk, 0.0), 0.1, true).unwrap();
        assert_eq!(p.status.chars().count(), 34);
        assert!(p.status.ends_with('…'));
    }
}
