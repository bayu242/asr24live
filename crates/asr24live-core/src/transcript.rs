//! `transcripts.log` — one line per transcription, capped at
//! [`MAX_TRANSCRIPTS`] entries (older lines are dropped on write).
//!
//! Format gains a duration field in Phase 1 of the migration:
//!
//! - old (Python): `2026-12-08T14:45:01 [en] hello world`
//! - new:          `2026-12-08T14:45:01 [en] 1.4s hello world`
//!
//! The parser accepts **both** (old lines simply have no duration), so files
//! written by the Python app keep working unchanged.

use std::io::Write as _;
use std::path::Path;

use crate::paths;

/// Maximum transcript lines kept in `transcripts.log`; the oldest lines are
/// dropped when a new transcription would exceed it.
pub const MAX_TRANSCRIPTS: usize = 20;

/// One parsed log line.
#[derive(Clone, Debug, PartialEq)]
pub struct Transcript {
    /// Local timestamp `%Y-%m-%dT%H:%M:%S` (string: exact bytes preserved).
    pub ts: String,
    /// Detected/hinted language, `?` when unknown.
    pub lang: String,
    /// Transcription duration in seconds (None on old-format lines).
    pub duration: Option<f64>,
    /// Whitespace-flattened transcript text.
    pub text: String,
}

/// Append a transcript line with duration (creates state dir as needed),
/// keeping at most [`MAX_TRANSCRIPTS`] lines in the file.
///
/// Mirrors Python `log_transcript` plus the new `{duration:.1}s` field:
/// text is whitespace-flattened, empty text becomes `(no speech detected)`.
pub fn log_transcript(text: &str, lang: Option<&str>, duration_secs: f64) {
    log_transcript_to(
        &paths::transcript_log(),
        text,
        lang,
        duration_secs,
        &now_ts(),
    );
}

/// Testable writer for [`log_transcript`] with an explicit timestamp.
pub fn log_transcript_to(
    path: &Path,
    text: &str,
    lang: Option<&str>,
    duration_secs: f64,
    ts: &str,
) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let flat = flatten(text);
    let lang = lang.filter(|l| !l.is_empty()).unwrap_or("?");
    let line = format!("{ts} [{lang}] {duration_secs:.1}s {flat}");

    let existing = std::fs::read_to_string(path).unwrap_or_default();
    let mut lines: Vec<&str> = existing.lines().collect();
    if lines.len() < MAX_TRANSCRIPTS {
        // Room for one more line — plain append.
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            let _ = writeln!(f, "{line}");
        }
        return;
    }
    // Cap reached: drop the oldest lines (raw lines, garbage included) so
    // exactly MAX_TRANSCRIPTS remain after the new one, then rewrite.
    let drop = lines.len() + 1 - MAX_TRANSCRIPTS;
    lines.drain(..drop);
    lines.push(&line);
    let _ = std::fs::write(path, format!("{}\n", lines.join("\n")));
}

/// Local time, Python `time.strftime("%Y-%m-%dT%H:%M:%S")` equivalent.
pub fn now_ts() -> String {
    chrono::Local::now().format("%Y-%m-%dT%H:%M:%S").to_string()
}

/// Python: `" ".join((text or "").split()) or "(no speech detected)"`.
fn flatten(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.is_empty() {
        "(no speech detected)".to_string()
    } else {
        flat
    }
}

/// Parse one line; None when the line has no `ts [lang]` prefix.
///
/// Tolerant: old lines without the duration field parse with `duration: None`.
/// A text that itself starts with `1.4s ` on an *old* line would be read as a
/// duration — inherent to the format, noted in the migration plan.
pub fn parse_line(line: &str) -> Option<Transcript> {
    let line = line.trim_end_matches(['\r', '\n']);
    let (ts, rest) = line.split_once(' ')?;
    if !rest.starts_with('[') {
        return None;
    }
    let close = rest.find(']')?;
    let lang = &rest[1..close];
    let after = &rest[close + 1..];
    let after = after.strip_prefix(' ').unwrap_or(after);

    // New format: `1.4s text` — token ending in `s` whose prefix is a float.
    if let Some((token, text)) = after.split_once(' ') {
        if let Some(num) = token.strip_suffix('s') {
            if num.contains('.') {
                if let Ok(d) = num.parse::<f64>() {
                    return Some(Transcript {
                        ts: ts.to_string(),
                        lang: lang.to_string(),
                        duration: Some(d),
                        text: text.to_string(),
                    });
                }
            }
        }
    }
    Some(Transcript {
        ts: ts.to_string(),
        lang: lang.to_string(),
        duration: None,
        text: after.to_string(),
    })
}

/// Parse the whole log; unparseable lines are skipped.
pub fn read_transcripts() -> Vec<Transcript> {
    read_transcripts_from(&paths::transcript_log())
}

/// Testable reader for [`read_transcripts`].
pub fn read_transcripts_from(path: &Path) -> Vec<Transcript> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    text.lines().filter_map(parse_line).collect()
}

/// Newest `limit` entries, newest first (Home screen's "recent transcripts").
pub fn recent_transcripts(limit: usize) -> Vec<Transcript> {
    let mut all = read_transcripts();
    all.reverse();
    all.truncate(limit);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_line_is_byte_identical_to_python_plus_duration() {
        // Python format was: f"{ts} [{lang}] {flat}\n"
        // New adds the duration: f"{ts} [{lang}] {duration:.1}s {flat}\n"
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("transcripts.log");
        log_transcript_to(
            &p,
            "  hello\n world ",
            Some("en"),
            1.44,
            "2026-12-08T14:45:01",
        );
        assert_eq!(
            std::fs::read_to_string(&p).unwrap(),
            "2026-12-08T14:45:01 [en] 1.4s hello world\n"
        );
    }

    #[test]
    fn append_accumulates() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("transcripts.log");
        log_transcript_to(&p, "one", Some("en"), 0.9, "2026-12-08T10:00:00");
        log_transcript_to(&p, "two", None, 2.0, "2026-12-08T10:00:05");
        let text = std::fs::read_to_string(&p).unwrap();
        assert_eq!(
            text,
            "2026-12-08T10:00:00 [en] 0.9s one\n2026-12-08T10:00:05 [?] 2.0s two\n"
        );
    }

    #[test]
    fn cap_keeps_at_most_20_newest_lines() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("transcripts.log");
        for i in 0..25 {
            log_transcript_to(
                &p,
                &format!("line {i}"),
                Some("en"),
                1.0,
                &format!("2026-12-08T10:00:{i:02}"),
            );
        }
        let text = std::fs::read_to_string(&p).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), MAX_TRANSCRIPTS);
        // The oldest entries (0..=4) were dropped; the newest survived.
        assert!(lines.first().unwrap().contains("line 5"));
        assert!(lines.last().unwrap().contains("line 24"));
        assert!(!text.contains("line 4\n") && !text.contains("line 0"));
        // Every kept line is still a parseable transcript.
        assert_eq!(
            lines.iter().filter_map(|l| parse_line(l)).count(),
            MAX_TRANSCRIPTS
        );
    }

    #[test]
    fn cap_rewrites_a_preexisting_oversized_file_including_garbage() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("transcripts.log");
        // 30 raw lines (29 valid + 1 garbage) — over the cap before we write.
        let mut seeded = String::new();
        for i in 0..29 {
            seeded.push_str(&format!("2026-12-08T09:00:{i:02} [en] 1.0s old {i}\n"));
        }
        seeded.push_str("garbage line\n");
        std::fs::write(&p, seeded).unwrap();

        log_transcript_to(&p, "fresh", Some("id"), 0.9, "2026-12-08T10:00:00");
        let text = std::fs::read_to_string(&p).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), MAX_TRANSCRIPTS);
        // Raw lines were trimmed (the garbage counted too), newest is last.
        assert!(lines.last().unwrap().contains("fresh"));
        assert!(lines.first().unwrap().contains("old 11"));
    }

    #[test]
    fn empty_text_becomes_placeholder() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("t.log");
        log_transcript_to(&p, "   ", Some("en"), 1.0, "2026-12-08T10:00:00");
        assert_eq!(
            std::fs::read_to_string(&p).unwrap(),
            "2026-12-08T10:00:00 [en] 1.0s (no speech detected)\n"
        );
    }

    #[test]
    fn parses_new_format() {
        let t = parse_line("2026-12-08T14:45:01 [en] 1.4s hello world").unwrap();
        assert_eq!(t.ts, "2026-12-08T14:45:01");
        assert_eq!(t.lang, "en");
        assert_eq!(t.duration, Some(1.4));
        assert_eq!(t.text, "hello world");
    }

    #[test]
    fn parses_old_format_without_duration() {
        // Lines written by the Python app before this migration.
        let t = parse_line("2026-12-08T14:45:01 [en] hello world").unwrap();
        assert_eq!(t.duration, None);
        assert_eq!(t.text, "hello world");

        let t = parse_line("2026-01-01T00:00:00 [?] sudo systemctl restart pipewire").unwrap();
        assert_eq!(t.lang, "?");
        assert_eq!(t.duration, None);
        assert_eq!(t.text, "sudo systemctl restart pipewire");
    }

    #[test]
    fn rejects_garbage() {
        assert!(parse_line("").is_none());
        assert!(parse_line("not a log line").is_none());
        assert!(parse_line("2026-12-08T14:45:01 no-brackets").is_none());
    }

    #[test]
    fn reads_mixed_log_and_recent_order() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("transcripts.log");
        std::fs::write(
            &p,
            "2026-12-08T10:00:00 [en] old line one\n\
             2026-12-08T10:00:05 [en] 1.4s new line two\n\
             garbage line\n\
             2026-12-08T10:00:09 [id] 0.9s new line three\n",
        )
        .unwrap();
        let all = read_transcripts_from(&p);
        assert_eq!(all.len(), 3); // garbage skipped
        assert_eq!(all[0].duration, None);
        assert_eq!(all[1].duration, Some(1.4));
        assert_eq!(all[2].text, "new line three");

        // recent_transcripts uses the real path; emulate its logic here:
        let mut rev = all;
        rev.reverse();
        rev.truncate(2);
        assert_eq!(rev[0].text, "new line three");
        assert_eq!(rev[1].text, "new line two");
    }

    #[test]
    fn flatten_semantics() {
        assert_eq!(flatten("  a \n b\t c  "), "a b c");
        assert_eq!(flatten(""), "(no speech detected)");
        assert_eq!(flatten("\n\t "), "(no speech detected)");
    }
}
