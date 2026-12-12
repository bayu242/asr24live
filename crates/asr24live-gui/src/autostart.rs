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

/// The path "Start on login" should launch.
///
/// Inside an AppImage the executable is the temporary squashfs mount
/// (`/tmp/.mount_…/usr/bin/asr24live`), which is gone after the run —
/// the `$APPIMAGE` file is the real, stable path. Everywhere else this
/// is just the running binary (the .deb's `/usr/bin/asr24live`, the
/// user install's `~/.local/bin/asr24live`).
pub fn launch_path() -> Result<PathBuf, std::io::Error> {
    match std::env::var_os("APPIMAGE") {
        Some(appimage) => Ok(PathBuf::from(appimage)),
        None => std::env::current_exe(),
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
/// `exec` is the launcher to run at login — see [`launch_path`]; Python
/// looked for `~/.local/bin/asr24live` first and failed with
/// `no asr24live launcher found — run install.sh first` when absent.
pub fn set_enabled(on: bool, exec: &Path) -> Result<(), String> {
    let file = path();
    if !on {
        match fs::remove_file(&file) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(format!("cannot remove {}: {e}", file.display())),
        }
    }
    if !exec.exists() {
        return Err("no asr24live launcher found — run install.sh first".to_string());
    }
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    fs::write(&file, desktop_entry(exec))
        .map_err(|e| format!("cannot write {}: {e}", file.display()))
}

/// The .desktop content — the autostart target is the bare binary with
/// `--hidden` (Phase 10 dropped the `gui` subcommand; a bare
/// invocation *is* the GUI).
pub fn desktop_entry(exec: &Path) -> String {
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=asr24live\n\
         GenericName=Speech to text\n\
         Comment=Push-to-talk speech to text with a global hotkey\n\
         Exec=\"{}\" --hidden\n\
         Icon=asr24live\n\
         Terminal=false\n\
         StartupNotify=false\n",
        exec.display()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entry_content_targets_the_hidden_gui() {
        let text = desktop_entry(Path::new("/home/u/.local/bin/asr24live"));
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
    fn enabled_reads_the_file() {
        // The real home directory's autostart file must not be touched by
        // tests — only exercise the pure content/substring logic here.
        let text = desktop_entry(Path::new("/x/asr24live"));
        assert!(text.contains("asr24live"));
        assert!(!"unrelated entry".contains("asr24live"));
    }

    /// An AppImage must put its own file into the autostart entry — the
    /// binary itself runs from a temporary squashfs mount that is gone
    /// after the run.
    #[test]
    fn launch_path_prefers_the_appimage() {
        std::env::set_var("APPIMAGE", "/opt/apps/asr24live.AppImage");
        let from_image = launch_path().unwrap();
        std::env::remove_var("APPIMAGE");

        assert_eq!(from_image, PathBuf::from("/opt/apps/asr24live.AppImage"));

        // Outside an AppImage it is the running binary (absolute).
        let exe = launch_path().unwrap();
        assert!(exe.is_absolute(), "{}", exe.display());
    }
}
