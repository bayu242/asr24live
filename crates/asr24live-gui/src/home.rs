//! Home — the new screen the redesign adds (fig frame `Home —
//! asr24live`): logo header, daemon hero card, recent transcripts,
//! mic test / open transcripts, paths footer.

use iced::widget::{button, column, container, row, scrollable, space, text};
use iced::{Alignment, Element, Length, Padding};

use crate::theme::{self, BOLD, INK, MED, MUTED, REG, SECONDARY};
use crate::widgets::{self, hint};
use crate::{statusvm, Gui, Message};

/// The hero explanatory line (fig: 13 px `#424242`, wraps to two lines).
const HOW_IT_WORKS: &str = "The transcript is typed into whatever input field has focus.";

pub fn view(gui: &Gui) -> Element<'_, Message> {
    let status = statusvm::home_status(gui.running, gui.pid, &gui.daemon_hotkey);

    // Hero buttons: Stop/Save & restart while running, Start/Save &
    // restart while stopped (the daemon card controls both directions).
    let stop_start = if gui.running {
        widgets::primary("Stop daemon", Message::StopDaemon)
    } else {
        widgets::primary("Start daemon", Message::StartDaemon)
    };
    let restart = widgets::outline("Save & restart", Message::Save { restart: true });

    // Title row: `Daemon running` + spacer + `pid N`.
    let mut title_row = row![
        text(status.title.clone())
            .font(BOLD)
            .line_height(1.165)
            .size(20.0)
            .color(INK),
        space().width(Length::Fill),
    ]
    .spacing(12)
    .align_y(Alignment::Center)
    .width(Length::Fill);
    if let Some(detail) = &status.detail {
        title_row = title_row.push(
            text(detail.clone())
                .font(REG)
                .line_height(1.165)
                .size(13.0)
                .color(MUTED),
        );
    }

    let hero = container(
        column![
            title_row,
            hint(&status.hint),
            text(HOW_IT_WORKS)
                .font(REG)
                .size(13.0)
                .color(SECONDARY)
                .width(300)
                .line_height(1.5),
            row![stop_start, restart].spacing(12),
        ]
        .spacing(14),
    )
    .style(theme::soft_card(16.0))
    .padding(24)
    .width(Length::Fill);

    // Actions: quick mic test + open the log; status shown once run.
    let mic_btn = if gui.mic_busy {
        button(
            text("Recording…")
                .font(MED)
                .line_height(1.165)
                .size(15.0)
                .color(INK),
        )
        .padding(Padding::from([12.0, 16.0]))
        .style(|t, _s| theme::outline(t, iced::widget::button::Status::Disabled))
        .into()
    } else {
        widgets::outline_padded(
            "Mic test (3 s)",
            Message::MicTest,
            Padding::from([12.0, 16.0]),
        )
    };
    let mut actions = row![
        mic_btn,
        widgets::outline_padded(
            "Open transcripts",
            Message::OpenTranscripts,
            Padding::from([12.0, 16.0]),
        ),
        space().width(Length::Fill),
    ]
    .spacing(12)
    .align_y(Alignment::Center)
    .width(Length::Fill);
    if let Some(status_line) = &gui.mic_status {
        actions = actions.push(
            text(status_line.clone())
                .font(REG)
                .line_height(1.165)
                .size(12.0)
                .color(MUTED),
        );
    }

    let mut body = column![hero, transcripts_section(gui), actions].spacing(16);
    if let Some(out) = &gui.mic_output {
        body = body.push(
            container(
                text(out.clone())
                    .font(REG)
                    .line_height(1.165)
                    .size(13.0)
                    .color(INK)
                    .width(Length::Fill),
            )
            .style(theme::field_box)
            .padding(12)
            .width(Length::Fill),
        );
    }

    column![
        widgets::header(gui.screen, gui.running),
        scrollable(container(body).padding(Padding {
            top: 0.0,
            right: 24.0,
            bottom: 24.0,
            left: 24.0
        }))
        .width(Length::Fill)
        .height(Length::Fill),
        widgets::footer(),
    ]
    .width(Length::Fill)
    .into()
}

/// `RECENT TRANSCRIPTS` + the last three log entries as cards (fig:
/// white, hairline, r12; text + `2 min ago · transcribed in 1.4 s`).
fn transcripts_section(gui: &Gui) -> Element<'_, Message> {
    let mut col = column![widgets::section_label("RECENT TRANSCRIPTS")].spacing(10);

    if gui.entries.is_empty() {
        col = col.push(
            container(
                text("No transcripts yet — press the hotkey to record.")
                    .font(REG)
                    .line_height(1.165)
                    .size(13.0)
                    .color(MUTED),
            )
            .style(theme::row_card)
            .padding(Padding::from([12.0, 16.0]))
            .width(Length::Fill),
        );
    } else {
        for entry in &gui.entries {
            let meta = crate::timefmt::meta_line(entry.epoch, entry.duration, gui.now);
            col = col.push(
                container(
                    column![
                        text(entry.text.clone())
                            .font(REG)
                            .line_height(1.165)
                            .size(15.0)
                            .color(INK),
                        text(meta)
                            .font(REG)
                            .line_height(1.165)
                            .size(12.0)
                            .color(MUTED),
                    ]
                    .spacing(4),
                )
                .style(theme::row_card)
                .padding(Padding::from([12.0, 16.0]))
                .width(Length::Fill),
            );
        }
    }
    col.width(Length::Fill).into()
}
