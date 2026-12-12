#!/usr/bin/env python3
"""Phase 8 live harness (reconstructed 2026-12-11 — the original was lost
with /tmp; flow and checks follow the Phase 8 worklog).

End-to-end: launch -> nav Settings -> Manage... (modal probes, tabs
Installed/Download) ->
chip Small / chip All (dimming-bug regression checks) -> verified search
filter -> download -> cancel (.part) -> download to completion -> Use
(config write + in-use badge) -> delete prompt guard (disabled Delete +
red warning) -> restore config -> close/reopen modal -> real delete ->
qwen search (Recommended badge) -> close -> final environment asserts.

Robustness notes (from first reconstruction attempt):
- typing needs delay>=0.15s or XTest keys get dropped; the query is
  verified by "rows appeared" and retried (clear + retype) if not.
- all row-button clicks are colour-driven from row geometry measured
  off the screenshot (hairline borders at x=550), never hardcoded y.
- row counts are asserted so no check can pass vacuously.

Screenshots 01-..*.png land in /tmp/opencode. Exits 0 only if every
check passes ("ALL CHECKS PASSED").
"""
import hashlib
import json
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

from PIL import Image
from Xlib import X, XK, display
from Xlib.ext import xtest

OUT = "/tmp/opencode"
REPO = os.path.expanduser("~/Developer/asr24live")
CONFIG = os.path.expanduser("~/.config/asr24live/config.json")
CONFIG_ORIG = os.path.join(OUT, "config.json.orig")
MODELS = Path(os.path.expanduser("~/.local/share/asr24live/models"))
EXPECTED_MD5 = None  # set in main() from a fresh pre-run backup
OUR_PID = None       # the launched app; find_client filters windows on it
TITLES = {"asr24live", "asr24live settings"}

# window-relative fixed points (640x909 settings window, panel 520x554
# centred at x 60..580, y 80..634; tab row at y~143..175, search at
# y~187..225, chips at y~238..263, list top y~276)
P_SCRIM = (20, 700)
P_PANEL = (300, 90)
P_TAB_INSTALLED = (112, 152)        # tab labels (row above the search)
P_TAB_DOWNLOAD = (195, 152)
P_SEARCH = (300, 206)
P_CHIP_ALL = (90, 250)
P_CHIP_SM = (143, 250)
P_CARD = (540, 281)
P_X_CLOSE = (548, 108)
P_BROWSE = (560, 331)
P_NAV = (487, 44)
P_BACKDROP = (30, 700)

R_LINK = (420, 588, 560, 616)       # footer right: the local-file link is gone
R_X = (536, 96, 560, 120)           # header close glyph
R_PROMPT = (120, 320, 520, 590)     # confirm prompt area

CHECKS = []


class Abort(Exception):
    """Fatal harness state (e.g. search never applied) — skip the rest
    but still run cleanup + the summary."""


def check(name, cond, detail=""):
    CHECKS.append((name, bool(cond)))
    print(f"  {'PASS' if cond else 'FAIL'}  {name}{(' — ' + str(detail)) if detail else ''}", flush=True)


def log(*a):
    print(*a, flush=True)


# ------------------------------------------------------------------ X utils

def title_of(win):
    try:
        v = win.get_wm_name()
        if v:
            return v
    except Exception:
        pass
    try:
        d = win.display
        p = win.get_full_property(
            d.intern_atom("_NET_WM_NAME"), d.intern_atom("UTF8_STRING")
        )
        if p and p.value:
            return p.value.decode("utf-8", "replace")
    except Exception:
        pass
    return None


def wm_pid(win):
    try:
        # get_property wants the interned atom, not the name string.
        atom = win.display.get_atom("_NET_WM_PID")
        prop = win.get_property(atom, X.AnyPropertyType, 0, 1)
        return prop.value[0] if prop.value else None
    except Exception:
        return None


def find_client(dpy):
    # Filter on OUR pid: other apps may legitimately carry the same
    # window title (a Zed tab titled "asr24live" broke an earlier run).
    def walk(win, depth):
        if depth > 3:
            return None
        for w in win.query_tree().children:
            if title_of(w) in TITLES and wm_pid(w) == OUR_PID:
                return w
            r = walk(w, depth + 1)
            if r:
                return r
        return None

    return walk(dpy.screen().root, 0)


def origin_of(dpy, win):
    t = dpy.screen().root.translate_coords(win, 0, 0)
    return t.x, t.y


def point_root(dpy, win, rel):
    ox, oy = origin_of(dpy, win)
    return ox + rel[0], oy + rel[1]


def verify_pointer(dpy, win, rx, ry):
    q = dpy.screen().root.query_pointer()
    if (q.root_x, q.root_y) != (rx, ry):
        return False
    cur = q.child
    seen = 0
    while cur is not None and getattr(cur, "id", 0) and seen < 6:
        if cur.id == win.id:
            return True
        try:
            cq = cur.query_pointer()
        except Exception:
            return False
        cur = cq.child
        seen += 1
    return False


def raise_and_point(dpy, win, rel, tries=5):
    for _ in range(tries):
        rx, ry = point_root(dpy, win, rel)
        subprocess.run(["wmctrl", "-i", "-a", hex(win.id)], capture_output=True)
        try:
            win.configure(stack_mode=X.Above)
        except Exception:
            pass
        dpy.sync()
        time.sleep(0.25)
        xtest.fake_input(
            dpy, X.MotionNotify, 0, time=X.CurrentTime,
            root=dpy.screen().root.id, x=rx, y=ry,
        )
        dpy.sync()
        time.sleep(0.2)
        if verify_pointer(dpy, win, rx, ry):
            return
    raise RuntimeError(f"could not safely position pointer at {rel}")


def click(dpy, win, rel):
    log(f"  click -> {rel}")
    raise_and_point(dpy, win, rel)
    xtest.fake_input(dpy, X.ButtonPress, 1, time=X.CurrentTime)
    dpy.sync()
    time.sleep(0.06)
    xtest.fake_input(dpy, X.ButtonRelease, 1, time=X.CurrentTime)
    dpy.sync()
    time.sleep(0.15)


KEYNAMES = {
    "-": "minus", ".": "period", "/": "slash", ";": "semicolon",
    "'": "apostrophe", "[": "bracketleft", "]": "bracketright",
    "=": "equal", ",": "comma", "\\": "backslash", " ": "space",
}


def send_key(dpy, name):
    ks = XK.string_to_keysym(name)
    if not ks:
        raise RuntimeError(f"no keysym for {name!r}")
    kc = dpy.keysym_to_keycode(ks)
    if not kc:
        raise RuntimeError(f"no keycode for {name!r}")
    xtest.fake_input(dpy, X.KeyPress, kc, time=X.CurrentTime)
    dpy.sync()
    time.sleep(0.05)
    xtest.fake_input(dpy, X.KeyRelease, kc, time=X.CurrentTime)
    dpy.sync()
    time.sleep(0.05)


def type_text(dpy, win, s, delay=0.15):
    """Type into the (already focused) search field. delay must stay
    >=0.15 — faster and XTest keys get dropped by the client."""
    for ch in s:
        send_key(dpy, KEYNAMES.get(ch, ch))
        time.sleep(max(0.0, delay - 0.10))


def clear_field(dpy, win):
    for _ in range(40):
        send_key(dpy, "BackSpace")


# --------------------------------------------------------------- image utils

def shot(name):
    p = os.path.join(OUT, name + ".png")
    subprocess.run(["import", "-window", "root", p], check=True)
    return p


def load(png):
    return Image.open(png).convert("RGB")


def px(im, OX, OY, rel):
    return im.getpixel((OX + rel[0], OY + rel[1]))


def near(c, e, tol=3):
    return all(abs(a - b) <= tol for a, b in zip(c, e))


def scan(im, OX, OY, rect, pred, min_count=1):
    """Count matching pixels in a window-relative rect; return (n, center)."""
    x0, y0, x1, y1 = rect
    xs, ys, n = [], [], 0
    for y in range(OY + y0, OY + y1):
        for x in range(OX + x0, OX + x1):
            if pred(im.getpixel((x, y))):
                n += 1
                xs.append(x)
                ys.append(y)
    center = ((sum(xs) // n - OX, sum(ys) // n - OY)) if n else None
    return n, center


IS_LIME = lambda c: near(c, (198, 244, 50), 14)
IS_WHITE = lambda c: c[0] > 250 and c[1] > 250 and c[2] > 250
IS_BLACK = lambda c: max(c) < 14
IS_LINK = lambda c: c[0] < 50 and 120 < c[1] < 175 and c[2] > 225
IS_MUTED = lambda c: near(c, (153, 153, 153), 20)
IS_RED = lambda c: c[0] > 235 and c[1] < 40 and 25 < c[2] < 85
IS_PINK = lambda c: near(c, (242, 184, 197), 14)
IS_HAIR = lambda c: near(c, (217, 217, 217), 8)


def find_rows(im, OX, OY, y0=270, y1=640):
    """Row card top/bottom borders: rows where most of the card width
    (x96..544, clear of corners/text/scrollbar) is light neutral gray.
    Borders land on fractional y and AA to 217..254, so accept the whole
    near-white gray band; the 60%-of-width threshold rules out text."""
    span = range(96, 545, 2)
    need = len(span) * 0.6
    lines = []
    for y in range(y0, y1):
        cnt = 0
        for x in span:
            c = im.getpixel((OX + x, OY + y))
            if 195 <= c[0] <= 254 and abs(c[0] - c[2]) <= 3:
                cnt += 1
        if cnt >= need:
            lines.append(y)
    # group consecutive y into border lines
    groups, cur = [], []
    for y in lines:
        if cur and y - cur[-1] > 3:
            groups.append(sum(cur) // len(cur))
            cur = []
        cur.append(y)
    if cur:
        groups.append(sum(cur) // len(cur))
    rows = []
    for i in range(0, len(groups) - 1, 2):
        rows.append((groups[i], groups[i + 1]))
    return rows


def wait_for(pred, timeout=8.0, interval=0.25):
    end = time.time() + timeout
    while time.time() < end:
        v = pred()
        if v:
            return v
        time.sleep(interval)
    return pred()


def md5(path):
    return hashlib.md5(open(path, "rb").read()).hexdigest()


def catalog_pick(variant):
    cat = json.load(open(os.path.join(REPO, "crates/asr24live-models/catalog.json")))
    vs = cat["variants"] if isinstance(cat, dict) and "variants" in cat else cat
    v = next(v for v in vs if v["variant"] == variant)
    return v["pick"]["filename"], v["pick"]["size_bytes"]


def type_query(dpy, win, q, expect_rows):
    """Focus the search field, type q, verify the exact row count (the
    only reliable proof the query applied — synthetic key events
    occasionally transpose characters). On mismatch: clear, pause, and
    retype, up to 3 attempts total."""
    click(dpy, win, P_SEARCH)
    time.sleep(0.3)
    for attempt in range(3):
        if attempt:
            log(f"  ! query {q!r} gave {len(rows)} rows (want {expect_rows}) — "
                f"clear + retry {attempt + 1}/3")
            clear_field(dpy, win)
            time.sleep(1.5)
        type_text(dpy, win, q)
        time.sleep(0.9)
        s = shot("tmp-query")
        im, (OX, OY) = load(s), origin_of(dpy, win)
        log(f"    origin {OX},{OY} ({s})")
        rows = find_rows(im, OX, OY)
        if len(rows) == expect_rows:
            return rows, im, (OX, OY)
    return rows, im, (OX, OY)


# --------------------------------------------------------------------- main

def main():
    dpy = display.Display()
    fname, fsize = catalog_pick("whisper-small")
    target = MODELS / fname

    global EXPECTED_MD5, OUR_PID
    # Fresh backup each run: the invariant is "the harness restores what
    # it found" — the user's own settings may differ from older runs.
    shutil.copy(CONFIG, CONFIG_ORIG)
    EXPECTED_MD5 = md5(CONFIG_ORIG)
    check("config backed up (md5 recorded)", md5(CONFIG_ORIG) == md5(CONFIG), EXPECTED_MD5)
    if MODELS.exists():
        shutil.rmtree(MODELS)

    applog = open(os.path.join(OUT, "app.log"), "w")
    proc = subprocess.Popen(
        # Phase 10: no subcommands — bare invocation opens the GUI.
        [os.path.join(REPO, "target/debug/asr24live")],
        cwd=REPO, stdout=applog, stderr=subprocess.STDOUT,
    )
    OUR_PID = proc.pid
    try:
        # ---------------------------------------------------------- launch
        win = wait_for(lambda: find_client(dpy), timeout=15)
        check("window opens", win is not None)
        time.sleep(1.2)
        g = win.get_geometry()
        check("home window 640x700", (g.width, g.height) == (640, 700), (g.width, g.height))
        check("home title", title_of(win) == "asr24live", title_of(win))
        s = shot("01-home")
        im, (OX, OY) = load(s), origin_of(dpy, win)
        log(f"    origin {OX},{OY} ({s})")
        check("home canvas white", near(px(im, OX, OY, (630, 690)), (255, 255, 255)),
              px(im, OX, OY, (630, 690)))

        # ------------------------------------------------------------- nav
        click(dpy, win, P_NAV)
        ok = wait_for(lambda: win.get_geometry().height == 909, timeout=5)
        check("nav -> settings window 909 tall", bool(ok))
        time.sleep(0.6)
        check("settings title", title_of(win) == "asr24live settings", title_of(win))
        shot("02-settings")

        # -------------------------------------------------- open the modal
        click(dpy, win, P_BROWSE)
        time.sleep(1.6)
        s = shot("03-modal")
        im, (OX, OY) = load(s), origin_of(dpy, win)
        log(f"    origin {OX},{OY} ({s})")
        check("scrim exact 40%", near(px(im, OX, OY, P_SCRIM), (153, 153, 153)), px(im, OX, OY, P_SCRIM))
        check("panel white", near(px(im, OX, OY, P_PANEL), (255, 255, 255)), px(im, OX, OY, P_PANEL))
        check("search #fafafa", near(px(im, OX, OY, P_SEARCH), (250, 250, 250)), px(im, OX, OY, P_SEARCH))
        check("chip All selected (black)", near(px(im, OX, OY, P_CHIP_ALL), (0, 0, 0), 4),
              px(im, OX, OY, P_CHIP_ALL))
        check("chip Small unselected (white)", IS_WHITE(px(im, OX, OY, P_CHIP_SM)),
              px(im, OX, OY, P_CHIP_SM))
        check("card white", IS_WHITE(px(im, OX, OY, P_CARD)), px(im, OX, OY, P_CARD))
        # No models yet (the harness wipes the dir) → the modal opens on
        # the Download tab, underlined.
        check("Download tab active (underlined)",
              max(px(im, OX, OY, (P_TAB_DOWNLOAD[0], 173))) <= 24,
              px(im, OX, OY, (P_TAB_DOWNLOAD[0], 173)))
        check("Installed tab inactive (no underline)",
              IS_WHITE(px(im, OX, OY, (P_TAB_INSTALLED[0], 173))),
              px(im, OX, OY, (P_TAB_INSTALLED[0], 173)))
        n, _ = scan(im, OX, OY, R_LINK, IS_LINK)
        check("footer has no local-file link", n == 0, n)
        n, _ = scan(im, OX, OY, R_X, IS_MUTED)
        check("close X present", n > 0, n)
        rows = find_rows(im, OX, OY)
        check("full list has rows", len(rows) >= 3, len(rows))
        if not rows:
            raise Abort("no rows in full list")
        r1top, r1bot = rows[0]
        n, dl_c = scan(im, OX, OY, (380, r1bot - 48, 560, r1bot - 6), IS_LIME)
        check("row-1 Download lime", n > 100, n)
        n, _ = scan(im, OX, OY, (96, r1top - 2, 544, r1top + 3),
                    lambda c: 195 <= c[0] <= 254 and abs(c[0] - c[2]) <= 3)
        check("row hairline present", n > 200, n)

        # ------------------------------------------ chips (dimming bug!)
        click(dpy, win, P_CHIP_SM)
        time.sleep(0.8)
        s = shot("04-chip-small")
        im, (OX, OY) = load(s), origin_of(dpy, win)
        log(f"    origin {OX},{OY} ({s})")
        check("[dimming] panel stays white after chip click",
              near(px(im, OX, OY, P_PANEL), (255, 255, 255)), px(im, OX, OY, P_PANEL))
        check("[dimming] search stays #fafafa",
              near(px(im, OX, OY, P_SEARCH), (250, 250, 250)), px(im, OX, OY, P_SEARCH))
        check("[dimming] card stays white",
              IS_WHITE(px(im, OX, OY, P_CARD)), px(im, OX, OY, P_CARD))
        check("[dimming] scrim still exact 153",
              near(px(im, OX, OY, P_SCRIM), (153, 153, 153)), px(im, OX, OY, P_SCRIM))
        n, _ = scan(im, OX, OY, (84, r1bot - 48, 560, r1bot - 6), IS_LIME)
        check("[dimming] row-1 Download lime exact", n > 100, n)
        check("chip Small now selected (black+hover)",
              max(px(im, OX, OY, P_CHIP_SM)) <= 40, px(im, OX, OY, P_CHIP_SM))
        check("chip All now unselected", IS_WHITE(px(im, OX, OY, P_CHIP_ALL)),
              px(im, OX, OY, P_CHIP_ALL))

        click(dpy, win, P_CHIP_ALL)
        time.sleep(0.8)
        s = shot("05-chip-all")
        im, (OX, OY) = load(s), origin_of(dpy, win)
        log(f"    origin {OX},{OY} ({s})")
        check("[dimming] panel white after 2nd chip click",
              near(px(im, OX, OY, P_PANEL), (255, 255, 255)), px(im, OX, OY, P_PANEL))
        check("chip All selected again (black+hover)",
              max(px(im, OX, OY, P_CHIP_ALL)) <= 40, px(im, OX, OY, P_CHIP_ALL))

        # ---------------------------------------------------------- search
        rows, im, (OX, OY) = type_query(dpy, win, "whisper-small", 2)
        s = shot("06-search")
        im, (OX, OY) = load(s), origin_of(dpy, win)
        log(f"    origin {OX},{OY} ({s})")
        rows = find_rows(im, OX, OY)
        check("search filters to 2 rows", len(rows) == 2, len(rows))
        if len(rows) != 2:
            raise Abort("search did not apply")
        check("[dimming] panel white after typing",
              near(px(im, OX, OY, P_PANEL), (255, 255, 255)), px(im, OX, OY, P_PANEL))
        r1top, r1bot = rows[0]
        n, dl_c = scan(im, OX, OY, (380, r1bot - 48, 560, r1bot - 6), IS_LIME)
        check("row-1 still Download lime", n > 100, n)

        # -------------------------------------------------------- download
        if dl_c:
            click(dpy, win, dl_c)
        prog = wait_for(
            lambda: scan(load(shot("07-progress")), *origin_of(dpy, win),
                         (84, rows[0][1] - 48, 400, rows[0][1] - 6), IS_LIME)[0] > 20,
            timeout=12, interval=0.8,
        )
        s = shot("07-progress")
        im, (OX, OY) = load(s), origin_of(dpy, win)
        log(f"    origin {OX},{OY} ({s})")
        n, prog_c = scan(im, OX, OY, (84, r1bot - 48, 400, r1bot - 6), IS_LIME)
        check("progress bar lime", n > 20, n)
        n, cancel_c = scan(im, OX, OY, (400, r1bot - 48, 560, r1bot - 4), IS_MUTED)
        # the pct text's AA also reads muted — Cancel is the rightmost
        # cluster, so re-centroid on the right 35% of the muted x-range
        if n:
            pts = [x for y in range(OY + r1bot - 48, OY + r1bot - 4)
                   for x in range(OX + 400, OX + 560)
                   if IS_MUTED(im.getpixel((x, y)))]
            if pts:
                lo, hi = min(pts), max(pts)
                cut = lo + 0.65 * (hi - lo)
                sel = [(x, y) for y in range(OY + r1bot - 48, OY + r1bot - 4)
                       for x in range(OX + 400, OX + 560)
                       if x >= cut and IS_MUTED(im.getpixel((x, y)))]
                if sel:
                    cancel_c = (sum(p[0] for p in sel) // len(sel) - OX,
                                sum(p[1] for p in sel) // len(sel) - OY)
        check("Cancel text visible", n > 8, f"n={n} at {cancel_c}")
        check("[dimming] panel white during download",
              near(px(im, OX, OY, P_PANEL), (255, 255, 255)), px(im, OX, OY, P_PANEL))

        # cancel (colour-driven click on the Cancel text)
        if cancel_c:
            click(dpy, win, cancel_c)
        time.sleep(1.2)
        s = shot("08-cancelled")
        im, (OX, OY) = load(s), origin_of(dpy, win)
        log(f"    origin {OX},{OY} ({s})")
        parts = list(MODELS.glob("*.part"))
        check(".part retained after cancel", len(parts) == 1, [p.name for p in parts])
        n, dl_c = scan(im, OX, OY, (380, r1bot - 48, 560, r1bot - 6), IS_LIME)
        check("row back to Download lime", n > 100, n)
        n_right = sum(
            1 for y in range(OY + r1bot - 48, OY + r1bot - 4)
            for x in range(OX + 470, OX + 560)
            if IS_MUTED(im.getpixel((x, y)))
        )
        check("Cancel gone after cancel", n_right < 8, n_right)
        check("[dimming] panel white after cancel",
              near(px(im, OX, OY, P_PANEL), (255, 255, 255)), px(im, OX, OY, P_PANEL))

        # download to completion (resumes from .part)
        if dl_c:
            click(dpy, win, dl_c)
        done = wait_for(
            lambda: target.exists() and target.stat().st_size == fsize
            and not list(MODELS.glob("*.part")),
            timeout=300, interval=1.0,
        )
        check(f"download completed ({fname}, {fsize} bytes)", bool(done))
        time.sleep(1.5)
        s = shot("09-downloaded")
        im, (OX, OY) = load(s), origin_of(dpy, win)
        log(f"    origin {OX},{OY} ({s})")
        rows = find_rows(im, OX, OY)
        check("rows still 2 after download", len(rows) == 2, len(rows))
        r1top, r1bot = rows[0]
        n, _ = scan(im, OX, OY, (380, r1bot - 48, 560, r1bot - 6), IS_LIME)
        check("Download gone (no lime)", n == 0, n)
        n, del_c = scan(im, OX, OY, (400, r1bot - 48, 560, r1bot - 4), IS_RED)
        check("Delete red text present", n > 8, n)
        check("[dimming] panel white after download",
              near(px(im, OX, OY, P_PANEL), (255, 255, 255)), px(im, OX, OY, P_PANEL))

        # ------------------------------------------------------------- Use
        # Use box sits left of the red Delete text (gap 12, box ~58 wide)
        cfg_ok = None
        for attempt in range(3):
            s = shot(f"10-use-try{attempt}")
            im, (OX, OY) = load(s), origin_of(dpy, win)
            log(f"    origin {OX},{OY} ({s})")
            rows_t = find_rows(im, OX, OY)
            if not rows_t:
                break
            r1t, r1b = rows_t[0]
            n, del_c = scan(im, OX, OY, (400, r1b - 48, 560, r1b - 4), IS_RED)
            if n <= 8 or not del_c:
                break
            click(dpy, win, (del_c[0] - 62, del_c[1]))
            cfg_ok = wait_for(
                lambda: json.load(open(CONFIG)).get("model", "").endswith(fname),
                timeout=3, interval=0.3,
            )
            if cfg_ok:
                break
        cfg_model = json.load(open(CONFIG)).get("model", "")
        check("Use wrote model to config", cfg_model.endswith(fname), cfg_model)
        time.sleep(0.8)
        s = shot("10-used")
        im, (OX, OY) = load(s), origin_of(dpy, win)
        log(f"    origin {OX},{OY} ({s})")
        rows = find_rows(im, OX, OY)
        r1top, r1bot = rows[0]
        n, _ = scan(im, OX, OY, (350, r1top + 4, 556, r1top + 34), IS_BLACK)
        check("in-use badge (black) on row 1", n > 30, n)
        check("[dimming] panel white after Use",
              near(px(im, OX, OY, P_PANEL), (255, 255, 255)), px(im, OX, OY, P_PANEL))

        # ------------------------------------------------ delete prompt guard
        n, del_c = scan(im, OX, OY, (400, r1bot - 48, 560, r1bot - 4), IS_RED)
        check("Delete text before prompt", n > 8, n)
        if del_c:
            click(dpy, win, del_c)
        pink = wait_for(lambda: scan(load(shot("11-guard")), *origin_of(dpy, win),
                                     R_PROMPT, IS_PINK)[0] > 100,
                        timeout=8, interval=0.8)
        s = shot("11-guard")
        im, (OX, OY) = load(s), origin_of(dpy, win)
        log(f"    origin {OX},{OY} ({s})")
        n, _ = scan(im, OX, OY, R_PROMPT, IS_PINK)
        check("guard: Delete disabled (pink)", n > 100, n)
        n, _ = scan(im, OX, OY, R_PROMPT, IS_RED)
        check("guard: red in-use warning", n > 15, n)
        click(dpy, win, P_BACKDROP)
        gone = wait_for(lambda: scan(load(shot("12-guard-off")), *origin_of(dpy, win),
                                     R_PROMPT, IS_PINK)[0] == 0,
                        timeout=8, interval=0.8)
        check("prompt dismissed", bool(gone))
        check("modal still open (scrim 153)",
              near(px(load(os.path.join(OUT, "12-guard-off.png")), *origin_of(dpy, win), P_SCRIM),
                   (153, 153, 153)))

        # -------------------------------------------------- restore config
        shutil.copy(CONFIG_ORIG, CONFIG)
        check("config restored (md5 pristine)", md5(CONFIG) == EXPECTED_MD5, md5(CONFIG))

        # close + reopen modal so the in-use snapshot rescans
        click(dpy, win, P_X_CLOSE)
        gone = wait_for(lambda: near(px(load(shot("13-settings")), *origin_of(dpy, win), P_SCRIM),
                                     (255, 255, 255)),
                        timeout=8, interval=0.8)
        check("modal closed (settings visible)", bool(gone))
        click(dpy, win, P_BROWSE)
        opened = wait_for(lambda: near(px(load(shot("14-reopen")), *origin_of(dpy, win), P_SCRIM),
                                       (153, 153, 153)),
                          timeout=8, interval=0.8)
        check("modal reopened", bool(opened))
        # A model is installed now, so the modal opens on the Installed
        # tab — switch to Download for the rest of the flow.
        click(dpy, win, P_TAB_DOWNLOAD)
        time.sleep(0.8)
        s = shot("14a-reopen-tab")
        im, (OX, OY) = load(s), origin_of(dpy, win)
        log(f"    origin {OX},{OY} ({s})")
        check("Download tab active after reopen",
              max(px(im, OX, OY, (P_TAB_DOWNLOAD[0], 173))) <= 24,
              px(im, OX, OY, (P_TAB_DOWNLOAD[0], 173)))
        check("Installed underline gone",
              IS_WHITE(px(im, OX, OY, (P_TAB_INSTALLED[0], 173))),
              px(im, OX, OY, (P_TAB_INSTALLED[0], 173)))
        # re-apply the search so whisper-small's row is visible
        rows, im, (OX, OY) = type_query(dpy, win, "whisper-small", 2)
        s = shot("14-reopen")
        im, (OX, OY) = load(s), origin_of(dpy, win)
        log(f"    origin {OX},{OY} ({s})")
        rows = find_rows(im, OX, OY)
        check("reopened: search gives 2 rows", len(rows) == 2, len(rows))
        if len(rows) != 2:
            raise Abort("reopened search did not apply")
        r1top, r1bot = rows[0]
        n, del_c = scan(im, OX, OY, (400, r1bot - 48, 560, r1bot - 4), IS_RED)
        check("reopened: whisper-small row shows Delete", n > 8, n)
        n2, _ = scan(im, OX, OY, (350, r1top + 4, 556, r1top + 34), IS_BLACK)
        check("in-use badge gone after restore", n2 == 0, n2)

        # ------------------------------------------------------ real delete
        if del_c:
            click(dpy, win, del_c)
        red = wait_for(lambda: scan(load(shot("15-delete-prompt")), *origin_of(dpy, win),
                                    R_PROMPT, IS_RED)[0] > 400,
                       timeout=8, interval=0.8)
        s = shot("15-delete-prompt")
        im, (OX, OY) = load(s), origin_of(dpy, win)
        log(f"    origin {OX},{OY} ({s})")
        n, red_c = scan(im, OX, OY, R_PROMPT, IS_RED)
        check("enabled Delete button (red fill)", n > 400, n)
        if red_c:
            click(dpy, win, red_c)
        # no screenshot polling right after the click: `import` grabs the
        # server ~1s per shot and the compositor can lag behind; rest
        # first, then verify.
        time.sleep(2.5)
        deleted = wait_for(lambda: not target.exists(), timeout=8, interval=0.3)
        check("model file deleted", bool(deleted))
        time.sleep(0.8)
        s = shot("16-deleted")
        im, (OX, OY) = load(s), origin_of(dpy, win)
        log(f"    origin {OX},{OY} ({s})")
        n, _ = scan(im, OX, OY, (380, 260, 560, 620), IS_LIME)
        check("a Download lime returned", n > 100, n)
        check("[dimming] panel white after delete",
              near(px(im, OX, OY, P_PANEL), (255, 255, 255)), px(im, OX, OY, P_PANEL))

        # ------------------------- qwen search: Recommended badge visible
        # "qwen" matches 3 variants; qwen3-asr-0.6b (the badge target)
        # has the fewest params -> row 3, inside the viewport.
        rows, im, (OX, OY) = type_query(dpy, win, "qwen", 3)
        s = shot("17-qwen-badge")
        im, (OX, OY) = load(s), origin_of(dpy, win)
        log(f"    origin {OX},{OY} ({s})")
        rows = find_rows(im, OX, OY)
        check("qwen search -> 3 rows", len(rows) == 3, len(rows))
        if len(rows) == 3:
            r3top, _ = rows[2]
            n, _ = scan(im, OX, OY, (300, r3top + 4, 556, r3top + 34), IS_LIME)
            check("Recommended badge lime on qwen3-asr-0.6b row", n > 50, n)

        # close modal
        click(dpy, win, P_X_CLOSE)
        gone = wait_for(lambda: near(px(load(shot("18-final")), *origin_of(dpy, win), P_SCRIM),
                                     (255, 255, 255)),
                        timeout=8, interval=0.8)
        check("modal closed at end", bool(gone))

        # ----------------------------------------------------------- final
        check("final config md5 pristine", md5(CONFIG) == EXPECTED_MD5, md5(CONFIG))
        leftovers = list(MODELS.glob("*")) if MODELS.exists() else []
        check("models dir empty/gone", not leftovers, [str(p) for p in leftovers])
        if MODELS.exists() and not any(MODELS.iterdir()):
            MODELS.rmdir()
        check("models dir removed", not MODELS.exists())
    except Abort as e:
        log(f"ABORTED: {e}")
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            proc.kill()
        time.sleep(0.5)
        alive = subprocess.run(["pgrep", "-f", "target/debug/asr24live"],
                               capture_output=True).returncode == 0
        check("no asr24live process left", not alive)
        if md5(CONFIG) != EXPECTED_MD5:
            shutil.copy(CONFIG_ORIG, CONFIG)
            log("!! config was dirty — restored from backup")

    failed = [n for n, ok in CHECKS if not ok]
    log(f"\n{len(CHECKS) - len(failed)}/{len(CHECKS)} checks passed")
    if failed:
        log("FAILED: " + "; ".join(failed))
        return 1
    log("ALL CHECKS PASSED")
    return 0


if __name__ == "__main__":
    sys.exit(main())
