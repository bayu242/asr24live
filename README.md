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
- **Overlay HUD** — a small click-through rounded pill in the top-right
  corner showing the recording timer, transcribing state and the short
  finish status.
- **Tray** — closing the window keeps the app running; click the tray
  icon to reopen, quit from its menu.
- **Wayland & X11** — the hotkey, typing and overlay adapt to the
  desktop automatically (`asr24live doctor` shows what was chosen).

## Under the hood

Speech-to-text runs in-process through
[**transcribe.cpp**](https://github.com/handy-computer/transcribe.cpp) — a
C/C++ speech-to-text library built on ggml — via its Rust bindings
([`transcribe-cpp`](https://crates.io/crates/transcribe-cpp)). Models are
GGUF checkpoints downloaded on demand; there is no separate transcriber
process and no network access at runtime.

## Requirements

- Linux with an **X11 or Wayland** session (Mint / Ubuntu / Fedora /
  GNOME / KDE Plasma / sway / Hyprland …).
- PulseAudio or PipeWire with `pipewire-pulse` for microphone capture.
- To build from source: a C++ toolchain, CMake (transcribe.cpp is
  compiled as part of the build). The Ubuntu fonts the UI embeds are
  vendored in `assets/fonts/`, so no font package is needed.

### How Wayland support works

Everything picks its backend automatically at startup; run
`asr24live doctor` any time to see what was chosen and why.

- **Hotkey** — on Wayland the key is bound through the desktop's own
  shortcut dialog (XDG GlobalShortcuts portal; KDE, GNOME 47+, sway,
  Hyprland). The portal requires the app's desktop entry to be
  installed (the packages ship one) — running without it (a bare
  checkout, an AppImage without desktop integration) the app writes a
  GNOME custom keybinding for the configured hotkey instead. On GNOME
  ≤46 the custom keybinding is written directly; elsewhere bind
  `asr24live toggle` to a key in your compositor settings.
- **Where the text goes** — typed directly into the focused window via
  libei (GNOME 47+ opt-in, KDE Plasma 6) or the virtual-keyboard
  protocol (sway / Hyprland / wlroots). On GNOME the default is the
  **clipboard** with a "ready to paste" notification (the libei
  permission prompt is heavy for dictation — switch it on in Settings
  if you prefer typing). `ydotool` is supported as a fallback.
- **The recording pill** — a layer-shell overlay where supported
  (KDE, sway, Hyprland); on GNOME it rides XWayland (the `xwayland`
  package must be installed).

## Install

### Flathub (recommended)

```bash
flatpak install flathub io.github.bayu242.asr24live
```

Works on every distro with flatpak (Fedora, Ubuntu, Mint, Arch,
openSUSE …), with automatic updates. *(Submission in progress — until
it lands, use the AppImage below.)*

### AppImage — single file, no installation

Download `asr24live-*_x86_64.AppImage` from the
[releases page](../../releases/latest):

```bash
chmod +x asr24live-*_x86_64.AppImage
./asr24live-*_x86_64.AppImage
```

Built on a glibc 2.35 baseline — runs on Ubuntu 22.04+/Mint 21+/
Debian 12+ and every newer distro. Needs FUSE2 to self-mount
(`libfuse2` on Ubuntu 23.04+/Mint 21.3+); without FUSE, run it with
`--appimage-extract-and-run`.

Uninstall either way by removing the Flatpak/AppImage — your settings,
transcripts and downloaded models stay in their XDG directories.

### From source (development only)

Prefer the release packages above. To build and run from a checkout you
need Rust 1.85+, CMake, a C++ toolchain, `pkg-config` and
`libpulse-dev` (the Ubuntu fonts are vendored in `assets/fonts/`):

```bash
sudo apt install build-essential cmake pkg-config libpulse-dev
git clone <repo-url> asr24live && cd asr24live
cargo run --release
```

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
