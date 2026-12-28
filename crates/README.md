# Crates

The workspace builds one binary, **`asr24live`** (from `asr24live-cli`).
Everything below it is a library, one crate per concern. The crates sit
on top of each other in a straight line — no crate depends on the GUI:

```
asr24live-cli ── gui, platform, core
│
├── asr24live-platform ── (wayland-client, x11rb, zbus)
└── asr24live-gui
    ├── asr24live-daemon ── core, audio, transcribe, x11, platform, wayland
    ├── asr24live-models ── core
    └── asr24live-core, asr24live-audio, asr24live-transcribe, asr24live-x11, asr24live-wayland
```

| crate | one line |
|---|---|
| [`asr24live-core`](#asr24live-core) | config, XDG paths, pid file, live state, transcript log, notifications, control IPC |
| [`asr24live-platform`](#asr24live-platform) | session detection + X11/Wayland backend selection (`asr24live doctor`) |
| [`asr24live-wayland`](#asr24live-wayland) | Wayland tiers: portal hotkey, injection, overlay pill |
| [`asr24live-audio`](#asr24live-audio) | microphone capture and input-source enumeration (libpulse) |
| [`asr24live-transcribe`](#asr24live-transcribe) | in-process speech-to-text (transcribe.cpp, GGUF models) |
| [`asr24live-models`](#asr24live-models) | embedded model catalog + resumable downloads + model storage |
| [`asr24live-x11`](#asr24live-x11) | global hotkey grab and XTest typing, HUD window helpers |
| [`asr24live-daemon`](#asr24live-daemon) | the push-to-talk service loop (record → transcribe → type) |
| [`asr24live-gui`](#asr24live-gui) | the iced app: Home, Settings, model library, tray, overlay HUD |
| [`asr24live-cli`](#asr24live-cli) | the `asr24live` binary (argument parsing, nothing else) |

## asr24live-core

Shared foundations used by every other crate. Ported from the original
Python `core.py`; the files it writes stay **byte-identical** to what
that app produced, so existing installs keep working.

| module | what it does |
|---|---|
| `config` | `Config` (raw key/value), `Settings` (resolved), `Overrides`; `load_config` / `save_config` and `resolve` with the precedence **env var > config file > default** |
| `paths` | XDG locations: `~/.config/asr24live/config.json`, `~/.local/state/asr24live/…`, `~/.local/share/asr24live/models/` |
| `pid` | `daemon.pid` (hotkey + pid), `pid_alive`, cleanup — drives the status pill and tray label |
| `state` | `state.json`, the live recording/transcribing state the overlay HUD polls |
| `transcript` | `transcripts.log` append/parse (`ts [lang] duration text`), capped at the newest 20 lines, `recent_transcripts` for Home |
| `notify` | desktop notifications over D-Bus (`notify` / `notify_always`), no `notify-send` |
| `pyjson` | Python-compatible JSON formatting (config diffs stay clean) |
| `control` | the daemon control channel (plan §8 Q4): `send(Command::Toggle/Rebind)` — D-Bus primary, `control.sock` fallback; what `asr24live toggle`, compositor keybindings and the GUI's rebind button speak |
| `pill` | the overlay pill view-model (Python `hud.py::refresh`, lifted from the GUI for the Wayland plan): pure `state.json` → `Pill` decisions shared by the iced HUD and the Wayland overlay renderers |

Also holds the audio constants used everywhere: `SAMPLE_RATE = 16000` and
`MIN_SECONDS = 0.4` (shorter recordings are discarded).

## asr24live-audio

Microphone capture and source enumeration via libpulse — no `parec` /
`pactl` subprocesses.

- `capture` — `Capture` records on its own thread in 50 ms chunks and
  yields 16 kHz mono `i16`; `stop()` returns a `Recording`
  (`samples`, optional error). `record_seconds` is the simple
  blocking helper (mic test).
- `sources` — `list_sources()` reproduces `pactl list short sources`
  byte-for-byte (parity test against the real binary);
  `input_source_names()` is what Settings lists: capture devices only
  (`alsa_output.*` / `*.monitor` are filtered out by `is_input_name`).
- `Error::{Open, Connect}` keeps the wording users see
  (`recording failed: …`, `cannot list sources: …`).

Integration tests in `tests/` need a live PulseAudio/PipeWire server.

## asr24live-transcribe

In-process speech-to-text on top of `transcribe-cpp` (CPU build, GGUF
models). The model and session are loaded once and reused by
`Transcriber::transcribe_s16(&[i16], model, language, cancel)`, which
returns `Outcome { text, lang, took }`.

- `pcm` — `s16` → `f32` conversion for the model.
- `silence` — the RMS gate that drops silent or too-short recordings
  before the model runs (no hallucinated text).
- Cancellation goes through the library's abort token, not a signal.
- An empty result is `""` (the caller renders `(no speech detected)`),
  and truncated/repeated outputs surface as errors instead of partial
  text.

`tests/parity.rs` checks the pipeline against reference data.

## asr24live-models

Everything about models: what exists, how to get it, and where it lives.

- `catalog` — the embedded `catalog.json` (generated from transcribe.cpp's
  catalog by `scripts/gen-catalog.py`): sizes, languages, capabilities and
  the recommended pick. `Variant::is_asr()` keeps the list speech-to-text
  only; `filter()` is the library's search; `variant_for_file()` resolves
  a model path back to its entry (language options); `all_languages()` is
  the ASR language union.
- `download` — Hugging Face downloads with `reqwest` (rustls), a `.part`
  file + HTTP `Range` resume, progress events over an async channel, and
  a `Cancel` flag that keeps the partial file for the next attempt.
- `store` — the XDG models dir, `local_files()`, the *in-use* guard
  (`in_use` / `delete`) and `activate*()`, which write the chosen model
  path into `config.json`.

## asr24live-x11

The X11 side (Linux Mint default; no Wayland support). All of it uses
`x11rb` (pure Rust), so these helpers need no `libX11` linkage — the
GUI's winit loads its own X11 libraries at runtime.

- `hotkey` — `XGrabKey` on the root window so the hotkey is consumed
  globally, with CapsLock/NumLock variants, conflict retries, and
  `parse_spec` / `parse_hotkey` for `ctrl+shift+space`-style strings.
- `typer` — XTest fake key events type the transcript into the focused
  window; characters missing from the current layout are mapped onto an
  unused keycode on the fly.
- `hud` — work-area/placement math and the overlay hints
  (always-on-top, skip taskbar) for the HUD window.

Error messages keep the wording the GUI surfaces (`failed to start: …`).

## asr24live-platform

Session detection and backend selection — Phase 0 of the Wayland plan
(`docs/wayland-support-plan.md`). Probes the live session, picks one
backend per desktop-dependent subsystem, and explains itself. No
behaviour change yet: the daemon and GUI keep their X11 paths until
Phases 2–4 route through `BackendPlan`.

| module | what it does |
|---|---|
| `session` | fail-soft probes (plan §4.1): Wayland connect + one registry roundtrip (`zwlr_layer_shell_v1`, `zwp_virtual_keyboard_manager_v1`), X-server reachability via `x11rb` (XWayland on Wayland sessions), portal `version` properties over D-Bus (GlobalShortcuts; RemoteDesktop ≥ v2 = `ConnectToEIS`/libei), `ydotool` in PATH. A missing display server reads as "absent", never an error |
| `plan` | pure tier selection per plan §5.2–§5.4 from a `ProbeResults` snapshot + the §4.2 env overrides (`ASR24LIVE_{HOTKEY,INJECT,OVERLAY}_BACKEND`); invalid values fall back to auto with a warning; forced-but-unsupported choices keep the force plus a caveat |
| `backend` | the runtime contracts (`HotkeyBackend`, `InjectorBackend`, `OverlayBackend`) Phases 2–4 implement — shapes modelled on today's X11 call sites |
| `report` | the `asr24live doctor` text |

`asr24live doctor` (new in the CLI) prints the whole plan with reasons —
on GNOME Wayland it reports portal hotkey, clipboard injection (libei
opt-in, decision Q2), and the XWayland override-redirect pill.

Tests: `tests/plan.rs` walks the tier tables with faked results (no
display needed); `tests/live.rs` runs the real probes against the
current session — it never skips, matching the "degrade, don't crash"
policy.

## asr24live-wayland

The Wayland tiers (plan §5.2–§5.4, `docs/wayland-support-plan.md`):
one module per subsystem, mirroring `asr24live-x11`'s layout. All of
it runs on plain threads with blocking APIs; the one async island —
ashpd — is driven with `smol::block_on` on its own thread, the same
pattern as the tray.

| module | what it does |
|---|---|
| `hotkey` | tier 1: GlobalShortcuts portal listener (ashpd; one consent dialog at first bind, then silent `Activated` signals → toggles) + tier 2: the GNOME ≤46 gsettings writer (a custom keybinding execs `asr24live toggle`) |
| `typer` | the injection facade the daemon drives: opens the planned backend and falls back **down** the tiers when one fails |
| `libei` | injection tier 1: EIS via the RemoteDesktop portal (`ashpd` + `reis`); restore-token cache in the state dir so consent is one-time; dispatcher thread pattern from wdotool; Unicode bounded by the server keymap |
| `vkbd` | injection tier 2: `zwp_virtual_keyboard_v1` — the wtype approach: a generated XKB keymap (own keycodes, one keysym per key, memfd) makes **full Unicode** typable with no prompts on wlroots compositors |
| `ydotool` | injection tier 3: the uinput client subprocess (needs its user daemon + `input` group; doctor explains — never auto-installed, §8 Q5) |
| `clipboard` | injection tier 4 (the GNOME default, §8 Q2): transcript on the clipboard + "ready to paste" notification; the arboard handle is parked process-lifetime so the Wayland clipboard keeps its owner |
| `pilldraw` | the pill renderer (tiny-skia + fontdue), geometry copied from the iced HUD — both Wayland overlay tiers draw through it, so they are pixel-identical by construction |
| `overlay` | overlay tier 1: a raw `wlr-layer-shell` surface (top layer, anchored top-right, empty input region = click-through, `keyboard_interactivity=none`, always-mapped-but-transparent while idle) + the [`OverlayHandle`] facade the GUI spawns instead of the iced HUD window on Wayland |
| `xwpill` | overlay tier 2 (GNOME): an XWayland **override-redirect** window — client-owned placement, above normal windows, no taskbar entry, no focus steal — drawn by the shared renderer, click-through via an empty input shape |

`examples/pill-smoke.rs` exercises an overlay surface standalone
(`cargo run -p asr24live-wayland --example pill-smoke`).

## asr24live-daemon

The push-to-talk service: hotkey → record → transcribe → deliver,
routed through the backend plan (Wayland plan §5.2–§5.3) at startup.

- `service::Service` — `start` / `stop` / restart semantics over a shared
  stop flag. Since the app is a single process, the GUI owns one and runs
  it on a worker thread.
- `run` — the event loop itself: the plan-picked hotkey source (the
  existing X11 `XGrabKey` poll, or a channel that merges portal
  activations, the gsettings binding, and IPC toggles), the
  record/stop state machine, capture, transcription, the XTest /
  Wayland injector, `daemon.pid` + `state.json` writes, and the cleanup
  that runs on stop. Logged language is *detected-or-hinted*: the
  model's LID result when it reports one, otherwise the configured
  `language` (a hint suppresses LID, so the hint is what the log
  records).
- `ipc` — the control channel server (§8 Q4): D-Bus primary
  (`io.github.bayu242.asr24live`, `Toggle()` / `Rebind()`) with a
  control-socket fallback — what `asr24live toggle` and the
  compositor-keybinding tiers speak.

## asr24live-gui

The application itself (iced, software renderer, **X11 and Wayland** —
winit picks the backend at runtime): the main window plus the tray,
and the recording pill — a second iced window on X11 (EWMH path), an
overlay thread (layer-shell / XWayland, via `asr24live-wayland`) on
Wayland. Settings' hotkey row offers key capture on X11 and the
desktop's rebind dialog on the Wayland tiers (§8 Q3).

| module | what it does |
|---|---|
| `lib` | `Gui` state, `Message` enum, `update`/`view`, window setup, the HUD visibility hints, subscriptions (status tick, HUD poll, blink, key capture) |
| `home` | Home screen: daemon card, recent transcripts, quick actions |
| `settings` | Settings form: hotkey, microphone, model (GGUF), language, toggles, mic test |
| `models` | Model library modal: Installed/Download tabs, search, size chips, language filter, download progress, delete prompt |
| `form` | form values ↔ config (`build_config`, `validate`), Python-compatible save order |
| `theme`, `widgets` | design tokens (colours, Ubuntu fonts embedded at build time) and shared widgets (header, footer, buttons, field boxes, dialog) |
| `tray` | StatusNotifierItem tray (ksni): open, start/stop, quit |
| `hud`, `pill` | the overlay window and the REC/transcribing/result pill it draws |
| `languages`, `micdev` | pick-list options: per-model languages with English names; input-only microphones with short labels |
| `mic_test` | "record 3 s and transcribe" round-trip |
| `transcripts`, `statusvm`, `timefmt` | transcript list, status strings, relative-time formatting |
| `hotkeyfmt` | turns captured key presses into a hotkey spec |
| `autostart`, `ops` | login autostart entry (AppImage-aware), opening the transcript log |

## asr24live-cli

The `asr24live` binary — argument parsing only. Bare `asr24live` opens the
GUI; `--hidden` boots with just the tray icon (login autostart). There
are no subcommands: the service, tray and HUD all live inside the app.

## Tests

- Unit tests live next to the code in every crate.
- Integration tests need a real environment: `asr24live-audio/tests`
  (PulseAudio + `pactl`), `asr24live-x11/tests/live.rs` (**X11 session**
  — it skips under Wayland, where XGrabKey/XTest semantics do not
  hold), `asr24live-transcribe/tests/parity.rs` (model data),
  `asr24live-platform/tests/live.rs` (any session, never skips).
- End-to-end XTest harnesses for the GUI live in `scripts/`
  (`phase8_live.py` model library, `phase10_live.py` app lifecycle).
- Wayland e2e is smoke-level (the protocols forbid the global capture
  those Python harnesses use): `.github/workflows/ci.yml` runs
  headless-sway lanes (`doctor`, GUI boot), and
  `cargo run -p asr24live-wayland --example pill-smoke` exercises an
  overlay surface. The release walk is the manual desktop matrix in
  `docs/wayland-support-plan.md` §7.1.
