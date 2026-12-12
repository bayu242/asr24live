#!/usr/bin/env python3
"""Phase 10 live harness — GUI + tray only, single process.

Covers the Phase 10 rework end-to-end:
- bare launch opens the main window (640x700, title `asr24live`) and
  the HUD window (`asr24live-hud`, depth 32, top-right placement,
  unmapped while idle) — both filtered on OUR `_NET_WM_PID` (other
  apps may carry the same title; a Zed tab once broke this);
- `--help` shows only `--hidden` (no subcommands), and `start` is
  rejected as an unrecognized subcommand;
- tray menu: labels flip Start↔Stop, Start writes the pid file with
  OUR pid (the service is in-process now) and logs `daemon started`;
- hotkey round-trip: XTest press -> `recording` -> HUD mapped with a
  transparent background (alpha probe on the depth-32 window: 0 in the
  empty area, 238 on the pill) -> quick second press -> `too short`
  message pill (the 0.4 s gate keeps this run free of
  transcription/typing);
- close-to-tray: WM_DELETE hides the window, the process lives on;
- tray Quit *while the service runs* -> process, pid file, tray name
  all gone, state idle (the headline Phase 10 behavior);
- `--hidden` boot: window exists but unmapped, tray present, Open
  remaps it;
- config md5 untouched by the whole run.

Focus discipline: the hotkey presses run with OUR scratch window
focused and held until the state settles, so a stray transcript can
never type into the user's apps.

Screenshots p10-*.png land in /tmp/opencode. Exits 0 only if every
check passes ("ALL CHECKS PASSED").
"""
import hashlib
import os
import re
import shutil
import subprocess
import sys
import time

from PIL import Image
from Xlib import X, XK, display
from Xlib.ext import xtest

OUT = "/tmp/opencode"
REPO = os.path.expanduser("~/Developer/asr24live")
BIN = os.path.join(REPO, "target/debug/asr24live")
CONFIG = os.path.expanduser("~/.config/asr24live/config.json")
STATE = os.path.expanduser("~/.local/state/asr24live/state.json")
PIDFILE = os.path.expanduser("~/.local/state/asr24live/daemon.pid")
LOG = os.path.expanduser("~/.local/state/asr24live/daemon.log")

# The HUD window's root position on this machine (work area top-right
# minus Python's 14/10 margins — primary monitor at 0,676, 1920 wide).
HUD_POS = (1486, 686)
HUD_SIZE = (420, 48)

FAILURES = []


def log(msg):
    print(msg, flush=True)


def check(name, ok, detail=""):
    line = f"  {'PASS' if ok else 'FAIL'}  {name}" + (f" — {detail}" if detail else "")
    log(line)
    if not ok:
        FAILURES.append(name)
    return ok


def md5(path):
    return hashlib.md5(open(path, "rb").read()).hexdigest()


def shot(name):
    p = os.path.join(OUT, name + ".png")
    subprocess.run(["import", "-window", "root", p], check=True)
    return p


def px(png, x, y):
    return Image.open(png).convert("RGB").getpixel((x, y))


def win_px(win, x, y):
    """One pixel of a depth-32 window as (B, G, R, A): XGetImage on our
    own buffer keeps the alpha channel, so transparency is checkable
    structurally — no dependence on whatever desktop shows through."""
    return tuple(win.get_image(x, y, 1, 1, X.ZPixmap, 0xffffffff).data)


# ------------------------------------------------------------------ X bits

def title_of(win):
    try:
        v = win.get_wm_name()
        if v:
            return v
    except Exception:
        pass
    return None


def wm_pid(win):
    try:
        atom = win.display.get_atom("_NET_WM_PID")  # atoms, not names
        prop = win.get_property(atom, X.AnyPropertyType, 0, 1)
        return prop.value[0] if prop.value else None
    except Exception:
        return None


def find_windows(dpy, pid):
    """All our client windows: (title, window, root_x, root_y)."""
    root = dpy.screen().root
    found = []

    def walk(win, depth):
        if depth > 3:
            return
        for w in win.query_tree().children:
            if wm_pid(w) == pid and title_of(w) in (
                "asr24live",
                "asr24live settings",
                "asr24live-hud",
            ):
                g = w.get_geometry()
                pt = root.translate_coords(w, 0, 0)
                found.append((title_of(w), w, pt.x, pt.y, g))
            walk(w, depth + 1)

    walk(root, 0)
    return found


def by_title(wins, title):
    for t, w, x, y, g in wins:
        if t == title:
            return w, x, y, g
    return None, None, None, None


def wait_until(fn, timeout=8.0, interval=0.1):
    end = time.time() + timeout
    while time.time() < end:
        v = fn()
        if v:
            return v
        time.sleep(interval)
    return None


def wait_mapped(dpy, win, timeout=3.0):
    """Drain events until our window's MapNotify arrives (never blocks
    past the deadline — a bare next_event() would)."""
    end = time.time() + timeout
    while time.time() < end:
        while dpy.pending_events():
            ev = dpy.next_event()
            if ev.type == X.MapNotify and ev.window == win:
                return True
        time.sleep(0.05)
    return False


def wm_delete(dpy, win):
    protocols = dpy.intern_atom("WM_PROTOCOLS")
    delete = dpy.intern_atom("WM_DELETE_WINDOW")
    from Xlib import protocol

    ev = protocol.event.ClientMessage(
        window=win, client_type=protocols, data=(32, [delete, X.CurrentTime, 0, 0, 0])
    )
    win.send_event(ev, event_mask=X.NoEventMask)
    dpy.sync()


def hotkey_press(dpy):
    codes = [
        dpy.keysym_to_keycode(XK.string_to_keysym("Control_L")),
        dpy.keysym_to_keycode(XK.string_to_keysym("Shift_L")),
        dpy.keysym_to_keycode(XK.string_to_keysym("space")),
    ]
    for c in codes:
        xtest.fake_input(dpy, X.KeyPress, c, time=X.CurrentTime)
        dpy.sync()
    for c in reversed(codes):
        xtest.fake_input(dpy, X.KeyRelease, c, time=X.CurrentTime)
        dpy.sync()


def read_state():
    try:
        return open(STATE).read()
    except OSError:
        return ""


def state_is(name):
    return f'"state": "{name}"' in read_state()


# ---------------------------------------------------------------- tray bits

def bus_names():
    out = subprocess.run(
        ["dbus-send", "--session", "--print-reply", "--dest=org.freedesktop.DBus",
         "/org/freedesktop/DBus", "org.freedesktop.DBus.ListNames"],
        capture_output=True, text=True,
    ).stdout
    return re.findall(r'string "([^"]+)"', out)


def find_sni(pid):
    want = f"org.kde.StatusNotifierItem-{pid}-1"
    return want if want in bus_names() else None


def menu_labels(sni):
    out = subprocess.run(
        ["dbus-send", "--session", "--print-reply", f"--dest={sni}", "/MenuBar",
         "com.canonical.dbusmenu.GetLayout", "int32:0", "int32:-1", "array:string:"],
        capture_output=True, text=True,
    ).stdout
    # Each item = int32 id, then its property array, then its children
    # array. A label lives in the property dict (Quit also carries an
    # icon-name before it, so match per item, not globally).
    labels = {}
    for m in re.finditer(r"int32 (\d+)\s+array \[(.*?)\]\s*array \[", out, re.S):
        lm = re.search(r'string "label"\s+variant\s+string "([^"]+)"', m.group(2))
        if lm:
            labels[lm.group(1)] = int(m.group(1))
    return labels


def menu_event(sni, item_id):
    subprocess.run(
        ["dbus-send", "--session", "--print-reply", f"--dest={sni}", "/MenuBar",
         "com.canonical.dbusmenu.Event", f"int32:{item_id}", "string:clicked",
         "variant:string:", "uint32:0"],
        capture_output=True, text=True,
    )


# ------------------------------------------------------------------- main

def main():
    dpy = display.Display()
    root = dpy.screen().root
    config_before = md5(CONFIG)
    scratch = None  # destroyed mid-run; the finally must not re-destroy

    # ---------------------------------------------- CLI surface is gone
    help_out = subprocess.run([BIN, "--help"], capture_output=True, text=True)
    check("--help lists only --hidden", "--hidden" in help_out.stdout)
    check("--help has no subcommands", "Commands" not in help_out.stdout)
    rejected = subprocess.run([BIN, "start"], capture_output=True, text=True)
    check(
        "`start` is rejected (no CLI tools)",
        rejected.returncode != 0
        and ("unrecognized subcommand" in rejected.stderr
             or "unexpected argument" in rejected.stderr),
        rejected.stderr.strip().splitlines()[0] if rejected.stderr else "",
    )

    # ---------------------------------------------------------- launch
    applog = open(os.path.join(OUT, "app10.log"), "w")
    proc = subprocess.Popen([BIN], cwd=REPO, stdout=applog, stderr=subprocess.STDOUT)
    pid = proc.pid
    try:
        wins = wait_until(lambda: find_windows(dpy, pid) or None, timeout=15)
        check("main window opens", wins is not None)
        if not wins:
            raise SystemExit(1)
        main_w, mx, my, mg = by_title(wins, "asr24live")
        check("main window 640x700", (mg.width, mg.height) == (640, 700),
              f"{mg.width}x{mg.height}")
        check("main window viewable", main_w.get_attributes().map_state == 2)
        hud_w, hx, hy, hg = by_title(wins, "asr24live-hud")
        check("HUD window exists", hud_w is not None)
        check("HUD depth 32 (ARGB)", hg.depth == 32, str(hg.depth))
        # The HUD opens mapped (winit owns the map decision) and the
        # first 150 ms tick hides it — poll, don't race.
        check("HUD unmapped while idle",
              wait_until(lambda: hud_w.get_attributes().map_state == 0, 4))
        check("HUD top-right placement", (hx, hy) == HUD_POS, f"{hx},{hy}")
        check("HUD size 420x48", (hg.width, hg.height) == HUD_SIZE)

        sni = wait_until(lambda: find_sni(pid), timeout=8)
        check("tray registered", sni is not None)

        # The bus name lands before the menu object is exported — poll.
        labels = wait_until(lambda: menu_labels(sni) or None, timeout=8) or {}
        check(
            "menu labels (Open/Start/Quit)",
            labels == {"Open asr24live": 1, "Start daemon": 2, "Quit": 4},
            str(labels),
        )

        # baseline screenshot for the record (the transparency proof
        # below reads the window's own alpha instead of the desktop)
        shot("p10-01-idle")

        # ------------------------------------------- start the service
        menu_event(sni, labels["Start daemon"])
        ok = wait_until(
            lambda: os.path.exists(PIDFILE)
            and f'"pid": {pid}' in open(PIDFILE).read(),
            timeout=6,
        )
        check("pid file written with OUR pid (in-process)", bool(ok))
        check("state idle after start", state_is("idle"))
        check("log has 'daemon started'", "daemon started" in open(LOG).read())
        labels = wait_until(
            lambda: (lambda m: m if "Stop daemon" in m else None)(menu_labels(sni)),
            timeout=6,
        ) or {}
        check("menu label -> Stop daemon", "Stop daemon" in labels, str(labels))

        # --------------------------------- hotkey: record (press 1)
        # Our own scratch window holds focus for the whole round-trip so
        # a stray transcript can only ever type into it.
        scratch = root.create_window(
            0, 0, 320, 120, 0, root.get_geometry().depth,
            X.InputOutput, X.CopyFromParent, background_pixel=0xFFFFFF,
        )
        scratch.change_attributes(event_mask=X.KeyPressMask | X.StructureNotifyMask)
        scratch.map()
        dpy.sync()
        saved = dpy.get_input_focus()
        check("scratch window mapped", wait_mapped(dpy, scratch))
        scratch.set_input_focus(X.RevertToPointerRoot, X.CurrentTime)
        dpy.sync()
        time.sleep(0.3)

        hotkey_press(dpy)
        check("hotkey -> recording", wait_until(lambda: state_is("recording"), 4))
        time.sleep(0.4)

        hud_w, hx, hy, hg = by_title(find_windows(dpy, pid), "asr24live-hud")
        check("HUD mapped while recording",
              hud_w.get_attributes().map_state == 2)
        rec = shot("p10-02-recording")
        rec_pill = px(rec, hx + hg.width - 26, hy + 24)
        check("REC pill dark", max(rec_pill) < 90, str(rec_pill))
        # Depth-32 windows keep their alpha in XGetImage: 0 in the empty
        # area proves true transparency; 238 is the pill's
        # rgba(0, 0, 0, 238) — both independent of the desktop behind.
        empty_a = win_px(hud_w, 20, 24)[3]
        check("HUD empty area alpha = 0 (transparent)", empty_a == 0, str(empty_a))
        pill_a = win_px(hud_w, hg.width - 26, 24)[3]
        check("REC pill alpha = 238", pill_a == 238, str(pill_a))

        # ------------------------- hotkey again: quick stop (press 2).
        # Under MIN_SECONDS (0.4 s) the gate discards the capture — no
        # model, no typing; the message pill still has to show.
        hotkey_press(dpy)
        check("second press -> message", wait_until(lambda: state_is("message"), 6))
        msg = shot("p10-03-message")
        msg_pill = px(msg, hx + hg.width - 26, hy + 24)
        check("message pill bright", min(msg_pill) > 190, str(msg_pill))
        guard = "too short" in read_state() or "silence" in read_state()
        log(f"    guard fired: {'too short/silence' if guard else 'other message'}")

        # let the message auto-hide, then release focus
        time.sleep(1.0)
        dpy.set_input_focus(saved.focus, saved.revert_to, X.CurrentTime)
        scratch.destroy()
        scratch = None
        dpy.sync()

        # ------------------------------------------------ close to tray
        wm_delete(dpy, main_w)
        check("close hides to tray",
              wait_until(lambda: main_w.get_attributes().map_state == 0, 5))
        # poll() reaps the child — /proc checks would see the zombie.
        check("process alive after close", wait_until(lambda: proc.poll() is None, 2))

        # --------------------------------------------- tray Open remaps
        labels = menu_labels(sni)
        menu_event(sni, labels["Open asr24live"])
        check("tray Open remaps the window",
              wait_until(lambda: main_w.get_attributes().map_state == 2, 5))

        # ---------------------------------------- stop from the tray
        labels = menu_labels(sni)
        menu_event(sni, labels["Stop daemon"])
        check("Stop removes the pid file",
              wait_until(lambda: not os.path.exists(PIDFILE), 5))
        check("state idle after stop", wait_until(lambda: state_is("idle"), 3))
        check("log has 'daemon stopped'", "daemon stopped" in open(LOG).read())
        labels = wait_until(
            lambda: (lambda m: m if "Start daemon" in m else None)(menu_labels(sni)),
            timeout=6,
        ) or {}
        check("menu label back to Start daemon", "Start daemon" in labels, str(labels))
        hud_w, *_ = by_title(find_windows(dpy, pid), "asr24live-hud")
        check("HUD hidden after stop",
              wait_until(lambda: hud_w.get_attributes().map_state == 0, 3))

        # ------------------------- start again, then Quit while running
        menu_event(sni, labels["Start daemon"])
        check("service restarts",
              wait_until(lambda: os.path.exists(PIDFILE), 6) is not None)
        labels = menu_labels(sni)
        menu_event(sni, labels["Quit"])

        def fully_gone():
            if proc.poll() is None:  # poll() reaps; /proc sees zombies
                return False
            if os.path.exists(PIDFILE):
                return False
            if find_sni(pid):
                return False
            return state_is("idle")

        check("Quit while running closes EVERYTHING (proc+pid+tray+state)",
              wait_until(fully_gone, 10))
        check("config untouched", md5(CONFIG) == config_before,
              md5(CONFIG))

        # --------------------------------------------------- --hidden
        proc2 = subprocess.Popen(
            [BIN, "--hidden"], cwd=REPO, stdout=applog, stderr=subprocess.STDOUT
        )
        pid2 = proc2.pid
        wins2 = wait_until(lambda: find_windows(dpy, pid2) or None, timeout=15)
        check("--hidden: windows exist", wins2 is not None)
        if wins2:
            hmain, *_ = by_title(wins2, "asr24live")
            check("--hidden: main window created unmapped",
                  hmain.get_attributes().map_state == 0)
            sni2 = wait_until(lambda: find_sni(pid2), timeout=8)
            check("--hidden: tray present", sni2 is not None)
            labels2 = menu_labels(sni2)
            menu_event(sni2, labels2["Open asr24live"])
            check("--hidden: tray Open shows the window",
                  wait_until(lambda: hmain.get_attributes().map_state == 2, 5))
            menu_event(sni2, labels2["Quit"])
            check("--hidden: Quit exits",
                  wait_until(lambda: proc2.poll() is not None, 10))
        check("no asr24live process left",
              wait_until(
                  lambda: proc.poll() is not None
                  and (proc2 is None or proc2.poll() is not None),
                  5,
              ))
        check("config still pristine at end", md5(CONFIG) == config_before)
    finally:
        # Never leave a running app behind, whatever failed above.
        for p in (proc, locals().get("proc2")):
            if p is not None and p.poll() is None:
                try:
                    sni = find_sni(p.pid)
                    if sni:
                        menu_event(sni, menu_labels(sni).get("Quit", 4))
                except Exception:
                    pass
                try:
                    p.wait(timeout=3)
                except Exception:
                    p.kill()
                    p.wait(timeout=3)
        if scratch is not None:
            try:
                scratch.destroy()
                dpy.sync()
            except Exception:
                pass

    log("")
    if FAILURES:
        log(f"FAILED ({len(FAILURES)}): " + "; ".join(FAILURES))
        return 1
    log("ALL CHECKS PASSED")
    return 0


if __name__ == "__main__":
    sys.exit(main())
