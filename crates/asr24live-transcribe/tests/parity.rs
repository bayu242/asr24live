//! Phase 2 acceptance: in-process output must match `transcribe-cli`.
//!
//! Reproduces Python `run_transcribe` end-to-end without the subprocess:
//! load a WAV → feed the same PCM to `Transcriber` → compare against the
//! CLI's stdout parsed exactly like Python parsed it (`text:` /
//! `detected-language:` lines).
//!
//! Skips (with a message, not a failure) when the transcribe.cpp checkout
//! with its built CLI and model is absent, so `cargo test` stays green on
//! machines without it.

use std::path::{Path, PathBuf};
use std::process::Command;

use asr24live_transcribe::{is_silent, s16_to_f32, Transcriber};

fn repo() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default()).join("repoClone/transcribe.cpp")
}

fn cli() -> PathBuf {
    repo().join("build/bin/transcribe-cli")
}

fn model() -> PathBuf {
    repo().join("models/whisper-large-v3-turbo-Q4_K_M.gguf")
}

fn require_assets() -> Option<(PathBuf, PathBuf)> {
    let (cli, model) = (cli(), model());
    if !cli.is_file() {
        eprintln!("SKIP parity test: {} not built", cli.display());
        return None;
    }
    if !model.is_file() {
        eprintln!("SKIP parity test: {} missing", model.display());
        return None;
    }
    Some((cli, model))
}

/// Read a 16 kHz mono 16-bit WAV into i16 samples.
fn load_wav_i16(path: &Path) -> Vec<i16> {
    let mut reader = hound::WavReader::open(path).expect("open wav");
    let spec = reader.spec();
    assert_eq!(spec.sample_rate, 16000, "test wav must be 16 kHz");
    assert_eq!(spec.channels, 1, "test wav must be mono");
    assert_eq!(spec.sample_format, hound::SampleFormat::Int);
    reader
        .samples::<i16>()
        .map(|s| s.expect("sample"))
        .collect()
}

/// Run the real CLI and parse its stdout the way Python's `run_transcribe`
/// did: take the `text:` and `detected-language:` lines.
fn run_cli(cli: &Path, model: &Path, wav: &Path) -> (String, Option<String>) {
    let out = Command::new(cli)
        .arg("-q")
        .arg("-m")
        .arg(model)
        .arg(wav)
        .output()
        .expect("run transcribe-cli");
    assert!(
        out.status.success(),
        "transcribe-cli failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut text = None;
    let mut lang = None;
    for line in stdout.lines() {
        if let Some(rest) = line.strip_prefix("text:") {
            text = Some(rest.trim().to_string());
        } else if let Some(rest) = line.strip_prefix("detected-language:") {
            lang = Some(rest.trim().to_string());
        }
    }
    (text.expect("CLI printed a text: line"), lang)
}

#[test]
fn in_process_output_matches_transcribe_cli() {
    let Some((cli, model)) = require_assets() else {
        return;
    };
    let wav = repo().join("samples/jfk.wav");
    assert!(wav.is_file(), "jfk.wav missing from samples/");

    // --- what transcribe-cli produces (Python's reference) ---
    let (cli_text, cli_lang) = run_cli(&cli, &model, &wav);

    // --- what the in-process path produces ---
    let samples = load_wav_i16(&wav);
    let pcm = s16_to_f32(&samples);
    let mut t = Transcriber::new();
    let first = t
        .transcribe(&pcm, &model, None, None)
        .expect("in-process transcription");

    assert_eq!(
        first.text, cli_text,
        "text must match transcribe-cli byte-for-byte"
    );
    assert_eq!(
        first.lang, cli_lang,
        "detected language must match transcribe-cli"
    );
    assert!(first.took > 0.0);

    // --- second call: cached model/session must stay consistent ---
    let second = t
        .transcribe(&pcm, &model, None, None)
        .expect("second transcription");
    assert_eq!(second.text, cli_text, "cached re-run must stay identical");
    assert_eq!(second.lang, cli_lang);
}

#[test]
fn language_hint_matches_cli_flag() {
    let Some((cli, model)) = require_assets() else {
        return;
    };
    let wav = repo().join("samples/jfk.wav");

    // CLI with -l en: text should be the same; detected-language may or may
    // not be printed (hint suppresses LID in some families) — we compare
    // whatever the CLI prints against our Outcome.lang.
    let out = Command::new(&cli)
        .arg("-q")
        .arg("-m")
        .arg(&model)
        .arg("-l")
        .arg("en")
        .arg(&wav)
        .output()
        .expect("run transcribe-cli");
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    let cli_text = stdout
        .lines()
        .find_map(|l| l.strip_prefix("text:"))
        .map(|s| s.trim().to_string())
        .expect("text: line");
    let cli_lang = stdout
        .lines()
        .find_map(|l| l.strip_prefix("detected-language:"))
        .map(|s| s.trim().to_string());

    let samples = load_wav_i16(&wav);
    let mut t = Transcriber::new();
    let got = t
        .transcribe_s16(&samples, &model, Some("en"), None)
        .expect("in-process transcription");

    assert_eq!(got.text, cli_text, "text with -l en must match");
    assert_eq!(got.lang, cli_lang, "lang with -l en must match");
}

/// The RMS gate on real files from the transcribe.cpp sample set.
#[test]
fn silence_gate_on_real_files() {
    let silence = repo().join("samples/silence.wav");
    let speech = repo().join("samples/jfk.wav");
    if !silence.is_file() || !speech.is_file() {
        eprintln!("SKIP silence test: transcribe.cpp samples/ missing");
        return;
    }
    assert!(
        is_silent(&load_wav_i16(&silence)),
        "digital silence must be gated"
    );
    assert!(
        !is_silent(&load_wav_i16(&speech)),
        "real speech must pass the gate"
    );
}
