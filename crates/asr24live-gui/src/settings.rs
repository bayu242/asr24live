//! Settings — fig frame `Settings — asr24live`: status card, four form
//! rows, four toggles, save buttons, mic-test panel. Follows Python
//! `gui.py`'s behaviour (save semantics, validation, mic test) with the
//! redesign's four rows (the Python-only `transcribe-cli` row is gone —
//! transcription is in-process now).

use iced::widget::{button, checkbox, column, container, pick_list, row, space, text, text_input};
use iced::{Alignment, Element, Length, Padding};

use crate::theme::{self, INK, MED, MUTED, RED, REG, SECONDARY};
use crate::widgets::{self, hint};
use crate::{languages, micdev, models, statusvm, Gui, Message};

pub fn view(gui: &Gui) -> Element<'_, Message> {
    let status = statusvm::settings_status(gui.running, gui.pid, &gui.daemon_hotkey);

    // ------------------------------------------------------- status card
    let mut title_row = row![
        text(status.title.clone())
            .font(MED)
            .line_height(1.165)
            .size(15.0)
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
                .size(12.0)
                .color(MUTED),
        );
    }
    let card = container(column![title_row, hint(&status.hint)].spacing(12))
        .style(theme::soft_card(16.0))
        .padding(20)
        .width(Length::Fill);

    // ------------------------------------------------------ hotkey row
    // Fig: `Label | Field (input only) | Change` — the Change button is
    // a *sibling* of the field (unlike Refresh/Manage…, which sit
    // inside theirs). On the Wayland tiers (§8 Q3) the desktop's
    // shortcut dialog owns the key: the field shows the bound label
    // read-only and the button becomes Rebind.
    let rebind = gui.plan.rebind_hotkey();
    let hotkey_field = if let Some(draft) = &gui.capture {
        let shown = if draft.is_empty() && gui.capture_error.is_none() {
            text("Press shortcut… (Esc to cancel)")
                .font(REG)
                .line_height(1.165)
                .size(15.0)
                .color(MUTED)
        } else {
            text(draft.clone())
                .font(REG)
                .line_height(1.165)
                .size(15.0)
                .color(SECONDARY)
        };
        widgets::field_box(shown.width(Length::Fill))
    } else if rebind {
        // The bound trigger (pid file) once running; the configured
        // spec as a stand-in before that.
        let shown = if gui.daemon_hotkey.is_empty() {
            gui.form.hotkey.clone()
        } else {
            gui.daemon_hotkey.clone()
        };
        widgets::field_box(
            text(shown)
                .font(REG)
                .line_height(1.165)
                .size(15.0)
                .color(SECONDARY)
                .width(Length::Fill),
        )
    } else {
        widgets::field_box(
            text_input("e.g. ctrl+shift+space", &gui.form.hotkey)
                .on_input(Message::HotkeyChanged)
                .size(theme::FIELD_TEXT)
                .padding(Padding::ZERO)
                .width(Length::Fill)
                .style(theme::bare_input),
        )
    };
    let hotkey_row = row![
        text("Global hotkey")
            .font(REG)
            .line_height(1.165)
            .size(theme::FIELD_TEXT)
            .color(SECONDARY)
            .width(140),
        hotkey_field,
        widgets::field_btn(
            if rebind { "Rebind" } else { "Change" },
            if rebind {
                Message::RebindHotkey
            } else {
                Message::ChangeHotkey
            },
        ),
    ]
    .spacing(16)
    .align_y(Alignment::Center)
    .width(Length::Fill);
    let mut hotkey_col = column![hotkey_row].spacing(6);
    if rebind {
        hotkey_col = hotkey_col.push(
            row![
                space().width(156),
                text("This desktop sets the key in its own shortcut dialog — press Rebind to open it.")
                    .font(REG)
                    .line_height(1.165)
                    .size(13.0)
                    .color(MUTED),
            ]
            .width(Length::Fill),
        );
    }
    if let Some(err) = &gui.capture_error {
        hotkey_col = hotkey_col.push(
            row![
                space().width(156),
                text(err.clone())
                    .font(REG)
                    .line_height(1.165)
                    .size(13.0)
                    .color(RED),
            ]
            .width(Length::Fill),
        );
    }

    // -------------------------------------------------- microphone row
    // Input devices only (the daemon only ever captures), each shown as
    // a short label — iced draws pick-list text unwrapped, so the raw
    // PulseAudio ids used to spill out of the popup. The pick-list
    // carries the field's own padding: iced hands a widget's padding to
    // its menu too, and that is what gives every dropdown row an inset.
    let mic_options = gui.mic_sources.as_slice();
    let mic_selected = micdev::selected(mic_options, &gui.form.source);
    let mic_field = field(
        row![
            pick_list(mic_options, mic_selected, |mic| Message::SourcePicked(
                mic.name
            ))
            .placeholder("Select a microphone…")
            .width(Length::Fill)
            .padding(theme::pad_field())
            .text_size(theme::FIELD_TEXT)
            .style(theme::field_pick)
            .menu_style(theme::pick_menu)
            .handle(pick_list::Handle::Arrow {
                size: Some(iced::Pixels(15.0)),
            }),
            trailing("Refresh", Message::RefreshMics),
        ]
        .spacing(0)
        .align_y(Alignment::Center),
    );

    // ------------------------------------------------------ model row
    // Names only: the path is the app's business (models dir + the
    // config), so the field offers the installed files and "Manage…"
    // opens the library to download more. The list is re-read per frame
    // (a `read_dir` of a small local dir) so a download or a delete
    // shows up without extra plumbing.
    let model_options = models::installed();
    let model_selected = models::selected(&model_options, &gui.form.model);
    let model_field = field(
        row![
            pick_list(model_options, model_selected, |model| {
                Message::ModelPicked(model.name)
            })
            .placeholder("No model downloaded yet")
            .width(Length::Fill)
            .padding(theme::pad_field())
            .text_size(theme::FIELD_TEXT)
            .style(theme::field_pick)
            .menu_style(theme::pick_menu)
            .handle(pick_list::Handle::Arrow {
                size: Some(iced::Pixels(15.0)),
            }),
            trailing("Manage…", Message::BrowseModel),
        ]
        .spacing(0)
        .align_y(Alignment::Center),
    );

    // --------------------------------------------------- language row
    // The options are the selected model's *real* language set from the
    // catalog (whisper-large-v3-turbo: 100, qwen3-asr: 30, parakeet:
    // English only) instead of one fixed list for every model. The menu
    // is height-capped so a 100-entry list scrolls instead of covering
    // the window.
    let lang_options = languages::options(&gui.form.model);
    let lang_selected = languages::selected(&lang_options, &gui.form.language);
    let language_field = field(
        pick_list(lang_options, lang_selected, |lang| {
            Message::LanguagePicked(lang.code)
        })
        .width(Length::Fill)
        .padding(theme::pad_field())
        .text_size(theme::FIELD_TEXT)
        .style(theme::field_pick)
        .menu_style(theme::pick_menu)
        .menu_height(Length::Fixed(320.0))
        .handle(pick_list::Handle::Arrow {
            size: Some(iced::Pixels(15.0)),
        }),
    );
    let language_row = widgets::form_row("Language", language_field);
    // A stale config (language saved under a different model) stays
    // visible — say so instead of silently changing it.
    let mut language_col = column![language_row].spacing(6);
    if !languages::supported(&gui.form.model, &gui.form.language) {
        language_col = language_col.push(
            row![
                space().width(156),
                text(format!(
                    "{} isn't supported by the selected model — pick another language.",
                    languages::name(&gui.form.language)
                ))
                .font(REG)
                .line_height(1.165)
                .size(13.0)
                .color(RED),
            ]
            .width(Length::Fill),
        );
    }

    // ------------------------------------------------------- toggles
    let toggles = column![
        toggle_row(
            "Show overlay HUD (top-right) while recording",
            gui.form.hud,
            Message::ToggleHud,
        ),
        toggle_row(
            "Also show desktop toast notifications",
            gui.form.notifications,
            Message::ToggleNotifications,
        ),
        toggle_row(
            "Minimize to tray when the window is closed",
            gui.form.tray,
            Message::ToggleTray,
        ),
        toggle_row(
            "Start on login (opens hidden in tray)",
            gui.form.autostart,
            Message::ToggleAutostart,
        ),
    ]
    .spacing(16);

    // The typing toggle only makes sense where the plan's default is
    // "ready to paste" (Wayland sessions; on X11 typing is always used
    // and on exotic compositors the toggle is a no-op — still shown,
    // it documents the choice).
    let toggles = if gui.plan.rebind_hotkey() {
        toggles.push(toggle_row(
            "Type into the focused window instead of copying (one-time permission prompt)",
            gui.form.typed,
            Message::ToggleTyped,
        ))
    } else {
        toggles
    };

    // ------------------------------------------------------- actions
    let actions = row![
        widgets::outline("Save settings", Message::Save { restart: false }),
        widgets::primary("Save & restart daemon", Message::Save { restart: true }),
    ]
    .spacing(12);

    // ---------------------------------------------------- mic test card
    let record = button(
        text("Record 3 s and transcribe")
            .font(MED)
            .line_height(1.165)
            .size(15.0)
            .color(theme::ON_INK),
    )
    .padding(Padding::from([12.0, 20.0]))
    .on_press_maybe((!gui.mic_busy).then_some(Message::MicTest))
    .style(theme::primary);
    let mic_status = gui
        .mic_status
        .clone()
        .unwrap_or_else(|| "Not run yet".to_string());
    let output_text = match &gui.mic_output {
        Some(out) => text(out.clone())
            .font(REG)
            .line_height(1.165)
            .size(13.0)
            .color(INK),
        None => text("Transcription appears here…")
            .font(REG)
            .size(13.0)
            .color(MUTED),
    };
    let mic_panel = container(
        column![
            text("Test your microphone")
                .font(MED)
                .line_height(1.165)
                .size(15.0)
                .color(INK),
            text("Records 3 seconds and transcribes it with your current settings.")
                .font(REG)
                .size(13.0)
                .color(MUTED)
                .width(370)
                .line_height(1.5),
            row![
                record,
                space().width(Length::Fill),
                text(mic_status)
                    .font(REG)
                    .line_height(1.165)
                    .size(12.0)
                    .color(MUTED),
            ]
            .spacing(12)
            .align_y(Alignment::Center)
            .width(Length::Fill),
            container(output_text.width(Length::Fill))
                .style(theme::field_box)
                .padding(12)
                .width(Length::Fill),
        ]
        .spacing(12),
    )
    .style(theme::soft_card(16.0))
    .padding(24)
    .width(Length::Fill);

    // ------------------------------------------------------------- body
    let body = column![
        card,
        hotkey_col,
        widgets::form_row("Microphone", mic_field),
        widgets::form_row("Model (GGUF)", model_field),
        language_col,
        toggles,
        actions,
        mic_panel,
    ]
    .spacing(16);

    column![
        widgets::header(gui.screen, gui.running),
        iced::widget::scrollable(container(body).padding(Padding {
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

/// A field box whose padding belongs to the widget *inside* it.
///
/// Pick-lists need the same padding for their closed label and for
/// every menu row (iced passes the widget's padding to the popup), so
/// the box itself adds none — otherwise the label would be inset twice
/// while the dropdown rows stayed flush against the popup edge.
fn field<'a>(inner: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(inner.into())
        .style(theme::field_box)
        .padding(Padding::ZERO)
        .width(Length::Fill)
        .into()
}

/// A trailing in-field link (Refresh / Manage…), inset by the field's
/// own right padding so it lines up with the label on the left.
fn trailing(label: &str, msg: Message) -> Element<'static, Message> {
    container(widgets::link_btn(label, msg))
        .padding(Padding {
            top: 0.0,
            right: 14.0,
            bottom: 0.0,
            left: 0.0,
        })
        .into()
}

/// One toggle: 16×16 round checkbox + 15 px label (fig `Option`).
fn toggle_row(label: &str, checked: bool, f: fn(bool) -> Message) -> Element<'static, Message> {
    row![checkbox(checked)
        .label(label.to_string())
        .size(16)
        .spacing(10)
        .text_size(theme::FIELD_TEXT)
        .text_line_height(1.165)
        .font(theme::REG)
        .on_toggle(f)
        .style(theme::check),]
    .align_y(Alignment::Center)
    .width(Length::Fill)
    .into()
}
