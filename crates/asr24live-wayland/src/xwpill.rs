//! Overlay tier 2 — the XWayland override-redirect pill (plan §5.4,
//! decision §8 Q1).
//!
//! GNOME/Mutter refuses `wlr-layer-shell`, so the pill rides XWayland
//! as an **override-redirect** window: the WM never manages it — the
//! client owns placement, it stacks above normal windows, appears in
//! no taskbar/Alt-Tab, and **cannot take focus** (typing targets keep
//! their focus, so injected text lands where the user was typing).
//! Same UX as the native X11 HUD; fono's shipped GNOME solution.
//!
//! Rendering shares [`crate::pilldraw`]; the pixels take one swizzle
//! (tiny-skia RGBA → X 32-bit ZPixmap BGRA) and ride `PutImage` — the
//! pill is 420×48, so a full-frame copy per redraw is nothing.

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use asr24live_core::pill::Pill;
use x11rb::connection::Connection as _;
use x11rb::protocol::xproto::{
    ColormapAlloc, ConnectionExt as _, CreateGCAux, CreateWindowAux, ImageFormat, VisualClass,
    Window as XWindow,
};

use crate::overlay::{current_pill, should_stop, tick};
use crate::pilldraw::{self, CANVAS_H, CANVAS_W};

/// Run the pill loop until `stop`. `Err` explains why the surface
/// could not be created (no X server at all → the caller should have
/// picked `noop`, but stay fail-soft).
pub fn loop_(enabled: &Arc<AtomicBool>, stop: &Arc<AtomicBool>) -> Result<(), String> {
    let (conn, screen_num) =
        x11rb::connect(None).map_err(|e| format!("no X server (XWayland?): {e}"))?;
    let screen = &conn.setup().roots[screen_num];
    let root = screen.root;

    // A 32-bit TrueColor visual for per-pixel alpha.
    let visual = screen
        .allowed_depths
        .iter()
        .filter(|d| d.depth == 32)
        .flat_map(|d| d.visuals.iter())
        .find(|v| v.class == VisualClass::TRUE_COLOR)
        .ok_or_else(|| "no 32-bit TrueColor visual on this X server".to_string())?;
    let colormap = conn.generate_id().map_err(|e| e.to_string())?;
    conn.create_colormap(ColormapAlloc::NONE, colormap, root, visual.visual_id)
        .map_err(|e| e.to_string())?;

    // Placement: the existing work-area helpers (RandR ∩ _NET_WORKAREA
    // — they see XWayland's RandR just like a native session).
    let area = asr24live_x11::hud::work_area(&conn, screen_num);
    let (x, y) = asr24live_x11::hud::window_position(&area, CANVAS_W);

    // Override-redirect window: unmanaged, unclickable-by-default is
    // not a thing here — instead we simply never select input events
    // and set an empty input shape so clicks fall through to whatever
    // is beneath (same trick as the X11 HUD's passthrough).
    let window: XWindow = conn.generate_id().map_err(|e| e.to_string())?;
    conn.create_window(
        32,
        window,
        root,
        x as i16,
        y as i16,
        CANVAS_W as u16,
        CANVAS_H as u16,
        0,
        x11rb::protocol::xproto::WindowClass::INPUT_OUTPUT,
        visual.visual_id,
        &CreateWindowAux::new()
            .override_redirect(1)
            .background_pixel(0)
            .border_pixel(0)
            .colormap(colormap),
    )
    .map_err(|e| e.to_string())?
    .check()
    .map_err(|e| format!("CreateWindow: {e}"))?;

    // Click-through: an **empty input shape** — zero rectangles on the
    // INPUT kind means the window takes no pointer events at all (the
    // classic xeyes trick; the X11 HUD's passthrough does the same
    // through winit).
    {
        use x11rb::protocol::shape::{self, ConnectionExt as _};
        conn.shape_rectangles(
            shape::SO::SET,
            shape::SK::INPUT,
            x11rb::protocol::xproto::ClipOrdering::UNSORTED,
            window,
            0,
            0,
            &[],
        )
        .map_err(|e| format!("input shape: {e}"))?
        .check()
        .map_err(|e| format!("input shape: {e}"))?;
    }

    let gc = conn.generate_id().map_err(|e| e.to_string())?;
    conn.create_gc(gc, window, &CreateGCAux::new().graphics_exposures(0))
        .map_err(|e| e.to_string())?;

    let mut canvas = tiny_skia::Pixmap::new(CANVAS_W, CANVAS_H).ok_or("canvas alloc")?;
    let mut frame = vec![0u8; (CANVAS_W * CANVAS_H * 4) as usize];
    let mut shown: Option<Option<Pill>> = None;
    let mut mapped = false;

    while !should_stop(stop) {
        tick();
        let want = current_pill(enabled);
        if shown.as_ref() == Some(&want) {
            continue;
        }
        shown = Some(want.clone());

        pilldraw::render(&mut canvas, want.as_ref());
        swizzle_bgra(canvas.data(), &mut frame);
        conn.put_image(
            ImageFormat::Z_PIXMAP,
            window,
            gc,
            CANVAS_W as u16,
            CANVAS_H as u16,
            0,
            0,
            0,
            32,
            &frame,
        )
        .map_err(|e| format!("PutImage: {e}"))?;

        match (want.is_some(), mapped) {
            (true, false) => {
                // Re-assert the position on every show, like the X11
                // HUD (the X server may have moved nothing, but the
                // work area can change with monitor hotplug).
                let area = asr24live_x11::hud::work_area(&conn, screen_num);
                let (x, y) = asr24live_x11::hud::window_position(&area, CANVAS_W);
                let _ = asr24live_x11::hud::configure_position(&conn, window, x, y);
                conn.map_window(window)
                    .map_err(|e| format!("MapWindow: {e}"))?;
                mapped = true;
            }
            (false, true) => {
                conn.unmap_window(window)
                    .map_err(|e| format!("UnmapWindow: {e}"))?;
                mapped = false;
            }
            _ => {}
        }
        let _ = conn.flush();
    }

    // Tear down (the app is quitting).
    let _ = conn.unmap_window(window);
    let _ = conn.free_gc(gc);
    let _ = conn.destroy_window(window);
    let _ = conn.flush();
    Ok(())
}

/// tiny-skia RGBA bytes → X 32-bit ZPixmap (little-endian 0xAARRGGBB,
/// memory order B,G,R,A).
fn swizzle_bgra(rgba: &[u8], out: &mut [u8]) {
    for (dst, src) in out.chunks_exact_mut(4).zip(rgba.chunks_exact(4)) {
        dst[0] = src[2];
        dst[1] = src[1];
        dst[2] = src[0];
        dst[3] = src[3];
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn swizzle_matches_the_x_pixmap_layout() {
        let rgba = [1, 2, 3, 4]; // r g b a
        let mut out = [0; 4];
        super::swizzle_bgra(&rgba, &mut out);
        assert_eq!(out, [3, 2, 1, 4]); // b g r a
    }
}
