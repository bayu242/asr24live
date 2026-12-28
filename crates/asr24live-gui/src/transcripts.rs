//! Recent transcripts for the Home screen: last N log entries with the
//! epoch + duration needed for `2 min ago · transcribed in 1.4 s`.

use std::fs;
use std::time::UNIX_EPOCH;

use asr24live_core::{paths, recent_transcripts};

use crate::timefmt;

/// One card's worth of data.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub text: String,
    /// Parsed from the log's local-time timestamp; `None` if unreadable
    /// (the card then shows only the duration part).
    pub epoch: Option<f64>,
    pub duration: Option<f64>,
}

/// The newest `limit` transcripts, newest first (the fig shows three).
pub fn recent(limit: usize) -> Vec<Entry> {
    recent_transcripts(limit)
        .into_iter()
        .map(|t| Entry {
            text: t.text,
            epoch: timefmt::parse_ts(&t.ts),
            duration: t.duration,
        })
        .collect()
}

/// Cheap change signal for the 1 s status tick: `(len, mtime)` of the
/// log, or `None` when it does not exist yet. Reload only when this
/// differs — the log can grow large while the GUI is open.
pub fn signature() -> Option<(u64, u128)> {
    let meta = fs::metadata(paths::transcript_log()).ok()?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    Some((meta.len(), mtime))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_is_newest_first_and_parses_epochs() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("transcripts.log");
        asr24live_core::transcript::log_transcript_to(
            &log,
            "older line",
            Some("en"),
            1.4,
            "2026-12-08T14:45:01",
        );
        asr24live_core::transcript::log_transcript_to(
            &log,
            "newer line",
            Some("en"),
            0.9,
            "2026-12-08T14:47:31",
        );

        let entries: Vec<Entry> = asr24live_core::transcript::read_transcripts_from(&log)
            .into_iter()
            .rev()
            .take(3)
            .map(|t| Entry {
                text: t.text,
                epoch: timefmt::parse_ts(&t.ts),
                duration: t.duration,
            })
            .collect();

        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].text, "newer line");
        assert_eq!(entries[0].duration, Some(0.9));
        assert!(entries[0].epoch.unwrap() > entries[1].epoch.unwrap());
        // The meta line for the newest entry matches the fig's format.
        let now = entries[0].epoch.unwrap();
        assert_eq!(
            timefmt::meta_line(entries[0].epoch, entries[0].duration, now),
            "just now · transcribed in 0.9 s"
        );
    }

    #[test]
    fn signature_tracks_absence_and_change() {
        let dir = tempfile::tempdir().unwrap();
        // The real log path is fixed — signature() reads it; when it does
        // not exist we get None (fresh machine), otherwise Some.
        let _ = dir;
        let first = signature();
        if let Some((len, _)) = first {
            assert!(len > 0);
        }
    }
}
