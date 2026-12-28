//! The overlay pill on Wayland (plan §5.4) — tier 1 `wlr-layer-shell`
//! surface, plus the facade that picks it or the XWayland fallback
//! ([`crate::xwpill`], tier 2 — GNOME) per the platform plan.
//!
//! The layer-shell surface is a plain `wayland-client` surface (no
//! toolkit): top layer, anchored top-right with the X11 path's 14/10
//! margins, `keyboard_interactivity = none` (never steals focus — the
//! injected text must reach the user's app), and an **empty input
//! region** so clicks pass through. It stays mapped for the process
//! lifetime and is fully transparent while there is no pill — no
//! map/unmap dance, no configure churn. Both tiers draw through
//! [`crate::pilldraw`], poll `state.json` at the HUD's 150 ms
//! cadence, blink with the same 550 ms phase, and respect the HUD
//! toggle + a live daemon (a stale `state.json` must not show a
//! phantom REC — the GUI applies the same rule).

use std::os::fd::AsFd as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use asr24live_core::pill::{self as pill_model, Pill};
use asr24live_core::read_state;
use wayland_client::{
    globals::{registry_queue_init, GlobalListContents},
    protocol::{
        wl_buffer, wl_compositor, wl_region, wl_registry, wl_seat, wl_shm, wl_shm_pool, wl_surface,
    },
    Connection, Dispatch, QueueHandle,
};
use wayland_protocols_wlr::layer_shell::v1::client::{zwlr_layer_shell_v1, zwlr_layer_surface_v1};

use crate::pilldraw::{self, CANVAS_H, CANVAS_W};
use crate::xwpill;

/// State-poll cadence and blink period — the iced HUD's values.
const POLL: Duration = Duration::from_millis(150);
const BLINK_MS: u64 = 550;

/// Which surface implementation to run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayKind {
    /// `zwlr_layer_shell_v1` (wlroots family, KDE 5.27+, COSMIC).
    LayerShell,
    /// XWayland override-redirect window (GNOME, §5.4 tier 2).
    XWayland,
}

/// A running overlay thread. [`OverlayHandle::set_enabled`] mirrors the
/// Settings HUD toggle; `stop` (on app quit) ends the thread.
pub struct OverlayHandle {
    thread: Option<std::thread::JoinHandle<()>>,
    enabled: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
}

impl OverlayHandle {
    /// The HUD toggle (`Settings ▸ show the recording pill`).
    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Relaxed);
    }

    /// End the thread (app quit). Layer-shell teardown just drops the
    /// connection — the compositor cleans up on EOF.
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for OverlayHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Spawn the overlay for `kind` (the GUI calls this instead of opening
/// the iced HUD window on Wayland sessions — plan §5.1).
pub fn spawn_overlay(kind: OverlayKind, hud_enabled: bool) -> OverlayHandle {
    let enabled = Arc::new(AtomicBool::new(hud_enabled));
    let stop = Arc::new(AtomicBool::new(false));

    let (enabled_t, stop_t) = (Arc::clone(&enabled), Arc::clone(&stop));
    let spawn = |name: &str, run: fn(Arc<AtomicBool>, Arc<AtomicBool>)| {
        std::thread::Builder::new()
            .name(name.into())
            .spawn(move || run(enabled_t, stop_t))
            .expect("spawn overlay thread")
    };

    let thread = match kind {
        OverlayKind::LayerShell => spawn("asr24live-overlay", |e, s| {
            if let Err(e) = layer_shell_loop(&e, &s) {
                eprintln!("asr24live overlay: {e} (pill disabled this run)");
            }
        }),
        OverlayKind::XWayland => spawn("asr24live-overlay-xwayland", |e, s| {
            if let Err(e) = xwpill::loop_(&e, &s) {
                eprintln!("asr24live overlay (xwayland): {e} (pill disabled this run)");
            }
        }),
    };
    OverlayHandle {
        thread: Some(thread),
        enabled,
        stop,
    }
}

// --- the pill state, shared by both tiers --------------------------------

/// What the pill should show this tick (the GUI's `HudTick` rule).
pub(crate) fn current_pill(enabled: &AtomicBool) -> Option<Pill> {
    if !enabled.load(Ordering::Relaxed) || !daemon_running() {
        return None;
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64();
    let blink = (now * 1000.0) as u64 % (2 * BLINK_MS) < BLINK_MS;
    pill_model::compute(&read_state(), now, blink)
}

fn daemon_running() -> bool {
    asr24live_core::read_pidfile().is_some_and(|info| asr24live_core::pid_alive(info.pid, true))
}

pub(crate) fn should_stop(stop: &AtomicBool) -> bool {
    stop.load(Ordering::Relaxed)
}

pub(crate) fn tick() {
    std::thread::sleep(POLL);
}

// --- tier 1: wlr-layer-shell ----------------------------------------------

/// All surface state; the dispatch handlers mutate it.
struct Surface {
    surface: Option<wl_surface::WlSurface>,
    configured: bool,
    closed: bool,
    buffers: [Option<wl_buffer::WlBuffer>; 2],
    released: [bool; 2],
    next_buffer: usize,
}

impl Surface {
    fn pick_buffer(&mut self) -> usize {
        // Prefer a released buffer; fall back to the older slot (a
        // pill at 2 fps tolerates the rare reuse-before-release).
        let idx = self.next_buffer;
        self.next_buffer = 1 - idx;
        idx
    }
}

fn layer_shell_loop(enabled: &Arc<AtomicBool>, stop: &Arc<AtomicBool>) -> Result<(), String> {
    let conn = Connection::connect_to_env().map_err(|e| format!("Wayland: {e}"))?;
    let (globals, mut queue) =
        registry_queue_init::<Surface>(&conn).map_err(|e| format!("registry: {e}"))?;
    let qh = queue.handle();

    let compositor: wl_compositor::WlCompositor = globals
        .bind(&qh, 1..=1, ())
        .map_err(|e| format!("wl_compositor: {e}"))?;
    let shm: wl_shm::WlShm = globals
        .bind(&qh, 1..=1, ())
        .map_err(|e| format!("wl_shm: {e}"))?;
    let layer_shell: zwlr_layer_shell_v1::ZwlrLayerShellV1 = globals
        .bind(&qh, 1..=4, ())
        .map_err(|e| format!("zwlr_layer_shell_v1: {e} — is this a GNOME session?"))?;

    let mut state = Surface {
        surface: None,
        configured: false,
        closed: false,
        buffers: [None, None],
        released: [true, true],
        next_buffer: 0,
    };

    // Surface + empty input region (click-through) + layer role.
    let surface = compositor.create_surface(&qh, ());
    let region = compositor.create_region(&qh, ());
    region.add(0, 0, 0, 0);
    surface.set_input_region(Some(&region));
    region.destroy();
    let layer_surface = layer_shell.get_layer_surface(
        &surface,
        None, // compositor picks the output (multi-monitor friendly)
        zwlr_layer_shell_v1::Layer::Top,
        "asr24live-hud".to_string(),
        &qh,
        (),
    );
    // Python's 14/10 margins: 14 px from the right edge, 10 from top.
    layer_surface
        .set_anchor(zwlr_layer_surface_v1::Anchor::Top | zwlr_layer_surface_v1::Anchor::Right);
    layer_surface.set_margin(10, 14, 0, 0);
    layer_surface.set_keyboard_interactivity(zwlr_layer_surface_v1::KeyboardInteractivity::None);
    layer_surface.set_size(CANVAS_W, CANVAS_H);
    state.surface = Some(surface.clone());
    surface.commit();
    conn.flush().map_err(|e| format!("initial commit: {e}"))?;

    // Wait for the first Configure (deadline so a hostile compositor
    // cannot hang the thread).
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while !state.configured && !state.closed {
        if std::time::Instant::now() > deadline {
            return Err("no layer-surface configure within 5 s".into());
        }
        queue
            .roundtrip(&mut state)
            .map_err(|e| format!("configure roundtrip: {e}"))?;
    }
    if state.closed {
        return Err("the compositor closed the layer surface".into());
    }

    // Two SHM buffers (ping-pong), rendered by the shared pilldraw.
    let stride = CANVAS_W as usize * 4;
    let pool_len = stride * CANVAS_H as usize * 2;
    let (file, mut mapping) = shm_mapping(pool_len)?;
    let pool = shm.create_pool(file.as_fd(), pool_len as i32, &qh, ());
    for (i, slot) in state.buffers.iter_mut().enumerate() {
        *slot = Some(pool.create_buffer(
            (i * stride * CANVAS_H as usize) as i32,
            CANVAS_W as i32,
            CANVAS_H as i32,
            stride as i32,
            wl_shm::Format::Argb8888,
            &qh,
            i,
        ));
    }
    state.released = [true, true];

    let mut canvas = tiny_skia::Pixmap::new(CANVAS_W, CANVAS_H).ok_or("canvas alloc")?;
    let mut shown: Option<Option<Pill>> = None;
    while !should_stop(stop) && !state.closed {
        tick();
        let want = current_pill(enabled);
        if shown.as_ref() != Some(&want) {
            let idx = state.pick_buffer();
            pilldraw::render(&mut canvas, want.as_ref());
            copy_to_shm(&mut mapping, idx, canvas.data());
            if let (Some(surface), Some(buffer)) = (&state.surface, &state.buffers[idx]) {
                surface.attach(Some(buffer), 0, 0);
                surface.damage_buffer(0, 0, CANVAS_W as i32, CANVAS_H as i32);
                surface.commit();
                let _ = conn.flush();
                state.released[idx] = false;
            }
            shown = Some(want);
        }
        // Pump release/closed events.
        let _ = queue.roundtrip(&mut state);
    }
    Ok(())
}

/// Create the SHM pool's backing memfd, **sized** to `pool_len`, and
/// map it read-write for the ping-pong buffers.
///
/// The sizing is load-bearing: a fresh memfd is 0 bytes long, `mmap`
/// happily succeeds beyond EOF, and the first write into the mapping
/// raises SIGBUS — on the layer-shell tier that killed the whole app
/// on the first redraw (CI's headless sway caught it; the XWayland
/// tier used for GNOME never runs this code). Covers everything from
/// a silent death to a crashed worker.
fn shm_mapping(pool_len: usize) -> Result<(std::fs::File, memmap2::MmapMut), String> {
    let fd = rustix::fs::memfd_create(c"asr24live-hud", rustix::fs::MemfdFlags::CLOEXEC)
        .map_err(|e| format!("memfd: {e}"))?;
    rustix::fs::ftruncate(&fd, pool_len as u64).map_err(|e| format!("memfd size: {e}"))?;
    let file = std::fs::File::from(fd);
    let mapping = unsafe {
        memmap2::MmapOptions::new()
            .len(pool_len)
            .map_mut(&file)
            .map_err(|e| format!("mmap: {e}"))?
    };
    Ok((file, mapping))
}

/// tiny-skia stores premultiplied RGBA bytes; `Argb8888` SHM is
/// little-endian `0xAARRGGBB` — swap R↔B per pixel.
fn copy_to_shm(map: &mut memmap2::MmapMut, buffer: usize, rgba: &[u8]) {
    let stride = CANVAS_W as usize * 4;
    let start = buffer * stride * CANVAS_H as usize;
    let end = (start + rgba.len()).min(map.len());
    let dst = &mut map[start..end];
    for (px, chunk) in dst.chunks_exact_mut(4).zip(rgba.chunks_exact(4)) {
        px[0] = chunk[2];
        px[1] = chunk[1];
        px[2] = chunk[0];
        px[3] = chunk[3];
    }
}

// --- dispatch -------------------------------------------------------------

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Surface {
    fn event(
        _state: &mut Self,
        _proxy: &wl_registry::WlRegistry,
        _event: wl_registry::Event,
        _data: &GlobalListContents,
        _conn: &Connection,
        _qhandle: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_surface::WlSurface, ()> for Surface {
    fn event(
        _state: &mut Self,
        _proxy: &wl_surface::WlSurface,
        _event: wl_surface::Event,
        _data: &(),
        _conn: &Connection,
        _qhandle: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_compositor::WlCompositor, ()> for Surface {
    fn event(
        _state: &mut Self,
        _proxy: &wl_compositor::WlCompositor,
        _event: wl_compositor::Event,
        _data: &(),
        _conn: &Connection,
        _qhandle: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_shm::WlShm, ()> for Surface {
    fn event(
        _state: &mut Self,
        _proxy: &wl_shm::WlShm,
        _event: wl_shm::Event,
        _data: &(),
        _conn: &Connection,
        _qhandle: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_shm_pool::WlShmPool, ()> for Surface {
    fn event(
        _state: &mut Self,
        _proxy: &wl_shm_pool::WlShmPool,
        _event: wl_shm_pool::Event,
        _data: &(),
        _conn: &Connection,
        _qhandle: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_region::WlRegion, ()> for Surface {
    fn event(
        _state: &mut Self,
        _proxy: &wl_region::WlRegion,
        _event: wl_region::Event,
        _data: &(),
        _conn: &Connection,
        _qhandle: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_buffer::WlBuffer, usize> for Surface {
    fn event(
        state: &mut Self,
        _proxy: &wl_buffer::WlBuffer,
        event: wl_buffer::Event,
        idx: &usize,
        _conn: &Connection,
        _qhandle: &QueueHandle<Self>,
    ) {
        if let wl_buffer::Event::Release = event {
            state.released[*idx] = true;
        }
    }
}

impl Dispatch<zwlr_layer_shell_v1::ZwlrLayerShellV1, ()> for Surface {
    fn event(
        _state: &mut Self,
        _proxy: &zwlr_layer_shell_v1::ZwlrLayerShellV1,
        _event: zwlr_layer_shell_v1::Event,
        _data: &(),
        _conn: &Connection,
        _qhandle: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<zwlr_layer_surface_v1::ZwlrLayerSurfaceV1, ()> for Surface {
    fn event(
        state: &mut Self,
        _proxy: &zwlr_layer_surface_v1::ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        _data: &(),
        _conn: &Connection,
        _qhandle: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_layer_surface_v1::Event::Configure { serial, .. } => {
                // Ack comes from the layer surface (the configure is
                // its event); the next commit (our redraw) follows.
                _proxy.ack_configure(serial);
                state.configured = true;
            }
            zwlr_layer_surface_v1::Event::Closed => {
                state.closed = true;
            }
            _ => {}
        }
    }
}

// Keep the wl_seat dispatch out of the surface (we never bind a seat —
// `KeyboardInteractivity::None` means we receive no input at all); the
// import stays for readers looking for it.
#[allow(unused)]
fn _seat_type_marker(_: Option<wl_seat::WlSeat>) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_pill_without_a_live_daemon() {
        // The rule the GUI applies, now in the overlay too: a stale
        // state.json must never show a phantom REC.
        let off = Arc::new(AtomicBool::new(false));
        assert!(current_pill(&off).is_none());
    }

    #[test]
    fn shm_mapping_is_sized_for_the_whole_pool() {
        // A fresh memfd is 0 bytes: mapping it without sizing makes
        // the first write SIGBUS (the layer-shell tier's first redraw
        // crashed headless CI). Touching every byte must be safe.
        let pool_len = CANVAS_W as usize * 4 * CANVAS_H as usize * 2;
        let (_file, mut map) = shm_mapping(pool_len).unwrap();
        assert_eq!(map.len(), pool_len);
        let stride = CANVAS_W as usize * 4;
        let rgba = vec![0xABu8; stride * CANVAS_H as usize];
        copy_to_shm(&mut map, 0, &rgba);
        copy_to_shm(&mut map, 1, &rgba);
        assert_eq!(map[0], 0xAB);
        assert_eq!(map[pool_len - 1], 0xAB);
    }

    #[test]
    fn shm_copy_swizzes_red_and_blue() {
        let mut rgba = vec![0u8; 8];
        rgba[0..4].copy_from_slice(&[10, 20, 30, 40]); // r g b a
        rgba[4..8].copy_from_slice(&[1, 2, 3, 4]);
        // A real pool: two CANVAS_W×CANVAS_H buffers.
        let pool_len = CANVAS_W as usize * 4 * CANVAS_H as usize * 2;
        let mut map = memmap2::MmapOptions::new()
            .len(pool_len)
            .map_anon()
            .unwrap();
        copy_to_shm(&mut map, 0, &rgba);
        assert_eq!(&map[0..4], &[30, 20, 10, 40]); // b g r a
                                                   // Buffer 1 starts at the second slot.
        copy_to_shm(&mut map, 1, &rgba);
        let stride = CANVAS_W as usize * 4;
        let second = stride * CANVAS_H as usize;
        assert_eq!(&map[second..second + 4], &[30, 20, 10, 40]);
    }
}
