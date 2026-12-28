# Flatpak / Flathub packaging

`io.github.bayu242.asr24live.yml` is the Flathub manifest; the app id
matches the GitHub namespace Flathub verifies (`bayu242/asr24live`) and
the app's own D-Bus control name. `cargo-sources.json` (all crates from
`Cargo.lock`, with checksums) is committed alongside — Flathub builds
with no network access to crates.io — and is regenerated with:

```bash
python3 flatpak-cargo-generator.py ../Cargo.lock -o cargo-sources.json
# (flatpak-builder-tools: github.com/flatpak/flatpak-builder-tools)
```

## Local test build

The builder runs inside its own sandbox (private `/tmp`), so the source
tarball must sit **next to the manifest**, and the user-space
`org.flatpak.Builder` flatpak avoids needing the distro's
`flatpak-builder` package:

```bash
# One-time: the builder (user install, no sudo) + flathub remote.
flatpak --user install flathub org.flatpak.Builder

# Roll a tarball of the working tree (git archive only has committed
# work) into the manifest dir — flatpak-builder shares that directory.
cd packaging/flatpak
tar -C ../.. -czf asr24live-1.0.0.tar.gz \
    --exclude=asr24live/target --exclude=asr24live/dist --exclude=asr24live/.git asr24live

sed 's|url: https://github.com/bayu242/asr24live/archive/refs/tags/v1.0.0.tar.gz|path: asr24live-1.0.0.tar.gz|; /sha256:/d' \
    io.github.bayu242.asr24live.yml > local-test.yml

flatpak run org.flatpak.Builder --user --install --force-clean \
    --install-deps-from=flathub build-dir local-test.yml
flatpak run io.github.bayu242.asr24live doctor
```

`local-test.yml`, `build-dir/`, `.flatpak-builder/` and the tarball are
gitignored scratch.

## Submitting to Flathub

1. Push everything, then tag the release:
   ```bash
   git tag v1.0.0 && git push origin main --tags
   ```
2. Fill the manifest's `sha256` from the real tag archive:
   ```bash
   curl -L https://github.com/bayu242/asr24live/archive/refs/tags/v1.0.0.tar.gz | sha256sum
   ```
3. Fork https://github.com/flathub/flathub, add
   `io.github.bayu242.asr24live.yml` + `cargo-sources.json` under a new
   `io.github.bayu242.asr24live/` directory, and open a PR. Flathub's
   bots build it; review verifies you own the `bayu242` namespace.
   Expect a day or two of back-and-forth (typical asks: justify
   `--socket=x11`, the screenshots, and the model-download network
   access — the manifest comments are the answers).
4. After acceptance: `flatpak install flathub io.github.bayu242.asr24live`
   works on every distro with flatpak, with automatic updates.

## Sandbox notes

- The GlobalShortcuts portal resolves the app id from the sandbox —
  no `.desktop` file installation is needed; the binding dialog works
  out of the box (the host Registry register in `hotkey.rs` is skipped
  when `FLATPAK_ID` is set).
- Autostart writes `Exec=flatpak run io.github.bayu242.asr24live` (the
  sandbox binary path means nothing to the host session).
- Models, transcripts and settings persist under
  `~/.var/app/io.github.bayu242.asr24live/` automatically.
- Known limitation to check during review: **Settings ▸ "Open
  transcripts"** opens a file inside the sandbox's private state dir —
  the host's viewer may not be able to read it. The log itself is
  always reachable at
  `~/.var/app/io.github.bayu242.asr24live/state/asr24live/transcripts.log`.
