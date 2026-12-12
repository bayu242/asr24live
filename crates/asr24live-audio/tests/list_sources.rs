//! The source list must match `pactl list short sources` byte-for-byte
//! (it feeds the Settings microphone pick-list and the mic test; this
//! pins the layer where the logic lives).

use std::process::Command;
use std::time::Duration;

use asr24live_audio::list_sources;

fn pactl_short() -> Option<String> {
    let out = Command::new("pactl")
        .args(["list", "short", "sources"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8(out.stdout).expect("pactl stdout is utf-8"))
}

#[test]
fn list_matches_pactl() {
    let Some(first) = pactl_short() else {
        eprintln!("SKIP: pactl missing or no PulseAudio server");
        return;
    };

    let mut last_got = String::new();
    let mut last_expected = first;

    for attempt in 1..=3 {
        let expected = if attempt == 1 {
            last_expected.clone()
        } else {
            match pactl_short() {
                Some(s) => s,
                None => break,
            }
        };

        let sources = list_sources().expect("pactl works, so must we");
        let got: String = sources.iter().map(|s| format!("{s}\n")).collect();

        if got == expected {
            return;
        }
        eprintln!("attempt {attempt} differed; retrying…");
        last_got = got;
        last_expected = expected;
        std::thread::sleep(Duration::from_millis(150));
    }

    panic!(
        "list_sources differs from pactl:\n--- pactl ---\n{last_expected}--- ours ---\n{last_got}"
    );
}
