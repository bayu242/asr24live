//! Byte-compatible reimplementation of Python's `json.dumps`.
//!
//! serde_json alone is *not* byte-identical to CPython:
//! - compact separators: Python uses `", "` / `": "`, serde_json uses `","` / `":"`
//! - `ensure_ascii=True` (Python default): non-ASCII becomes `\uXXXX`
//!   (lowercase hex, surrogate pairs for astral chars), DEL (0x7f) is escaped
//! - floats: Python always emits a decimal point (`0.0`, not `0`)
//!
//! Float note: `py_float` matches `repr()` for values in `[1e-4, 1e16)`
//! (plain decimal, shortest round-trip). Our JSON floats are epoch seconds
//! (`state.json` `since`) which always sit in that range.

use serde_json::{Map, Value};
use std::fmt::Write as _;

/// Compact dumps: `{"a": 1, "b": 2}` (Python `json.dumps(v)`).
pub fn dumps(value: &Value) -> String {
    let mut out = String::new();
    write_value(value, None, 0, &mut out);
    out
}

/// Pretty dumps with indent 2 (Python `json.dumps(v, indent=2)`).
/// No trailing newline — `save_config` adds it, like Python.
pub fn dumps_pretty(value: &Value) -> String {
    let mut out = String::new();
    write_value(value, Some(2), 0, &mut out);
    out
}

/// Python `repr()` for f64 (shortest round-trip, always has a `.`).
pub fn py_float(f: f64) -> String {
    if f.is_nan() {
        return "NaN".to_string();
    }
    if f.is_infinite() {
        return if f > 0.0 { "Infinity" } else { "-Infinity" }.to_string();
    }
    if f == 0.0 {
        // Preserve the sign of negative zero: Python repr(-0.0) == "-0.0".
        return if f.is_sign_negative() { "-0.0" } else { "0.0" }.to_string();
    }
    let mut s = format!("{}", f); // Rust Display: shortest round-trip, never scientific
    if !s.contains('.') {
        s.push_str(".0"); // Python repr(1.0) == "1.0", Rust gives "1"
    }
    s
}

fn write_value(v: &Value, indent: Option<usize>, level: usize, out: &mut String) {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Number(n) => {
            if let Some(u) = n.as_u64() {
                let _ = write!(out, "{u}");
            } else if let Some(i) = n.as_i64() {
                let _ = write!(out, "{i}");
            } else if let Some(f) = n.as_f64() {
                out.push_str(&py_float(f));
            }
        }
        Value::String(s) => write_py_string(s, out),
        Value::Array(items) => {
            if items.is_empty() {
                out.push_str("[]");
                return;
            }
            match indent {
                None => {
                    out.push('[');
                    for (i, item) in items.iter().enumerate() {
                        if i > 0 {
                            out.push_str(", ");
                        }
                        write_value(item, None, 0, out);
                    }
                    out.push(']');
                }
                Some(n) => {
                    out.push('[');
                    for (i, item) in items.iter().enumerate() {
                        out.push('\n');
                        push_pad(out, n * (level + 1));
                        write_value(item, indent, level + 1, out);
                        // Python indent mode: `,` at end of line, then newline.
                        if i + 1 < items.len() {
                            out.push(',');
                        }
                    }
                    out.push('\n');
                    push_pad(out, n * level);
                    out.push(']');
                }
            }
        }
        Value::Object(map) => {
            if map.is_empty() {
                out.push_str("{}");
                return;
            }
            match indent {
                None => {
                    out.push('{');
                    for (i, (k, val)) in map.iter().enumerate() {
                        if i > 0 {
                            out.push_str(", ");
                        }
                        write_py_string(k, out);
                        out.push_str(": ");
                        write_value(val, None, 0, out);
                    }
                    out.push('}');
                }
                Some(n) => {
                    out.push('{');
                    let len = map.len();
                    for (i, (k, val)) in map.iter().enumerate() {
                        out.push('\n');
                        push_pad(out, n * (level + 1));
                        write_py_string(k, out);
                        out.push_str(": ");
                        write_value(val, indent, level + 1, out);
                        if i + 1 < len {
                            out.push(',');
                        }
                    }
                    out.push('\n');
                    push_pad(out, n * level);
                    out.push('}');
                }
            }
        }
    }
}

fn push_pad(out: &mut String, n: usize) {
    for _ in 0..n {
        out.push(' ');
    }
}

/// String quoting with CPython's `ensure_ascii=True` rules.
fn write_py_string(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            // CPython escapes anything outside printable ASCII 0x20..=0x7e.
            c if (c as u32) < 0x20 || (c as u32) > 0x7e => {
                let cp = c as u32;
                if cp > 0xffff {
                    // Astral plane: UTF-16 surrogate pair, lowercase hex.
                    let v = cp - 0x10000;
                    let hi = 0xd800 + (v >> 10);
                    let lo = 0xdc00 + (v & 0x3ff);
                    let _ = write!(out, "\\u{hi:04x}\\u{lo:04x}");
                } else {
                    let _ = write!(out, "\\u{cp:04x}");
                }
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Convenience: build an object map preserving insertion order.
pub fn object() -> Map<String, Value> {
    Map::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // Goldens below were produced by `python3 -c 'import json; print(json.dumps(...))'`
    // on this machine — they define "byte-identical".

    #[test]
    fn compact_simple() {
        assert_eq!(
            dumps(&json!({"hotkey": "ctrl+shift+space", "hud": true})),
            r#"{"hotkey": "ctrl+shift+space", "hud": true}"#
        );
    }

    #[test]
    fn compact_nested() {
        let v = json!({"a": {"b": [1, 2], "c": null}, "d": true, "e": []});
        assert_eq!(
            dumps(&v),
            r#"{"a": {"b": [1, 2], "c": null}, "d": true, "e": []}"#
        );
    }

    #[test]
    fn pretty_nested() {
        let v = json!({"a": {"b": [1, 2], "c": null}, "d": true, "e": []});
        let expected = r#"{
  "a": {
    "b": [
      1,
      2
    ],
    "c": null
  },
  "d": true,
  "e": []
}"#;
        assert_eq!(dumps_pretty(&v), expected);
    }

    #[test]
    fn pretty_empty_containers() {
        assert_eq!(dumps_pretty(&json!({})), "{}");
        assert_eq!(dumps_pretty(&json!([])), "[]");
    }

    #[test]
    fn config_golden_pretty() {
        // Exact output of json.dumps(<real config dict>, indent=2).
        let cfg = json!({
            "hotkey": "ctrl+shift+space",
            "source": "alsa_input.pci-0000_00_1f_3.analog-stereo",
            "model": "/home/bay24/repoClone/transcribe.cpp/models/Qwen3-ASR-0.6B-Q8_0.gguf",
            "cli": "/home/bay24/repoClone/transcribe.cpp/build/bin/transcribe-cli",
            "language": null,
            "hud": true,
            "notifications": false,
            "tray": true,
            "autostart": false
        });
        let expected = r#"{
  "hotkey": "ctrl+shift+space",
  "source": "alsa_input.pci-0000_00_1f_3.analog-stereo",
  "model": "/home/bay24/repoClone/transcribe.cpp/models/Qwen3-ASR-0.6B-Q8_0.gguf",
  "cli": "/home/bay24/repoClone/transcribe.cpp/build/bin/transcribe-cli",
  "language": null,
  "hud": true,
  "notifications": false,
  "tray": true,
  "autostart": false
}"#;
        assert_eq!(dumps_pretty(&cfg), expected);
    }

    #[test]
    fn edge_chars_golden() {
        // json.dumps({"bs": "a\\b", "del": "\x7f", "tab": "\t", "nl": "\n",
        //             "q": "\"", "unicode": "é中"})
        let v = json!({
            "bs": "a\\b",
            "del": "\u{7f}",
            "tab": "\t",
            "nl": "\n",
            "q": "\"",
            "unicode": "é中"
        });
        let expected = r#"{"bs": "a\\b", "del": "\u007f", "tab": "\t", "nl": "\n", "q": "\"", "unicode": "\u00e9\u4e2d"}"#;
        assert_eq!(dumps(&v), expected);
    }

    #[test]
    fn astral_chars_surrogate_pairs() {
        // json.dumps({"t": "🎤"}) == {"t": "\ud83c\udfa4"}
        assert_eq!(dumps(&json!({"t": "🎤"})), r#"{"t": "\ud83c\udfa4"}"#);
    }

    #[test]
    fn floats_golden() {
        // json.dumps({"z": 0.0, "n": -0.0, "one": 1.0, "d": 1.4,
        //             "big": 1765200000.123456, "i": 42, "neg": -7})
        let v = json!({"z": 0.0, "n": -0.0, "one": 1.0, "d": 1.4,
                       "big": 1765200000.123456_f64, "i": 42, "neg": -7});
        assert_eq!(
            dumps(&v),
            r#"{"z": 0.0, "n": -0.0, "one": 1.0, "d": 1.4, "big": 1765200000.123456, "i": 42, "neg": -7}"#
        );
    }

    #[test]
    fn py_float_basics() {
        assert_eq!(py_float(0.0), "0.0");
        assert_eq!(py_float(-0.0), "-0.0");
        assert_eq!(py_float(1.0), "1.0");
        assert_eq!(py_float(1.4), "1.4");
        assert_eq!(py_float(42.5), "42.5");
        assert_eq!(py_float(1765200000.5), "1765200000.5");
    }

    #[test]
    fn key_order_preserved() {
        // preserve_order feature: insertion order wins over sorted.
        let mut m = Map::new();
        m.insert("z".into(), json!(1));
        m.insert("a".into(), json!(2));
        assert_eq!(dumps(&Value::Object(m)), r#"{"z": 1, "a": 2}"#);
    }
}
