use wb_core::pacing::PacingWindow;
use wb_core::window_log::{WindowLog, WindowRecord, WindowSpan, WINDOW_LOG_LEN};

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
    let mut log = WindowLog::new(WINDOW_LOG_LEN);
    for i in 0..361u64 {
        log.push(rec(i * 10_000, 300));
    }
    let kept = log.since(0);
    assert_eq!(kept.len(), 360);
    assert_eq!(kept[0].start_ms, 10_000, "the oldest window went");
    assert_eq!(kept[359].start_ms, 3_600_000);
}

#[test]
fn consecutive_windows_tile_without_gap_or_overlap() {
    // A gate pages with since_ms = <last end_ms>: the next window must start exactly there.
    let mut span = WindowSpan::new(1_000);
    assert_eq!(span.close(11_003), (1_000, 11_003));
    assert_eq!(span.close(21_010), (11_003, 21_010));
    assert_eq!(span.close(31_000), (21_010, 31_000));
}

#[test]
fn a_clock_stepped_back_still_gives_windows_of_1_ms_or_more_in_order() {
    // A zero-length window would start where the next one starts, and a reader paging with
    // since_ms = <last end_ms> would get it twice.
    let mut span = WindowSpan::new(50_000);
    assert_eq!(span.close(40_000), (50_000, 50_001));
    assert_eq!(span.close(40_010), (50_001, 50_002));
    assert_eq!(span.close(60_000), (50_002, 60_000));
}

#[test]
fn a_restart_after_a_pause_starts_then_but_never_before_the_last_end() {
    // The engine restarts the span at each acquire of the wall: the pause in between is no
    // window, and a clock stepped back meanwhile must not start one before the last end.
    let mut span = WindowSpan::new(1_000);
    assert_eq!(span.close(11_000), (1_000, 11_000));
    span.restart(15_000);
    assert_eq!(span.close(25_000), (15_000, 25_000));
    span.restart(20_000);
    assert_eq!(span.close(30_000), (25_000, 30_000));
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
    // songplayer's gate reads this payload (#36): exactly these keys.
    let mut keys: Vec<&str> = v.as_object().unwrap().keys().map(|k| k.as_str()).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        vec![
            "arrival_ms_p50",
            "arrival_ms_p90",
            "drops",
            "end_ms",
            "interval_vb",
            "lock_timeouts",
            "missed_vblanks",
            "new",
            "phase_mean",
            "queue",
            "repeats",
            "runs",
            "show_us_max",
            "start_ms",
            "vblanks",
        ]
    );
}
