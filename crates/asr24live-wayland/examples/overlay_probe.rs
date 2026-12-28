//! Dev probe — spawn the real XWayland overlay pill against a faked
//! "recording" daemon state and verify it maps on screen: after a
//! second, walk the X root window tree and look for the 420×48
//! override-redirect pill. Restores the state files afterwards.
use asr24live_core::{set_state, write_pidfile, PidInfo};
use asr24live_wayland::overlay::{spawn_overlay, OverlayKind};
use x11rb::connection::Connection as _;
use x11rb::protocol::xproto::ConnectionExt as _;

/// `pilldraw::CANVAS_W/H` (crate-private): the pill's fixed size.
const PILL_W: u16 = 420;
const PILL_H: u16 = 48;

fn main() {
    let state_path = asr24live_core::paths::state_file();
    let pid_path = asr24live_core::paths::pid_file();
    let saved_state = std::fs::read(&state_path).ok();
    let saved_pid = std::fs::read(&pid_path).ok();

    // Fake a live, recording daemon so `current_pill` has something to
    // show (our own pid passes `pid_alive`: the cmdline contains
    // "asr24live" via the repo path).
    let probe = PidInfo {
        pid: std::process::id() as i64,
        started: "probe".into(),
        hotkey: "probe".into(),
        source: "probe".into(),
    };
    write_pidfile(&probe).expect("write fake pid file");
    set_state("recording", "", "");

    let mut overlay = spawn_overlay(OverlayKind::XWayland, true);
    std::thread::sleep(std::time::Duration::from_millis(1200));

    // Walk the root tree: the pill must be a mapped 420×48
    // override-redirect window.
    let (conn, screen_num) = match x11rb::connect(None) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("no X server: {e}");
            restore(saved_state, saved_pid);
            overlay.stop();
            std::process::exit(1);
        }
    };
    let root = conn.setup().roots[screen_num].root;
    let root_geom = conn.get_geometry(root).unwrap().reply().unwrap();
    let area = asr24live_x11::hud::work_area(&conn, screen_num);
    let (px, py) = asr24live_x11::hud::window_position(&area, PILL_W as u32);
    println!(
        "root {}x{}, work area {:?}, pill placed at +{px}+{py}",
        root_geom.width, root_geom.height, area
    );
    let tree = conn.query_tree(root).unwrap().reply().unwrap();
    let mut found = 0;
    for &child in &tree.children {
        let Ok(geom) = conn.get_geometry(child).unwrap().reply() else {
            continue;
        };
        if geom.width == PILL_W && geom.height == PILL_H {
            let attrs = conn.get_window_attributes(child).unwrap().reply().unwrap();
            found += 1;
            println!(
                "PILL WINDOW: id={child:x} {}x{}+{}+{} mapped={} override_redirect={}",
                geom.width,
                geom.height,
                geom.x,
                geom.y,
                attrs.map_state != x11rb::protocol::xproto::MapState::UNMAPPED,
                attrs.override_redirect,
            );
        }
    }
    println!(
        "{}",
        if found > 0 {
            "OVERLAY OK"
        } else {
            "OVERLAY NOT FOUND"
        }
    );

    overlay.stop();
    restore(saved_state, saved_pid);
}

fn restore(state: Option<Vec<u8>>, pid: Option<Vec<u8>>) {
    // Remove the fake pid file, then put the original files back.
    let _ = std::fs::remove_file(asr24live_core::paths::pid_file());
    if let Some(bytes) = state {
        let _ = std::fs::write(asr24live_core::paths::state_file(), bytes);
    } else {
        set_state("idle", "", "");
    }
    if let Some(bytes) = pid {
        let _ = std::fs::write(asr24live_core::paths::pid_file(), bytes);
    }
}
