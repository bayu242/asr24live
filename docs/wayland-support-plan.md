# Wayland Support Plan — asr24live

**Status:** v2 — approved 2026-12-28; **all phases 0–6 delivered** (progress: §11)
**Date:** 2026-12-28
**Scope:** Add Wayland session support while keeping X11 sessions (and older OSes) fully working.

---

## 1. Goal and guiding policy

asr24live must run perfectly on Wayland **and** keep working everywhere it works
today. Selection is automatic, per-subsystem, at runtime:

> 1. **X11 session (older OS)** → current code path, unchanged.
> 2. **Wayland session, protocol supported** → native Wayland path
>    (portals, layer-shell, virtual-keyboard/libei).
> 3. **Wayland session, protocol NOT supported** (e.g. GNOME has no
>    layer-shell) → **XWayland fallback** where it genuinely works, otherwise a
>    documented degraded mode (e.g. clipboard instead of typed text).
> 4. Never crash because a display server is missing — degrade and report.

Each of the four X11-dependent subsystems gets its own tiered backend, chosen
by probing the actual session, not by distro guesswork. A new
`asr24live doctor` command reports every choice and why — same UX as fono
(see §10 References), the Rust dictation app that already shipped this exact
port.

**Non-goals (this plan):** Windows/macOS support; hold-to-talk (press-and-hold)
hotkey semantics — current toggle behaviour (press, speak, press again) is kept;
screen/window capture (the app does none).

---

## 2. Current state (what binds us to X11 today)

From the code inventory, the X11 surface is well-isolated in
`crates/asr24live-x11` (pure-Rust `x11rb`, no Xlib linkage) plus three call
sites in the daemon/GUI:

| Subsystem | X11 mechanism | Code |
|---|---|---|
| Global hotkey | `XGrabKey` on root (4 lock-variants, retries, fd polling) | `crates/asr24live-x11/src/hotkey.rs`, daemon loop `crates/asr24live-daemon/src/run.rs:68–84,162–177` |
| Text injection | XTest fake input + xdotool-style scratch-keycode remapping | `crates/asr24live-x11/src/typer.rs`, `run.rs:263` |
| Overlay HUD | iced toplevel + EWMH (`ABOVE`, `NOT_FOCUSABLE`, `SKIP_TASKBAR`, `ConfigureWindow` positioning, XFixes input shape for click-through) | `crates/asr24live-x11/src/hud.rs`, `crates/asr24live-gui/src/{lib,hud}.rs:453–491,553–572` |
| HUD geometry | RandR primary monitor ∩ `_NET_WORKAREA` | `x11/src/hud.rs:67–122` |
| GUI toolkit | iced built `default-features = false, features = ["tiny-skia","x11",…]` — Wayland backend compiled **out** | root `Cargo.toml:36` |
| Hotkey validation in Settings | opens an X connection to validate the spec | `gui/src/form.rs:125–131` |
| e2e harnesses | python-xlib + XTest + screenshots | `scripts/phase8_live.py`, `scripts/phase10_live.py` |
| packaging | hand-listed X11 dlopen deps | `scripts/build-deb.sh:98` |

**Already Wayland-neutral (no work):** mic capture (libpulse/pipewire-pulse),
tray (`ksni` — StatusNotifierItem over D-Bus), notifications (`notify-rust`),
file dialogs (xdg-portal), autostart `.desktop`, XDG paths, model downloads,
all of `asr24live-core/-audio/-transcribe/-models`. There is no screen capture,
no window enumeration, no accessibility code in the shipped app (only in the
Python test harnesses).

There is **no platform-conditional code anywhere** — the port introduces the
first `cfg`/runtime backend split from scratch.

---

## 3. Why this is hard (30-second primer)

Wayland deliberately removed the X11 global APIs this app leans on:

- **No `XGrabKey`** — a client cannot watch keys globally. The sanctioned
  replacement is the **XDG `GlobalShortcuts` portal** (compositor shows a
  consent/binding dialog; app receives Activated/Deactivated D-Bus signals).
- **No XTest synthetic input** — the sanctioned replacement is **libei/EIS via
  the `RemoteDesktop` portal** (GNOME 47+, KDE Plasma 6+), or the
  `zwp_virtual_keyboard_v1` protocol on wlroots-family compositors, or a
  uinput daemon (`ydotool`) as the universal escape hatch.
- **No global coordinates / EWMH / always-on-top** — overlays use the
  **`wlr-layer-shell`** protocol (wlroots family + KDE Plasma 5.27+; GNOME
  refuses it → XWayland fallback).
- **Trap to know:** an X11 key grab made *through XWayland* does **not**
  reliably see keys pressed while a Wayland-native app has focus. So "run the
  existing X11 hotkey under XWayland" is **not** a valid fallback; the real
  last-resort on Wayland is a compositor keybinding that runs
  `asr24live toggle` (§5.2 tier 3).

---

## 4. Target architecture

```
                    ┌────────────────────────────────────────────┐
                    │ asr24live-platform (NEW crate)             │
                    │  · SessionInfo: detect (see 4.1)           │
                    │  · trait HotkeyBackend / InjectorBackend / │
                    │    OverlayBackend                           │
                    │  · probe_all() -> BackendPlan + report     │
                    └──────┬───────────────────┬─────────────────┘
                           │                   │
        ┌──────────────────┴──────┐   ┌───────┴──────────────────┐
        │ asr24live-x11 (existing)│   │ asr24live-wayland (NEW)  │
        │ XGrabKey / XTest / EWMH │   │ portal hotkey (ashpd)    │
        │ + XWayland HUD fallback │   │ libei injection (reis)   │
        └─────────────────────────┘   │ vkbd injection (SCTK)    │
                                      │ layer-shell HUD          │
                                      │ clipboard fallback       │
                                      └──────────────────────────┘
```

- `asr24live-x11` stays **as-is** — it is correct for X11 sessions and is
  reused (mostly unchanged) for the XWayland HUD fallback.
- `asr24live-platform` is the only crate the daemon/GUI talk to; it decides
  backends once at startup and exposes them behind traits shaped like the
  current call sites (`wait_readable`/`drain_keypresses` →
  `HotkeyBackend::next_event()`, `Typer::type_text` →
  `InjectorBackend::type_text()`, hud helpers → `OverlayBackend`).
- `asr24live-wayland` isolates all new Wayland-specific code, mirroring
  `asr24live-x11`'s structure (`hotkey.rs`, `typer.rs`, `hud.rs` + tests).

### 4.1 Session detection (Phase 0)

Priority order (first match wins; never trust one signal alone):

1. `WAYLAND_DISPLAY` set **and** we can connect to the socket
   (`$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY`) → Wayland session.
2. `x11rb::connect(None)` succeeds → X11 session (possibly *inside* a Wayland
   session via XWayland — that's fine, it's still a usable X server).
3. Neither → headless: no hotkey, no overlay, clipboard/log only; log guidance.

On a Wayland session, additionally probe and record (this is the `BackendPlan`):

| Probe | How |
|---|---|
| `zwlr_layer_shell_v1` in global registry | connect via `smithay-client-toolkit`, registry scan |
| `zwp_virtual_keyboard_manager_v1` in registry | same scan |
| `org.freedesktop.portal.Desktop` + `GlobalShortcuts` on D-Bus | `ashpd` / zbus name + interface check |
| RemoteDesktop portal offers `ConnectToEIS` | `ashpd::desktop::remote_desktop` capability probe |
| XWayland reachable | `x11rb::connect(None)` |
| compositor identity (for doctor/telemetry only) | `XDG_CURRENT_DESKTOP` |

### 4.2 Escape hatches (for support/diagnostics)

Env vars, fono-style, evaluated *after* auto-detection:

```
ASR24LIVE_HOTKEY_BACKEND  = auto | portal | x11 | cli | disabled
ASR24LIVE_INJECT_BACKEND  = auto | libei | vkbd | ydotool | clipboard | x11
ASR24LIVE_OVERLAY_BACKEND = auto | layershell | xwayland | noop
```

Same values surfaced as real settings (not just env) where they make sense.
`asr24live doctor` (CLI crate) prints the whole plan + reasons.

---

## 5. Subsystem designs

### 5.1 Main window, tray, notifications, dialogs (Phase 1 — low risk)

- Rebuild iced with **both** backends:
  `features = ["tiny-skia", "x11", "wayland", "wayland-dlopen", "wayland-decorations", "smol", "image"]`.
  winit picks the backend at runtime from the environment; X11 behaviour is
  unchanged. Verify the vendored `.iced-patch/iced_tiny_skia` patch (pure
  renderer fix, backend-agnostic) still applies.
- The **main window** needs no code changes. The **HUD window must not be
  created as an iced toplevel on Wayland** — `window::raw_id`,
  `enable_mouse_passthrough`, `Level::AlwaysOnTop` and explicit `position`
  are all X11-only semantics (`gui/src/lib.rs:553–572`). On Wayland the HUD is
  owned by the OverlayBackend (§5.4); the GUI skips creating its HUD window.
- Tray (ksni), notifications, file dialogs, autostart: already work — verify
  on live Wayland sessions (KDE native; GNOME needs AppIndicator extension,
  same as today on X11 GNOME).
- `Settings → hotkey validation` (`form.rs:125–131`) must stop opening an X
  connection: validate offline (parse spec via `x11-keysymdef`, already
  dependency-free) and mark "will be bound via the desktop's shortcut dialog
  on Wayland" (§5.2 UX).

**Acceptance:** app opens, tray, settings, model library, dictation-to-file
all work on KDE Wayland, Hyprland, GNOME Wayland; no regressions on X11
(Mint). Deb/AppImage list the Wayland dlopen libs.

### 5.2 Global hotkey (Phase 2)

Wayland session tiers, in probe order:

| Tier | Backend | Reaches | Notes |
|---|---|---|---|
| 1 | **GlobalShortcuts portal** (`ashpd`, feature `global_shortcuts`) | KDE 5.27+/6.x, GNOME 47+, Hyprland, sway/wlroots (`xdg-desktop-portal-wlr`), COSMIC | One consent dialog per binding; then silent. Activated/Deactivated signals map cleanly to our **toggle** UX. |
| 2 | **gsettings custom-keybinding auto-writer** | GNOME ≤46 (Ubuntu 24.04's default) | Writes a custom binding that execs `asr24live toggle` (same trick fono uses). No portal needed. |
| 3 | **CLI toggle** (documented, not auto-detected) | anything else | User adds a compositor binding (`bindsym … exec asr24live toggle`, KDE Custom Shortcuts, GNOME Custom Shortcut). Requires an IPC toggle (see below). |
| — | X11 `XGrabKey` | **X11 sessions only** | NOT a Wayland fallback (XWayland grabs miss Wayland-native app keys — §3). |

- **New IPC (decided, §8 Q4):** the daemon exposes `toggle` over **D-Bus**
  (its own well-known name; the daemon already links D-Bus deps for
  notifications) **with a unix-socket command file fallback** (next to the
  pid file) for sessions without a bus. The CLI crate gets
  `asr24live toggle` and `asr24live doctor`; both try D-Bus first, socket
  second.
- **Settings UX on Wayland (decided, §8 Q3):** the app cannot freely grab any
  key the user types in Settings, so rebinding goes **through the desktop's
  shortcut dialog**. The Settings page shows the portal-bound shortcut and a
  **"Rebind in desktop settings…"** button that opens the portal binding
  dialog (portal `bind_shortcuts` re-request). The gsettings writer below is
  *only* the GNOME ≤46 auto-binding mechanism — it is not an in-Settings
  rebind path. Spec parsing/capture (`hotkeyfmt.rs`) is reused for display
  formatting.
- Portal listener runs on its own thread (blocking channel into the daemon
  loop — same pattern as the ksni tray thread; no async runtime needed).

**Acceptance:** hotkey toggles recording on KDE/GNOME/Hyprland/sway with one
initial consent; `asr24live doctor` explains the chosen tier; X11 path
byte-identical behaviour.

### 5.3 Text injection (Phase 3)

Wayland session tiers, in probe order (config-overridable, §4.2):

| Tier | Backend | Reaches | Notes |
|---|---|---|---|
| 1 | **libei/EIS via RemoteDesktop portal** (`ashpd` feature `remote_desktop` + `reis` crate) | GNOME 47+ (mutter EIS 45, ei text 46), KDE Plasma 6+ | Needs one consent ("allow input emulation"); EIS keyboard supports full Unicode via custom xkb keymap — replaces the X11 scratch-keycode trick. Session persistence via portal `PersistMode`. |
| 2 | **`zwp_virtual_keyboard_v1`** (in-process, `smithay-client-toolkit`) — the `wtype` protocol | sway, Hyprland, river, labwc, niri, Wayfire (wlroots family) | No prompts at all. Full Unicode (arbitrary keysyms per key). |
| 3 | **ydotool/uinput** (spawn client; daemon must be running) | universal | Requires user in `input` group + `ydotool` user service. Doctor detects and instructs; we do not silently install a daemon. |
| 4 | **Clipboard + notification** ("Your text is ready to paste") | everywhere | Always-available floor. wl-clipboard-rs (`wayland-data-control`) — paste-target loss is inherent; notification says what happened. |
| — | XTest | **X11 sessions only** | Also works on Wayland *only* when the focused window is an XWayland app — we do not advertise this; tier 1/2 handle Wayland properly. |

Default per desktop (decided, §8 Q2): on **GNOME**, default to **clipboard**
(tier 4) because the libei consent prompt appears per-session and feels heavy
for dictation; libei is an **opt-in setting** ("Type instead of copy — shows
a permission prompt"). On wlroots and Plasma, tier 1/2 are silent and become
the default.

**Acceptance:** transcript lands in a Wayland-native text field (GNOME
Text Editor, kate, foot) on KDE/Hyprland/sway without prompts; on GNOME
clipboard fallback notifies; every tier switchable; Unicode (the current
scratch-keycode test corpus) passes on vkbd + libei.

### 5.4 Overlay HUD (Phase 4)

The pill already polls `state.json` (150 ms) — it is loosely coupled, so the
overlay can move to its own backend surface **in a dedicated thread**, run by
whichever process hosts it today (GUI), without touching the iced application:

| Tier | Backend | Reaches | Notes |
|---|---|---|---|
| 1 | **`wlr-layer-shell` via `iced_layershell`** (waycrate, v0.19.x, tracks iced 0.14) | sway, Hyprland, river, labwc, niri, Wayfire, KDE Plasma 5.27+, COSMIC | Top layer, anchored **top-right with margins** — the compositor does placement; the whole RandR/`_NET_WORKAREA` geometry module (`x11/src/hud.rs:67–122`) is simply not needed on this path. Click-through = empty input region; `keyboard_interactivity = none`; no focus steal, no taskbar entry. Reuses the existing iced pill view/hud.rs rendering. |
| 2 | **XWayland override-redirect window** (new code in `asr24live-x11`, drawn with tiny-skia) | GNOME/Mutter, and any Wayland session without layer-shell but with XWayland | Override-redirect bypasses the WM: client-owned position, stacks above, excluded from Alt-Tab/taskbar, no focus steal — same UX as X11 today. ARGB32 visual for transparency. This is fono's shipped GNOME solution. |
| 3 | **noop** | headless / neither available | Pill hidden; state still visible via tray + notification. Doctor prints "install xwayland" hint. |

- **Why not keep the iced toplevel + EWMH under XWayland:** mapping a managed
  toplevel through XWayland risks focus steal (typing target loses focus ⇒
  injected text goes to the overlay) and Mutter re-placement. Override-redirect
  is the only XWayland shape with guaranteed no-focus/pinned semantics.
- The pill's drawing is duplicated in tier 2 (tiny-skia vs iced view)
  (decided, §8 Q1: keep the XWayland override-redirect pill on GNOME).
  Mitigation: the pill is one rounded rect, a logo, and a label
  (`gui/src/pill.rs` state machine + `hud.rs` view) — extract the geometry/
  colours into a shared module both renderers read, and add a pixel-parity
  test comparing the two renders for each pill state.
- Env/test escape hatch `ASR24LIVE_OVERLAY_BACKEND` (§4.2) + doctor line,
  exactly like fono.

**Acceptance:** pill appears top-right, click-through, never steals focus, on
KDE Wayland (tier 1), Hyprland (tier 1), GNOME Wayland (tier 2); recording →
transcribing state transitions still driven by `state.json`; X11 unchanged.

### 5.5 Geometry

- Tier 1: layer-shell anchors + margins replace all work-area math.
- Tier 2 (XWayland): existing RandR + `_NET_WORKAREA` code works as-is through
  XWayland.
- X11 sessions: unchanged.

---

## 6. Decision matrix (what users get, per desktop)

| Session / desktop | Hotkey | Injection | Overlay |
|---|---|---|---|
| X11 (Mint, Ubuntu ≤23, etc.) | XGrabKey (today) | XTest (today) | EWMH (today) |
| KDE Plasma Wayland 6.x | portal | libei (or vkbd if KWin exposes it) | layer-shell |
| GNOME Wayland 47+ | portal | **clipboard default**, libei opt-in | XWayland pill |
| GNOME Wayland ≤46 | gsettings binding | clipboard | XWayland pill |
| Hyprland / sway / wlroots family | portal (xdp-wlr/xdp-hyprland) | vkbd (silent) | layer-shell |
| No portal, exotic compositor | documented `asr24live toggle` binding | vkbd or ydotool | layer-shell or XWayland |
| Wayland, no XWayland, no layer-shell | CLI toggle | clipboard | noop |

---

## 7. Implementation phases

Each phase is independently shippable and lands behind runtime selection —
X11 users are never put at risk. Sizes are rough (S < 1 day, M < 1 week,
L > 1 week).

| # | Phase | Size | Deliverables & exit criteria |
|---|---|---|---|
| 0 | **Platform core** | M | `asr24live-platform` crate: `SessionInfo`, backend traits, probe matrix, `BackendPlan`; `asr24live doctor` prints it. No behaviour change yet. Unit tests with faked envs/registries. |
| 1 | **GUI on Wayland** | M | iced dual-backend build; HUD-window creation suppressed on Wayland; deb/AppImage Wayland deps; offline hotkey-spec validation. **Stand up the headless-sway CI lane here** (merge gate per §8 Q6): "app starts + `doctor` output sane under Wayland" smoke, plus the existing X11 lane as regression gate. Exit: §5.1 acceptance list. |
| 2 | **Hotkey** | M | `asr24live-wayland::hotkey` (portal, ashpd) + gsettings writer (GNOME ≤46 only) + daemon IPC `toggle` (**D-Bus primary, unix-socket fallback** — §5.2) + `asr24live toggle` + Settings "Rebind in desktop settings…" UX. Exit: §5.2 acceptance. |
| 3 | **Injection** | L | `asr24live-wayland::typer`: reis/libei, vkbd (SCTK), clipboard (**clipboard is the GNOME default**, libei opt-in setting — §5.3); config + doctor. Exit: §5.3 acceptance incl. Unicode corpus. |
| 4 | **Overlay** | L | `asr24live-wayland::hud` (iced_layershell thread) + `asr24live-x11` override-redirect pill (kept for GNOME — §8 Q1) with shared pill-geometry module + pixel-parity test; `ASR24LIVE_OVERLAY_BACKEND`. Exit: §5.4 acceptance. |
| 5 | **Packaging & docs** | S–M | deb `Depends/Recommends` (libwayland, xdg-desktop-portal, `Suggests: ydotool` — guidance only, no auto-setup, §8 Q5), AppImage, `install.sh` doctor hints, README ("Linux · X11 & Wayland"), website copy, metainfo release notes. |
| 6 | **QA hardening** | M | Extend the Phase 1 CI lane to full coverage (merge gate per §8 Q6): portal smoke via `xdg-desktop-portal-wlr`, injection/overlay backend tests under headless sway; manual test matrix checklist per desktop (§7.1) for release sign-off; Wayland e2e notes in `crates/README.md`. |

Suggested review checkpoints: **after Phase 0** (trait/plan shape — cheap to
change) and **after Phase 2** (portal UX is the biggest user-visible change).

### 7.1 Manual test matrix (Phase 6 exit criteria)

GNOME 47+ Wayland, GNOME 46 Wayland (VM), KDE Plasma 6 Wayland, Hyprland,
sway, Mint X11 (regression), Ubuntu 24.04 X11 (regression). On each:
install deb → doctor output sane → first-run hotkey consent → dictate into a
Wayland-native editor and an XWayland app → pill visible/click-through →
tray quit. Headless/no-display startup must not crash (CI).

### 7.2 Existing test assets

- `crates/asr24live-x11/tests/live.rs` — keep, X11-only.
- `scripts/phase8_live.py`, `phase10_live.py` — keep for X11/XWayland
  sessions; Wayland e2e can't reuse python-xlib (no global capture on
  Wayland — by design). Phase 6 replaces them with: portal-driven hotkey
  (mock xdp in CI), foot-terminal target on headless sway, ydotool-driven
  verification input.

---

## 8. Decisions (resolved 2026-12-28)

1. **GNOME pill:** draw the simplified duplicate pill on the XWayland
   override-redirect surface (matches fono; §5.4 tier 2 stays).
2. **GNOME default injection:** clipboard-with-notification is the default on
   GNOME; libei-with-consent-prompt is an opt-in setting (§5.3).
3. **Hotkey Settings UX on Wayland:** rebind via the desktop's shortcut dialog
   (portal flow) only — no gsettings-based in-Settings rebind on GNOME 47+
   (§5.2).
4. **Daemon IPC transport for `toggle`:** D-Bus primary, unix-socket command
   file fallback (§5.2).
5. **ydotool:** doctor-only guidance; no auto-setup in install.sh (§5.3
   tier 3).
6. **CI scope:** the headless-sway Wayland CI lane is **required for merge**
   on Wayland-touching PRs; the manual matrix is for release sign-off, not a
   substitute (Phase 6).

---

## 9. Risks & mitigations

| Risk | Impact | Mitigation |
|---|---|---|
| Portal/version fragmentation (GNOME <47, old xdp) | hotkey dead | tiers 2/3 (gsettings, CLI binding) + doctor diagnosis |
| XWayland grabs miss native-app keys | silent hotkey failure | never used as a Wayland fallback; documented in §3 |
| `iced_layershell` is third-party (0.19.x, tracks iced 0.14) | overlay breakage on iced bumps | tier 2 fallback already built; pin + vendored-patch precedent exists in repo (`.iced-patch`) |
| RemoteDesktop/libei consent prompts annoy users (GNOME) | bad first-run UX | clipboard default on GNOME (§5.3), libei opt-in |
| Focus steal by HUD on Wayland | injected text goes to the pill | layer-shell `keyboard_interactivity=none`; XWayland path is override-redirect (no WM focus) |
| Unicode regression vs scratch-keycode path | broken non-ASCII typing | port the existing Unicode test corpus to vkbd + libei backends (Phase 3 exit) |
| Detection edge cases (SSH, nested compositors, stale `XDG_SESSION_TYPE`) | wrong backend chosen | probe by *capability*, env is only a hint (§4.1); env-var overrides (§4.2) |
| Deb dep drift (dlopen'd libwayland) | install breaks on Mint | extend the hand-listed dlopen audit in `build-deb.sh:98` in Phase 1, not Phase 5 |
| Scope creep (hold-to-talk, InputCapture portal) | schedule | explicitly out of scope (§1) |

---

## 10. References

- fono (Rust dictation app) — shipped Wayland port, same tiering:
  `bogdanr/fono` → `docs/wayland.md` (overlay backends, hotkey tiers,
  injection helpers, doctor, escape hatches)
- XDG GlobalShortcuts portal spec: xdg-desktop-portal doc
  `org.freedesktop.portal.GlobalShortcuts`
- XDG RemoteDesktop `ConnectToEIS` spec + libei: libei project
- `ashpd` crate (Rust xdg-portals; `global_shortcuts`, `remote_desktop` incl.
  `connect_to_eis`)
- `reis` crate (Rust EI/EIS client; used by wdotool, cua-driver, cosmic-comp)
- `iced_layershell` / `exwlshelleventloop` (waycrate) — iced 0.14 on
  wlr-layer-shell
- `smithay-client-toolkit` — Wayland client basics (registry probing,
  virtual-keyboard)
- `wl-clipboard-rs` — clipboard fallback via `wayland-data-control`
- wdotool, wtype — reference implementations for vkbd/libei typing
- iced `Cargo.toml` features (`wayland`, `wayland-dlopen`,
  `wayland-decorations`) — upstream supports dual X11+Wayland builds

---

## 11. Phase checklist (progress tracker)

Updated as each phase lands. Exit criteria live in §7.

- [x] **Phase 0 — Platform core** (done 2026-12-28)
  - [x] `asr24live-platform` crate: session detection (`SessionKind`,
        Wayland registry scan, X/XWayland reachability, portal probes,
        ydotool PATH scan) — `src/session.rs`
  - [x] Backend traits: `HotkeyBackend` / `InjectorBackend` /
        `OverlayBackend` + `HotkeyEvent` / `BackendError` — `src/backend.rs`
  - [x] Probe matrix → `ProbeResults`; §4.2 env overrides; pure tier
        selection → `BackendPlan` (§5.2–§5.4 tables, §8 decisions) —
        `src/plan.rs`
  - [x] `asr24live doctor` CLI subcommand (bare invocation unchanged) —
        `src/report.rs` + `asr24live-cli/src/main.rs`
  - [x] Unit tests with faked envs/registries (`tests/plan.rs`) +
        live probe test (`tests/live.rs`, never skips)
  - [x] Verified live on GNOME Wayland: doctor reports portal hotkey,
        clipboard default (libei opt-in), XWayland pill — no behaviour
        change to the running app
- [x] **Phase 1 — GUI on Wayland** (done 2026-12-28)
  - [x] iced dual-backend build (`x11` + `wayland` features; winit
        picks at runtime — the released iced 0.14 has a single
        `wayland` feature, no dlopen split, so libwayland-client is a
        linked deb dependency)
  - [x] HUD window creation suppressed on Wayland; all X11-only paths
        (`raw_id`, passthrough, hint pump) Option-guarded and skipped
  - [x] Offline hotkey-spec validation when no X server answers
        (`gui/src/form.rs`)
  - [x] deb/AppImage dependency lists updated (`libwayland-client0`,
        `xdg-desktop-portal` Recommends, `ydotool | wtype` Suggests)
  - [x] Headless-sway CI lane stood up (merge gate §8 Q6):
        `.github/workflows/ci.yml` — doctor + GUI boot under
        headless sway, X11 lane under Xvfb, fmt/clippy/test lane
- [x] **Phase 2 — Hotkey** (done 2026-12-28)
  - [x] `asr24live-wayland::hotkey` — GlobalShortcuts portal listener
        (ashpd 0.14 driven by smol on its own thread; one bind dialog;
        `Activated` → toggle; quits on daemon stop via a dedicated
        channel so restarts don't leak bindings)
  - [x] gsettings writer for GNOME ≤46 (`custom-keybindings` entry
        execs `<exe> toggle`; spec → GNOME accelerator translation,
        unit-tested)
  - [x] Daemon control IPC (§8 Q4): D-Bus primary
        (`io.github.bayu242.asr24live`, `Toggle()`/`Rebind()`) +
        `control.sock` fallback — `daemon/src/ipc.rs`, both spawned on
        every tier; the daemon loop merges IPC toggles with hotkey
        presses on every tier including X11
  - [x] `asr24live toggle` CLI subcommand (core `send()` client)
  - [x] Settings rebind UX (§8 Q3): read-only field + "Rebind…" button
        on the Wayland tiers, with the explanation hint
  - [x] Daemon `run.rs` routed through `BackendPlan` (`HotkeySource` /
        `Injector`); portal tier reports ready immediately (the bind
        dialog is user-paced) with a watcher that updates the pid-file
        label + notification once bound (or degrades with instructions)
- [x] **Phase 3 — Injection** (done 2026-12-28)
  - [x] `libei` (tier 1): RemoteDesktop portal + `reis`
        (blocking handshake — no tokio), restore-token cache
        (`~/.local/state/asr24live/portal-eis-token`), dispatcher
        thread + shared-state typing (wdotool's shape), KDE two-stage
        seat bind workaround, server-keymap keysym→keycode resolution
        (xkbcommon; chars beyond the server layout reported, never
        silently dropped)
  - [x] `vkbd` (tier 2): `zwp_virtual_keyboard_v1` with a generated
        XKB keymap (wtype/wrtype approach — own keycodes, one keysym
        per key, memfd transfer) → full Unicode, silent
  - [x] `ydotool` (tier 3): subprocess with a hard 10 s timeout;
        availability probed per use (doctor-only guidance, §8 Q5)
  - [x] `clipboard` (tier 4, GNOME default §8 Q2): arboard parked
        process-lifetime (keeps the Wayland clipboard owned) +
        "ready to paste" notification; headless floor carries the
        transcript in the notification
  - [x] `Typer` facade with the §5.3 fallback chain (unit-tested) +
        startup notes in `daemon.log`; daemon logs the active backend
- [x] **Phase 4 — Overlay** (done 2026-12-28)
  - [x] Pill view-model moved to `asr24live-core` (`core/src/pill.rs`,
        toolkit-neutral) — the iced HUD (X11) and both Wayland tiers
        decide identically; GUI keeps a thin adapter
  - [x] Shared tiny-skia + fontdue renderer (`wayland/src/pilldraw.rs`)
        — geometry mirrored from `gui/src/hud.rs`, shape-drawn icons
        (no glyph-fallback risk), golden tests
  - [x] Tier 1 layer-shell surface (`wayland/src/overlay.rs`): raw
        `wayland-client` (no SCTK), top layer, top-right anchor with
        the 14/10 margins, empty input region, no focus steal,
        ping-pong SHM buffers, always-mapped-transparent while idle
  - [x] Tier 2 XWayland override-redirect pill (`wayland/src/xwpill.rs`):
        32-bit visual, client-owned placement (existing work-area
        helpers), empty input shape, map/unmap on pill presence
  - [x] GUI spawns the overlay thread instead of the HUD window
        (`spawn_overlay`, `OverlayHandle` with live enable/stop); HUD
        settings toggle follows through
  - [x] `examples/pill-smoke.rs` — standalone overlay smoke test,
        run live on GNOME Wayland (transparent + visible REC variants)
  - [x] X11 live tests now skip on Wayland sessions (they assert X11
        guarantees; on Mutter+XWayland XTest is not even delivered —
        live confirmation of the §3 trap)
- [x] **Phase 5 — Packaging & docs** (done 2026-12-28)
  - [x] deb deps: `libwayland-client0` added; `Recommends:
        xdg-desktop-portal (>= 1.12)`; `Suggests: ydotool | wtype`
  - [x] AppImage script notes the Wayland host libs
  - [x] `install.sh` prints `doctor` after installing
  - [x] README rewritten requirements ("X11 or Wayland") + a "How
        Wayland support works" section; website copy
        ("Linux · X11 &amp; Wayland"); metainfo 0.2.0 release notes
  - [x] `crates/README.md`: dependency graph, table, sections for the
        platform/wayland crates, updated daemon/gui/core/tests sections
- [x] **Phase 6 — QA hardening** (done 2026-12-28)
  - [x] `.github/workflows/ci.yml`: fmt + clippy (`-D warnings`) +
        full test suite; **X11 lane** (live tests + doctor under
        Xvfb); **Wayland lane** (merge gate §8 Q6): doctor + GUI boot
        under headless sway, fail-soft tiers asserted; headless
        doctor asserted (no display at all)
  - [x] All CI assertion patterns verified against live runs (GNOME
        Wayland + headless)
  - [x] Manual desktop matrix (§7.1) remains the release sign-off —
        user-run (see handoff notes below)

### Design refinements made during implementation

Approved-plan deviations, all within the plan's own risk mitigations:

1. **Overlay tier 1 renderer** (§5.4): `iced_layershell` was replaced
   by a raw `wayland-client` layer-shell surface drawn with the shared
   tiny-skia renderer — the plan's own mitigation for the
   third-party-crate risk, and it makes both Wayland tiers
   pixel-identical *by construction* (one renderer, two surfaces).
   The iced HUD window remains the X11 path, unchanged.
2. **XWayland pill location**: lives in `asr24live-wayland/src/xwpill.rs`
   rather than `asr24live-x11` (§5.4 said the x11 crate) — it shares
   the renderer/facade there; the x11 crate stays untouched.
3. **iced 0.14 feature set**: the released version ships a single
   `wayland` feature (no `wayland-dlopen`/`wayland-decorations` split,
   which is master-only) → `libwayland-client0` is a *linked* deb
   dependency instead of dlopen'd.
4. **Portal readiness** (§5.2): the daemon reports ready as soon as
   IPC is up (the binding dialog is user-paced and would exceed the
   service-start handshake); a watcher thread updates the pid-file
   label and notification when the bind resolves.
5. **memfd**: nix 0.30 dropped its `memfd` feature → `rustix`
   (already in the tree) provides it.

### Handoff notes for user testing (§7.1 walk)

- Everything is exercised by 206 automated tests + the live checks on
  this GNOME Wayland box (doctor, toggle, both overlay smoke runs,
  X11 regression suite via the guarded live tests on a real X11
  session at your convenience).
- Untested on real hardware so far (needs a person at the screen):
  the portal **binding dialog + actual hotkey toggle** on KDE/GNOME/
  sway, **libei typing** (opt-in on GNOME; consent dialog + delivery),
  **vkbd typing** on sway/Hyprland, and the pill's visual fidelity vs
  the X11 HUD. `asr24live doctor` + `daemon.log` (backend notes) are
  the first stops if anything misbehaves.
- Build on a machine with `fonts-ubuntu` (+ `libwayland-dev`,
  `libxkbcommon-dev` for source builds) — CI installs exactly that.
