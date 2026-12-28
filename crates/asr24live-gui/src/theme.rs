//! Design tokens and widget styles for the GUI — straight from the fig
//! (page 🖥 UI with logo) and Python's QSS (`gui.py:42-115`).
//!
//! Typeface: **Ubuntu** (the design's system-ui substitute). iced's
//! `FontSystem` only knows fonts embedded at startup, so the three
//! static weights are vendored in the repo (`assets/fonts/`) and
//! compiled in — they are free to redistribute (Ubuntu Font License)
//! and travel with the binary, so neither the build machine nor a
//! target machine needs a font package installed.

use iced::font::Weight;
use iced::widget::{button, checkbox, container, pick_list, text_input};
use iced::{Border, Color, Font, Shadow};

// ---------------------------------------------------------------- colours

pub const INK: Color = Color::from_rgb8(0x00, 0x00, 0x00);
pub const ON_INK: Color = Color::from_rgb8(0xff, 0xff, 0xff);
pub const CANVAS: Color = Color::from_rgb8(0xff, 0xff, 0xff);
pub const SOFT: Color = Color::from_rgb8(0xf5, 0xf5, 0xf5);
pub const HAIRLINE: Color = Color::from_rgb8(0xd9, 0xd9, 0xd9);
pub const SECONDARY: Color = Color::from_rgb8(0x42, 0x42, 0x42);
pub const MUTED: Color = Color::from_rgb8(0x99, 0x99, 0x99);
pub const LINK: Color = Color::from_rgb8(0x00, 0x95, 0xf6);
pub const LINK_HOVER: Color = Color::from_rgb8(0x00, 0x77, 0xcc);
/// Input focus ring (Python's QSS `#1877f2`).
pub const FOCUS: Color = Color::from_rgb8(0x18, 0x77, 0xf2);
/// The brand lime — hotkey hint chip and the logo tile.
pub const LIME: Color = Color::from_rgb8(0xc6, 0xf4, 0x32);
pub const RED: Color = Color::from_rgb8(0xff, 0x00, 0x34);

// ------------------------------------------------------------------ fonts

/// The embedded Ubuntu faces — vendored at the repo root
/// (`assets/fonts/`, Ubuntu Font Licence; see packaging/copyright) so
/// the build needs no system font package.
const UBUNTU_R: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/fonts/Ubuntu-R.ttf"
));
const UBUNTU_M: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/fonts/Ubuntu-M.ttf"
));
const UBUNTU_B: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/fonts/Ubuntu-B.ttf"
));

/// The three font bytes handed to `iced::Settings::fonts`.
pub fn font_bytes() -> Vec<&'static [u8]> {
    vec![UBUNTU_R, UBUNTU_M, UBUNTU_B]
}

pub const REG: Font = Font::with_name("Ubuntu");
pub const MED: Font = Font {
    weight: Weight::Medium,
    ..Font::with_name("Ubuntu")
};
pub const BOLD: Font = Font {
    weight: Weight::Bold,
    ..Font::with_name("Ubuntu")
};

// --------------------------------------------------------------- buttons

fn border(color: Color, radius: f32) -> Border {
    Border {
        color,
        width: 1.0,
        radius: radius.into(),
    }
}

/// Black primary button (fig: Stop daemon / Save & restart daemon /
/// Record 3 s and transcribe) — r10, padding 12/20, Medium 15.
pub fn primary(_theme: &iced::Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered => Color::from_rgb8(0x1f, 0x1f, 0x1f),
        button::Status::Pressed => Color::from_rgb8(0x33, 0x33, 0x33),
        button::Status::Disabled => Color::from_rgb8(0x99, 0x99, 0x99),
        button::Status::Active => INK,
    };
    button::Style {
        background: Some(iced::Background::Color(bg)),
        text_color: ON_INK,
        border: border(Color::TRANSPARENT, 10.0),
        shadow: Shadow::default(),
        snap: false,
    }
}

/// White outline button (fig: Save & restart / Save settings / Mic test
/// / Open transcripts) — r10, hairline border.
pub fn outline(_theme: &iced::Theme, status: button::Status) -> button::Style {
    let (bg, fg, line) = match status {
        button::Status::Hovered => (Color::from_rgb8(0xfa, 0xfa, 0xfa), INK, HAIRLINE),
        button::Status::Pressed => (SOFT, INK, HAIRLINE),
        button::Status::Disabled => (CANVAS, MUTED, HAIRLINE),
        button::Status::Active => (CANVAS, INK, HAIRLINE),
    };
    button::Style {
        background: Some(iced::Background::Color(bg)),
        text_color: fg,
        border: border(line, 10.0),
        shadow: Shadow::default(),
        snap: false,
    }
}

/// Blue text link button (Refresh / Manage… / nav) — no chrome.
pub fn link(_theme: &iced::Theme, status: button::Status) -> button::Style {
    let fg = match status {
        button::Status::Hovered => LINK_HOVER,
        button::Status::Pressed => Color::from_rgb8(0x00, 0x5f, 0xa3),
        _ => LINK,
    };
    button::Style {
        background: None,
        text_color: fg,
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 0.0.into(),
        },
        shadow: Shadow::default(),
        snap: false,
    }
}

// ------------------------------------------------------------- containers

/// The white field box (fig `Field`: white, hairline, r10).
pub fn field_box(_theme: &iced::Theme) -> container::Style {
    container::Style {
        background: Some(iced::Background::Color(CANVAS)),
        border: border(HAIRLINE, 10.0),
        text_color: None,
        shadow: Shadow::default(),
        snap: false,
    }
}

/// Soft grey card (hero / status card / mic-test panel): `#F5F5F5`,
/// radius supplied per fig node (16).
pub fn soft_card(radius: f32) -> impl Fn(&iced::Theme) -> container::Style {
    move |_theme| container::Style {
        background: Some(iced::Background::Color(SOFT)),
        border: border(Color::TRANSPARENT, radius),
        text_color: None,
        shadow: Shadow::default(),
        snap: false,
    }
}

/// Bordered white card (transcript rows): hairline, r12.
pub fn row_card(_theme: &iced::Theme) -> container::Style {
    container::Style {
        background: Some(iced::Background::Color(CANVAS)),
        border: border(HAIRLINE, 12.0),
        text_color: None,
        shadow: Shadow::default(),
        snap: false,
    }
}

/// The lime hotkey-hint chip (r8, padding set by the caller).
pub fn hint_chip(_theme: &iced::Theme) -> container::Style {
    container::Style {
        background: Some(iced::Background::Color(LIME)),
        border: border(Color::TRANSPARENT, 8.0),
        text_color: None,
        shadow: Shadow::default(),
        snap: false,
    }
}

/// The header status pill (r999, `#F5F5F5`).
pub fn pill(running: bool) -> impl Fn(&iced::Theme) -> container::Style {
    move |_theme| container::Style {
        background: Some(iced::Background::Color(SOFT)),
        border: if running {
            Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 999.0.into(),
            }
        } else {
            border(HAIRLINE, 999.0)
        },
        text_color: None,
        shadow: Shadow::default(),
        snap: false,
    }
}

/// The 8×8 status dot.
pub fn dot(color: Color) -> impl Fn(&iced::Theme) -> container::Style {
    move |_theme| container::Style {
        background: Some(iced::Background::Color(color)),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 999.0.into(),
        },
        text_color: None,
        shadow: Shadow::default(),
        snap: false,
    }
}

/// Dialog scrim: 40 % black over the screen.
pub fn scrim(_theme: &iced::Theme) -> container::Style {
    container::Style {
        background: Some(iced::Background::Color(Color::from_rgba8(0, 0, 0, 0.4))),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 0.0.into(),
        },
        text_color: None,
        shadow: Shadow::default(),
        snap: false,
    }
}

/// The message-dialog box (white, r16).
pub fn dialog_box(_theme: &iced::Theme) -> container::Style {
    container::Style {
        background: Some(iced::Background::Color(CANVAS)),
        border: border(HAIRLINE, 16.0),
        text_color: None,
        shadow: Shadow::default(),
        snap: false,
    }
}

// ------------------------------------------------- Phase 8: model library

/// The Model-library modal (fig `Modal — Model library`: white, r20,
/// drop shadow 0/12/40 at 20 % black — no hairline).
pub fn modal_box(_theme: &iced::Theme) -> container::Style {
    container::Style {
        background: Some(iced::Background::Color(CANVAS)),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 20.0.into(),
        },
        text_color: None,
        shadow: Shadow {
            color: Color::from_rgba8(0, 0, 0, 0.2),
            offset: iced::Vector::new(0.0, 12.0),
            blur_radius: 40.0,
        },
        snap: false,
    }
}

/// The confirm-delete prompt box (fig `Prompt — Confirm delete`: white,
/// r16, padding 24, gap 16).
pub fn prompt_box(_theme: &iced::Theme) -> container::Style {
    dialog_box(_theme)
}

/// Size-chip, selected (fig: black fill, white label, r999, pad 6/14).
pub fn chip_on(_theme: &iced::Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered => Color::from_rgb8(0x1f, 0x1f, 0x1f),
        button::Status::Pressed => Color::from_rgb8(0x33, 0x33, 0x33),
        _ => INK,
    };
    button::Style {
        background: Some(iced::Background::Color(bg)),
        text_color: ON_INK,
        border: border(Color::TRANSPARENT, 999.0),
        shadow: Shadow::default(),
        snap: false,
    }
}

/// Size-chip, unselected (fig: white, hairline, r999).
pub fn chip_off(_theme: &iced::Theme, status: button::Status) -> button::Style {
    let (bg, fg, line) = match status {
        button::Status::Hovered => (Color::from_rgb8(0xfa, 0xfa, 0xfa), SECONDARY, HAIRLINE),
        button::Status::Pressed => (SOFT, SECONDARY, HAIRLINE),
        _ => (CANVAS, SECONDARY, HAIRLINE),
    };
    button::Style {
        background: Some(iced::Background::Color(bg)),
        text_color: fg,
        border: border(line, 999.0),
        shadow: Shadow::default(),
        snap: false,
    }
}

/// The search field (fig `Search`: `#FAFAFA`, hairline, r10, pad 10/14).
pub fn search_input(_theme: &iced::Theme, _status: text_input::Status) -> text_input::Style {
    text_input::Style {
        background: iced::Background::Color(Color::from_rgb8(0xfa, 0xfa, 0xfa)),
        border: border(HAIRLINE, 10.0),
        icon: MUTED,
        placeholder: MUTED,
        value: SECONDARY,
        selection: Color::from_rgba8(0x00, 0x95, 0xf6, 0.25),
    }
}

/// The Model-library language filter — a pick-list dressed like the
/// modal's search field (`#FAFAFA`, hairline, r10), so the two read as
/// one filter bar.
pub fn filter_pick(_theme: &iced::Theme, _status: pick_list::Status) -> pick_list::Style {
    pick_list::Style {
        text_color: SECONDARY,
        placeholder_color: MUTED,
        handle_color: MUTED,
        background: iced::Background::Color(Color::from_rgb8(0xfa, 0xfa, 0xfa)),
        border: border(HAIRLINE, 10.0),
    }
}

/// The lime **Download** action (fig `Action`: lime, r8, pad 7/16).
pub fn lime(_theme: &iced::Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered => Color::from_rgb8(0xb8, 0xe6, 0x2a),
        button::Status::Pressed => Color::from_rgb8(0xa8, 0xd6, 0x26),
        button::Status::Disabled => Color::from_rgb8(0xe6, 0xf7, 0xb0),
        _ => LIME,
    };
    button::Style {
        background: Some(iced::Background::Color(bg)),
        text_color: INK,
        border: border(Color::TRANSPARENT, 8.0),
        shadow: Shadow::default(),
        snap: false,
    }
}

/// The white **Use** action (fig: white, hairline, r8, pad 7/16).
pub fn use_btn(_theme: &iced::Theme, status: button::Status) -> button::Style {
    let (bg, fg, line) = match status {
        button::Status::Hovered => (Color::from_rgb8(0xfa, 0xfa, 0xfa), INK, HAIRLINE),
        button::Status::Pressed => (SOFT, INK, HAIRLINE),
        button::Status::Disabled => (CANVAS, MUTED, HAIRLINE),
        _ => (CANVAS, INK, HAIRLINE),
    };
    button::Style {
        background: Some(iced::Background::Color(bg)),
        text_color: fg,
        border: border(line, 8.0),
        shadow: Shadow::default(),
        snap: false,
    }
}

/// The red **Delete** button in the confirm prompt (fig `Btn delete`:
/// `#FF0034`, white label, r10, pad 10/18).
pub fn danger(_theme: &iced::Theme, status: button::Status) -> button::Style {
    let (bg, fg) = match status {
        button::Status::Hovered => (Color::from_rgb8(0xe6, 0x00, 0x2e), ON_INK),
        button::Status::Pressed => (Color::from_rgb8(0xcc, 0x00, 0x29), ON_INK),
        // In use → the button is refused (guard), so it reads as off.
        button::Status::Disabled => (Color::from_rgb8(0xf2, 0xb8, 0xc5), ON_INK),
        _ => (RED, ON_INK),
    };
    button::Style {
        background: Some(iced::Background::Color(bg)),
        text_color: fg,
        border: border(Color::TRANSPARENT, 10.0),
        shadow: Shadow::default(),
        snap: false,
    }
}

/// The red **Delete** text link in a row (fig: `#FF0034`, Medium 12).
pub fn danger_link(_theme: &iced::Theme, status: button::Status) -> button::Style {
    let fg = match status {
        button::Status::Hovered => Color::from_rgb8(0xd4, 0x00, 0x2a),
        button::Status::Pressed => Color::from_rgb8(0xa8, 0x00, 0x21),
        _ => RED,
    };
    button::Style {
        background: None,
        text_color: fg,
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 0.0.into(),
        },
        shadow: Shadow::default(),
        snap: false,
    }
}

/// Chrome-less grey text button (the modal's ✕ and the progress
/// **Cancel** — fig: `#999999`, no chrome).
pub fn muted_btn(_theme: &iced::Theme, status: button::Status) -> button::Style {
    let fg = match status {
        button::Status::Hovered => SECONDARY,
        button::Status::Pressed => INK,
        _ => MUTED,
    };
    button::Style {
        background: None,
        text_color: fg,
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 0.0.into(),
        },
        shadow: Shadow::default(),
        snap: false,
    }
}

/// The download progress bar (fig `Track`/`Bar`: `#EDEDED` track, lime
/// fill, 6 px tall, r3).
pub fn lime_progress(_theme: &iced::Theme) -> iced::widget::progress_bar::Style {
    iced::widget::progress_bar::Style {
        background: iced::Background::Color(Color::from_rgb8(0xed, 0xed, 0xed)),
        bar: iced::Background::Color(LIME),
        border: border(Color::TRANSPARENT, 3.0),
    }
}

// ---------------------------------------------------------- form widgets

/// Bare text input for sitting *inside* a [`field_box`] — no chrome of
/// its own, so the box owns the border (the focus ring moves to the box
/// cursor instead: iced exposes no per-input focus callback).
pub fn bare_input(_theme: &iced::Theme, _status: text_input::Status) -> text_input::Style {
    text_input::Style {
        background: iced::Background::Color(Color::TRANSPARENT),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 0.0.into(),
        },
        icon: MUTED,
        placeholder: MUTED,
        value: SECONDARY,
        selection: Color::from_rgba8(0x00, 0x95, 0xf6, 0.25),
    }
}

/// Pick-list matching the field box (white, hairline, r10, 15 px).
pub fn field_pick(_theme: &iced::Theme, _status: pick_list::Status) -> pick_list::Style {
    pick_list::Style {
        text_color: SECONDARY,
        placeholder_color: MUTED,
        handle_color: MUTED,
        background: iced::Background::Color(Color::TRANSPARENT),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 0.0.into(),
        },
    }
}

/// The pick-list popup.
pub fn pick_menu(_theme: &iced::Theme) -> iced::widget::overlay::menu::Style {
    iced::widget::overlay::menu::Style {
        background: iced::Background::Color(CANVAS),
        border: border(HAIRLINE, 10.0),
        text_color: SECONDARY,
        selected_text_color: ON_INK,
        selected_background: iced::Background::Color(INK),
        shadow: Shadow {
            color: Color::from_rgba8(0, 0, 0, 0.18),
            offset: iced::Vector::new(0.0, 4.0),
            blur_radius: 12.0,
        },
    }
}

/// 16×16 round checkbox (fig: black + white ✓ when on, white + hairline
/// when off).
pub fn check(_theme: &iced::Theme, status: checkbox::Status) -> checkbox::Style {
    let checked = match status {
        checkbox::Status::Active { is_checked }
        | checkbox::Status::Hovered { is_checked }
        | checkbox::Status::Disabled { is_checked } => is_checked,
    };
    checkbox::Style {
        background: iced::Background::Color(if checked { INK } else { CANVAS }),
        icon_color: ON_INK,
        border: if checked {
            border(INK, 999.0)
        } else {
            border(HAIRLINE, 999.0)
        },
        text_color: None,
    }
}

/// Helper: the standard fig field height (39 px) via text size 15.
pub const FIELD_TEXT: f32 = 15.0;
pub const SMALL_TEXT: f32 = 13.0;
pub const META_TEXT: f32 = 12.0;

/// Padding conversions used across the fig (`[top/bottom, left/right]`).
pub fn pad_btn() -> iced::Padding {
    iced::Padding::from([12.0, 20.0])
}
pub fn pad_field() -> iced::Padding {
    iced::Padding::from([10.0, 14.0])
}

/// Icon image handle, built once (re-creating per frame would re-decode
/// the PNG).
pub fn logo_handle() -> iced::widget::image::Handle {
    use std::sync::OnceLock;
    static HANDLE: OnceLock<iced::widget::image::Handle> = OnceLock::new();
    HANDLE
        .get_or_init(|| {
            iced::widget::image::Handle::from_bytes(
                include_bytes!("../../../assets/icon-256.png").to_vec(),
            )
        })
        .clone()
}

/// The window/taskbar icon (Phase 6 assets).
pub fn window_icon() -> Option<iced::window::Icon> {
    iced::window::icon::from_file_data(include_bytes!("../../../assets/icon-256.png"), None).ok()
}
