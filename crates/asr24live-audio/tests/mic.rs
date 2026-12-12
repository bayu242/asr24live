//! Phase 3 DoD: the 3-second mic test passes.
//!
//! Reproduces Python's `MicTestThread.run()` end-to-end without subprocesses
//! or temp files: record 3 s → RMS silence gate → (if not silent) transcribe
//! with the default model. Capture mechanics are asserted unconditionally;
//! transcription runs only when the environment provides audio and a model.

use std::path::PathBuf;

use asr24live_audio::{list_sources, record_seconds};
use asr24live_transcribe::{is_silent, s16_to_f32, Transcriber};

/// `~/.config`-independent model location used by the other parity tests.
fn default_model() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default())
        .join("repoClone/transcribe.cpp/models/whisper-large-v3-turbo-Q4_K_M.gguf")
}

#[test]
fn three_second_mic_test() {
    // A machine without a PulseAudio server (or sources) can't run a mic
    // test — skip with a reason instead of failing.
    match list_sources() {
        Err(e) => {
            eprintln!("SKIP: no PulseAudio server ({e})");
            return;
        }
        Ok(v) if v.is_empty() => {
            eprintln!("SKIP: no audio sources");
            return;
        }
        Ok(_) => {}
    }

    let rec = match record_seconds(None, 3.0) {
        Ok(r) => r,
        Err(e) => panic!("cannot record from the default source: {e}"),
    };
    if let Some(err) = &rec.error {
        panic!("device died during capture: {err}");
    }

    // ~3 s of audio: 48000 samples ± stream setup/teardown slack.
    let n = rec.samples.len();
    assert!(
        (44_000..=56_000).contains(&n),
        "expected ~3 s of audio (48000 samples at 16 kHz), got {n} ({:.2}s)",
        n as f64 / 16_000.0
    );
    assert!(
        (2.75..=3.5).contains(&rec.duration_secs()),
        "duration_secs disagrees with the sample count: {:.3}",
        rec.duration_secs()
    );

    // Python mic test: silence → "silence — mic captured no audio".
    if is_silent(&rec.samples) {
        eprintln!("note: mic captured silence — capture verified, transcription skipped");
        return;
    }

    let model = default_model();
    if !model.is_file() {
        eprintln!("SKIP transcription: {} not found", model.display());
        return;
    }

    // The full Python pipeline: i16 → gate → dr_wav-exact f32 → model.
    let pcm = s16_to_f32(&rec.samples);
    let mut t = Transcriber::new();
    let out = t
        .transcribe(&pcm, &model, None, None)
        .expect("transcribe the 3 s capture");
    assert!(out.took > 0.0);
    eprintln!("mic test transcript: {:?}", out.text);
}
