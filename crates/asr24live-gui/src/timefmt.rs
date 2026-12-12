//! Relative-time formatting for the Home screen's recent transcripts
//! ("just now", "2 min ago", "18 min ago" — the fig's strings).

/// Format `epoch` as a relative time against `now` (both Unix seconds).
///
/// - `< 60 s` → `just now`
/// - `< 1 h`  → `N min ago`
/// - `< 24 h` → `N h ago`
/// - else     → `N d ago`
pub fn relative(epoch: f64, now: f64) -> String {
    let delta = (now - epoch).max(0.0);
    if delta < 60.0 {
        "just now".to_string()
    } else if delta < 3600.0 {
        format!("{} min ago", (delta / 60.0) as u64)
    } else if delta < 86_400.0 {
        format!("{} h ago", (delta / 3600.0) as u64)
    } else {
        format!("{} d ago", (delta / 86_400.0) as u64)
    }
}

/// The meta line under a transcript card: `2 min ago · transcribed in 1.4 s`.
///
/// Old log lines have no duration (the field was added in Phase 1) — they
/// show only the relative time.
pub fn meta_line(epoch: Option<f64>, duration: Option<f64>, now: f64) -> String {
    let rel = epoch.map(|e| relative(e, now));
    match (rel, duration) {
        (Some(rel), Some(d)) => format!("{rel} · transcribed in {d:.1} s"),
        (Some(rel), None) => rel,
        (None, Some(d)) => format!("transcribed in {d:.1} s"),
        (None, None) => String::new(),
    }
}

/// Parse a transcript log timestamp (`%Y-%m-%dT%H:%M:%S`, local time —
/// the exact bytes `log_transcript` writes) into Unix seconds.
pub fn parse_ts(ts: &str) -> Option<f64> {
    use chrono::NaiveDateTime;
    let naive = NaiveDateTime::parse_from_str(ts, "%Y-%m-%dT%H:%M:%S").ok()?;
    naive
        .and_local_timezone(chrono::Local)
        .single()
        .map(|dt| dt.timestamp() as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: f64 = 1_765_200_000.0;

    #[test]
    fn fig_strings() {
        assert_eq!(relative(NOW, NOW), "just now");
        assert_eq!(relative(NOW - 59.0, NOW), "just now");
        assert_eq!(relative(NOW - 120.0, NOW), "2 min ago");
        assert_eq!(relative(NOW - 18.0 * 60.0, NOW), "18 min ago");
        assert_eq!(relative(NOW - 5.0 * 3600.0, NOW), "5 h ago");
        assert_eq!(relative(NOW - 3.0 * 86_400.0, NOW), "3 d ago");
    }

    #[test]
    fn future_timestamp_clamps_to_just_now() {
        assert_eq!(relative(NOW + 999.0, NOW), "just now");
    }

    #[test]
    fn meta_with_and_without_duration() {
        assert_eq!(
            meta_line(Some(NOW - 120.0), Some(1.4), NOW),
            "2 min ago · transcribed in 1.4 s"
        );
        // Old-format line: no duration field.
        assert_eq!(meta_line(Some(NOW - 120.0), None, NOW), "2 min ago");
        assert_eq!(meta_line(None, None, NOW), "");
    }

    #[test]
    fn ts_round_trip() {
        let epoch = parse_ts("2026-12-08T14:45:01").expect("parses");
        // The log stores local time; reconstruct the same wall clock.
        let back = chrono::DateTime::from_timestamp(epoch as i64, 0)
            .expect("valid timestamp")
            .with_timezone(&chrono::Local)
            .format("%Y-%m-%dT%H:%M:%S")
            .to_string();
        assert_eq!(back, "2026-12-08T14:45:01");
        assert!(parse_ts("not a timestamp").is_none());
    }
}
