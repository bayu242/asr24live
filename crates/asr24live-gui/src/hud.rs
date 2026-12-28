//! The overlay HUD window — Phase 5's pill, hosted by the GUI process
//! since Phase 10 (it used to be a standalone `asr24live hud`
//! application; the window mechanics are unchanged).
//!
//! - **Window** — [`window_settings`]: transparent, undecorated,
//!   always-on-top, created mapped (winit must own the map decision —
//!   see the migration plan's Phase 5 notes) and hidden by the first
//!   visibility pass until there is a pill to show.
//! - **View** — [`view`]: the pill anchored to the window's top-right
//!   corner; the rest of the window is transparent slack
//!   (click-through anyway). The clear colour comes from the
//!   application-wide `.style` (`Color::TRANSPARENT`), otherwise iced's
//!   default white background paints a box around the pill.
//! - Show/hide, click-through, X-side overlay hints and placement live
//!   in `lib.rs` (they need `Gui` state and `asr24live_x11::hud`).

use iced::widget::{container, row, text};
use iced::{window, Alignment, Border, Color, Element, Font, Length, Padding, Point, Size};

use crate::pill::Pill;
use crate::Message;

/// Window title (Python `setWindowTitle("asr24live-hud")`) — also how
/// tests find the window.
pub const TITLE: &str = "asr24live-hud";

/// Fixed window size; the pill hugs its text at the window's top-right
/// corner, so the transparent remainder is pure slack (click-through
/// anyway). Wide enough for the 34-character message cap. `u32` because
/// `asr24live_x11::hud::window_position` wants the width.
pub const WINDOW_WIDTH: u32 = 420;
const WINDOW_HEIGHT: f32 = 48.0;

/// Python used `QFont("Ubuntu")` at 13 px (status) and 14 px (dot).
const HUD_FONT: &str = "Ubuntu";
const STATUS_SIZE: f32 = 13.0;
const DOT_SIZE: f32 = 14.0;

/// Pill padding: Python `setContentsMargins(14, 8, 18, 8)` (L, T, R, B).
const PADDING: Padding = Padding {
    top: 8.0,
    bottom: 8.0,
    left: 14.0,
    right: 18.0,
};

/// The HUD window's settings (iced `window::Settings`), placed at the
/// work area's top-right minus Python's 14/10 margins.
pub fn window_settings(position: (i32, i32)) -> window::Settings {
    window::Settings {
        size: Size::new(WINDOW_WIDTH as f32, WINDOW_HEIGHT),
        position: window::Position::Specific(Point::new(position.0 as f32, position.1 as f32)),
        transparent: true,
        decorations: false,
        resizable: false,
        closeable: false,
        level: window::Level::AlwaysOnTop,
        // Never exits the app on a close attempt (a WM-level close
        // would just re-show on the next pill otherwise — we hide
        // instead, which keeps the window id stable).
        exit_on_close_request: false,
        // Created mapped — winit must own the map/unmap decisions (see
        // module docs). With an idle daemon the view draws nothing, so
        // the window is fully transparent until there is a pill; the
        // first visibility pass hides it outright, like Python's
        // `self.hide()` in `Hud.__init__`.
        visible: true,
        ..Default::default()
    }
}

/// Anchor the pill to the window's top-right corner; the window sits
/// at the work area's top-right minus Python's 14/10 margins.
pub fn view(pill: Option<&Pill>) -> Element<'_, Message> {
    let content: Element<'_, Message> = match pill {
        // The window is unmapped; render nothing meaningful.
        None => text("").into(),
        Some(p) => {
            let font = Font {
                family: iced::font::Family::Name(HUD_FONT),
                weight: if p.bold {
                    iced::font::Weight::Bold
                } else {
                    iced::font::Weight::Normal
                },
                ..Font::default()
            };
            let status_color = if p.dark { Color::WHITE } else { Color::BLACK };
            let icon = text(p.icon).size(DOT_SIZE).font(font).color(p.icon_color);
            let status = text(p.status.as_str())
                .size(STATUS_SIZE)
                .font(font)
                .color(status_color);
            container(row![icon, status].spacing(8).align_y(Alignment::Center))
                .padding(PADDING)
                .style(|_| pill_style(p))
                .into()
        }
    };

    container(content)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::End)
        .align_y(Alignment::Start)
        .into()
}

/// Python's two stylesheets: `_DARK` (active states) and `_LIGHT`
/// (result messages).
fn pill_style(p: &Pill) -> container::Style {
    let (background, border, text_color) = if p.dark {
        (
            // rgba(0, 0, 0, 238)
            Color {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 238.0 / 255.0,
            },
            // rgba(255, 255, 255, 36)
            Color {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 36.0 / 255.0,
            },
            Color::WHITE,
        )
    } else {
        (
            Color::WHITE,
            // #d9d9d9
            Color {
                r: 0xd9 as f32 / 255.0,
                g: 0xd9 as f32 / 255.0,
                b: 0xd9 as f32 / 255.0,
                a: 1.0,
            },
            Color::BLACK,
        )
    };
    container::Style {
        background: Some(iced::Background::Color(background)),
        border: Border {
            color: border,
            width: 1.0,
            // r12 rounded rectangle — matches the Wayland pill
            // (pilldraw.rs); the old Qt-era 999-px stadium read as an
            // ellipse.
            radius: 12.0.into(),
        },
        text_color: Some(text_color),
        ..Default::default()
    }
}
