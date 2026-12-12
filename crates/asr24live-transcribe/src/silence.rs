//! RMS silence gate — port of Python `core.wav_is_silent` on raw samples.
//!
//! Python read a WAV file and ran this on its i16 frames; the Rust pipeline
//! hands us the captured i16 samples directly (no temp WAV). The arithmetic
//! is byte-for-byte the Python one: exact i64 sum of squares, `/ len` as f64,
//! `sqrt < threshold`.

/// Python's default threshold (i16 RMS units; digital silence ≈ 0).
pub const SILENCE_THRESHOLD: f64 = 12.0;

/// True when the recording carries essentially no signal (RMS < threshold).
///
/// Guards against whisper hallucinating words out of digital silence —
/// same purpose and semantics as Python `wav_is_silent`.
/// An empty sample buffer counts as silent (Python: `if not data: return True`).
pub fn is_silent(samples: &[i16]) -> bool {
    is_silent_with(samples, SILENCE_THRESHOLD)
}

/// [`is_silent`] with an explicit threshold (Python: `threshold=12.0` param).
pub fn is_silent_with(samples: &[i16], threshold: f64) -> bool {
    if samples.is_empty() {
        return true;
    }
    // Python: step = max(1, len(samples) // 200_000) — subsample long captures.
    let step = (samples.len() / 200_000).max(1);
    let mut sum_sq: i64 = 0;
    let mut n: i64 = 0;
    let mut i = 0;
    while i < samples.len() {
        let v = samples[i] as i64;
        sum_sq += v * v;
        n += 1;
        i += step;
    }
    // sum_sq ≤ ~2.15e14 for any realistic capture: exact in i64 and in f64
    // (< 2^53), so this matches Python's int-sum / float-division exactly.
    ((sum_sq as f64) / (n as f64)).sqrt() < threshold
}

#[cfg(test)]
mod tests {
    use super::*;

    // Goldens below were produced by running Python's exact
    // `wav_is_silent` arithmetic (see migration plan Phase 2).

    #[test]
    fn empty_is_silent() {
        assert!(is_silent(&[])); // Python: `if not data: return True`
    }

    #[test]
    fn digital_silence_is_silent() {
        assert!(is_silent(&[0i16; 1000]));
    }

    #[test]
    fn const_8_below_threshold_is_silent() {
        // RMS(8) = 8 < 12 → True
        assert!(is_silent(&[8i16; 1000]));
    }

    #[test]
    fn const_12_boundary_is_not_silent() {
        // RMS(12) = 12, and Python tests `sqrt(mean) < 12.0` → False
        assert!(!is_silent(&[12i16; 1000]));
    }

    #[test]
    fn const_100_is_not_silent() {
        assert!(!is_silent(&[100i16; 1000]));
    }

    #[test]
    fn mixed_quiet_is_silent() {
        let mut s = Vec::new();
        for _ in 0..250 {
            s.extend_from_slice(&[5, -5, 3, -3]);
        }
        assert!(is_silent(&s)); // RMS ≈ 4.0 < 12
    }

    #[test]
    fn subsampling_matches_python_step() {
        // len 400_000 → step 2: Python takes samples[::2].
        // Even indices silent → whole subsample silent, although the
        // full signal is loud. Proves the step logic matches Python.
        let half_loud = [0i16, 30000].repeat(200_000); // even idx = 0
        assert!(is_silent(&half_loud));
        let even_loud = [30000i16, 0].repeat(200_000); // even idx = 30000
        assert!(!is_silent(&even_loud));
    }

    #[test]
    fn explicit_threshold() {
        assert!(is_silent_with(&[100i16; 100], 200.0));
        assert!(!is_silent_with(&[100i16; 100], 50.0));
    }
}
