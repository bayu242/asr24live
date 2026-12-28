//! Dev probe — render the pill's three states (recording, transcribing,
//! finished) into one PNG over a checkered backdrop, and print each
//! state's text-ink band so centring can be checked without recording.
//! Text starts at box_left + border(1) + pad_l(14) + icon(9) + gap(8).
use asr24live_core::pill::compute;
use asr24live_core::DaemonState;
use asr24live_wayland::pilldraw::{self, CANVAS_H, CANVAS_W};

fn state(state: &str, kind: &str, text: &str) -> DaemonState {
    DaemonState {
        state: state.into(),
        kind: kind.into(),
        text: text.into(),
        since: 3.2,
    }
}

fn main() {
    let cases = [
        state("recording", "", ""),
        state("transcribing", "", ""),
        state("message", "ok", "satu dua tiga empat lima"),
    ];

    let gap = 24u32;
    let h = cases.len() as u32 * CANVAS_H + (cases.len() as u32 + 1) * gap;
    let mut sheet = tiny_skia::Pixmap::new(CANVAS_W, h).unwrap();
    // A checkered backdrop so both the dark and the light pill show.
    for y in 0..h {
        for x in 0..CANVAS_W {
            let c = if ((x / 16) + (y / 16)) % 2 == 0 {
                200
            } else {
                160
            };
            let i = (y as usize * CANVAS_W as usize + x as usize) * 4;
            let d = &mut sheet.data_mut()[i..i + 4];
            d[0] = c;
            d[1] = c;
            d[2] = c;
            d[3] = 255;
        }
    }

    for (n, st) in cases.iter().enumerate() {
        let mut frame = tiny_skia::Pixmap::new(CANVAS_W, CANVAS_H).unwrap();
        let pill = compute(st, 3.2, true);
        pilldraw::render(&mut frame, pill.as_ref());

        // Diagnostics: the TEXT ink band — white on the dark skins,
        // black on the light one — past the icon slot.
        if let Some(p) = pill.as_ref() {
            let box_left = (0..CANVAS_W)
                .find(|&x| frame.pixel(x, CANVAS_H / 2).unwrap().alpha() > 200)
                .unwrap();
            let text_x = box_left + 34;
            let dark = p.dark;
            let is_text = |x: u32, y: u32| {
                let c = frame.pixel(x, y).unwrap();
                if c.alpha() < 250 {
                    return false;
                }
                if dark {
                    c.red() > 200 && c.green() > 200
                } else {
                    c.red() < 60
                }
            };
            let rows: Vec<u32> = (0..CANVAS_H)
                .filter(|&y| (text_x..CANVAS_W).any(|x| is_text(x, y)))
                .collect();
            let first = *rows.first().expect("text ink");
            let last = *rows.last().expect("text ink");
            println!(
                "{:14} text rows {first}..{last} (mid {:.1}) — line centre 17",
                p.status.split(' ').next().unwrap_or("?"),
                (first + last) as f32 / 2.0
            );
        }

        let y0 = gap + n as u32 * (CANVAS_H + gap);
        for y in 0..CANVAS_H {
            for x in 0..CANVAS_W {
                let s = frame.pixel(x, y).unwrap();
                let i = ((y0 + y) as usize * CANVAS_W as usize + x as usize) * 4;
                let d = &mut sheet.data_mut()[i..i + 4];
                let a = s.alpha() as f32 / 255.0;
                let inv = 1.0 - a;
                d[0] = (s.red() as f32 + d[0] as f32 * inv) as u8;
                d[1] = (s.green() as f32 + d[1] as f32 * inv) as u8;
                d[2] = (s.blue() as f32 + d[2] as f32 * inv) as u8;
                d[3] = 255;
            }
        }
    }

    let out = "/tmp/opencode/pill_preview.png";
    std::fs::write(out, sheet.encode_png().unwrap()).unwrap();
    println!("wrote {out}");
}
