//! The Settings form: load values (Python `resolve_args` precedence for
//! the fields, config/file existence for the toggles), validate like
//! Python `_validate`, and build the config dict Python's `on_save`
//! wrote — same keys, same order, byte-identical JSON.

use asr24live_core::{load_config, resolve, Config, Overrides, Settings};
use serde_json::Value;

use crate::autostart;

/// The four toggle keys, in save order (Python `_settings_from_form`).
pub const LANGUAGE_AUTO: &str = "auto";

#[derive(Debug, Clone, PartialEq)]
pub struct Form {
    pub hotkey: String,
    pub source: String,
    pub model: String,
    /// Shown as `auto` when the daemon should auto-detect.
    pub language: String,
    pub hud: bool,
    pub notifications: bool,
    pub tray: bool,
    pub autostart: bool,
    /// Opt-in typing (Wayland §8 Q2): prefer libei over the clipboard
    /// floor on desktops whose default is "ready to paste" (GNOME).
    pub typed: bool,
}

impl Form {
    /// Load the form the way Python did: text fields via
    /// `resolve_args` (flag > env > config > default), toggles from
    /// config (HUD on, toasts off, tray on), autostart from the
    /// `~/.config/autostart` file's existence.
    pub fn load() -> Form {
        Self::from_settings(
            &resolve(&Overrides::default(), &load_config()),
            &load_config(),
        )
    }

    pub fn from_settings(settings: &Settings, cfg: &Config) -> Form {
        Form {
            hotkey: settings.hotkey.clone(),
            source: settings.source.clone(),
            model: settings.model.to_string_lossy().into_owned(),
            language: settings
                .language
                .clone()
                .unwrap_or_else(|| LANGUAGE_AUTO.to_string()),
            hud: cfg.get_bool("hud", true),
            notifications: cfg.get_bool("notifications", false),
            tray: cfg.get_bool("tray", true),
            autostart: autostart::enabled(),
            typed: cfg.get_bool("typed", false),
        }
    }

    /// The language as the daemon wants it: `auto`/empty → `None`.
    pub fn language_opt(&self) -> Option<String> {
        let lang = self.language.trim();
        if lang.is_empty() || lang == LANGUAGE_AUTO {
            None
        } else {
            Some(lang.to_string())
        }
    }

    /// Python `_validate`, minus the `transcribe-cli` check (this port
    /// transcribes in-process — there is no CLI to find).
    ///
    /// - hotkey: full `parse_hotkey` against the live display →
    ///   `Invalid hotkey: {err}`
    /// - model: non-empty but missing → `Model file not found:\n{path}`
    /// - language: must be in the selected model's catalog language set
    ///   (the daemon rejects anything else at runtime) →
    ///   `Language not supported by the selected model:\n{Name} ({code})`
    pub fn validate(&self) -> Result<(), String> {
        validate_hotkey(self.hotkey.trim())?;
        let model = self.model.trim();
        if !model.is_empty() && !std::path::Path::new(model).exists() {
            return Err(format!("Model file not found:\n{model}"));
        }
        if let Some(lang) = self.language_opt() {
            if !crate::languages::supported(model, &lang) {
                return Err(format!(
                    "Language not supported by the selected model:\n{} ({lang})",
                    crate::languages::name(&lang)
                ));
            }
        }
        Ok(())
    }

    /// The config dict `on_save` wrote plus the Wayland plan's
    /// `typed` key: Python's order (`hotkey, source, model, cli,
    /// language, hud, notifications, tray, autostart`), `language`
    /// as JSON `null` for auto, `typed` last (§8 Q2 — existing installs
    /// keep byte-identical saves until it changes). `cli` has no form
    /// field any more — its existing value is preserved.
    pub fn build_config(&self, existing: &Config) -> Config {
        let cli = existing
            .get_str("cli")
            .map(str::to_owned)
            .unwrap_or_else(|| {
                resolve(&Overrides::default(), &Config::default())
                    .cli
                    .to_string_lossy()
                    .into_owned()
            });

        let mut cfg = Config::default();
        cfg.set("hotkey", Value::String(self.hotkey.trim().to_string()));
        cfg.set("source", Value::String(self.source.trim().to_string()));
        cfg.set("model", Value::String(self.model.trim().to_string()));
        cfg.set("cli", Value::String(cli));
        cfg.set(
            "language",
            match self.language_opt() {
                Some(l) => Value::String(l),
                None => Value::Null,
            },
        );
        cfg.set("hud", Value::Bool(self.hud));
        cfg.set("notifications", Value::Bool(self.notifications));
        cfg.set("tray", Value::Bool(self.tray));
        cfg.set("autostart", Value::Bool(self.autostart));
        // Wayland §8 Q2: the opt-in typing preference. Last key — the
        // nine Python keys keep their order and untouched installs
        // keep writing byte-identical files until this is changed.
        cfg.set("typed", Value::Bool(self.typed));
        cfg
    }
}

/// `Invalid hotkey: …` around the exact `parse_hotkey` error (Python
/// `_validate`'s wrapper, including an unreachable-display failure).
/// With an X server reachable (X11 session, or XWayland) the full
/// keycode check runs; otherwise (Wayland tiers, §5.2) only the
/// offline spec parse — the actual binding belongs to the desktop's
/// shortcut dialog, not us.
pub fn validate_hotkey(spec: &str) -> Result<(), String> {
    match x11rb::connect(None) {
        Ok((conn, _)) => asr24live_x11::parse_hotkey(&conn, spec)
            .map(|_| ())
            .map_err(|e| format!("Invalid hotkey: {e}")),
        Err(_) => asr24live_x11::parse_spec(spec)
            .map(|_| ())
            .map_err(|e| format!("Invalid hotkey: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn form() -> Form {
        Form {
            hotkey: "ctrl+shift+space".into(),
            source: "alsa_input.pci-0000_00_1f_3.analog-stereo".into(),
            model: "/models/whisper.gguf".into(),
            language: "auto".into(),
            hud: true,
            notifications: false,
            tray: true,
            autostart: false,
            typed: false,
        }
    }

    #[test]
    fn build_config_is_python_byte_identical() {
        let cfg = form().build_config(&Config::default());
        let json = cfg.to_json();
        // Key order and formatting match Python's json.dumps(indent=2);
        // `typed` (Wayland §8 Q2) rides last.
        let expected = serde_json::to_string_pretty(&json!({
            "hotkey": "ctrl+shift+space",
            "source": "alsa_input.pci-0000_00_1f_3.analog-stereo",
            "model": "/models/whisper.gguf",
            "cli": resolve(&Overrides::default(), &Config::default()).cli.to_string_lossy(),
            "language": null,
            "hud": true,
            "notifications": false,
            "tray": true,
            "autostart": false,
            "typed": false,
        }))
        .unwrap();
        assert_eq!(json.trim_end(), expected, "byte-identical save");
    }

    #[test]
    fn language_auto_becomes_null_and_values_are_trimmed() {
        let mut f = form();
        f.language = "  ".into();
        f.hotkey = " alt+f5 ".into();
        let cfg = f.build_config(&Config::default());
        assert_eq!(cfg.get("language"), Some(&Value::Null));
        assert_eq!(cfg.get_str("hotkey"), Some("alt+f5"));
        assert_eq!(f.language_opt(), None);

        f.language = "id".into();
        assert_eq!(f.language_opt(), Some("id".to_string()));
        assert_eq!(
            f.build_config(&Config::default()).get_str("language"),
            Some("id")
        );
    }

    #[test]
    fn existing_cli_is_preserved() {
        let mut existing = Config::default();
        existing.set("cli", Value::String("/opt/my-cli".into()));
        existing.set("unknown-key", Value::String("kept-out".into()));
        let cfg = form().build_config(&existing);
        assert_eq!(cfg.get_str("cli"), Some("/opt/my-cli"));
        // Python replaced the whole dict — unknown keys do not survive.
        assert_eq!(cfg.get("unknown-key"), None);
    }

    #[test]
    fn missing_model_reports_python_message() {
        let mut f = form();
        f.model = "/definitely/not/here.gguf".into();
        assert_eq!(
            f.validate().unwrap_err(),
            "Model file not found:\n/definitely/not/here.gguf"
        );
        // Empty model is allowed (Python only checked non-empty paths).
        f.model = String::new();
        assert!(f.validate().is_ok());
    }

    /// The language must be advertised by the model in the catalog (the
    /// daemon rejects anything else at runtime).
    #[test]
    fn language_must_be_supported_by_the_selected_model() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("whisper-base.en-Q4_K_M.gguf");
        std::fs::write(&path, b"x").unwrap();

        let mut f = form();
        f.model = path.display().to_string();

        f.language = "en".into();
        assert!(f.validate().is_ok(), "en is whisper-base.en's language");

        f.language = "id".into();
        assert_eq!(
            f.validate().unwrap_err(),
            "Language not supported by the selected model:\nIndonesian (id)"
        );

        f.language = "auto".into();
        assert!(f.validate().is_ok(), "auto always passes");
    }

    #[test]
    fn bad_hotkey_reports_python_message() {
        // Format errors need no display resolution path — parse_spec is
        // the first stage of parse_hotkey (its messages are identical).
        let err = asr24live_x11::parse_spec("x").unwrap_err().to_string();
        assert_eq!(err, "hotkey must be like 'ctrl+shift+space', got 'x'");
    }

    #[test]
    fn load_defaults_match_python() {
        // Against a synthetic config, not the real home directory.
        let cfg = Config::from_json(r#"{"hud": false, "notifications": true}"#);
        let settings = resolve(&Overrides::default(), &cfg);
        let f = Form::from_settings(&settings, &cfg);
        assert!(!f.hud);
        assert!(f.notifications);
        assert!(f.tray); // default when absent
        assert_eq!(f.hotkey, "ctrl+shift+space"); // built-in default
        assert_eq!(f.language, "auto");
    }
}
