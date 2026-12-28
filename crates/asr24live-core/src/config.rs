//! `~/.config/asr24live/config.json` — load/save + settings resolution.
//!
//! Byte-identical with the Python implementation: `json.dumps(cfg, indent=2)`
//! + trailing newline, key order preserved (Python dicts are ordered).

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::paths;
use crate::pyjson;

/// User settings as an ordered JSON object (unknown keys round-trip).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Config(pub Map<String, Value>);

impl Config {
    /// Parse config JSON text. Not an object (or invalid) → empty, like Python.
    pub fn from_json(text: &str) -> Self {
        match serde_json::from_str::<Value>(text) {
            Ok(Value::Object(m)) => Config(m),
            _ => Config(Map::new()),
        }
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0.get(key)
    }

    /// String value, or None when missing / JSON null / not a string.
    /// (Python `cfg.get(key)` returns the raw value; callers cast — we only
    /// accept strings so a corrupt value falls back to the default.)
    pub fn get_str(&self, key: &str) -> Option<&str> {
        self.0.get(key).and_then(Value::as_str)
    }

    /// Python truthiness of a JSON value (`0`, `""`, `[]`, `{}`, null → false).
    pub fn get_bool(&self, key: &str, default: bool) -> bool {
        match self.0.get(key) {
            None => default,
            Some(v) => py_truthy(v),
        }
    }

    pub fn set(&mut self, key: &str, value: Value) {
        self.0.insert(key.to_string(), value);
    }

    /// Serialize exactly like Python `json.dumps(cfg, indent=2) + "\n"`.
    pub fn to_json(&self) -> String {
        let mut s = pyjson::dumps_pretty(&Value::Object(self.0.clone()));
        s.push('\n');
        s
    }
}

/// CPython truthiness for JSON-representable values.
pub fn py_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|f| f != 0.0).unwrap_or(true),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// Read `~/.config/asr24live/config.json` (`{}` when missing/invalid).
pub fn load_config() -> Config {
    load_config_from(&paths::config_file())
}

/// Read a config file (`{}` when missing/invalid/non-object).
pub fn load_config_from(path: &Path) -> Config {
    match std::fs::read_to_string(path) {
        Ok(text) => Config::from_json(&text),
        Err(_) => Config::default(),
    }
}

/// Write the config, creating parent dirs (Python `save_config`).
pub fn save_config(cfg: &Config) -> std::io::Result<()> {
    save_config_to(&paths::config_file(), cfg)
}

/// Write a config file at `path`.
pub fn save_config_to(path: &Path, cfg: &Config) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, cfg.to_json())
}

// ---------------------------------------------------------------- resolve

/// CLI-flag overrides (`None` = not given on the command line).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Overrides {
    pub cli: Option<String>,
    pub model: Option<String>,
    pub source: Option<String>,
    pub language: Option<String>,
    pub hotkey: Option<String>,
}

/// Fully resolved settings used by daemon / GUI.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub cli: PathBuf,
    pub model: PathBuf,
    pub source: String,
    pub language: Option<String>,
    pub hotkey: String,
    /// Opt-in "type instead of copy" (Wayland plan §5.3, decision §8
    /// Q2): `true` prefers libei typing where the plan's default is the
    /// clipboard floor (GNOME). Config key `typed`, default `false`.
    pub typed: bool,
}

/// Resolve with the real environment (Python `resolve_args`).
pub fn resolve(ov: &Overrides, cfg: &Config) -> Settings {
    resolve_with(ov, cfg, &|k| std::env::var(k).ok())
}

/// Resolve with an injectable environment (testable, mirrors
/// `CLI flag > env > config file > built-in default` exactly:
/// empty env strings are skipped, JSON null in config falls through).
pub fn resolve_with(
    ov: &Overrides,
    cfg: &Config,
    env: &dyn Fn(&str) -> Option<String>,
) -> Settings {
    fn pick(
        ov: Option<&str>,
        env: &dyn Fn(&str) -> Option<String>,
        env_name: &str,
        cfg: &Config,
        cfg_name: &str,
        default: Option<&str>,
    ) -> Option<String> {
        if let Some(v) = ov {
            return Some(v.to_string());
        }
        if let Some(v) = env(env_name) {
            if !v.is_empty() {
                return Some(v);
            }
        }
        if let Some(v) = cfg.get_str(cfg_name) {
            return Some(v.to_string());
        }
        default.map(str::to_string)
    }

    let home = dirs::home_dir().unwrap_or_default();
    let default_cli = home.join("repoClone/transcribe.cpp/build/bin/transcribe-cli");
    let default_model = home.join("repoClone/transcribe.cpp/models/Qwen3-ASR-0.6B-Q8_0.gguf");

    Settings {
        cli: PathBuf::from(
            pick(
                ov.cli.as_deref(),
                env,
                "ASR_CLI",
                cfg,
                "cli",
                default_cli.to_str(),
            )
            .unwrap_or_default(),
        ),
        model: PathBuf::from(
            pick(
                ov.model.as_deref(),
                env,
                "ASR_MODEL",
                cfg,
                "model",
                default_model.to_str(),
            )
            .unwrap_or_default(),
        ),
        source: pick(
            ov.source.as_deref(),
            env,
            "ASR_SOURCE",
            cfg,
            "source",
            Some("alsa_input.pci-0000_00_1f_3.analog-stereo"),
        )
        .unwrap_or_default(),
        language: pick(
            ov.language.as_deref(),
            env,
            "ASR_LANG",
            cfg,
            "language",
            None,
        ),
        hotkey: pick(
            ov.hotkey.as_deref(),
            env,
            "ASR_HOTKEY",
            cfg,
            "hotkey",
            Some("ctrl+shift+space"),
        )
        .unwrap_or_else(|| "ctrl+shift+space".to_string()),
        // Bool, config-only: the opt-in typing preference (§8 Q2).
        typed: cfg.get_bool("typed", false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // Golden produced by Python: json.dumps(<dict>, indent=2) + "\n"
    const CONFIG_GOLDEN: &str = r#"{
  "hotkey": "ctrl+shift+space",
  "source": "alsa_input.pci-0000_00_1f_3.analog-stereo",
  "model": "/home/bay24/repoClone/transcribe.cpp/models/Qwen3-ASR-0.6B-Q8_0.gguf",
  "cli": "/home/bay24/repoClone/transcribe.cpp/build/bin/transcribe-cli",
  "language": null,
  "hud": true,
  "notifications": false,
  "tray": true,
  "autostart": false
}
"#;

    #[test]
    fn roundtrip_is_byte_identical() {
        let cfg = Config::from_json(CONFIG_GOLDEN);
        assert_eq!(
            cfg.to_json(),
            CONFIG_GOLDEN,
            "load→save must not change a byte"
        );
    }

    #[test]
    fn missing_file_is_empty() {
        let cfg = load_config_from(Path::new("/nonexistent/asr24live-config.json"));
        assert!(cfg.0.is_empty());
    }

    #[test]
    fn invalid_json_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("c.json");
        std::fs::write(&p, "not json at all").unwrap();
        assert!(load_config_from(&p).0.is_empty());
        // Python also returns {} for a valid JSON non-object:
        std::fs::write(&p, "[1, 2, 3]").unwrap();
        assert!(load_config_from(&p).0.is_empty());
    }

    #[test]
    fn save_creates_dirs_and_matches_golden() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("nested").join("config.json");
        let cfg = Config::from_json(CONFIG_GOLDEN);
        save_config_to(&p, &cfg).unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), CONFIG_GOLDEN);
    }

    #[test]
    fn getters() {
        let cfg = Config::from_json(CONFIG_GOLDEN);
        assert_eq!(cfg.get_str("hotkey"), Some("ctrl+shift+space"));
        assert_eq!(cfg.get_str("language"), None); // JSON null
        assert!(cfg.get_bool("hud", false));
        assert!(!cfg.get_bool("notifications", true));
        assert_eq!(cfg.get_str("nope"), None);
        // default applies only when the key is absent:
        assert!(cfg.get_bool("nope", true));
        // present-but-null is falsy (Python `.get(key, default)` returns null):
        assert!(!cfg.get_bool("language", true));
    }

    #[test]
    fn unknown_keys_roundtrip() {
        let cfg = Config::from_json(r#"{"a": 1, "custom": "x"}"#);
        assert_eq!(cfg.to_json(), "{\n  \"a\": 1,\n  \"custom\": \"x\"\n}\n");
    }

    #[test]
    fn truthiness_matches_python() {
        assert!(!py_truthy(&Value::Null));
        assert!(!py_truthy(&json!(false)));
        assert!(!py_truthy(&json!(0)));
        assert!(!py_truthy(&json!(0.0)));
        assert!(!py_truthy(&json!("")));
        assert!(!py_truthy(&json!([])));
        assert!(!py_truthy(&json!({})));
        assert!(py_truthy(&json!(true)));
        assert!(py_truthy(&json!(1)));
        assert!(py_truthy(&json!("x")));
        assert!(py_truthy(&json!([1])));
    }

    fn env_map(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let owned: Vec<(String, String)> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |k: &str| owned.iter().find(|(ek, _)| ek == k).map(|(_, v)| v.clone())
    }

    #[test]
    fn resolve_flag_beats_env_beats_cfg_beats_default() {
        let cfg = Config::from_json(
            r#"{"cli": "/cfg/cli", "model": "/cfg/model", "source": "cfg-src",
                 "language": "id", "hotkey": "cfg+hotkey"}"#,
        );
        let env = env_map(&[
            ("ASR_CLI", "/env/cli"),
            ("ASR_MODEL", "/env/model"),
            ("ASR_SOURCE", "env-src"),
            ("ASR_LANG", "en"),
            ("ASR_HOTKEY", "env+hotkey"),
        ]);

        // All layers present → flag wins everywhere.
        let ov = Overrides {
            cli: Some("/flag/cli".into()),
            model: Some("/flag/model".into()),
            source: Some("flag-src".into()),
            language: Some("de".into()),
            hotkey: Some("flag+hotkey".into()),
        };
        let s = resolve_with(&ov, &cfg, &env);
        assert_eq!(s.cli, PathBuf::from("/flag/cli"));
        assert_eq!(s.model, PathBuf::from("/flag/model"));
        assert_eq!(s.source, "flag-src");
        assert_eq!(s.language.as_deref(), Some("de"));
        assert_eq!(s.hotkey, "flag+hotkey");

        // No flags → env wins.
        let s = resolve_with(&Overrides::default(), &cfg, &env);
        assert_eq!(s.cli, PathBuf::from("/env/cli"));
        assert_eq!(s.model, PathBuf::from("/env/model"));
        assert_eq!(s.source, "env-src");
        assert_eq!(s.language.as_deref(), Some("en"));
        assert_eq!(s.hotkey, "env+hotkey");

        // No flags, no env → config wins.
        let s = resolve_with(&Overrides::default(), &cfg, &env_map(&[]));
        assert_eq!(s.cli, PathBuf::from("/cfg/cli"));
        assert_eq!(s.model, PathBuf::from("/cfg/model"));
        assert_eq!(s.source, "cfg-src");
        assert_eq!(s.language.as_deref(), Some("id"));
        assert_eq!(s.hotkey, "cfg+hotkey");

        // Nothing set → built-ins. (Model default: Qwen3-ASR, the
        // deliberate deviation from Python's whisper default — see
        // `default_settings_match_python_constants`.)
        let s = resolve_with(&Overrides::default(), &Config::default(), &env_map(&[]));
        assert!(s.cli.to_string_lossy().ends_with("transcribe-cli"));
        assert!(s
            .model
            .to_string_lossy()
            .ends_with("Qwen3-ASR-0.6B-Q8_0.gguf"));
        assert_eq!(s.source, "alsa_input.pci-0000_00_1f_3.analog-stereo");
        assert_eq!(s.language, None);
        assert_eq!(s.hotkey, "ctrl+shift+space");
    }

    #[test]
    fn resolve_skips_empty_env_and_null_cfg() {
        // Python: `if env:` skips "", `cfg.get(k) is not None` skips null.
        let cfg = Config::from_json(r#"{"language": null, "source": ""}"#);
        let env = env_map(&[("ASR_SOURCE", ""), ("ASR_LANG", "")]);
        let s = resolve_with(&Overrides::default(), &cfg, &env);
        assert_eq!(s.language, None); // null cfg + empty env → default None
        assert_eq!(s.source, ""); // empty env skipped, cfg "" is a string → kept
                                  // wait: Python `cfg.get("source") is not None` → "" is not None → "" returned.
                                  // Our get_str returns Some("") for JSON "" — matches.
    }
}
