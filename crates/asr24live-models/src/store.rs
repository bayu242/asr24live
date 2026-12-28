//! Model storage — the XDG models dir (`~/.local/share/asr24live/models/`),
//! the *in-use* guard (the config's current `model` path), delete and
//! activate (per the plan: *delete with in-use guard (compares config
//! model path)*). The models dir is the only place a model comes from —
//! the Settings field picks among the installed files by name.

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::catalog::Variant;

/// `~/.local/share/asr24live/models` (created on demand).
pub fn models_dir() -> PathBuf {
    asr24live_core::paths::models_dir()
}

/// Create the models dir if missing (downloads land here).
pub fn ensure_models_dir() -> std::io::Result<()> {
    asr24live_core::paths::ensure_models_dir()
}

/// The `.part` sidecar of `dest` — kept between runs so an interrupted
/// transfer resumes (footer: *downloads resume automatically*).
pub fn part_path(dest: &Path) -> PathBuf {
    PathBuf::from(format!("{}.part", dest.display()))
}

/// Basenames of the `*.gguf` files currently in the models dir, sorted —
/// what marks a row as downloaded.
pub fn local_files() -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir(models_dir()) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.ends_with(".gguf") && entry.path().is_file() {
                out.push(name);
            }
        }
    }
    out.sort();
    out
}

/// Whether the row's file exists in the models dir.
pub fn is_downloaded(variant: &Variant) -> bool {
    variant.path().is_file()
}

/// Same-file test: exact path first, then canonicalized (so
/// `~`-expanded / symlinked paths compare correctly when both exist).
fn same_file(a: &Path, b: &Path) -> bool {
    if a.as_os_str().is_empty() || b.as_os_str().is_empty() {
        return false;
    }
    if a == b {
        return true;
    }
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

/// The *in-use* guard: is the config's current `model` this row's file?
/// (Plan: *In use: the config's current model path — Delete is refused
/// with the red warning until another model is set*.)
pub fn in_use(variant: &Variant, current_model: &Path) -> bool {
    same_file(current_model, &variant.path())
}

/// Delete the row's file (and its `.part`), refusing when it is the
/// config's current model. Returns the removed path for the caller.
pub fn delete(variant: &Variant, current_model: &Path) -> Result<PathBuf, String> {
    delete_file(&variant.path(), current_model, &variant.pick.filename)
}

/// The guard + removal, with an explicit path (unit-testable without
/// touching the real models dir).
fn delete_file(path: &Path, current_model: &Path, name: &str) -> Result<PathBuf, String> {
    if same_file(current_model, path) {
        return Err(format!("{name} is in use — set another model first."));
    }
    let part = part_path(path);
    if path.exists() {
        std::fs::remove_file(path).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    if part.exists() {
        let _ = std::fs::remove_file(&part);
    }
    Ok(path.to_path_buf())
}

/// Point the config's `model` at `path` — the model library's **Use**
/// stores the app-managed path in config.
///
/// Only the `model` key is written; every other key on disk is kept.
/// A missing config (fresh install) is filled with the nine-key
/// defaults first, so the file stays a complete Python-shaped config.
pub fn activate_path(path: &Path) -> Result<(), String> {
    if !path.is_file() {
        return Err(format!("Model file not found:\n{}", path.display()));
    }
    let mut cfg = asr24live_core::load_config();
    if cfg.0.is_empty() {
        cfg = default_config();
    }
    cfg.set("model", Value::String(path.display().to_string()));
    asr24live_core::save_config(&cfg).map_err(|e| e.to_string())
}

/// Activate the row's downloaded file.
pub fn activate(variant: &Variant) -> Result<(), String> {
    activate_path(&variant.path())
}

/// The nine keys Python's `on_save` wrote, at their defaults — used only
/// when `config.json` does not exist yet (mirrors `gui::Form::build_config`).
fn default_config() -> asr24live_core::Config {
    use asr24live_core::{resolve, Config, Overrides};
    let s = resolve(&Overrides::default(), &Config::default());
    let mut cfg = Config::default();
    cfg.set("hotkey", Value::String(s.hotkey));
    cfg.set("source", Value::String(s.source));
    cfg.set("model", Value::String(String::new()));
    cfg.set("cli", Value::String(s.cli.display().to_string()));
    cfg.set("language", Value::Null);
    cfg.set("hud", Value::Bool(true));
    cfg.set("notifications", Value::Bool(false));
    cfg.set("tray", Value::Bool(true));
    cfg.set("autostart", Value::Bool(false));
    cfg
}

/// The config's current `model` path (what the in-use guard compares
/// against) — empty when unset.
pub fn current_model() -> PathBuf {
    asr24live_core::load_config()
        .get_str("model")
        .map(PathBuf::from)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{filter, load, Chip};

    fn variant(id: &str) -> Variant {
        load()
            .variants
            .iter()
            .find(|v| v.variant == id)
            .unwrap()
            .clone()
    }

    #[test]
    fn part_path_appends_suffix() {
        assert_eq!(
            part_path(Path::new("/x/model.gguf")),
            PathBuf::from("/x/model.gguf.part")
        );
    }

    #[test]
    fn in_use_compares_paths_and_never_matches_empty() {
        let v = variant("whisper-base");
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("somewhere.gguf");
        std::fs::write(&file, b"x").unwrap();

        assert!(!in_use(&v, Path::new("")), "empty config model");
        assert!(!in_use(&v, &file), "different file");

        // A path equal to the row's file counts even before it exists…
        assert!(in_use(&v, &v.path()), "same literal path");
        // …and a canonicalized alias of it too.
        let models = models_dir();
        if models.is_dir() {
            let row = v.path();
            if row.is_file() {
                assert!(in_use(&v, &row.canonicalize().unwrap()));
            }
        }
    }

    #[test]
    fn delete_refuses_the_in_use_model() {
        let v = variant("whisper-base");
        let err = delete(&v, &v.path()).unwrap_err();
        assert!(
            err.ends_with("is in use — set another model first."),
            "{err}"
        );
    }

    #[test]
    fn delete_file_removes_file_and_part_and_keeps_others() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("scratch.gguf");
        let part = part_path(&file);
        let other = dir.path().join("other.gguf");
        std::fs::write(&file, b"model").unwrap();
        std::fs::write(&part, b"partial").unwrap();
        std::fs::write(&other, b"y").unwrap();

        // In use → refused, nothing removed.
        assert!(delete_file(&file, &file, "scratch.gguf").is_err());
        assert!(file.exists() && part.exists());

        // Not in use → file + .part go, neighbours stay.
        delete_file(&file, &other, "scratch.gguf").unwrap();
        assert!(!file.exists(), "model removed");
        assert!(!part.exists(), ".part removed");
        assert!(other.exists(), "unrelated file kept");
    }

    #[test]
    fn local_files_lists_only_gguf() {
        for name in local_files() {
            assert!(name.ends_with(".gguf"), "{name}");
            assert!(!name.ends_with(".part"), "{name}");
        }
    }

    #[test]
    fn activate_rejects_missing_files() {
        let err = activate_path(Path::new("/definitely/not/here.gguf")).unwrap_err();
        assert_eq!(err, "Model file not found:\n/definitely/not/here.gguf");
    }

    #[test]
    fn default_config_has_the_nine_python_keys() {
        let cfg = default_config();
        let keys: Vec<&str> = cfg.0.keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            [
                "hotkey",
                "source",
                "model",
                "cli",
                "language",
                "hud",
                "notifications",
                "tray",
                "autostart"
            ]
        );
        assert_eq!(cfg.get("language"), Some(&Value::Null));
        assert!(cfg.get_bool("hud", false));
        assert!(!cfg.get_bool("autostart", true));
        // Round-trips byte-identically like any other config.
        assert!(cfg.to_json().ends_with("}\n"));
    }

    #[test]
    fn filter_and_variant_helpers_agree() {
        let all = filter(&load().variants, Chip::All, "");
        assert_eq!(all.len(), 83);
        let v = variant("qwen3-asr-0.6b");
        assert!(v.supports_language("id"));
        assert!(!v.supports_language("sw"));
        assert!(v.path().ends_with("models/Qwen3-ASR-0.6B-Q4_K_M.gguf"));
    }
}
