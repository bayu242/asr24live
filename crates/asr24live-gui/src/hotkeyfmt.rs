//! Hotkey formatting for the GUI: spec → hint text (`ctrl+shift+space` →
//! `Ctrl + Shift + Space`, the fig's hint string) and the inverse for the
//! Settings **Change** capture (iced key events → a spec `parse_spec`
//! accepts).

use iced::keyboard::{key::Named, Key, Modifiers};

/// Format a hotkey spec for display: modifiers and key title-cased,
/// joined with ` + ` — `ctrl+shift+space` → `Ctrl + Shift + Space`.
pub fn display(spec: &str) -> String {
    spec.split('+')
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .map(|part| match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => "Ctrl".to_string(),
            "shift" => "Shift".to_string(),
            "alt" | "mod1" => "Alt".to_string(),
            "super" | "meta" | "win" | "mod4" => "Super".to_string(),
            "mod3" => "Mod3".to_string(),
            "mod5" => "Mod5".to_string(),
            _ => capitalize(part),
        })
        .collect::<Vec<_>>()
        .join(" + ")
}

fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// Build a hotkey spec from a captured key press, or `None` when the key
/// cannot name a spec segment (lock keys, unidentified, punctuation we
/// have no keysymdef name for).
///
/// The result is only a *candidate*: callers gate on
/// `asr24live_x11::parse_spec` (so modifier-less presses like `x` are
/// rejected exactly like Python: `hotkey must be like 'ctrl+shift+space'`).
pub fn capture_spec(key: &Key, modifiers: Modifiers) -> Option<String> {
    let key_name = key_name(key)?;

    let mut parts: Vec<&str> = Vec::new();
    // Fixed order so captured specs read naturally (`ctrl+shift+a`).
    if modifiers.contains(Modifiers::CTRL) {
        parts.push("ctrl");
    }
    if modifiers.contains(Modifiers::SHIFT) {
        parts.push("shift");
    }
    if modifiers.contains(Modifiers::ALT) {
        parts.push("alt");
    }
    if modifiers.contains(Modifiers::LOGO) {
        parts.push("super");
    }
    parts.push(key_name);
    Some(parts.join("+"))
}

/// The keysymdef-style name for a pressed key (`XK.string_to_keysym`
/// spelling — what `parse_spec`'s lookup expects), or `None` if the press
/// is a modifier itself or has no name.
fn key_name(key: &Key) -> Option<&'static str> {
    match key {
        Key::Named(named) => named_name(named),
        Key::Character(c) => char_name(c),
        Key::Unidentified => None,
    }
}

/// `true` when the key is a modifier — capture keeps waiting (only a
/// non-modifier key completes a hotkey).
pub fn is_modifier(key: &Key) -> bool {
    matches!(
        key,
        Key::Named(
            Named::Control
                | Named::Shift
                | Named::Alt
                | Named::Super
                | Named::Meta
                | Named::Hyper
                | Named::AltGraph
                | Named::CapsLock
                | Named::NumLock
                | Named::ScrollLock
        )
    )
}

/// `true` when Escape cancels a capture.
pub fn is_escape(key: &Key) -> bool {
    matches!(key, Key::Named(Named::Escape))
}

fn named_name(named: &Named) -> Option<&'static str> {
    Some(match named {
        Named::Space => "space",
        Named::Enter => "return",
        Named::Tab => "tab",
        Named::Escape => "escape",
        Named::Backspace => "backspace",
        Named::Delete => "delete",
        Named::Insert => "insert",
        Named::Home => "home",
        Named::End => "end",
        Named::PageUp => "page_up",
        Named::PageDown => "page_down",
        Named::ArrowUp => "up",
        Named::ArrowDown => "down",
        Named::ArrowLeft => "left",
        Named::ArrowRight => "right",
        Named::Pause => "pause",
        Named::PrintScreen => "print",
        Named::F1 => "f1",
        Named::F2 => "f2",
        Named::F3 => "f3",
        Named::F4 => "f4",
        Named::F5 => "f5",
        Named::F6 => "f6",
        Named::F7 => "f7",
        Named::F8 => "f8",
        Named::F9 => "f9",
        Named::F10 => "f10",
        Named::F11 => "f11",
        Named::F12 => "f12",
        _ => return None,
    })
}

/// Graphic characters → keysymdef names (`-` → `minus`, `!` → `exclam`);
/// letters and digits use themselves (specs are lowercased by
/// `parse_spec` anyway).
fn char_name(c: &str) -> Option<&'static str> {
    let mut chars = c.chars();
    let ch = chars.next()?;
    if chars.next().is_some() {
        return None; // multi-char "character" key — not a single keysym
    }
    if ch.is_ascii_alphanumeric() {
        // Leak-free: map to a 'static str via a table for the 62 alnum
        // chars is overkill — static strs for a-z/0-9 are not buildable
        // at runtime, so hand them back through the punctuation table's
        // fallback below.
        return alnum_name(ch);
    }
    punct_name(ch)
}

fn alnum_name(ch: char) -> Option<&'static str> {
    Some(match ch {
        'a' => "a",
        'b' => "b",
        'c' => "c",
        'd' => "d",
        'e' => "e",
        'f' => "f",
        'g' => "g",
        'h' => "h",
        'i' => "i",
        'j' => "j",
        'k' => "k",
        'l' => "l",
        'm' => "m",
        'n' => "n",
        'o' => "o",
        'p' => "p",
        'q' => "q",
        'r' => "r",
        's' => "s",
        't' => "t",
        'u' => "u",
        'v' => "v",
        'w' => "w",
        'x' => "x",
        'y' => "y",
        'z' => "z",
        '0' => "0",
        '1' => "1",
        '2' => "2",
        '3' => "3",
        '4' => "4",
        '5' => "5",
        '6' => "6",
        '7' => "7",
        '8' => "8",
        '9' => "9",
        _ => return None,
    })
}

fn punct_name(ch: char) -> Option<&'static str> {
    Some(match ch {
        '-' => "minus",
        '=' => "equal",
        '[' => "bracketleft",
        ']' => "bracketright",
        '\\' => "backslash",
        ';' => "semicolon",
        '\'' => "apostrophe",
        '`' => "grave",
        ',' => "comma",
        '.' => "period",
        '/' => "slash",
        '+' => "plus",
        '#' => "numbersign",
        '$' => "dollar",
        '%' => "percent",
        '&' => "ampersand",
        '(' => "parenleft",
        ')' => "parenright",
        '*' => "asterisk",
        '<' => "less",
        '>' => "greater",
        '?' => "question",
        '@' => "at",
        '^' => "asciicircum",
        '_' => "underscore",
        '|' => "bar",
        '~' => "asciitilde",
        '!' => "exclam",
        '"' => "quotedbl",
        ':' => "colon",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use asr24live_x11::parse_spec;

    fn char_key(s: &str) -> Key {
        Key::Character(s.into())
    }

    #[test]
    fn display_formats_the_fig_hint() {
        assert_eq!(display("ctrl+shift+space"), "Ctrl + Shift + Space");
        assert_eq!(display("alt+f5"), "Alt + F5");
        assert_eq!(display(" CTRL + Shift + Space "), "Ctrl + Shift + Space");
        assert_eq!(display("super+return"), "Super + Return");
    }

    #[test]
    fn capture_builds_python_accepted_specs() {
        let spec =
            capture_spec(&char_key("a"), Modifiers::CTRL | Modifiers::SHIFT).expect("named char");
        assert_eq!(spec, "ctrl+shift+a");
        assert!(parse_spec(&spec).is_ok());

        let spec = capture_spec(&Key::Named(Named::Space), Modifiers::CTRL).unwrap();
        assert_eq!(spec, "ctrl+space");

        let spec = capture_spec(&Key::Named(Named::F5), Modifiers::ALT).unwrap();
        assert_eq!(spec, "alt+f5");
        assert!(parse_spec(&spec).is_ok());
    }

    #[test]
    fn capture_maps_punctuation_to_keysymdef_names() {
        let spec = capture_spec(&char_key("-"), Modifiers::CTRL).unwrap();
        assert_eq!(spec, "ctrl+minus");
        assert!(parse_spec(&spec).is_ok());

        let spec = capture_spec(&char_key("!"), Modifiers::CTRL | Modifiers::SHIFT).unwrap();
        assert_eq!(spec, "ctrl+shift+exclam");
        assert!(parse_spec(&spec).is_ok());
    }

    #[test]
    fn modifier_keys_never_commit() {
        assert!(is_modifier(&Key::Named(Named::Control)));
        assert!(is_modifier(&Key::Named(Named::Super)));
        assert!(!is_modifier(&char_key("a")));
        assert!(is_escape(&Key::Named(Named::Escape)));
        assert!(!is_escape(&char_key("a")));
    }

    #[test]
    fn lock_and_unidentified_keys_have_no_name() {
        assert!(capture_spec(&Key::Named(Named::CapsLock), Modifiers::empty()).is_none());
        assert!(capture_spec(&Key::Unidentified, Modifiers::CTRL).is_none());
    }

    #[test]
    fn modifier_less_candidate_is_rejected_like_python() {
        // Capture of a bare `x`: the candidate parses exactly like
        // Python's `parse_hotkey('x')` failure.
        let spec = capture_spec(&char_key("x"), Modifiers::empty()).unwrap();
        let err = parse_spec(&spec).unwrap_err().to_string();
        assert_eq!(err, "hotkey must be like 'ctrl+shift+space', got 'x'");
    }
}
