# asr24live

<img src="assets/icon-128.png" width="96" alt="asr24live">

Speech → text for your desktop. Press the global hotkey, talk, and the
transcript is typed into whatever input field has focus. Everything runs
on your machine, in one app (window, tray and overlay HUD) — nothing
leaves the device.

**Website:** https://bayu242.github.io/asr24live/

## Features

- **Push-to-talk with a global hotkey** — press, speak, press again; the
  text appears wherever you were typing.
- **On-device transcription** — local speech-to-text models (GGUF), no
  cloud service and no account.
- **Model library** — search, download and switch speech-to-text models
  from inside the app; interrupted downloads resume automatically.
- **Settings** — global hotkey, microphone, model and language (the
  language list follows what the selected model supports).
- **Overlay HUD** — a small click-through pill in the top-right corner
  while recording and transcribing.
- **Tray** — closing the window keeps the app running; quit from the tray.

## Under the hood

Speech-to-text runs in-process through
[**transcribe.cpp**](https://github.com/handy-computer/transcribe.cpp) — a
C/C++ speech-to-text library built on ggml — via its Rust bindings
([`transcribe-cpp`](https://crates.io/crates/transcribe-cpp)). Models are
GGUF checkpoints downloaded on demand; there is no separate transcriber
process and no network access at runtime.

## Requirements

- Linux with an **X11** session (Linux Mint / Ubuntu; Wayland is not
  supported).
- PulseAudio or PipeWire with `pipewire-pulse` for microphone capture.
- To build from source: a C++ toolchain and CMake (transcribe.cpp is
  compiled as part of the build).

## Install

### Debian / Ubuntu / Mint — `.deb` (recommended)

Download `asr24live_*_amd64.deb` from the
[releases page](../../releases/latest), then:

```bash
sudo apt install ./asr24live_*_amd64.deb
```

Remove it with `sudo apt remove asr24live` — your settings, transcripts
and downloaded models stay in your home directory.

### AppImage — single file, no installation

Download `asr24live-*_x86_64.AppImage` from the same
[releases page](../../releases/latest):

```bash
chmod +x asr24live-*_x86_64.AppImage
./asr24live-*_x86_64.AppImage
```

Needs FUSE2 to self-mount (`libfuse2` on Ubuntu 23.04+/Mint 21.3+);
without FUSE, run it with `--appimage-extract-and-run`.

### From source

Building needs Rust 1.85+, CMake, a C++ toolchain, `pkg-config`,
`libpulse-dev` and `fonts-ubuntu`:

```bash
sudo apt install build-essential cmake pkg-config libpulse-dev fonts-ubuntu
git clone <repo-url> asr24live && cd asr24live
./install.sh
```

`./install.sh` builds the app and installs it into `~/.local` (no sudo);
`./uninstall.sh` removes it.

## Getting started

1. Open **asr24live**.
2. **Settings ▸ Model (GGUF) ▸ Manage…** — no model ships with the app,
   so download one and press **Use**.
3. Pick your **microphone** and try *Test your microphone*.
4. Press **Start daemon** on Home (or in the tray).
5. Anywhere: press `Ctrl+Shift+Space`, speak, then press it again — the
   transcript is typed into the focused field.

## License

MIT. The Ubuntu fonts embedded in the binary are under the Ubuntu Font
Licence 1.0 — see `packaging/copyright`.
