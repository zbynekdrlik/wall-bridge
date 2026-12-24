use wb_core::topology::{
    decide, list_panels, part, Grid, KeeperAction, KeeperHistory, Step, WallDef, CONFIRM_READS,
    MAX_FAILS,
};

const A: u32 = 0x8006_1086;
const B: u32 = 0x8006_1087;
const C: u32 = 0x8006_1083;
const GRABBER: u32 = 0x8006_1081;
const MIN: u64 = 60_000;

fn def() -> WallDef {
    WallDef {
        ids: vec![A, B, C],
        width: 2560,
        height: 1080,
        freq: 60,
        keep_single: vec![GRABBER],
    }
}

fn grid(rows: u32, cols: u32, ids: &[u32]) -> Grid {
    Grid {
        rows,
        cols,
        ids: ids.to_vec(),
        width: 2560,
        height: 1080,
        freq: 60,
    }
}

fn wall() -> Vec<Grid> {
    vec![grid(1, 3, &[A, B, C]), grid(1, 1, &[GRABBER])]
}

fn collapsed() -> Vec<Grid> {
    let mut g = grid(1, 1, &[0x8006_1088]);
    g.width = 3840;
    g.height = 2160;
    g.freq = 30;
    vec![g, grid(1, 1, &[GRABBER])]
}

const RESTORE: [Step; 4] = [
    Step::Separate,
    Step::FormGrid,
    Step::VerifyGrid,
    Step::Specialize,
];

/// Feeds the same read until the keeper may act (CONFIRM_READS reads, 10 s apart); the reads
/// before the last must not act. Returns the last action and the time after it.
fn confirmed(read: &[Grid], h: &mut KeeperHistory, t0: u64) -> (KeeperAction, u64) {
    let mut t = t0;
    for _ in 1..CONFIRM_READS {
        assert_eq!(
            decide(&def(), || Ok(read.to_vec()), false, true, h, t),
            KeeperAction::None
        );
        t += 10_000;
    }
    (
        decide(&def(), || Ok(read.to_vec()), false, true, h, t),
        t + 10_000,
    )
}

#[test]
fn matching_topology_no_action() {
    let mut h = KeeperHistory::default();
    for t in 0..10 {
        assert_eq!(
            decide(&def(), || Ok(wall()), false, true, &mut h, t * 10_000),
            KeeperAction::None
        );
    }
    assert!(h.matches);
}

#[test]
fn collapsed_span_restores_via_separate() {
    let mut h = KeeperHistory::default();
    // Mismatching reads may be a driver mid-switch: act only on the third one in a row.
    assert_eq!(CONFIRM_READS, 3);
    assert_eq!(
        decide(&def(), || Ok(collapsed()), false, true, &mut h, 0),
        KeeperAction::None
    );
    assert!(!h.matches);
    assert_eq!(
        decide(&def(), || Ok(collapsed()), false, true, &mut h, 10_000),
        KeeperAction::None
    );
    assert_eq!(
        decide(&def(), || Ok(collapsed()), false, true, &mut h, 20_000),
        KeeperAction::Restore(RESTORE.to_vec())
    );
}

#[test]
fn a_matching_read_breaks_the_confirmation() {
    let mut h = KeeperHistory::default();
    decide(&def(), || Ok(collapsed()), false, true, &mut h, 0);
    decide(&def(), || Ok(collapsed()), false, true, &mut h, 10_000);
    decide(&def(), || Ok(wall()), false, true, &mut h, 20_000);
    assert_eq!(
        decide(&def(), || Ok(collapsed()), false, true, &mut h, 30_000),
        KeeperAction::None
    );
}

#[test]
fn wrong_order_is_drift() {
    let mut h = KeeperHistory::default();
    let swapped = vec![grid(1, 3, &[B, A, C]), grid(1, 1, &[GRABBER])];
    assert_eq!(
        confirmed(&swapped, &mut h, 0).0,
        KeeperAction::Restore(RESTORE.to_vec())
    );
}

#[test]
fn wrong_mode_is_drift() {
    let mut h = KeeperHistory::default();
    let mut g = wall();
    g[0].freq = 30;
    assert!(matches!(
        confirmed(&g, &mut h, 0).0,
        KeeperAction::Restore(_)
    ));
}

#[test]
fn failed_read_is_not_drift() {
    let mut h = KeeperHistory::default();
    decide(&def(), || Ok(wall()), false, true, &mut h, 0);
    for t in 1..=3 {
        assert_eq!(
            decide(
                &def(),
                || Err("NVAPI_ERROR".into()),
                false,
                true,
                &mut h,
                t * 10_000
            ),
            KeeperAction::None
        );
    }
    assert_eq!(h.read_errors, 3);
    // A read error between mismatches breaks the confirmation run.
    decide(&def(), || Ok(collapsed()), false, true, &mut h, 40_000);
    decide(&def(), || Ok(collapsed()), false, true, &mut h, 50_000);
    decide(&def(), || Err("x".into()), false, true, &mut h, 60_000);
    let (a, _) = confirmed(&collapsed(), &mut h, 70_000);
    assert!(matches!(a, KeeperAction::Restore(_)));
    assert_eq!(h.read_errors, 0, "a good read resets the error count");
}

#[test]
fn gives_up_after_3_failed_restores_in_30_min() {
    let mut h = KeeperHistory::default();
    let mut t = 0;
    for _ in 0..3 {
        let (a, next) = confirmed(&collapsed(), &mut h, t);
        assert!(matches!(a, KeeperAction::Restore(_)));
        h.restore_finished(next, false);
        t = next + 2 * MIN;
    }
    let (a, next) = confirmed(&collapsed(), &mut h, t);
    assert_eq!(a, KeeperAction::GiveUp);
    assert!(h.gave_up);
    // Every action needs a fresh confirmation; still given up a bit later.
    assert_eq!(
        confirmed(&collapsed(), &mut h, next + 5 * MIN).0,
        KeeperAction::GiveUp
    );
    // Tries again once the 30 min window has passed.
    let (a, _) = confirmed(&collapsed(), &mut h, t + 31 * MIN);
    assert!(matches!(a, KeeperAction::Restore(_)));
    assert!(!h.gave_up);
}

#[test]
fn wall_that_formed_anyway_clears_failures() {
    // SNV 6.11.: TVs switched on, FormGrid returned -191, yet the 1x3 grid and the
    // specialization were there 6 s later. Such a restore must not count toward giving up.
    // Specialized on SNV, NVAPI lists only the grabber; the live span is the proof.
    let specialized = vec![grid(1, 1, &[GRABBER])];
    let mut h = KeeperHistory::default();
    let mut t = 0;
    for _ in 0..3 {
        let (a, next) = confirmed(&collapsed(), &mut h, t);
        assert!(matches!(a, KeeperAction::Restore(_)));
        h.restore_finished(next, false);
        let mut at = next;
        for _ in 0..CONFIRM_READS {
            at += 10_000;
            let healthy = decide(&def(), || Ok(specialized.clone()), true, true, &mut h, at);
            assert_eq!(healthy, KeeperAction::None);
        }
        assert_eq!(
            h.failures(at),
            0,
            "a wall healthy for 3 reads clears the failures"
        );
        t = at + 2 * MIN;
    }
    let (a, _) = confirmed(&collapsed(), &mut h, t);
    assert!(matches!(a, KeeperAction::Restore(_)));
    assert!(!h.gave_up);
}

#[test]
fn one_healthy_read_between_collapses_still_gives_up() {
    // A wall that flaps (collapsed, one good read, collapsed again) is not fixed: the
    // failures must still add up to giving up.
    let specialized = vec![grid(1, 1, &[GRABBER])];
    let mut h = KeeperHistory::default();
    let mut t = 0;
    for _ in 0..3 {
        let (a, next) = confirmed(&collapsed(), &mut h, t);
        assert!(matches!(a, KeeperAction::Restore(_)));
        h.restore_finished(next, false);
        decide(
            &def(),
            || Ok(specialized.clone()),
            true,
            true,
            &mut h,
            next + 10_000,
        );
        assert!(
            h.failures(next + 10_000) > 0,
            "one good read clears nothing"
        );
        t = next + 2 * MIN;
    }
    let (a, _) = confirmed(&collapsed(), &mut h, t);
    assert_eq!(a, KeeperAction::GiveUp);
}

#[test]
fn healthy_run_broken_by_any_bad_read_starts_over() {
    let specialized = vec![grid(1, 1, &[GRABBER])];
    let partial = vec![grid(1, 1, &[A]), grid(1, 1, &[GRABBER])];
    let breakers: Vec<Result<Vec<Grid>, String>> = vec![
        Ok(collapsed()),
        Err("EnumDisplayGrids = -1".into()),
        Ok(partial),
    ];
    for bad in breakers {
        let mut h = KeeperHistory::default();
        let (_, t) = confirmed(&collapsed(), &mut h, 0);
        h.restore_finished(t, false);
        let mut at = t;
        let mut read = |r: Result<Vec<Grid>, String>, live: bool, h: &mut KeeperHistory| {
            at += 10_000;
            decide(&def(), || r, live, live, h, at);
            at
        };
        read(Ok(specialized.clone()), true, &mut h);
        read(Ok(specialized.clone()), true, &mut h);
        read(bad.clone(), false, &mut h);
        read(Ok(specialized.clone()), true, &mut h);
        let now = read(Ok(specialized.clone()), true, &mut h);
        assert_eq!(
            h.failures(now),
            1,
            "2 + 2 healthy reads around {bad:?} clear nothing"
        );
        let now = read(Ok(specialized.clone()), true, &mut h);
        assert_eq!(h.failures(now), 0, "the third in a row clears");
    }
}

#[test]
fn given_up_stays_until_the_wall_is_healthy_for_3_reads() {
    let specialized = vec![grid(1, 1, &[GRABBER])];
    let mut h = KeeperHistory::default();
    let mut t = 0;
    for _ in 0..3 {
        let (_, next) = confirmed(&collapsed(), &mut h, t);
        h.restore_finished(next, false);
        t = next + 2 * MIN;
    }
    let (a, mut at) = confirmed(&collapsed(), &mut h, t);
    assert_eq!(a, KeeperAction::GiveUp);
    for k in 1..=CONFIRM_READS {
        at += 10_000;
        decide(&def(), || Ok(specialized.clone()), true, true, &mut h, at);
        assert_eq!(h.gave_up, k < CONFIRM_READS, "after {k} healthy reads");
    }
}

#[test]
fn successful_restore_clears_failures() {
    let mut h = KeeperHistory::default();
    let (_, t) = confirmed(&collapsed(), &mut h, 0);
    h.restore_finished(t, false);
    let (_, t) = confirmed(&collapsed(), &mut h, t);
    h.restore_finished(t, true);
    assert_eq!(h.failures(t), 0);
    assert_eq!(h.last_restore_ms, Some(t));
}

#[test]
fn grabber_grid_untouched() {
    let d = def();
    let sep = d.separate_grids(&collapsed());
    let ids: Vec<Vec<u32>> = sep.iter().map(|g| g.ids.clone()).collect();
    assert_eq!(ids, vec![vec![A], vec![B], vec![C], vec![GRABBER]]);
    assert!(sep[..3]
        .iter()
        .all(|g| g.rows == 1 && g.cols == 1 && g.width == 2560));
    let formed = d.formed_grids(&collapsed());
    assert_eq!(formed[0].ids, vec![A, B, C]);
    assert_eq!((formed[0].rows, formed[0].cols), (1, 3));
    assert_eq!(formed[1].ids, vec![GRABBER]);
    // The grabber keeps whatever mode it has.
    assert_eq!(formed[1], collapsed()[1]);
}

#[test]
fn absent_grabber_is_not_invented() {
    let d = def();
    let only_wall = vec![grid(1, 1, &[0x8006_1088])];
    assert_eq!(d.formed_grids(&only_wall).len(), 1);
    assert_eq!(d.separate_grids(&only_wall).len(), 3);
}

#[test]
fn config_topology_defaults_are_the_snv_wall() {
    let c = wb_core::config::Config::from_toml("").unwrap();
    assert!(c.topology.enabled);
    assert_eq!(c.topology.wall_def(), def());
}

#[test]
fn drift_warnings_name_the_difference() {
    use wb_core::config::{drift_warnings, TopologyCfg};
    let t = TopologyCfg::default();
    assert!(drift_warnings(&t, Some(26200), Some(58157)).is_empty());
    assert_eq!(
        drift_warnings(&t, Some(22631), Some(62101)),
        vec![
            "Windows build 22631 != 26200 (25H2)".to_string(),
            "NVIDIA driver 621.01 != 581.57".to_string()
        ]
    );
    assert_eq!(
        drift_warnings(&t, None, None),
        vec![
            "Windows build unknown".to_string(),
            "NVIDIA driver version unknown".to_string()
        ]
    );
    assert_eq!(
        drift_warnings(&t, Some(26200), Some(58105)),
        vec!["NVIDIA driver 581.05 != 581.57".to_string()]
    );
}

#[test]
fn live_specialized_span_matches_without_its_grid() {
    // Measured on SNV: with the wall removed from the desktop NVAPI lists only the grabber.
    let mut h = KeeperHistory::default();
    let only_grabber = vec![grid(1, 1, &[GRABBER])];
    for t in 0..5 {
        assert_eq!(
            decide(
                &def(),
                || Ok(only_grabber.clone()),
                true,
                true,
                &mut h,
                t * 10_000
            ),
            KeeperAction::None
        );
        assert!(h.matches);
    }
    // The same read without a live span shows no wall display at all: unknown, never acted on.
    for t in 5..10 {
        assert_eq!(
            decide(
                &def(),
                || Ok(only_grabber.clone()),
                false,
                true,
                &mut h,
                t * 10_000
            ),
            KeeperAction::None
        );
        assert!(!h.matches);
        assert!(h.unknown);
    }
    // A wall display showing up again (collapsed span) is acted on.
    assert!(matches!(
        confirmed(&collapsed(), &mut h, 100_000).0,
        KeeperAction::Restore(_)
    ));
    assert!(!h.unknown);
}

#[test]
fn failure_window_is_exactly_30_minutes() {
    use wb_core::topology::FAIL_WINDOW_MS;
    let mut h = KeeperHistory::default();
    h.restore_finished(1_000, false);
    assert_eq!(h.failures(1_000), 1);
    assert_eq!(h.failures(1_000 + FAIL_WINDOW_MS - 1), 1);
    assert_eq!(h.failures(1_000 + FAIL_WINDOW_MS), 0);
}

#[test]
fn grid_back_on_desktop_is_respecialized() {
    // Review I1: the 1x3 grid is intact (NVAPI lists it, so the span is on the desktop), but
    // the engine cannot hold the wall and it is not specialized: only re-specialize.
    let mut h = KeeperHistory::default();
    for t in 0..2 {
        assert_eq!(
            decide(&def(), || Ok(wall()), false, false, &mut h, t * 10_000),
            KeeperAction::None
        );
    }
    assert_eq!(
        decide(&def(), || Ok(wall()), false, false, &mut h, 20_000),
        KeeperAction::Restore(vec![Step::Specialize])
    );
    // Specialized again (or the engine holds it): nothing to do.
    for t in 3..8 {
        assert_eq!(
            decide(&def(), || Ok(wall()), false, true, &mut h, t * 10_000),
            KeeperAction::None
        );
    }
    assert!(h.matches);
}

#[test]
fn span_live_needs_the_live_specialization() {
    use wb_core::topology::span_live;
    // Live on SNV 30.10.: the wall went back to the desktop while the engine still held its
    // target and reported specialized. Only the live target list may say "off the desktop".
    assert!(span_live(true, true, (7680, 1080), (7680, 1080)));
    assert!(!span_live(true, false, (7680, 1080), (7680, 1080)));
    assert!(!span_live(false, true, (7680, 1080), (7680, 1080)));
    assert!(!span_live(true, true, (2560, 1080), (7680, 1080)));
    assert!(!span_live(true, true, (7680, 720), (7680, 1080)));
}

#[test]
fn wall_back_on_desktop_under_the_engine_is_respecialized() {
    let mut h = KeeperHistory::default();
    let live = span_live_for_test(false);
    for t in 0..2 {
        assert_eq!(
            decide(&def(), || Ok(wall()), live, false, &mut h, t * 10_000),
            KeeperAction::None
        );
    }
    assert_eq!(
        decide(&def(), || Ok(wall()), live, false, &mut h, 20_000),
        KeeperAction::Restore(vec![Step::Specialize])
    );
}

fn span_live_for_test(specialized: bool) -> bool {
    wb_core::topology::span_live(true, specialized, (7680, 1080), (7680, 1080))
}

#[test]
fn panels_switched_off_are_reported_not_restored() {
    // SNV 30.10.: TVs B and C off, a restore dissolved the wall and could not re-form it (-191).
    let mut h = KeeperHistory::default();
    let read = vec![grid(1, 1, &[A]), grid(1, 1, &[GRABBER])];
    for k in 0..(CONFIRM_READS as u64 * 3) {
        assert_eq!(
            decide(
                &def(),
                || Ok(read.clone()),
                false,
                false,
                &mut h,
                k * 10_000
            ),
            KeeperAction::None
        );
    }
    assert!(!h.matches);
    assert_eq!(h.missing, vec![B, C]);
}

#[test]
fn panels_back_on_clear_the_report_and_restore() {
    let mut h = KeeperHistory::default();
    let partial = vec![grid(1, 1, &[A]), grid(1, 1, &[C])];
    decide(&def(), || Ok(partial), false, false, &mut h, 0);
    assert_eq!(h.missing, vec![B]);
    let separate = vec![grid(1, 1, &[A]), grid(1, 1, &[B]), grid(1, 1, &[C])];
    let (action, _) = confirmed(&separate, &mut h, 10_000);
    assert!(h.missing.is_empty());
    assert_eq!(action, KeeperAction::Restore(RESTORE.to_vec()));
}

#[test]
fn collapsed_span_lists_no_wall_panel_and_is_not_missing() {
    let mut h = KeeperHistory::default();
    decide(&def(), || Ok(collapsed()), false, true, &mut h, 0);
    assert!(h.missing.is_empty());
}

#[test]
fn intact_wall_and_live_span_report_nothing_missing() {
    let mut h = KeeperHistory::default();
    decide(&def(), || Ok(wall()), false, true, &mut h, 0);
    assert!(h.missing.is_empty());
    decide(
        &def(),
        || Ok(vec![grid(1, 1, &[GRABBER])]),
        true,
        true,
        &mut h,
        10_000,
    );
    assert!(h.missing.is_empty());
}

/// 13.11. 09:03Z (and 12.11. 16:13Z – 13.11. 08:55Z, 30.10.): with the whole wall specialized
/// and scanned out, NVAPI's EnumDisplayGrids(count) returns -130 on every read. With the TVs
/// off it reads fine. The live span proves the wall is whole, so the keeper must report a match
/// (the snv-e2e failed on `topology_mismatch` for this alone, #19).
const MINUS_130: &str = "EnumDisplayGrids(count) = -130";

#[test]
fn unreadable_layout_with_a_live_span_matches() {
    let mut h = KeeperHistory::default();
    for t in 0..3 {
        assert_eq!(
            decide(
                &def(),
                || Err(MINUS_130.into()),
                true,
                true,
                &mut h,
                t * 10_000
            ),
            KeeperAction::None
        );
        assert!(h.matches, "read {t}: the live span is the whole wall");
    }
}

/// `EnumDisplayGrids` held up the picture's read in the same process, longer from hour to hour
/// (24.12.2026, #34), and with a live span its answer changes nothing.
#[test]
fn the_driver_is_not_asked_while_the_span_is_live() {
    let mut h = KeeperHistory::default();
    decide(&def(), || Err(MINUS_130.into()), false, true, &mut h, 0);
    assert_eq!(h.read_errors, 1);
    let mut asked = 0;
    for t in 1..=3 {
        let read = || {
            asked += 1;
            Err(MINUS_130.into())
        };
        let action = decide(&def(), read, true, true, &mut h, t * 10_000);
        assert_eq!(action, KeeperAction::None);
        assert!(h.matches);
    }
    assert_eq!(asked, 0);
    assert_eq!(h.read_errors, 0, "no read, no error");
}

#[test]
fn unreadable_layout_with_a_live_span_clears_failures_after_3_reads() {
    let mut h = KeeperHistory::default();
    let (_, t) = confirmed(&collapsed(), &mut h, 0);
    h.restore_finished(t, false);
    assert_eq!(h.failures(t), 1);
    let mut at = t;
    for _ in 0..2 {
        at += 10_000;
        decide(&def(), || Err(MINUS_130.into()), true, true, &mut h, at);
    }
    assert_eq!(h.failures(at), 1, "two healthy reads clear nothing");
    at += 10_000;
    decide(&def(), || Err(MINUS_130.into()), true, true, &mut h, at);
    assert_eq!(h.failures(at), 0, "the third in a row clears");
}

#[test]
fn unreadable_layout_without_a_live_span_is_no_match() {
    let mut h = KeeperHistory::default();
    for t in 0..3 {
        decide(
            &def(),
            || Err(MINUS_130.into()),
            false,
            true,
            &mut h,
            t * 10_000,
        );
    }
    assert!(!h.matches);
}

#[test]
fn unreadable_layout_with_a_live_span_clears_missing_and_unknown() {
    // TVs come on while a read still lists only panel A (missing B, C); then the span goes
    // live and every read is -130. The stale report must not survive (review of PR #21).
    let mut h = KeeperHistory::default();
    decide(
        &def(),
        || Ok(vec![grid(1, 1, &[A]), grid(1, 1, &[GRABBER])]),
        false,
        true,
        &mut h,
        0,
    );
    assert_eq!(h.missing, vec![B, C]);
    decide(&def(), || Err(MINUS_130.into()), true, true, &mut h, 10_000);
    assert!(h.missing.is_empty());
    assert!(!h.unknown);
}

#[test]
fn a_preset_without_a_surround_clears_what_was_counted_for_the_wall() {
    let mut h = KeeperHistory::default();
    for i in 0..wb_core::topology::MAX_FAILS as u64 {
        h.restore_finished(100 + i, false);
    }
    h.gave_up = true;
    h.missing = vec![1];
    h.unknown = true;
    h.start_over();
    assert!(h.matches);
    assert!(!h.gave_up && !h.unknown && h.missing.is_empty());
    assert_eq!(h.failures(200), 0);
    // The time of the last restore is history, not a fault.
    assert_eq!(
        h.last_restore_ms,
        Some(100 + wb_core::topology::MAX_FAILS as u64 - 1)
    );
}

/// Back from a preset with separate outputs (SNV, 22.12.2026): NVAPI answers -130 while the
/// panels are off the desktop one by one.
#[test]
fn panels_off_the_desktop_are_listed_first_and_then_joined_at_once() {
    let mut h = KeeperHistory::default();
    assert_eq!(
        list_panels(&mut h, 0),
        KeeperAction::Restore(vec![Step::Desktop])
    );
    h.restore_finished(3_000, true);
    let apart = [A, B, C].map(|id| grid(1, 1, &[id])).to_vec();
    assert_eq!(
        decide(&def(), || Ok(apart.clone()), false, false, &mut h, 3_000),
        KeeperAction::Restore(RESTORE.to_vec())
    );
    // A panel that is switched off is still waited for.
    let mut h = KeeperHistory::default();
    list_panels(&mut h, 0);
    assert_eq!(
        decide(
            &def(),
            || Ok(apart[..2].to_vec()),
            false,
            false,
            &mut h,
            3_000
        ),
        KeeperAction::None
    );
    assert_eq!(h.missing, vec![C]);
}

#[test]
fn a_joined_wall_is_parted_and_neither_way_is_tried_for_ever() {
    let mut h = KeeperHistory::default();
    for t in 0..MAX_FAILS as u64 {
        assert_eq!(
            part(&mut h, t),
            KeeperAction::Restore(vec![Step::Desktop, Step::Separate, Step::VerifyApart])
        );
        assert!(!h.gave_up);
        h.restore_finished(t, false);
    }
    assert_eq!(part(&mut h, 10), KeeperAction::GiveUp);
    assert_eq!(list_panels(&mut h, 10), KeeperAction::GiveUp);
    assert!(h.gave_up);
    h.start_over();
    assert_eq!(
        list_panels(&mut h, 11),
        KeeperAction::Restore(vec![Step::Desktop])
    );
}
