//! The pill view-model — a thin GUI adapter over
//! [`asr24live_core::pill`] (the shared, toolkit-neutral port of Python
//! `hud.py::refresh`). The state machine lives in core so the Wayland
//! overlay renderers (Wayland plan §5.4) decide *identically* to the
//! iced HUD; this module only converts to iced types and glyph strings.

use asr24live_core::pill::{PillIcon, Rgb8};
use asr24live_core::DaemonState;
use iced::Color;

/// A message pill vanishes this long after its `since` timestamp
/// (Python `AUTO_HIDE_SECONDS`).
pub use asr24live_core::pill::AUTO_HIDE_SECONDS;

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

/// Decide what to show for a `state.json` snapshot at `now_epoch`
/// (seconds since the Unix epoch), with the 550 ms blink phase
/// `blink_on`.
pub fn compute(state: &DaemonState, now_epoch: f64, blink_on: bool) -> Option<Pill> {
    asr24live_core::pill::compute(state, now_epoch, blink_on).map(|p| Pill {
        dark: p.dark,
        status: p.status,
        icon: glyph(p.icon),
        icon_color: to_iced(p.icon_color),
        bold: p.bold,
    })
}

fn glyph(icon: PillIcon) -> &'static str {
    match icon {
        PillIcon::Dot => "●",
        PillIcon::Check => "✓",
        PillIcon::Warn => "⚠",
        PillIcon::Cross => "✖",
    }
}

fn to_iced(c: Rgb8) -> Color {
    Color {
        r: c.r as f32 / 255.0,
        g: c.g as f32 / 255.0,
        b: c.b as f32 / 255.0,
        a: 1.0,
    }
}
