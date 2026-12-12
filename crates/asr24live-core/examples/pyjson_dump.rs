//! Dev tool: print dumps/dumps_pretty for fixed fixtures so they can be
//! diffed against `python3 -c 'import json; ...'` output.
//! Run: cargo run -p asr24live-core --example pyjson_dump

use asr24live_core::pyjson::{dumps, dumps_pretty};
use serde_json::json;

fn main() {
    let fixtures = vec![
        json!({"hotkey": "ctrl+shift+space", "source": "alsa_input.pci-0000_00_1f_3.analog-stereo", "model": "/home/bay24/repoClone/transcribe.cpp/models/Qwen3-ASR-0.6B-Q8_0.gguf", "cli": "/home/bay24/repoClone/transcribe.cpp/build/bin/transcribe-cli", "language": null, "hud": true, "notifications": false, "tray": true, "autostart": false}),
        json!({"a": {"b": [1, 2], "c": null}, "d": true, "e": []}),
        json!({"bs": "a\\b", "del": "\u{7f}", "tab": "\t", "nl": "\n", "q": "\"", "unicode": "é中"}),
        json!({"emoji": "🎤🚀", "empty": "", "spaces": "  x  "}),
        json!({"z": 0.0, "n": -0.0, "one": 1.0, "d": 1.4, "big": 1765200000.123456, "i": 42, "neg": -7, "negf": -2.5}),
        json!({"state": "message", "kind": "ok", "text": "hi, there", "since": 1765200000.5}),
        json!({"pid": 123, "started": "2026-12-08T14:45:01", "hotkey": "ctrl+shift+space", "source": "alsa_input.x"}),
        json!([]),
        json!({}),
        json!([1, [2, [3]]]),
        json!({"nested": {"deep": {"deeper": [{"x": 1}]}}}),
    ];
    for f in &fixtures {
        println!("C|{}", dumps(f));
        println!("P|{}", dumps_pretty(f));
    }
}
