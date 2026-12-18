use wb_core::pacing::PacingWindow;
use wb_core::window_log::{WindowLog, WindowRecord, WINDOW_LOG_LEN};

/// A 10 s window starting at `start_ms`, with `new` pictures.
fn rec(start_ms: u64, new: u64) -> WindowRecord {
    WindowRecord {
        start_ms,
        end_ms: start_ms + 10_000,
        pacing: PacingWindow {
            vblanks: 600,
            new,
            ..PacingWindow::default()
        },
        lock_timeouts: 0,
        show_us_max: 0,
    }
}

fn starts(v: &[WindowRecord]) -> Vec<u64> {
    v.iter().map(|r| r.start_ms).collect()
}

#[test]
fn keeps_one_hour_of_windows() {
    assert_eq!(WINDOW_LOG_LEN, 360);
}

#[test]
fn since_returns_windows_started_at_or_after_the_time_oldest_first() {
    let mut log = WindowLog::new(10);
    for s in [0, 10_000, 20_000, 30_000] {
        log.push(rec(s, 300));
    }
    assert_eq!(starts(&log.since(10_000)), vec![10_000, 20_000, 30_000]);
    assert_eq!(starts(&log.since(10_001)), vec![20_000, 30_000]);
    assert_eq!(starts(&log.since(0)), vec![0, 10_000, 20_000, 30_000]);
    assert!(log.since(30_001).is_empty());
}

#[test]
fn a_full_log_drops_the_oldest_window() {
    let mut log = WindowLog::new(3);
    for s in [0, 10_000, 20_000, 30_000, 40_000] {
        log.push(rec(s, 300));
    }
    assert_eq!(starts(&log.since(0)), vec![20_000, 30_000, 40_000]);
}

#[test]
fn a_log_of_capacity_zero_still_keeps_the_newest_window() {
    let mut log = WindowLog::new(0);
    log.push(rec(0, 300));
    log.push(rec(10_000, 301));
    assert_eq!(starts(&log.since(0)), vec![10_000]);
}

#[test]
fn a_window_serializes_flat_with_its_runs_and_times() {
    let mut r = rec(1_766_072_512_000, 300);
    r.pacing.runs = [1, 298, 1, 0, 0, 0, 0, 0, 0];
    r.pacing.missed_vblanks = 2;
    r.lock_timeouts = 571;
    r.show_us_max = 6864;
    let v = serde_json::to_value(&r).unwrap();
    assert_eq!(v["start_ms"], 1_766_072_512_000u64);
    assert_eq!(v["end_ms"], 1_766_072_522_000u64);
    assert_eq!(v["vblanks"], 600);
    assert_eq!(v["new"], 300);
    assert_eq!(v["runs"], serde_json::json!([1, 298, 1, 0, 0, 0, 0, 0, 0]));
    assert_eq!(v["missed_vblanks"], 2);
    assert_eq!(v["lock_timeouts"], 571);
    assert_eq!(v["show_us_max"], 6864);
    assert!(v.get("pacing").is_none(), "the pacing fields are flattened");
}
