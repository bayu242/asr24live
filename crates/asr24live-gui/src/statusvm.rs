//! Status view-model: what the header pill, Home hero and Settings card
//! show for the daemon's up/down state (fig strings, verbatim).

/// Header pill state — fig: `#F5F5F5` pill, dot + label.
#[derive(Debug, Clone, PartialEq)]
pub struct Pill {
    pub running: bool,
    pub label: &'static str,
    pub dot_red: bool,
}

pub fn pill(running: bool) -> Pill {
    Pill {
        running,
        label: if running { "Running" } else { "Stopped" },
        // Fig draws the running dot `#FF0034`; stopped keeps Python's
        // muted `#999999` dot.
        dot_red: running,
    }
}

/// The hero/card line pair for a daemon state.
#[derive(Debug, Clone, PartialEq)]
pub struct StatusLine {
    /// Bold/medium title: `Daemon running` / `Running — pid N` /
    /// `Not running`.
    pub title: String,
    /// Right-aligned muted detail (`pid N` / `hotkey active`), hidden
    /// when stopped.
    pub detail: Option<String>,
    /// The hint slot: the lime hotkey hint while running, Python's
    /// muted subtitle while stopped.
    pub hint: Hint,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Hint {
    /// Lime `#C6F432` chip: `Press {hotkey} anywhere`.
    Hotkey(String),
    /// Muted 13 px line (stopped): `Start the background service to
    /// enable the global hotkey.`
    Stopped,
}

/// Home hero (fig: title `Daemon running`, detail `pid 122604`).
pub fn home_status(running: bool, pid: Option<i64>, hotkey: &str) -> StatusLine {
    if running {
        StatusLine {
            title: "Daemon running".to_string(),
            detail: pid.map(|p| format!("pid {p}")),
            hint: Hint::Hotkey(crate::hotkeyfmt::display(hotkey)),
        }
    } else {
        StatusLine {
            title: "Not running".to_string(),
            detail: None,
            hint: Hint::Stopped,
        }
    }
}

/// Settings card (fig: title `Running — pid 122604`, detail
/// `hotkey active`).
pub fn settings_status(running: bool, pid: Option<i64>, hotkey: &str) -> StatusLine {
    if running {
        StatusLine {
            title: match pid {
                Some(p) => format!("Running — pid {p}"),
                None => "Running".to_string(),
            },
            detail: Some("hotkey active".to_string()),
            hint: Hint::Hotkey(crate::hotkeyfmt::display(hotkey)),
        }
    } else {
        StatusLine {
            title: "Not running".to_string(),
            detail: None,
            hint: Hint::Stopped,
        }
    }
}

/// The stopped-state subtitle both screens show in the hint slot.
pub const STOPPED_SUBTITLE: &str = "Start the background service to enable the global hotkey.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fig_running_strings() {
        let p = pill(true);
        assert_eq!(p.label, "Running");
        assert!(p.dot_red);

        let home = home_status(true, Some(122604), "ctrl+shift+space");
        assert_eq!(home.title, "Daemon running");
        assert_eq!(home.detail.as_deref(), Some("pid 122604"));
        assert_eq!(
            home.hint,
            Hint::Hotkey("Ctrl + Shift + Space".to_string())
        );

        let settings = settings_status(true, Some(122604), "ctrl+shift+space");
        assert_eq!(settings.title, "Running — pid 122604");
        assert_eq!(settings.detail.as_deref(), Some("hotkey active"));
        assert_eq!(
            settings.hint,
            Hint::Hotkey("Ctrl + Shift + Space".to_string())
        );
    }

    #[test]
    fn stopped_strings_match_python() {
        let p = pill(false);
        assert_eq!(p.label, "Stopped");
        assert!(!p.dot_red);

        for line in [
            home_status(false, None, "x"),
            settings_status(false, None, "x"),
        ] {
            assert_eq!(line.title, "Not running");
            assert_eq!(line.detail, None);
            assert_eq!(line.hint, Hint::Stopped);
        }
        assert_eq!(
            STOPPED_SUBTITLE,
            "Start the background service to enable the global hotkey."
        );
    }
}
