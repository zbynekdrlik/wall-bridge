use wb_core::pacing::{Pacer, Show};

const WARMUP_VB: u64 = 120;

/// Drives a Pacer with sources arriving every `interval_vb` vblanks, first at phase `phase`.
/// `jitter(i)` shifts arrival i (in vblank periods). The first 120 vblanks are warm-up (the
/// phase mean settles); returns the window of the vblanks after that.
fn drive(
    interval_vb: f64,
    phase: f64,
    vblanks: u64,
    jitter: impl Fn(u64) -> f64,
) -> wb_core::pacing::PacingWindow {
    let mut p = Pacer::new(5);
    let mut next_arrival = phase;
    let mut i = 0u64;
    for vb in 0..vblanks + WARMUP_VB {
        if vb == WARMUP_VB {
            p.window();
        }
        p.on_vblank();
        // Arrivals inside this vblank interval [vb, vb + 1).
        loop {
            let t = next_arrival + jitter(i);
            if t >= (vb + 1) as f64 {
                break;
            }
            p.arrive((t - vb as f64).max(0.0));
            i += 1;
            next_arrival += interval_vb;
        }
    }
    p.window()
}

#[test]
fn steady_30fps_alternates_2_vblanks() {
    let w = drive(2.0, 0.3, 600, |_| 0.0);
    let total: u64 = w.runs.iter().sum();
    assert!(w.runs[1] * 100 >= total * 95, "runs {:?}", w.runs);
    assert_eq!(w.drops, 0);
    assert!(
        (w.interval_vb - 2.0).abs() < 0.01,
        "interval {}",
        w.interval_vb
    );
}

#[test]
fn jitter_near_boundary_keeps_cadence() {
    // Arrivals sit right on the vblank boundary and wobble across it.
    let w = drive(2.0, 0.99, 600, |i| if i % 2 == 0 { 0.0 } else { 0.04 });
    assert_eq!(w.runs[0], 0, "1-vblank runs from jitter: {:?}", w.runs);
    assert_eq!(w.runs[2], 0, "3-vblank runs from jitter: {:?}", w.runs);
    assert_eq!(w.drops, 0);
}

#[test]
fn steady_25fps_gives_2_3_cadence() {
    // 25 fps on 59.978 Hz: 2.399 vblanks per picture, a 2/3 pattern. Arrivals walk through
    // every phase, so the phase mean wanders and a few pictures land off-pattern (the MVP does
    // the same); at most 2 % of runs may be 1 or 4+ vblanks.
    let w = drive(59.978 / 25.0, 0.5, 1200, |i| {
        ((i * 7919) % 11) as f64 * 0.01 - 0.05
    });
    let total: u64 = w.runs.iter().sum();
    let off_pattern = total - w.runs[1] - w.runs[2];
    assert!(off_pattern * 50 <= total, "runs {:?}", w.runs);
    assert!(
        w.runs[1] > w.runs[2],
        "2-runs should dominate: {:?}",
        w.runs
    );
    assert_eq!(w.drops, 0);
}

#[test]
fn picture_shows_two_vblanks_after_its_interval() {
    let mut p = Pacer::new(5);
    assert_eq!(p.on_vblank(), Show::Repeat(None)); // vb 1
    let slot = p.arrive(0.4); // belongs to vb 1 -> shown at vb 3
    assert_eq!(p.on_vblank(), Show::Repeat(None)); // vb 2
    assert_eq!(p.on_vblank(), Show::New(slot)); // vb 3
    assert_eq!(p.on_vblank(), Show::Repeat(Some(slot))); // vb 4
    assert_eq!(p.vb_index(), 4);
}

#[test]
fn ring_full_evicts_oldest_and_counts_drop() {
    let mut p = Pacer::new(5);
    p.on_vblank();
    let first = p.arrive(0.1);
    let slots: Vec<usize> = (0..4).map(|_| p.arrive(0.2)).collect();
    assert!(!slots.contains(&first));
    let sixth = p.arrive(0.3);
    assert_eq!(sixth, first, "the oldest queued slot is reused");
    assert_eq!(p.window().drops, 1);
}

#[test]
fn two_due_pictures_show_newest_and_count_drop() {
    let mut p = Pacer::new(5);
    p.on_vblank(); // vb 1
    p.arrive(0.1);
    let b = p.arrive(0.6);
    p.on_vblank(); // vb 2
    assert_eq!(p.on_vblank(), Show::New(b)); // vb 3: both due, newest wins
    let w = p.window();
    assert_eq!(w.drops, 1);
    assert_eq!(w.new, 1);
    assert_eq!(w.repeats, 2);
}

#[test]
fn window_resets_counters() {
    let mut p = Pacer::new(5);
    for _ in 0..10 {
        p.on_vblank();
    }
    let w = p.window();
    assert_eq!(w.repeats, 10);
    let w2 = p.window();
    assert_eq!(w2.repeats, 0);
    assert_eq!(w2.new, 0);
}

#[test]
fn window_counts_vblanks() {
    let mut p = Pacer::new(5);
    for _ in 0..7 {
        p.on_vblank();
    }
    assert_eq!(p.window().vblanks, 7);
}

#[test]
fn phase_mean_is_the_circular_ema() {
    let mut p = Pacer::new(5);
    p.on_vblank();
    p.arrive(0.25);
    // c = 0.97 * 1 + 0.03 * cos(pi/2), s = 0.03 * sin(pi/2)
    let want = 0.03f64.atan2(0.97) / std::f64::consts::TAU;
    let got = p.window().phase_mean;
    assert!((got - want).abs() < 1e-12, "{got} vs {want}");
}

#[test]
fn phase_mean_converges_to_arrival_phase() {
    let mut p = Pacer::new(5);
    for _ in 0..400 {
        p.on_vblank();
        p.arrive(0.3);
    }
    let got = p.window().phase_mean;
    assert!((got - 0.3).abs() < 1e-4, "{got}");
}

/// Settles the phase mean at `phase`, pictures 2 and 3 vblanks apart: no steady beat, so each
/// picture is judged by its phase alone. The last one comes at the last vblank.
fn settled(phase: f64) -> Pacer {
    let mut p = Pacer::new(5);
    for i in 0..1000 {
        p.on_vblank();
        if i % 5 == 1 || i % 5 == 4 {
            p.arrive(phase);
        }
    }
    p
}

#[test]
fn early_arrival_belongs_to_previous_interval() {
    // Mean at 0.95: an arrival 0.02 after the vblank is late for the previous interval.
    let mut p = settled(0.95);
    p.on_vblank();
    let x = p.arrive(0.02);
    assert_eq!(p.on_vblank(), Show::New(x));
}

#[test]
fn late_arrival_belongs_to_next_interval() {
    // Mean at 0.05: an arrival 0.97 after the vblank is early for the next interval.
    let mut p = settled(0.05);
    p.on_vblank();
    let x = p.arrive(0.97);
    assert!(matches!(p.on_vblank(), Show::New(s) if s != x));
    assert!(matches!(p.on_vblank(), Show::Repeat(_)));
    assert_eq!(p.on_vblank(), Show::New(x));
}

#[test]
fn arrival_near_mean_stays_in_its_interval() {
    let mut p = settled(0.5);
    p.on_vblank();
    let x = p.arrive(0.9);
    assert!(matches!(p.on_vblank(), Show::New(s) if s != x));
    assert_eq!(p.on_vblank(), Show::New(x));
}

fn interval_after(gap_vb: u64, off_a: f64, off_b: f64) -> f64 {
    let mut p = Pacer::new(5);
    p.on_vblank();
    p.arrive(off_a);
    for _ in 0..gap_vb {
        p.on_vblank();
    }
    p.arrive(off_b);
    p.window().interval_vb
}

#[test]
fn interval_is_an_ema_of_arrival_gaps() {
    assert!((interval_after(3, 0.0, 0.0) - (0.95 * 2.0 + 0.05 * 3.0)).abs() < 1e-12);
    assert!((interval_after(5, 0.0, 0.5) - (0.95 * 2.0 + 0.05 * 5.5)).abs() < 1e-12);
    assert!((interval_after(0, 0.0, 0.75) - (0.95 * 2.0 + 0.05 * 0.75)).abs() < 1e-12);
}

#[test]
fn interval_ignores_gaps_out_of_range() {
    assert_eq!(interval_after(0, 0.25, 0.75), 2.0); // exactly 0.5
    assert_eq!(interval_after(6, 0.0, 0.0), 2.0); // exactly 6.0
    assert_eq!(interval_after(0, 0.1, 0.2), 2.0); // 0.1
}

#[test]
fn arrival_exactly_on_the_mean_belongs_to_its_own_interval() {
    // Fresh pacer: mean 0, an arrival at phase 0 is in the interval of the vblank just passed.
    let mut p = Pacer::new(5);
    p.on_vblank(); // vb 1
    let x = p.arrive(0.0);
    assert_eq!(p.on_vblank(), Show::Repeat(None)); // vb 2
    assert_eq!(p.on_vblank(), Show::New(x)); // vb 3
}

#[test]
fn arrival_half_a_period_from_the_mean_goes_forward() {
    // Mean 0, arrival at 0.5: the distance wraps to -0.5, so it belongs to the next interval.
    let mut p = Pacer::new(5);
    p.on_vblank(); // vb 1
    p.on_vblank(); // vb 2
    let x = p.arrive(0.5);
    for _ in 0..2 {
        assert_eq!(p.on_vblank(), Show::Repeat(None)); // vb 3, 4
    }
    assert_eq!(p.on_vblank(), Show::New(x)); // vb 5
}

/// Drives 30 fps arrivals, but none in vblanks [gap_from, gap_to). Returns the vblank
/// indices (1-based, as `on_vblank` counts them) at which `take_long_hold` reported a hold,
/// with its length.
fn holds_with_gap(gap_from: u64, gap_to: u64, vblanks: u64) -> Vec<(u64, u64)> {
    let mut p = Pacer::new(5);
    let mut out = vec![];
    for vb in 0..vblanks {
        p.on_vblank();
        if let Some(len) = p.take_long_hold() {
            out.push((p.vb_index(), len));
        }
        if vb % 2 == 0 && !(gap_from..gap_to).contains(&vb) {
            p.arrive(0.3);
        }
    }
    out
}

#[test]
fn long_hold_is_reported_once_with_its_length() {
    // Steady 30 fps = 2-vblank runs; a 60-vblank gap in arrivals gives one run of 62.
    let h = holds_with_gap(200, 260, 400);
    assert_eq!(h.len(), 1, "holds {h:?}");
    let (at, len) = h[0];
    assert_eq!(len, 62);
    // Reported at the vblank that ends it: the first picture after the gap, 2 vblanks later.
    assert_eq!(at, 263);
}

#[test]
fn short_runs_report_no_hold() {
    // A 14-vblank gap gives a 16-vblank run (>= 9): reported. A 6-vblank gap gives an
    // 8-vblank run: below the threshold, not reported.
    assert_eq!(holds_with_gap(100, 106, 300).len(), 0);
    assert_eq!(holds_with_gap(100, 114, 300), vec![(117, 16)]);
}

#[test]
fn long_hold_is_taken_only_once() {
    // First picture shown at vb 3, second at vb 43: a 40-vblank run closed at vb 43.
    let mut p2 = Pacer::new(5);
    let mut seen = vec![];
    for vb in 0..100u64 {
        p2.on_vblank();
        if let Some(l) = p2.take_long_hold() {
            seen.push((p2.vb_index(), l));
        }
        assert_eq!(
            p2.take_long_hold(),
            None,
            "taken twice at {}",
            p2.vb_index()
        );
        if vb == 0 || vb == 40 {
            p2.arrive(0.3);
        }
    }
    assert_eq!(seen, vec![(43, 40)]);
}

#[test]
fn hms_utc_formats_unix_ms() {
    use wb_core::timefmt::hms_utc;
    // 2026-11-13T02:02:05.372Z
    assert_eq!(hms_utc(1_794_535_325_372), "02:02:05.372");
    assert_eq!(hms_utc(0), "00:00:00.000");
    assert_eq!(hms_utc(86_399_999), "23:59:59.999");
}

/// Length of the hold between two pictures arriving `gap` vblanks apart, if reported.
fn hold_between(gap: u64) -> Option<u64> {
    let mut p = Pacer::new(5);
    let mut got = None;
    for vb in 0..gap + 10 {
        p.on_vblank();
        if let Some(l) = p.take_long_hold() {
            got = Some(l);
        }
        if vb == 0 || vb == gap {
            p.arrive(0.3);
        }
    }
    got
}

#[test]
fn long_hold_threshold_is_nine_vblanks() {
    assert_eq!(hold_between(8), None);
    assert_eq!(hold_between(9), Some(9));
}

/// The wall's refresh in microseconds (59.978 Hz).
const REFRESH_US: f64 = 1e6 / 59.978;

/// Arrival times (µs) of Arena's pictures on resolume-snv, 25.12.2026, while it received the
/// two NDI sources of songs-snv (#55): 49 s each, 30 pictures a second, up to a refresh late.
const SONGS: [&str; 2] = [
    include_str!("../data/arrivals_songs_1.txt"),
    include_str!("../data/arrivals_songs_2.txt"),
];

/// Replays arrival times in vblanks. Returns the window without the first 80 vblanks (the phase
/// settles, the beat is found), and the delay of every picture shown.
fn replay(arrivals: &[f64]) -> (wb_core::pacing::PacingWindow, Vec<f64>) {
    let mut p = Pacer::new(5);
    let mut at = [0.0; 5];
    let mut delays = Vec::new();
    let mut next = arrivals.iter().peekable();
    for vb in 0..arrivals.last().unwrap().ceil() as u64 + 4 {
        if vb == 80 {
            p.window();
        }
        if let Show::New(slot) = p.on_vblank() {
            delays.push(vb as f64 - at[slot]);
        }
        while let Some(t) = next.next_if(|t| **t < (vb + 1) as f64) {
            at[p.arrive(t - vb as f64)] = *t;
        }
    }
    (p.window(), delays)
}

/// Pictures that stood for another number of vblanks than two.
fn uneven(w: &wb_core::pacing::PacingWindow) -> u64 {
    w.runs.iter().sum::<u64>() - w.runs[1]
}

#[test]
fn late_pictures_of_a_steady_source_keep_the_beat() {
    for trace in SONGS {
        // The phase between Arena and the wall is arbitrary: try them all.
        for phase in 0..10 {
            let arrivals: Vec<f64> = trace
                .split_whitespace()
                .map(|t| t.parse::<f64>().unwrap() / REFRESH_US + phase as f64 / 10.0)
                .collect();
            let (w, delays) = replay(&arrivals);
            // 49 s: at most 3 uneven pictures in 10 s, where each picture judged alone gave 7 to 15.
            assert!(uneven(&w) <= 15, "phase {phase}: runs {:?}", w.runs);
            assert_eq!(w.drops, 0, "phase {phase}");
            let mean = delays.iter().sum::<f64>() / delays.len() as f64;
            assert!((1.2..1.75).contains(&mean), "phase {phase}: delay {mean}");
            // Shown at the vblank after its arrival at the earliest, with time to copy it.
            let least = delays.iter().cloned().fold(9.0, f64::min);
            assert!(least >= 0.2, "phase {phase}: least delay {least}");
        }
    }
}

/// 200 pictures every 2 vblanks from phase 0.5; `shift(i)` moves picture i.
fn beat(shift: impl Fn(usize) -> f64) -> Vec<f64> {
    (0..200).map(|i| 0.5 + 2.0 * i as f64 + shift(i)).collect()
}

#[test]
fn one_late_picture_does_not_move_the_beat() {
    let (w, _) = replay(&beat(|i| if i == 100 { 0.9 } else { 0.0 }));
    assert_eq!(uneven(&w), 0, "runs {:?}", w.runs);
    let (w, _) = replay(&beat(|i| if i == 100 { -0.9 } else { 0.0 }));
    assert_eq!(uneven(&w), 0, "runs {:?}", w.runs);
}

#[test]
fn a_picture_too_late_for_its_vblank_is_shown_at_the_next_one() {
    // Expected at vblank n + 1.5, there only at n + 1.4: too late to copy it for n + 1.5.
    let (w, delays) = replay(&beat(|i| if i == 100 { 1.4 } else { 0.0 }));
    assert_eq!(w.runs[2], 1, "runs {:?}", w.runs);
    assert_eq!(w.runs[0], 1, "runs {:?}", w.runs);
    assert!((delays[100] - 1.1).abs() < 0.01, "delay {}", delays[100]);
    assert!((delays[101] - 1.5).abs() < 0.01, "delay {}", delays[101]);
}

#[test]
fn a_source_that_really_moved_gets_its_new_beat() {
    // Arena left out one refresh: every picture from the 100th on comes one vblank later.
    let (w, delays) = replay(&beat(|i| if i >= 100 { 1.0 } else { 0.0 }));
    assert_eq!(uneven(&w), 1, "one step, no wobble: runs {:?}", w.runs);
    assert!((delays[110] - 1.5).abs() < 0.01, "delay {}", delays[110]);
    let (w, delays) = replay(&beat(|i| if i >= 100 { -1.0 } else { 0.0 }));
    assert_eq!(uneven(&w), 1, "one step, no wobble: runs {:?}", w.runs);
    assert!((delays[110] - 1.5).abs() < 0.01, "delay {}", delays[110]);
}

#[test]
fn a_slow_drift_moves_the_beat_one_step_at_a_time() {
    // The source's clock is off by one vblank in 100 pictures.
    let (w, delays) = replay(&beat(|i| i as f64 / 100.0));
    assert!(uneven(&w) <= 2, "runs {:?}", w.runs);
    for d in delays {
        assert!((0.2..=2.6).contains(&d), "delay {d}");
    }
}

#[test]
fn a_pause_starts_a_new_beat() {
    let (_, delays) = replay(&beat(|i| if i >= 100 { 7.3 } else { 0.0 }));
    assert!((delays[100] - 1.2).abs() < 0.01, "delay {}", delays[100]);
    assert!((delays[110] - 1.2).abs() < 0.01, "delay {}", delays[110]);
}

#[test]
fn a_change_to_60_fps_leaves_no_delay() {
    for phase in 0..20 {
        let first = phase as f64 / 20.0;
        let arrivals: Vec<f64> = (0..200)
            .map(|i| first + 2.0 * i as f64)
            .chain((1..=400).map(|i| first + 398.0 + i as f64))
            .collect();
        let (w, delays) = replay(&arrivals);
        let before = delays[150];
        let after = delays[delays.len() - 1];
        assert!(
            after < before + 0.01,
            "phase {phase}: {before} then {after}"
        );
        assert!(w.drops <= 1, "phase {phase}: {} drops", w.drops);
    }
}

#[test]
fn a_change_from_60_to_30_fps_is_even_at_once() {
    let arrivals: Vec<f64> = (0..400)
        .map(|i| 0.1 + i as f64)
        .chain((1..=200).map(|i| 499.1 - 100.0 + 2.0 * i as f64))
        .collect();
    let (w, _) = replay(&arrivals);
    assert_eq!(w.runs[2], 0, "runs {:?}", w.runs);
}

#[test]
fn more_pictures_than_vblanks_do_not_stop_the_wall() {
    let arrivals: Vec<f64> = (0..6000).map(|i| 0.3 + i as f64 * 0.98).collect();
    let (w, _) = replay(&arrivals);
    assert!(w.new * 100 >= w.vblanks * 98, "{} of {}", w.new, w.vblanks);
}

#[test]
fn the_beat_counts_from_the_eleventh_picture_after_the_first() {
    // Phase 0.1, the 0.6 later one is nearer to the next interval: alone it shows a vblank later.
    let late_at = |k: usize| {
        let (_, delays) = replay(&beat(|i| if i == k { 0.2 } else { -0.4 }));
        delays[k]
    };
    assert!((late_at(10) - 2.3).abs() < 0.01, "{}", late_at(10));
    assert!((late_at(11) - 1.3).abs() < 0.01, "{}", late_at(11));
}

#[test]
fn a_source_that_jumped_ahead_loses_no_picture() {
    // Two pictures 1.45 vblanks early: the second one's own vblank is the first one's.
    let (w, delays) = replay(&beat(|i| if i >= 100 { -1.65 } else { -0.2 }));
    assert_eq!(w.drops, 0);
    assert_eq!(delays.len(), 200);
    // A vblank more than its phase alone asks for: the beat moves only when it has to.
    assert!((delays[110] - 2.15).abs() < 0.01, "delay {}", delays[110]);
}
