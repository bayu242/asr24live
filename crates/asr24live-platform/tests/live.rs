//! Live doctor run — exercises the real probes (Wayland registry, X
//! server, session bus) against whatever session this test runs in.
//! Unlike `asr24live-x11`'s live tests this never skips: `doctor` is
//! designed to answer on headless boxes too (plan policy 4). Run with
//! `--nocapture` to eyeball the full report.

use asr24live_platform::doctor_report;

#[test]
fn doctor_report_answers_on_any_session() {
    let text = doctor_report();
    println!("\n--- live doctor output ---\n{text}\n--------------------------");
    assert!(text.starts_with("asr24live doctor"));
    // One decision line per subsystem, whatever the session turned out
    // to be.
    assert!(text.contains("Hotkey      : "));
    assert!(text.contains("Injection   : "));
    assert!(text.contains("Overlay     : "));
}
