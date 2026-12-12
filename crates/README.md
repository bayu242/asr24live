# Crates

The workspace builds one binary, **`asr24live`** (from `asr24live-cli`).
Everything below it is a library, one crate per concern. The crates sit
on top of each other in a straight line — no crate depends on the GUI:

```
asr24live-cli
└── asr24live-gui
    ├── asr24live-daemon ── core, audio, transcribe, x11
    ├── asr24live-models ── core
    └── asr24live-core, asr24live-audio, asr24live-transcribe, asr24live-x11
```

| crate | one line |
|---|---|
| [`asr24live-core`](#asr24live-core) | config, XDG paths, pid file, live state, transcript log, notifications |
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

## asr24live-daemon

The push-to-talk service: global hotkey → record → transcribe → type.

- `service::Service` — `start` / `stop` / restart semantics over a shared
  stop flag. Since the app is a single process, the GUI owns one and runs
  it on a worker thread.
- `run` — the event loop itself: hotkey grab, the record/stop state
  machine, capture, transcription, XTest typing, `daemon.pid` +
  `state.json` writes, and the cleanup that runs on stop. Logged language
  is *detected-or-hinted*: the model's LID result when it reports one,
  otherwise the configured `language` (a hint suppresses LID, so the hint
  is what the log records).

## asr24live-gui

The application itself (iced, software renderer, X11): two windows — the
main screen and the click-through HUD — plus the tray icon.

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
  (PulseAudio + `pactl`), `asr24live-x11/tests/live.rs` (X11 display),
  `asr24live-transcribe/tests/parity.rs` (model data).
- End-to-end XTest harnesses for the GUI live in `scripts/`
  (`phase8_live.py` model library, `phase10_live.py` app lifecycle).
