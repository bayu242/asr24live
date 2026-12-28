//! "Start on login" — the `~/.config/autostart/asr24live.desktop` file
//! (Python `gui.set_autostart` / `autostart_enabled`, byte-identical
//! content).

use std::fs;
use std::path::{Path, PathBuf};

/// `~/.config/autostart/asr24live.desktop` (XDG config home, not the
/// app's own config dir — Python wrote to `~/.config/autostart`).
pub fn path() -> PathBuf {
    let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from(".config"));
    base.join("autostart").join("asr24live.desktop")
}

/// The command line "Start on login" should run.
///
/// - Inside a **Flatpak** the sandbox binary's path (`/app/bin/…`) is
///   meaningless to the host session — launch through `flatpak run`
///   with the app id from `$FLATPAK_ID`.
/// - Inside an **AppImage** the executable is the temporary squashfs
///   mount (`/tmp/.mount_…/usr/bin/asr24live`), which is gone after
///   the run — the `$APPIMAGE` file is the real, stable path.
/// - Everywhere else this is just the running binary (the user
///   install's `~/.local/bin/asr24live`, a checkout's
///   `target/release/asr24live`).
pub fn launch_command() -> Result<String, std::io::Error> {
    if let Some(id) = std::env::var_os("FLATPAK_ID") {
        return Ok(format!("flatpak run {}", id.to_string_lossy()));
    }
    match std::env::var_os("APPIMAGE") {
        Some(appimage) => Ok(format!("\"{}\"", appimage.to_string_lossy())),
        None => Ok(format!("\"{}\"", std::env::current_exe()?.display())),
    }
}

/// Whether autostart is on: the file exists and mentions `asr24live`
/// (Python's substring check — a stale unrelated file does not count).
pub fn enabled() -> bool {
    match fs::read_to_string(path()) {
        Ok(text) => text.contains("asr24live"),
        Err(_) => false,
    }
}

/// Turn autostart on (write the .desktop) or off (delete it).
///
/// `command` is the launcher line to run at login — see
/// [`launch_command`]; Python looked for `~/.local/bin/asr24live`
/// first and failed with `no asr24live launcher found` when absent.
pub fn set_enabled(on: bool, command: &str) -> Result<(), String> {
    let file = path();
    if !on {
        match fs::remove_file(&file) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(format!("cannot remove {}: {e}", file.display())),
        }
    }
    // A file-backed launcher must exist (AppImage, installed binary);
    // the flatpak form cannot be stat'd, and we are *running* from it.
    if !command.starts_with("flatpak run") && !Path::new(command.trim_matches('"')).exists() {
        return Err("no asr24live launcher found — install it from a release first".to_string());
    }
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    fs::write(&file, desktop_entry(command))
        .map_err(|e| format!("cannot write {}: {e}", file.display()))
}

/// The .desktop content — the autostart target runs the app with
/// `--hidden` (Phase 10 dropped the `gui` subcommand; a bare
/// invocation *is* the GUI).
pub fn desktop_entry(command: &str) -> String {
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=asr24live\n\
         GenericName=Speech to text\n\
         Comment=Push-to-talk speech to text with a global hotkey\n\
         Exec={command} --hidden\n\
         Icon=asr24live\n\
         Terminal=false\n\
         StartupNotify=false\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entry_content_targets_the_hidden_gui() {
        let text = desktop_entry("\"/home/u/.local/bin/asr24live\"");
        assert_eq!(
            text,
            "[Desktop Entry]\n\
             Type=Application\n\
             Name=asr24live\n\
             GenericName=Speech to text\n\
             Comment=Push-to-talk speech to text with a global hotkey\n\
             Exec=\"/home/u/.local/bin/asr24live\" --hidden\n\
             Icon=asr24live\n\
             Terminal=false\n\
             StartupNotify=false\n"
        );
    }

    #[test]
    fn flatpak_launches_through_flatpak_run() {
        // The sandbox binary's path is meaningless to the host session.
        let text = desktop_entry("flatpak run io.github.bayu242.asr24live");
        assert!(text.contains("Exec=flatpak run io.github.bayu242.asr24live --hidden"));
    }

    #[test]
    fn enabled_reads_the_file() {
        // The real home directory's autostart file must not be touched by
        // tests — only exercise the pure content/substring logic here.
        let text = desktop_entry("\"/x/asr24live\"");
        assert!(text.contains("asr24live"));
        assert!(!"unrelated entry".contains("asr24live"));
    }

    /// One serial test: these probe process-global environment
    /// variables, so parallel `set_var`/`remove_var` from separate
    /// tests would race. An AppImage must put its own file into the
    /// autostart entry (the binary runs from a temporary squashfs
    /// mount that is gone after the run); a Flatpak must launch
    /// through `flatpak run` (the sandbox path means nothing to the
    /// host session).
    #[test]
    fn launch_command_picks_the_right_launcher_per_environment() {
        std::env::set_var("APPIMAGE", "/opt/apps/asr24live.AppImage");
        let from_image = launch_command().unwrap();
        std::env::remove_var("APPIMAGE");
        assert_eq!(from_image, "\"/opt/apps/asr24live.AppImage\"");

        std::env::set_var("FLATPAK_ID", "io.github.bayu242.asr24live");
        let in_flatpak = launch_command().unwrap();
        std::env::remove_var("FLATPAK_ID");
        assert_eq!(in_flatpak, "flatpak run io.github.bayu242.asr24live");

        // Outside both it is the running binary (absolute, quoted).
        let exe = launch_command().unwrap();
        assert!(exe.starts_with("\"/"), "{exe}");
    }
}
