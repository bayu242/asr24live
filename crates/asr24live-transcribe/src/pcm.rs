//! Sample-format helpers for feeding captured audio to the model.
//!
//! The Python pipeline wrote a temp WAV and let `transcribe-cli` (dr_wav)
//! convert s16 → f32; here we do it in-process with the *same* scale factor
//! dr_wav uses (`* 0.000030517578125f` == `1/32768`) so the f32 PCM the model
//! sees is bit-identical to what transcribe-cli fed it.

/// i16 → f32 using dr_wav's exact scale (1/32768).
pub fn s16_to_f32(samples: &[i16]) -> Vec<f32> {
    samples
        .iter()
        .map(|&s| s as f32 * (1.0 / 32768.0))
        .collect()
}

/// Convert interleaved little-endian s16 bytes (parec/raw capture output)
/// into samples. Trailing odd byte is dropped, like reading whole frames.
pub fn s16le_bytes_to_samples(bytes: &[u8]) -> Vec<i16> {
    bytes
        .chunks_exact(2)
        .map(|c| i16::from_le_bytes([c[0], c[1]]))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // Goldens produced with Python: struct.unpack('f', struct.pack('f', s * 0.000030517578125))
    // Full precision kept on purpose: these literals *are* the exact values
    // dr_wav/Python produce (3.0517578125e-05 == 1/32768), not approximations.
    #[allow(clippy::excessive_precision)]
    #[test]
    fn scale_matches_dr_wav() {
        let cases: [(i16, f32); 6] = [
            (0, 0.0),
            (1, 3.0517578125e-05),
            (-1, -3.0517578125e-05),
            (32767, 0.999969482421875),
            (-32768, -1.0),
            (16384, 0.5),
        ];
        for (input, expected) in cases {
            assert_eq!(s16_to_f32(&[input])[0], expected, "input {input}");
        }
    }

    #[test]
    fn empty_input() {
        assert!(s16_to_f32(&[]).is_empty());
    }

    #[test]
    fn bytes_le_conversion() {
        // 1 → [0x01, 0x00]; -1 → [0xFF, 0xFF]; -32768 → [0x00, 0x80]
        let bytes = [0x01, 0x00, 0xFF, 0xFF, 0x00, 0x80, 0x01];
        assert_eq!(s16le_bytes_to_samples(&bytes), vec![1, -1, -32768]); // odd tail dropped
        assert!(s16le_bytes_to_samples(&[]).is_empty());
    }

    #[test]
    fn roundtrip_scales_consistently() {
        let samples = vec![0i16, 1, -1, 16384, -16384, 32767, -32768];
        let f = s16_to_f32(&samples);
        assert_eq!(f.len(), samples.len());
        assert_eq!(f[0], 0.0);
        assert_eq!(f[3], 0.5);
        assert_eq!(f[4], -0.5);
        assert_eq!(f[6], -1.0);
    }
}
