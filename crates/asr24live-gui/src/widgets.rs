//! Shared building blocks for both screens: header (logo · wordmark ·
//! nav · status pill), footer paths line, buttons, field rows, the lime
//! hint chip and the message dialog.

use iced::widget::{button, container, image, row, space, text};
use iced::{Alignment, Border, Color, Element, Length, Padding, Shadow};

use crate::theme::{self, BOLD, CANVAS, MED, MUTED, ON_INK, REG, SECONDARY};
use crate::{Message, Screen};

/// The 40×40 logo tile (Phase 6 asset, baked rounded corners).
pub fn logo() -> Element<'static, Message> {
    image(theme::logo_handle()).width(40).height(40).into()
}

/// The fig header: logo · wordmark · spacer · nav link · status pill.
pub fn header(screen: Screen, running: bool) -> Element<'static, Message> {
    let nav = match screen {
        Screen::Home => link_btn("Settings", Message::Nav(Screen::Settings)),
        Screen::Settings => link_btn("Home", Message::Nav(Screen::Home)),
    };
    container(
        row![
            logo(),
            text("asr24live")
                .font(BOLD)
                .line_height(1.165)
                .size(20.0)
                .color(theme::INK),
            space().width(Length::Fill),
            nav,
            status_pill(running),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .padding(Padding {
        top: 24.0,
        right: 24.0,
        bottom: 20.0,
        left: 24.0,
    })
    .width(Length::Fill)
    .into()
}

/// The header pill — fig: `#F5F5F5` pill, 8 px dot, 13 px label.
pub fn status_pill(running: bool) -> Element<'static, Message> {
    let (label, dot_color) = if running {
        ("Running", theme::RED)
    } else {
        ("Stopped", MUTED)
    };
    container(
        row![
            container(text(""))
                .width(8)
                .height(8)
                .style(theme::dot(dot_color)),
            text(label)
                .font(REG)
                .line_height(1.165)
                .size(13.0)
                .color(SECONDARY),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .style(theme::pill(running))
    .padding(Padding::from([6.0, 12.0]))
    .into()
}

/// `~`-shortened path for the footers (fig shows `~`-shortened paths).
pub fn tilde(p: &std::path::Path) -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    match p.to_str().and_then(|s| s.strip_prefix(&format!("{home}/"))) {
        Some(rest) => format!("~/{rest}"),
        None => p.display().to_string(),
    }
}

/// The footer paths line: `~/.config/asr24live/config.json ·
/// ~/.local/state/asr24live/transcripts.log` (fig shows `~`-shortened
/// paths, single `·`).
pub fn footer() -> Element<'static, Message> {
    let line = format!(
        "{} · {}",
        tilde(&asr24live_core::paths::config_file()),
        tilde(&asr24live_core::paths::transcript_log()),
    );
    container(
        text(line)
            .font(REG)
            .line_height(1.165)
            .size(12.0)
            .color(MUTED),
    )
    .padding(Padding {
        top: 16.0,
        right: 24.0,
        bottom: 20.0,
        left: 24.0,
    })
    .width(Length::Fill)
    .into()
}

// ---------------------------------------------------------------- buttons

/// Black primary button (fig r10, padding 12/20).
pub fn primary(label: &str, msg: Message) -> Element<'static, Message> {
    primary_padded(label, msg, Padding::from([12.0, 20.0]))
}

pub fn primary_padded(label: &str, msg: Message, padding: Padding) -> Element<'static, Message> {
    button(
        text(label.to_string())
            .font(MED)
            .line_height(1.165)
            .size(15.0)
            .color(ON_INK),
    )
    .padding(padding)
    .on_press(msg)
    .style(theme::primary)
    .into()
}

/// White outline button (fig r10, hairline border, padding 12/20).
pub fn outline(label: &str, msg: Message) -> Element<'static, Message> {
    outline_padded(label, msg, Padding::from([12.0, 20.0]))
}

pub fn outline_padded(label: &str, msg: Message, padding: Padding) -> Element<'static, Message> {
    button(
        text(label.to_string())
            .font(MED)
            .line_height(1.165)
            .size(15.0)
            .color(theme::INK),
    )
    .padding(padding)
    .on_press(msg)
    .style(theme::outline)
    .into()
}

/// Blue text link (Refresh / Manage… / header nav).
pub fn link_btn(label: &str, msg: Message) -> Element<'static, Message> {
    button(
        text(label.to_string())
            .font(MED)
            .line_height(1.165)
            .size(15.0),
    )
    .padding(0)
    .on_press(msg)
    .style(theme::link)
    .into()
}

/// Small white bordered button *inside* a field box (fig `Change`:
/// r10, padding 9/16).
pub fn field_btn(label: &str, msg: Message) -> Element<'static, Message> {
    button(
        text(label.to_string())
            .font(MED)
            .line_height(1.165)
            .size(15.0)
            .color(theme::INK),
    )
    .padding(Padding::from([9.0, 16.0]))
    .on_press(msg)
    .style(theme::outline)
    .into()
}

// ------------------------------------------------------------- containers

/// A settings row: fixed 140 px label + the field box.
pub fn form_row<'a>(label: &'a str, field: Element<'a, Message>) -> Element<'a, Message> {
    row![
        text(label)
            .font(REG)
            .line_height(1.165)
            .size(15.0)
            .color(SECONDARY)
            .width(140),
        field,
    ]
    .spacing(16)
    .align_y(Alignment::Center)
    .width(Length::Fill)
    .into()
}

/// The longest label a field may draw.
///
/// iced renders pick-list text **unwrapped** (both the closed label and
/// every menu row), so a longer string spills out of the component —
/// the exact "text out of the box" the mic dropdown used to show. 38
/// Ubuntu-15 px characters fit the field with room to spare before the
/// arrow handle.
pub const LABEL_MAX: usize = 38;

/// Truncate to [`LABEL_MAX`] (or `max`) characters with a trailing `…`.
pub fn ellipsize(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// The white bordered field box holding an input + trailing actions.
pub fn field_box<'a>(inner: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(inner.into())
        .style(theme::field_box)
        .padding(theme::pad_field())
        .width(Length::Fill)
        .into()
}

/// The lime hotkey-hint chip: `Press Ctrl + Shift + Space anywhere`.
pub fn hint_chip(label: &str) -> Element<'static, Message> {
    container(
        text(label.to_string())
            .font(MED)
            .line_height(1.165)
            .size(13.0)
            .color(theme::INK),
    )
    .style(theme::hint_chip)
    .padding(Padding::from([8.0, 12.0]))
    .width(Length::Fill)
    .into()
}

/// The muted stopped-state subtitle, shown where the hint chip goes.
pub fn hint_subtitle(label: &str) -> Element<'static, Message> {
    container(
        text(label.to_string())
            .font(REG)
            .line_height(1.165)
            .size(13.0)
            .color(MUTED),
    )
    .padding(Padding::from([8.0, 12.0]))
    .width(Length::Fill)
    .into()
}

/// Section label (`RECENT TRANSCRIPTS`).
pub fn section_label(label: &str) -> Element<'static, Message> {
    text(label.to_string())
        .font(MED)
        .line_height(1.165)
        .size(12.0)
        .color(MUTED)
        .into()
}

/// The hero/card hint slot: the lime hotkey chip while running, Python's
/// muted subtitle while stopped.
pub fn hint(hint: &crate::statusvm::Hint) -> Element<'static, Message> {
    match hint {
        crate::statusvm::Hint::Hotkey(spec) => hint_chip(spec),
        crate::statusvm::Hint::Stopped => hint_subtitle(crate::statusvm::STOPPED_SUBTITLE),
    }
}

// ---------------------------------------------------------------- dialog

/// The message dialog (QMessageBox replacement): 40 % scrim that swallows
/// clicks + centred white box with the message and one OK button.
pub fn dialog(message: &str) -> Element<'static, Message> {
    let panel = container(
        column![
            text(message.to_string())
                .font(REG)
                .line_height(1.165)
                .size(15.0)
                .color(theme::INK)
                .width(Length::Fill),
            row![
                space().width(Length::Fill),
                primary("OK", Message::DialogOk),
                space().width(Length::Fill),
            ]
            .width(Length::Fill),
        ]
        .spacing(24),
    )
    .style(theme::dialog_box)
    .padding(24)
    .width(420);

    let inner = container(panel)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill);

    // The scrim is a full-screen transparent-styled button so clicks
    // outside the box are swallowed instead of falling through.
    button(inner)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(0)
        .on_press(Message::DialogDismiss)
        .style(|_t, _s| button::Style {
            background: Some(iced::Background::Color(Color::from_rgba(
                0.0, 0.0, 0.0, 0.4,
            ))),
            text_color: theme::INK,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 0.0.into(),
            },
            shadow: Shadow::default(),
            snap: false,
        })
        .into()
}

use iced::widget::column;

/// Canvas background for the whole window.
pub fn canvas<'a>(content: Element<'a, Message>) -> Element<'a, Message> {
    container(content)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(|_t| iced::widget::container::Style {
            background: Some(iced::Background::Color(CANVAS)),
            text_color: None,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 0.0.into(),
            },
            shadow: Shadow::default(),
            snap: false,
        })
        .into()
}
