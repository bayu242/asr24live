//! The pill renderer — the same pill the iced HUD draws on X11
//! (`gui/src/hud.rs`), painted with tiny-skia + fontdue so both Wayland
//! overlay tiers (layer-shell, XWayland override-redirect) share one
//! pixel implementation and are identical by construction (plan §5.4).
//!
//! Geometry mirrors `gui/src/hud.rs` verbatim: canvas 420×48 with the
//! pill hugging the **top-right** corner, padding (L14 T8 R18 B8),
//! icon→text spacing 8 px, status 13 px / dot 14 px Ubuntu, the two
//! Python skins — dark `rgba(0,0,0,238)` with a white 36-alpha border,
//! light white with `#d9d9d9` — on a rounded rectangle (r12, like the
//! app's cards; the Qt-era 999-px stadium read as an ellipse).
//! Icons are drawn as shapes (dot/check/warn/cross) rather than glyphs
//! so no font-fallback surprises exist off the X11 path.

use asr24live_core::pill::{Pill, PillIcon, Rgb8};

/// Canvas size — the X11 HUD window's fixed size (`hud::WINDOW_WIDTH`).
pub const CANVAS_W: u32 = 420;
pub const CANVAS_H: u32 = 48;

/// Pill metrics mirrored from `gui/src/hud.rs` (Python's Qt layout).
const PAD_L: f32 = 14.0;
const PAD_T: f32 = 8.0;
const PAD_R: f32 = 18.0;
const PAD_B: f32 = 8.0;
const SPACING: f32 = 8.0;
const STATUS_PX: f32 = 13.0;
const BORDER: f32 = 1.0;
/// Pill height: padding + one line + padding + both borders.
const PILL_H: f32 = PAD_T + 16.0 + PAD_B + 2.0 * BORDER;
/// Corner radius of the rounded-rectangle background — r12, the app's
/// card language (widgets.rs); replaces the Qt-era 999-px stadium.
const CORNER_R: f32 = 12.0;

/// The embedded Ubuntu faces — vendored at the repo root
/// (`assets/fonts/`, Ubuntu Font Licence; see packaging/copyright), the
/// same convention as `gui/src/theme.rs`.
const UBUNTU_M: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/fonts/Ubuntu-M.ttf"
));
const UBUNTU_B: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/fonts/Ubuntu-B.ttf"
));

/// Append a rounded rectangle to `path`. tiny-skia 0.11 ships no
/// built-in rounded rect, so the four corners are cubic Béziers with
/// the circle-approximation constant (k = 4/3·(√2−1) ≈ 0.5523).
fn push_rounded_rect(path: &mut tiny_skia::PathBuilder, rect: tiny_skia::Rect, r: f32) {
    let (l, t) = (rect.left(), rect.top());
    let (rt, b) = (rect.right(), rect.bottom());
    // Clamp to half the shorter side so narrow pills stay valid.
    let r = r.min((rt - l) / 2.0).min((b - t) / 2.0);
    let k = r * 0.552_284_7;
    path.move_to(l + r, t);
    path.line_to(rt - r, t);
    path.cubic_to(rt - r + k, t, rt, t + r - k, rt, t + r);
    path.line_to(rt, b - r);
    path.cubic_to(rt, b - r + k, rt - r + k, b, rt - r, b);
    path.line_to(l + r, b);
    path.cubic_to(l + r - k, b, l, b - r + k, l, b - r);
    path.line_to(l, t + r);
    path.cubic_to(l, t + r - k, l + r - k, t, l + r, t);
    path.close();
}

/// Draw `pill` (or nothing, for a fully transparent frame) into the
/// canvas, anchored top-right. Cheap enough to run at the 150 ms state
/// poll cadence.
pub fn render(canvas: &mut tiny_skia::Pixmap, pill: Option<&Pill>) {
    canvas.fill(tiny_skia::Color::TRANSPARENT);
    let Some(pill) = pill else { return };

    let font = match font(pill.bold) {
        Some(f) => f,
        None => return, // no faces (headless build box) — nothing to draw
    };

    let text_w = text_width(font, STATUS_PX, &pill.status);
    let pill_w = BORDER + PAD_L + icon_w(pill.icon) + SPACING + text_w + PAD_R + BORDER;
    let x0 = CANVAS_W as f32 - pill_w;
    let y0 = 0.0;

    // --- background + border (both skins, r12 rounded rectangle)
    let rect = tiny_skia::Rect::from_xywh(x0, y0, pill_w, PILL_H).expect("non-empty");
    let mut path = tiny_skia::PathBuilder::new();
    push_rounded_rect(&mut path, rect, CORNER_R);
    let shape = path.finish().unwrap();
    let mut bg = tiny_skia::Paint {
        anti_alias: true,
        ..Default::default()
    };
    bg.set_color(color(
        if pill.dark {
            Rgb8 { r: 0, g: 0, b: 0 }
        } else {
            Rgb8 {
                r: 255,
                g: 255,
                b: 255,
            }
        },
        alpha(if pill.dark { 238 } else { 255 }),
    ));
    canvas.fill_path(
        &shape,
        &bg,
        tiny_skia::FillRule::Winding,
        tiny_skia::Transform::identity(),
        None,
    );
    let mut stroke = tiny_skia::Paint {
        anti_alias: true,
        ..Default::default()
    };
    stroke.set_color(color(
        if pill.dark {
            Rgb8 {
                r: 255,
                g: 255,
                b: 255,
            }
        } else {
            Rgb8 {
                r: 0xd9,
                g: 0xd9,
                b: 0xd9,
            }
        },
        alpha(if pill.dark { 36 } else { 255 }),
    ));
    canvas.stroke_path(
        &shape,
        &stroke,
        &tiny_skia::Stroke {
            width: BORDER,
            ..Default::default()
        },
        tiny_skia::Transform::identity(),
        None,
    );

    // --- icon, then text, both vertically centred in the line.
    let icon_color = color(pill.icon_color, alpha(255));
    let icon_x = x0 + BORDER + PAD_L;
    let center_y = y0 + BORDER + PAD_T + 8.0; // middle of the 16-px line
    draw_icon(canvas, pill.icon, icon_x, center_y, icon_color);

    let text_x = icon_x + icon_w(pill.icon) + SPACING;
    let text_color = if pill.dark {
        color(
            Rgb8 {
                r: 255,
                g: 255,
                b: 255,
            },
            alpha(255),
        )
    } else {
        color(Rgb8 { r: 0, g: 0, b: 0 }, alpha(255))
    };
    draw_text(
        canvas,
        font,
        STATUS_PX,
        text_x,
        center_y,
        text_color,
        &pill.status,
    );
}

fn alpha(a: u8) -> f32 {
    a as f32 / 255.0
}

fn color(c: Rgb8, a: f32) -> tiny_skia::Color {
    tiny_skia::Color::from_rgba(
        c.r as f32 / 255.0,
        c.g as f32 / 255.0,
        c.b as f32 / 255.0,
        a,
    )
    .expect("in-range")
}

fn font(bold: bool) -> Option<&'static fontdue::Font> {
    // The faces are static and fontdue parsing is deterministic —
    // parse once per process, per weight.
    use std::sync::OnceLock;
    static NORMAL: OnceLock<fontdue::Font> = OnceLock::new();
    static BOLD: OnceLock<fontdue::Font> = OnceLock::new();
    let lock = if bold { &BOLD } else { &NORMAL };
    Some(lock.get_or_init(|| {
        fontdue::Font::from_bytes(
            if bold { UBUNTU_B } else { UBUNTU_M },
            fontdue::FontSettings::default(),
        )
        .expect("static Ubuntu face parses")
    }))
}

// --- icon shapes -----------------------------------------------------------

/// Advance width of the icon slot.
fn icon_w(icon: PillIcon) -> f32 {
    match icon {
        PillIcon::Dot => 9.0,
        _ => 12.0,
    }
}

fn draw_icon(
    canvas: &mut tiny_skia::Pixmap,
    icon: PillIcon,
    x: f32,
    center_y: f32,
    color: tiny_skia::Color,
) {
    let mut paint = tiny_skia::Paint {
        anti_alias: true,
        ..Default::default()
    };
    paint.set_color(color);
    match icon {
        PillIcon::Dot => {
            let d = icon_w(PillIcon::Dot);
            let rect = tiny_skia::Rect::from_xywh(x, center_y - d / 2.0, d, d).expect("non-empty");
            let mut pb = tiny_skia::PathBuilder::new();
            pb.push_oval(rect);
            canvas.fill_path(
                &pb.finish().unwrap(),
                &paint,
                tiny_skia::FillRule::Winding,
                tiny_skia::Transform::identity(),
                None,
            );
        }
        PillIcon::Check | PillIcon::Cross => {
            let s = icon_w(icon) / 2.0;
            let (a, b): ((f32, f32), (f32, f32)) = if icon == PillIcon::Check {
                ((x, center_y - 1.0), (x + s, center_y + s - 2.0))
            } else {
                ((x, center_y - s), (x + 2.0 * s, center_y + s))
            };
            let mut pb = tiny_skia::PathBuilder::new();
            pb.move_to(a.0, a.1);
            if icon == PillIcon::Check {
                // down-right, then up-right — a ✓.
                pb.line_to(a.0 + s * 0.45, a.1 + s * 0.9);
                pb.line_to(b.0 + s * 0.8, b.1 - s * 1.3);
            } else {
                // an ✖.
                pb.line_to(b.0, b.1);
                pb.move_to(b.0, a.1);
                pb.line_to(a.0, b.1);
            }
            canvas.stroke_path(
                &pb.finish().unwrap(),
                &paint,
                &tiny_skia::Stroke {
                    width: 2.0,
                    line_cap: tiny_skia::LineCap::Round,
                    ..Default::default()
                },
                tiny_skia::Transform::identity(),
                None,
            );
        }
        PillIcon::Warn => {
            let w = icon_w(icon);
            let h = w;
            let mut pb = tiny_skia::PathBuilder::new();
            pb.move_to(x + w / 2.0, center_y - h / 2.0);
            pb.line_to(x + w, center_y + h / 2.0);
            pb.line_to(x, center_y + h / 2.0);
            pb.close();
            canvas.stroke_path(
                &pb.finish().unwrap(),
                &paint,
                &tiny_skia::Stroke {
                    width: 2.0,
                    line_join: tiny_skia::LineJoin::Round,
                    ..Default::default()
                },
                tiny_skia::Transform::identity(),
                None,
            );
        }
    }
}

// --- text ------------------------------------------------------------------

fn text_width(font: &fontdue::Font, px: f32, text: &str) -> f32 {
    text.chars()
        .map(|ch| font.rasterize(ch, px).0.advance_width)
        .sum::<f32>()
        .max(0.0)
}

/// Rasterize `text` at `px`, centred vertically on `center_y`, left
/// edge at `x`.
///
/// fontdue's metric conventions, honoured here (both were previously
/// misread, which put every glyph a full glyph-height below the
/// baseline — differently per glyph — and made the text wavy):
///
/// - `Metrics::ymin` is the bitmap's **bottom** edge in up-positive
///   units (negative = below the baseline), so the top edge to blit
///   from is `baseline − ymin − height`.
/// - `HorizontalLineMetrics::descent` is **negative** (below the
///   baseline), so the baseline that centres the ascent↔descent line
///   on `center_y` is `center_y + (ascent − descent) / 2`.
///
/// Glyph origins round to whole pixels — fractional placement made
/// stem weights uneven.
fn draw_text(
    canvas: &mut tiny_skia::Pixmap,
    font: &fontdue::Font,
    px: f32,
    x: f32,
    center_y: f32,
    color: tiny_skia::Color,
    text: &str,
) {
    let metrics = font
        .horizontal_line_metrics(px)
        .expect("valid size for static face");
    // Centre the ascent↔descent line on `center_y`, then drop to the
    // baseline (descent is negative — below the baseline).
    let baseline = (center_y + (metrics.ascent - metrics.descent) / 2.0).round() as i32;

    let mut pen_x = x;
    for ch in text.chars() {
        let (m, bitmap) = font.rasterize(ch, px);
        // Left edge at the pen; top edge one bitmap-height above the
        // bottom edge. Rounding keeps stems on the pixel grid.
        let gx = (pen_x + m.xmin as f32).round() as i32;
        let gy = baseline - m.ymin - m.height as i32;
        let (cr, cg, cb) = (color.red(), color.green(), color.blue());
        for (i, coverage) in bitmap.iter().enumerate() {
            if *coverage == 0 {
                continue;
            }
            let dx = i % m.width;
            let dy = i / m.width;
            let px_x = gx + dx as i32;
            let px_y = gy + dy as i32;
            if px_x < 0 || px_y < 0 || px_x >= CANVAS_W as i32 || px_y >= CANVAS_H as i32 {
                continue;
            }
            // Premultiplied-over: src is the glyph colour scaled by its
            // coverage, dst stays premultiplied (the pill background).
            let a = *coverage as f32 / 255.0;
            let inv = 1.0 - a;
            let idx = (px_y as usize * CANVAS_W as usize + px_x as usize) * 4;
            let d = &mut canvas.data_mut()[idx..idx + 4];
            d[0] = (cr * a * 255.0 + d[0] as f32 * inv).round() as u8;
            d[1] = (cg * a * 255.0 + d[1] as f32 * inv).round() as u8;
            d[2] = (cb * a * 255.0 + d[2] as f32 * inv).round() as u8;
            d[3] = (a * 255.0 + d[3] as f32 * inv).round() as u8;
        }
        pen_x += m.advance_width;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use asr24live_core::pill::compute;
    use asr24live_core::DaemonState;

    fn pill(status: &str, dark: bool, icon: PillIcon) -> Pill {
        Pill {
            dark,
            status: status.into(),
            icon,
            icon_color: Rgb8 {
                r: 255,
                g: 0,
                b: 52,
            },
            bold: dark,
        }
    }

    fn opaque(p: &tiny_skia::Pixmap, x: u32, y: u32) -> bool {
        p.pixel(x, y).map(|c| c.alpha() > 229).unwrap_or(false)
    }

    #[test]
    fn background_is_a_rounded_rectangle_not_an_ellipse() {
        let mut canvas = tiny_skia::Pixmap::new(CANVAS_W, CANVAS_H).unwrap();
        render(&mut canvas, Some(&pill("REC 00:03.2", true, PillIcon::Dot)));

        // The pill hugs the canvas's top-right corner; find its left
        // edge on the vertical middle line.
        let mid = CANVAS_H / 2;
        let x0 = (0..CANVAS_W)
            .find(|&x| opaque(&canvas, x, mid))
            .expect("pill");

        // The rectangle's very corner is cut away by the r12 arc…
        assert!(!opaque(&canvas, x0, 0), "the corner must be rounded away");
        // …but the top edge runs straight past the corner arc — the
        // old 999-px stadium (an ellipse) is transparent everywhere
        // along it.
        assert!(
            opaque(&canvas, x0 + CORNER_R as u32 + 4, 0),
            "the top edge must be straight past the corner"
        );
    }

    /// Bright ink = the white status text (the dark background and the
    /// 36-alpha border stay far below; the icon sits left of the scan
    /// area).
    fn bright(p: &tiny_skia::Pixmap, x: u32, y: u32) -> bool {
        p.pixel(x, y)
            .map(|c| c.red() > 200 && c.alpha() > 250)
            .unwrap_or(false)
    }

    #[test]
    fn text_sits_centred_on_the_line_not_below_it() {
        let mut canvas = tiny_skia::Pixmap::new(CANVAS_W, CANVAS_H).unwrap();
        render(&mut canvas, Some(&pill("REC 00:03.2", true, PillIcon::Dot)));

        // The text column starts past the icon slot.
        let text_x = (BORDER + PAD_L + icon_w(PillIcon::Dot) + SPACING) as u32 + 6;
        let rows: Vec<u32> = (0..CANVAS_H)
            .filter(|&y| (text_x..CANVAS_W).any(|x| bright(&canvas, x, y)))
            .collect();
        assert!(!rows.is_empty(), "the status text must render");

        // All ink strictly inside the pill's box…
        assert!(*rows.first().unwrap() > 1, "ink spills above the pill");
        assert!(
            *rows.last().unwrap() < PILL_H as u32 - 1,
            "ink spills below the pill"
        );
        // …and centred on the 16-px line (center_y = border + pad_t +
        // 8). Typographic centring leaves an all-caps string a couple
        // of pixels below the geometric middle — the old bug was ~10.
        let center_y = BORDER + PAD_T + 8.0;
        let ink_mid = (*rows.first().unwrap() + *rows.last().unwrap()) as f32 / 2.0;
        assert!(
            (ink_mid - center_y).abs() <= 3.0,
            "ink mid {ink_mid} vs line centre {center_y}"
        );

        // And no glyph wanders: a 13-px line's ink spans few rows (the
        // old `baseline + ymin` placement dropped each glyph a full
        // glyph-height, differently per glyph — wavy).
        let span = rows.last().unwrap() - rows.first().unwrap();
        assert!(
            span <= 12,
            "a 13-px line's ink must span ≤ 12 rows, spans {span}"
        );
    }

    #[test]
    fn empty_frame_is_fully_transparent() {
        let mut canvas = tiny_skia::Pixmap::new(CANVAS_W, CANVAS_H).unwrap();
        render(&mut canvas, None);
        for y in 0..CANVAS_H {
            for x in 0..CANVAS_W {
                assert_eq!(canvas.pixel(x, y).unwrap().alpha(), 0u8);
            }
        }
    }

    #[test]
    fn pill_hugs_the_top_right_and_is_transparent_outside() {
        let mut canvas = tiny_skia::Pixmap::new(CANVAS_W, CANVAS_H).unwrap();
        let p = pill("REC 00:12.3", true, PillIcon::Dot);
        render(&mut canvas, Some(&p));

        // Left of the pill: transparent (canvas slack).
        assert!(!opaque(&canvas, 5, 10));
        assert!(!opaque(&canvas, 100, 10));
        // Inside the pill: opaque dark background.
        assert!(opaque(&canvas, CANVAS_W - 60, 10));
        assert!(opaque(&canvas, CANVAS_W - 100, 25));
        // Rounded ends: the pill's top-left corner pixel is transparent.
        let pill_left = CANVAS_W as f32 - (BORDER + PAD_L + 9.0 + SPACING + 130.0 + PAD_R + BORDER);
        assert!(!opaque(&canvas, pill_left as u32 + 1, 1));
        assert!(!opaque(&canvas, CANVAS_W - 2, CANVAS_H - 2));
    }

    #[test]
    fn pill_grows_with_its_text_and_blinks_via_color() {
        let mut short = tiny_skia::Pixmap::new(CANVAS_W, CANVAS_H).unwrap();
        let mut long = tiny_skia::Pixmap::new(CANVAS_W, CANVAS_H).unwrap();
        render(&mut short, Some(&pill("ok", false, PillIcon::Check)));
        render(
            &mut long,
            Some(&pill("a much longer status line", false, PillIcon::Check)),
        );

        let leftmost = |p: &tiny_skia::Pixmap| {
            (0..CANVAS_W)
                .find(|x| (0..CANVAS_H).any(|y| p.pixel(*x, y).unwrap().alpha() > 128))
                .expect("ink somewhere")
        };
        assert!(
            leftmost(&long) < leftmost(&short),
            "longer text → wider pill"
        );

        // The blink: same frame, different dot colour.
        let state = DaemonState {
            state: "recording".into(),
            kind: String::new(),
            text: String::new(),
            since: 0.0,
        };
        let mut on = tiny_skia::Pixmap::new(CANVAS_W, CANVAS_H).unwrap();
        let mut off = tiny_skia::Pixmap::new(CANVAS_W, CANVAS_H).unwrap();
        render(&mut on, compute(&state, 1.0, true).as_ref());
        render(&mut off, compute(&state, 1.0, false).as_ref());
        assert_ne!(on.data(), off.data());
    }
}
