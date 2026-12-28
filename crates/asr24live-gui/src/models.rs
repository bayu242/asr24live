//! Model library — fig frames `Modal — Model library (opens from
//! Browse…)` and `Prompt — Confirm delete` (page 🖥 UI with logo); the
//! app opens it from Settings ▸ **Manage…**.
//!
//! Geometry, colours and type come straight from the `.figcraft` file
//! (nodes 728/793): modal 520×554, r20, drop shadow 0/12/40 @20 %,
//! header pad 20/24/12, body pad 8/24/24/24 with a 12 px rhythm, rows
//! 472 wide (hairline, r12, pad 14/16, gap 10), chips r999 pad 6/14,
//! prompt 400 wide (r16, pad 24, gap 16).
//!
//! Behaviour follows the migration plan: one row per variant (the row's
//! file = smallest quant), size chips from `size_bytes`, live progress +
//! Cancel, **Use** activates immediately (writes `model` to config),
//! **Delete** goes through the confirm prompt with the in-use guard.
//! Two tabs split "my models" (files in the models dir) from the
//! download catalog — see [`Tab`] — and a language filter narrows the
//! rows to models that speak a given base language. The Settings field
//! picks among the installed files; the path is always the app-managed
//! one, so there is no local-file picker any more.

use std::path::{Path, PathBuf};

use iced::widget::{
    button, column, container, pick_list, progress_bar, row, rule, scrollable, space, text,
    text_input,
};
use iced::{Border, Color, Element, Length, Padding, Shadow};

use asr24live_models::{filter, load, recommended, Chip, Variant};

use crate::theme::{self, BOLD, INK, MED, MUTED, ON_INK, RED, REG, SECONDARY};
use crate::widgets;
use crate::{languages, Gui, Message};

// ------------------------------------------------------------------ state

/// Which slice of the catalog the modal lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    /// Only models whose file is in the models dir — "my models".
    Installed,
    /// The whole catalog (installed rows keep their Use / Delete
    /// actions) — what you can download.
    Download,
}

impl Tab {
    pub const ALL: [Tab; 2] = [Tab::Installed, Tab::Download];

    pub fn label(self) -> &'static str {
        match self {
            Tab::Installed => "Installed",
            Tab::Download => "Download",
        }
    }
}

/// Modal state while open (search + chip + tab + language filter + the
/// two snapshots the rows need: which files exist, and which model the
/// config points at).
#[derive(Debug, Clone)]
pub struct Modal {
    pub search: String,
    pub chip: Chip,
    pub tab: Tab,
    /// Language filter: a base code (`en`, `id`) — empty means any.
    pub language: String,
    /// `*.gguf` basenames in the models dir — rescanned on open and
    /// after every download / delete.
    pub files: Vec<String>,
    /// The config's `model` when the modal opened — the in-use guard.
    pub model_path: PathBuf,
}

impl Modal {
    pub fn open() -> Modal {
        let files = asr24live_models::local_files();
        // My models first when there are any, otherwise straight to the
        // downloads (fresh install).
        let tab = if files.is_empty() {
            Tab::Download
        } else {
            Tab::Installed
        };
        Modal {
            search: String::new(),
            chip: Chip::All,
            tab,
            language: String::new(),
            files,
            model_path: asr24live_models::current_model(),
        }
    }

    pub fn rescan(&mut self) {
        self.files = asr24live_models::local_files();
        self.model_path = asr24live_models::current_model();
    }
}

/// The confirm-delete prompt riding above the modal.
#[derive(Debug, Clone)]
pub struct Confirm {
    pub variant: String,
    pub in_use: bool,
}

/// One in-flight download. Lives on `Gui` (not `Modal`) so progress
/// keeps flowing and Cancel keeps working if the modal is closed.
#[derive(Debug)]
pub struct Active {
    pub variant: String,
    pub done: u64,
    pub total: u64,
    pub cancel: asr24live_models::Cancel,
}

/// The `variant` id lookup used by the message handlers.
pub fn find(id: &str) -> Option<&'static Variant> {
    load().variants.iter().find(|v| v.variant == id)
}

/// The rows a tab lists: catalog entries matching the search, size chip
/// and language filter, narrowed to the downloaded ones on the Installed
/// tab. The Download tab keeps the whole catalog (installed rows simply
/// show Use / Delete instead of Download), so a finished transfer never
/// makes a row vanish mid-flow.
///
/// `language` is a base code (`en`): a model advertising `en-US` counts
/// as English; empty means any language.
pub fn tab_rows<'a>(
    variants: &'a [Variant],
    tab: Tab,
    chip: Chip,
    search: &str,
    language: &str,
    files: &[String],
) -> Vec<&'a Variant> {
    let language = language.trim();
    filter(variants, chip, search)
        .into_iter()
        // asr24live is speech-to-text only: keep VAD / LID /
        // diarization / turn-detection entries out of the library.
        .filter(|v| v.is_asr())
        .filter(|v| {
            language.is_empty()
                || v.languages
                    .iter()
                    .any(|code| crate::languages::base(code) == language)
        })
        .filter(|v| match tab {
            Tab::Installed => files.iter().any(|f| f == &v.pick.filename),
            Tab::Download => true,
        })
        .collect()
}

// --------------------------------------------------- Settings ▸ model row

/// One entry of the Settings ▸ Model (GGUF) dropdown: the file name is
/// what the field shows, the path is what gets saved — always under the
/// app's models dir, so the path itself never appears in the UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelOpt {
    pub name: String,
    pub path: PathBuf,
}

impl std::fmt::Display for ModelOpt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // iced draws the field label and every menu row unwrapped.
        f.write_str(&crate::widgets::ellipsize(
            &self.name,
            crate::widgets::LABEL_MAX,
        ))
    }
}

/// Every model the dropdown can offer: the ASR `*.gguf` files in the
/// models dir, plus the config's current model when an older version
/// stored it somewhere else (it must stay visible and selectable).
///
/// Files the catalog knows as VAD / LID / diarization are skipped —
/// this app only does speech to text. Unknown files (an older local
/// model) are kept: the catalog cannot judge them.
pub fn installed() -> Vec<ModelOpt> {
    let dir = asr24live_models::models_dir();
    let mut out: Vec<ModelOpt> = asr24live_models::local_files()
        .into_iter()
        .filter(|name| asr_file(name))
        .map(|name| ModelOpt {
            path: dir.join(&name),
            name,
        })
        .collect();

    let current = asr24live_models::current_model();
    if let Some(name) = current.file_name() {
        let name = name.to_string_lossy().into_owned();
        if asr_file(&name) && !out.iter().any(|o| o.name == name) {
            out.push(ModelOpt {
                path: current,
                name,
            });
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Whether a model file is (or may be) a speech-to-text model.
fn asr_file(name: &str) -> bool {
    match asr24live_models::variant_for_file(Path::new(name)) {
        Some(v) => v.is_asr(),
        None => true,
    }
}

/// The config's current `model` as the option to preselect — looked up
/// in `options` when it is one of them, otherwise built from the path.
pub fn selected(options: &[ModelOpt], model: &str) -> Option<ModelOpt> {
    let model = model.trim();
    if model.is_empty() {
        return None;
    }
    let path = Path::new(model);
    options
        .iter()
        .find(|o| o.path == path)
        .cloned()
        .or_else(|| {
            Some(ModelOpt {
                name: path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| model.to_string()),
                path: path.to_path_buf(),
            })
        })
}

// ------------------------------------------------------------------- view

/// The full modal overlay: 40 % scrim (swallows clicks, does nothing on
/// press — QMessageBox parity) + the 520×554 panel at y=80, centred.
pub fn library<'a>(gui: &'a Gui, m: &'a Modal) -> Element<'a, Message> {
    let all = load();
    let rec = recommended(&all.variants, gui.form.language_opt().as_deref())
        .variant
        .clone();

    let matching = tab_rows(
        &all.variants,
        Tab::Download,
        m.chip,
        &m.search,
        &m.language,
        &m.files,
    );
    let hits = tab_rows(
        &all.variants,
        m.tab,
        m.chip,
        &m.search,
        &m.language,
        &m.files,
    );

    let mut list = column![].spacing(12).width(Length::Fill);
    if !hits.is_empty() {
        for v in hits {
            list = list.push(row_view(gui, m, v, &rec));
        }
    } else {
        let message = match m.tab {
            // Nothing installed at all (but the catalog does match the
            // search) → point at the other tab instead of "no match".
            Tab::Installed if !matching.is_empty() => {
                "No models installed yet — pick one in the Download tab."
            }
            _ => "No models match.",
        };
        list = list.push(
            text(message)
                .font(REG)
                .line_height(1.165)
                .size(13.0)
                .color(MUTED),
        );
    }

    // Tabs: "my models" vs the catalog. Underline style so they are not
    // mistaken for the size chips below (those are pills).
    let mut tabs = row![].spacing(20).align_y(iced::Alignment::Start);
    for tab in Tab::ALL {
        tabs = tabs.push(tab_button(tab, m.tab == tab));
    }

    let search = text_input("Search models…", &m.search)
        .on_input(Message::LibrarySearch)
        .size(14.0)
        .padding(Padding::from([10.0, 14.0]))
        .style(theme::search_input)
        .width(Length::Fill);

    // Language filter — "find a model that speaks Indonesian". Base
    // languages: `en-US`-only models count as English.
    let lang_options = languages::filter_options();
    let lang_selected =
        languages::find(&lang_options, &m.language).or_else(|| lang_options.first().cloned());
    let language_filter = pick_list(lang_options, lang_selected, |lang| {
        Message::LibraryLanguage(lang.code)
    })
    .width(Length::Fixed(175.0))
    .padding(Padding::from([10.0, 14.0]))
    .text_size(14.0)
    .style(theme::filter_pick)
    .menu_style(theme::pick_menu)
    .menu_height(Length::Fixed(320.0))
    .handle(pick_list::Handle::Arrow {
        size: Some(iced::Pixels(14.0)),
    });

    let search_row = row![search, language_filter]
        .spacing(8)
        .align_y(iced::Alignment::Center);

    let mut chips = row![].spacing(8);
    for chip in Chip::ALL {
        let on = m.chip == chip;
        chips = chips.push(
            button(
                text(chip.label())
                    .font(MED)
                    .line_height(1.165)
                    .size(13.0)
                    .color(if on { ON_INK } else { SECONDARY }),
            )
            .padding(Padding::from([6.0, 14.0]))
            .on_press(Message::LibraryChip(chip))
            .style(if on { theme::chip_on } else { theme::chip_off }),
        );
    }

    // Footer: XDG storage path (design delta: the fig still says the
    // old `~/models/`). No local-file fallback — the models dir is the
    // only place a model comes from.
    let footer = text(format!(
        "Saved to {} · downloads resume automatically",
        widgets::tilde(&asr24live_models::models_dir())
    ))
    .font(REG)
    .line_height(1.165)
    .size(12.0)
    .color(MUTED)
    .width(Length::Fill);

    let body = container(
        column![
            tabs,
            search_row,
            chips,
            scrollable(list).width(Length::Fill).height(Length::Fill),
            footer
        ]
        .spacing(12),
    )
    .padding(Padding {
        top: 8.0,
        right: 24.0,
        bottom: 24.0,
        left: 24.0,
    })
    .width(Length::Fill)
    .height(Length::Fill);

    let header = container(
        row![
            text("Model library")
                .font(BOLD)
                .line_height(1.165)
                .size(18.0)
                .color(INK),
            space().width(Length::Fill),
            button(
                text("✕")
                    .font(REG)
                    .line_height(1.165)
                    .size(16.0)
                    .color(MUTED),
            )
            .padding(0)
            .on_press(Message::LibraryClose)
            .style(theme::muted_btn),
        ]
        .spacing(12)
        .align_y(iced::Alignment::Center)
        .width(Length::Fill),
    )
    .padding(Padding {
        top: 20.0,
        right: 24.0,
        bottom: 12.0,
        left: 24.0,
    })
    .width(Length::Fill);

    let panel = container(column![header, body])
        .width(520)
        .height(554)
        .style(theme::modal_box);

    // `width(Fill)` matters: without it the column hugs the panel and
    // `align_x` has nothing to centre within (the panel went flush left).
    let inner = container(
        column![space().height(80), panel]
            .width(Length::Fill)
            .align_x(iced::Alignment::Center),
    )
    .width(Length::Fill)
    .height(Length::Fill);

    // The scrim is a full-screen button so clicks outside the panel are
    // swallowed; pressing it does nothing (the ✕ closes).
    button(inner)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(0)
        .on_press(Message::ModalDismiss)
        .style(scrim)
        .into()
}

/// One modal tab: its label plus a 2 px underline while active.
///
/// Deliberately not a pill — the size chips below are pills, and the two
/// groups must not read as one filter row.
fn tab_button<'a>(tab: Tab, active: bool) -> Element<'a, Message> {
    let line = if active { INK } else { Color::TRANSPARENT };
    column![
        button(
            text(tab.label())
                .font(MED)
                .line_height(1.165)
                .size(14.0)
                .color(if active { INK } else { MUTED }),
        )
        .padding(Padding::from([6.0, 2.0]))
        .on_press(Message::LibraryTab(tab))
        .style(theme::muted_btn),
        rule::horizontal(2.0).style(move |_theme| iced::widget::rule::Style {
            color: line,
            radius: 1.0.into(),
            fill_mode: iced::widget::rule::FillMode::Full,
            snap: false,
        }),
    ]
    .spacing(4)
    .align_x(iced::Alignment::Center)
    .width(Length::Shrink)
    .into()
}

/// One catalog row (fig `Model — …`): top = file name + badges,
/// bottom = meta + actions, or the progress row while downloading.
fn row_view<'a>(
    gui: &'a Gui,
    m: &'a Modal,
    v: &'a Variant,
    recommended_id: &str,
) -> Element<'a, Message> {
    let active = gui.dl.as_ref().filter(|d| d.variant == v.variant);
    let downloaded = m.files.iter().any(|f| f == &v.pick.filename);
    let in_use = asr24live_models::in_use(v, &m.model_path);

    let mut top = row![
        text(v.pick.filename.clone())
            .font(REG)
            .line_height(1.165)
            .size(13.0)
            .color(INK),
        space().width(Length::Fill),
    ]
    .spacing(8)
    .align_y(iced::Alignment::Center)
    .width(Length::Fill);
    if v.variant == recommended_id {
        top = top.push(badge("Recommended", true));
    }
    if in_use {
        top = top.push(badge("✓ In use", false));
    }

    let bottom: Element<'_, Message> = if let Some(dl) = active {
        progress_row(dl)
    } else {
        let mut actions = row![].spacing(12).align_y(iced::Alignment::Center);
        if !downloaded {
            actions = actions.push(
                button(
                    text("Download")
                        .font(MED)
                        .line_height(1.165)
                        .size(13.0)
                        .color(INK),
                )
                .padding(Padding::from([7.0, 16.0]))
                .on_press(Message::DownloadStart(v.variant.clone()))
                .style(theme::lime),
            );
        } else {
            if !in_use {
                actions = actions.push(
                    button(
                        text("Use")
                            .font(MED)
                            .line_height(1.165)
                            .size(13.0)
                            .color(INK),
                    )
                    .padding(Padding::from([7.0, 16.0]))
                    .on_press(Message::UseModel(v.variant.clone()))
                    .style(theme::use_btn),
                );
            }
            actions = actions.push(
                button(text("Delete").font(MED).line_height(1.165).size(12.0))
                    .padding(0)
                    .on_press(Message::DeleteAsk(v.variant.clone()))
                    .style(theme::danger_link),
            );
        }
        row![
            // `Fill` so a long meta wraps inside the row instead of
            // pushing the actions out (the fig's sample metas are all
            // short; real ones like `537 MB · 100 languages · …` are not).
            text(v.meta())
                .font(REG)
                .line_height(1.165)
                .size(12.0)
                .color(MUTED)
                .width(Length::Fill),
            actions,
        ]
        .spacing(8)
        .align_y(iced::Alignment::Center)
        .width(Length::Fill)
        .into()
    };

    container(column![top, bottom].spacing(10))
        .style(theme::row_card)
        .padding(Padding::from([14.0, 16.0]))
        .width(Length::Fill)
        .into()
}

/// The fig badge: r6, pad 3/9, Medium 11 — lime (Recommended) or black
/// (In use).
fn badge(label: &str, lime: bool) -> Element<'static, Message> {
    let color = if lime { INK } else { ON_INK };
    container(
        text(label.to_string())
            .font(MED)
            .line_height(1.165)
            .size(11.0)
            .color(color),
    )
    .style(move |_theme: &iced::Theme| container_style(if lime { theme::LIME } else { INK }))
    .padding(Padding::from([3.0, 9.0]))
    .into()
}

fn container_style(color: Color) -> iced::widget::container::Style {
    iced::widget::container::Style {
        background: Some(iced::Background::Color(color)),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 6.0.into(),
        },
        text_color: None,
        shadow: Shadow::default(),
        snap: false,
    }
}

/// The in-flight row bottom: `42% · 460 MB of 1.1 GB` + Cancel (fig
/// nodes 761–765).
fn progress_row(dl: &Active) -> Element<'_, Message> {
    let frac = if dl.total > 0 {
        (dl.done as f64 / dl.total as f64).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let pct = (f64::from(frac) * 100.0).floor() as u64;
    row![
        progress_bar(0.0..=1.0, frac)
            .length(Length::Fill)
            .girth(6)
            .style(theme::lime_progress),
        text(format!(
            "{pct}% · {} of {}",
            asr24live_models::fmt_size(dl.done),
            asr24live_models::fmt_size(dl.total),
        ))
        .font(MED)
        .line_height(1.165)
        .size(12.0)
        .color(SECONDARY),
        button(
            text("Cancel")
                .font(REG)
                .line_height(1.165)
                .size(12.0)
                .color(MUTED),
        )
        .padding(0)
        .on_press(Message::DownloadCancel)
        .style(theme::muted_btn),
    ]
    .spacing(8)
    .align_y(iced::Alignment::Center)
    .width(Length::Fill)
    .into()
}

/// The confirm-delete prompt (fig `Prompt — Confirm delete`, 400 wide).
pub fn confirm(c: &Confirm) -> Element<'_, Message> {
    let Some(v) = find(&c.variant) else {
        return Element::from(space());
    };

    let body = text(format!(
        "{} ({}) will be deleted from {}.\n\
         You can download it again at any time.",
        v.pick.filename,
        v.size_label(),
        widgets::tilde(&asr24live_models::models_dir()).trim_end_matches('/'),
    ))
    .font(REG)
    .line_height(1.5)
    .size(14.0)
    .color(SECONDARY)
    .width(Length::Fill);

    let mut col = column![
        text("Delete model?")
            .font(BOLD)
            .line_height(1.165)
            .size(16.0)
            .color(INK),
        body,
    ]
    .spacing(16);

    // The red in-use warning blocks the Delete button (plan: *Delete is
    // refused with the red warning until another model is set*).
    if c.in_use {
        col = col.push(
            row![
                container(text(""))
                    .width(8)
                    .height(8)
                    .style(theme::dot(RED)),
                text("It's currently in use · set another model first.")
                    .font(REG)
                    .line_height(1.165)
                    .size(13.0)
                    .color(RED),
            ]
            .spacing(8)
            .align_y(iced::Alignment::Center)
            .width(Length::Fill),
        );
    }

    let delete = button(
        text("Delete")
            .font(MED)
            .line_height(1.165)
            .size(15.0)
            .color(ON_INK),
    )
    .padding(Padding::from([10.0, 18.0]))
    .on_press_maybe((!c.in_use).then_some(Message::DeleteConfirm))
    .style(theme::danger);

    let cancel = button(
        text("Cancel")
            .font(MED)
            .line_height(1.165)
            .size(15.0)
            .color(INK),
    )
    .padding(Padding::from([10.0, 18.0]))
    .on_press(Message::DeleteCancel)
    .style(theme::outline);

    col = col.push(
        row![space().width(Length::Fill), cancel, delete]
            .spacing(12)
            .align_y(iced::Alignment::Center)
            .width(Length::Fill),
    );

    let panel = container(col)
        .style(theme::prompt_box)
        .padding(24)
        .width(400);

    let inner = container(panel)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill);

    // Backdrop click cancels the prompt (the modal stays open).
    button(inner)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(0)
        .on_press(Message::DeleteCancel)
        .style(scrim)
        .into()
}

/// The 40 % black scrim (same as the message dialog).
fn scrim(_theme: &iced::Theme, _status: button::Status) -> button::Style {
    button::Style {
        background: Some(iced::Background::Color(Color::from_rgba(
            0.0, 0.0, 0.0, 0.4,
        ))),
        text_color: INK,
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 0.0.into(),
        },
        shadow: Shadow::default(),
        snap: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use asr24live_models::load;

    /// How many catalog entries are speech-to-text — what the library
    /// lists with no filters.
    fn asr_variant_count() -> usize {
        load().variants.iter().filter(|v| v.is_asr()).count()
    }

    /// The fig's row contract: the whisper samples keep their quants and
    /// the badges are exactly the two the design draws.
    #[test]
    fn fig_sample_rows_exist_in_the_catalog() {
        let c = load();
        let turbo = find("whisper-large-v3-turbo").unwrap();
        assert_eq!(turbo.pick.filename, "whisper-large-v3-turbo-Q4_K_M.gguf");
        assert_eq!(turbo.size_label(), "536 MB");
        for id in ["whisper-medium", "whisper-small", "whisper-base"] {
            assert!(c.variants.iter().any(|v| v.variant == id), "{id}");
        }
    }

    /// The recommended badge target follows the Phase 8 user decision:
    /// qwen (app default) for auto + supported languages, else turbo.
    #[test]
    fn recommended_badge_targets() {
        let c = load();
        assert_eq!(recommended(&c.variants, None).variant, "qwen3-asr-0.6b");
        assert_eq!(
            recommended(&c.variants, Some("de")).variant,
            "qwen3-asr-0.6b"
        );
        assert_eq!(
            recommended(&c.variants, Some("sw")).variant,
            "whisper-large-v3-turbo"
        );
    }

    /// The modal must not blow up when the models dir / config are
    /// absent (fresh machine).
    #[test]
    fn modal_open_is_safe_without_any_state() {
        let m = Modal::open();
        assert_eq!(m.chip, Chip::All);
        assert!(m.search.is_empty());
        assert!(m.language.is_empty(), "no language filter by default");
        // Installed first when there is something to show, else the
        // download catalog.
        assert_eq!(m.tab == Tab::Download, m.files.is_empty());
        // Every listed file is a real `.gguf` basename.
        for f in &m.files {
            assert!(f.ends_with(".gguf"));
        }
    }

    /// The Installed tab narrows to files on disk; Download keeps the
    /// whole catalog so a finished transfer never makes a row vanish.
    #[test]
    fn tabs_split_installed_from_the_catalog() {
        let c = load();
        let small = find("whisper-small").unwrap();
        let files = vec![small.pick.filename.clone()];

        let installed = tab_rows(&c.variants, Tab::Installed, Chip::All, "", "", &files);
        assert_eq!(installed.len(), 1);
        assert_eq!(installed[0].variant, "whisper-small");

        let download = tab_rows(&c.variants, Tab::Download, Chip::All, "", "", &files);
        assert_eq!(download.len(), asr_variant_count());
        assert!(
            download.iter().all(|v| v.is_asr()),
            "VAD / LID / diarization entries must stay out of the library"
        );

        // Search / chip filters still apply inside the Installed tab.
        let miss = tab_rows(&c.variants, Tab::Installed, Chip::All, "qwen", "", &files);
        assert!(miss.is_empty());
    }

    /// The language filter asks "does this model speak X?" — it matches
    /// base codes, so a model advertising only `en-US` answers English.
    #[test]
    fn language_filter_follows_the_catalog() {
        let c = load();
        let ids = |language: &str| {
            tab_rows(&c.variants, Tab::Download, Chip::All, "", language, &[])
                .into_iter()
                .map(|v| v.variant.clone())
                .collect::<Vec<_>>()
        };

        let indonesian = ids("id");
        assert!(
            indonesian.iter().any(|v| v == "qwen3-asr-0.6b"),
            "qwen speaks Indonesian"
        );
        assert!(indonesian.iter().any(|v| v == "whisper-large-v3-turbo"));
        assert!(
            !indonesian.iter().any(|v| v == "parakeet-tdt-0.6b-v2"),
            "English-only model must not match"
        );

        // nemotron advertises `en-US` / `en-GB` only.
        let english = ids("en");
        assert!(english
            .iter()
            .any(|v| v == "nemotron-3.5-asr-streaming-0.6b"));
        assert!(english.iter().any(|v| v == "parakeet-tdt-0.6b-v2"));

        // Swahili: whisper yes, qwen no.
        let swahili = ids("sw");
        assert!(swahili.iter().any(|v| v == "whisper-large-v3-turbo"));
        assert!(!swahili.iter().any(|v| v == "qwen3-asr-0.6b"));

        // Empty filter = every ASR entry (no VAD / LID / diarization).
        assert_eq!(ids("").len(), asr_variant_count());
        assert!(!ids("").iter().any(|v| v == "silero-vad-v6.2"));
        assert!(!ids("").iter().any(|v| v == "lang-id-voxlingua107-ecapa"));
    }
}
