use wb_core::sender::{SenderAction, SenderSeen, SenderWatch, STALL_REOPEN_MAX_MS};

fn seen(handle: u32) -> Option<SenderSeen> {
    Some(SenderSeen {
        handle,
        width: 7680,
        height: 1080,
        listed: true,
    })
}

#[test]
fn first_sight_opens() {
    let mut w = SenderWatch::new("Arena - Screen 2");
    assert_eq!(
        w.tick(0, seen(0x4000_2c42)),
        SenderAction::Open(0x4000_2c42)
    );
    assert!(w.state(0).connected);
}

#[test]
fn reopen_on_handle_change() {
    let mut w = SenderWatch::new("Arena - Screen 2");
    w.picture(0);
    w.tick(0, seen(0x4000_2c42));
    w.picture(500);
    assert_eq!(w.tick(500, seen(0x4000_2c42)), SenderAction::Keep);
    assert_eq!(
        w.tick(1000, seen(0x4000_3000)),
        SenderAction::Reopen(0x4000_3000)
    );
}

#[test]
fn hold_while_missing() {
    let mut w = SenderWatch::new("Arena - Screen 2");
    w.picture(0);
    w.tick(0, seen(0x4000_2c42));
    assert_eq!(w.tick(500, None), SenderAction::Hold);
    let s = w.state(500);
    assert!(!s.connected);
    assert_eq!(s.last_picture_age_ms, Some(500));
    // Arena is back with a new handle: open it, not keep the dead one.
    assert_eq!(
        w.tick(9000, seen(0x4000_5555)),
        SenderAction::Open(0x4000_5555)
    );
}

#[test]
fn static_scene_is_not_loss() {
    let mut w = SenderWatch::new("Arena - Screen 2");
    w.picture(0);
    w.tick(0, seen(0x4000_2c42));
    for t in (500..=600_000).step_by(500) {
        // Never a loss; a periodic re-open of the same handle is allowed (stall re-open).
        let a = w.tick(t, seen(0x4000_2c42));
        assert!(
            a == SenderAction::Keep || a == SenderAction::Reopen(0x4000_2c42),
            "{a:?} at {t}"
        );
    }
    let s = w.state(600_000);
    assert!(s.connected);
    assert_eq!(s.last_picture_age_ms, Some(600_000));
}

#[test]
fn static_scene_never_reopens_its_handle() {
    // #34: every OpenSharedResource of Arena's 7680x1080 texture stays allocated in the
    // driver (+33 MB per open, SNV 18.12.2026). The old stall re-open of the same handle
    // leaked up to ~400 MB/h on an idle Arena, and after ~1 day the vblank thread's probe
    // stalled 30-47 ms every 80 s (missed vblanks 8-33/h grew to 100-180/h).
    let mut w = SenderWatch::new("Arena - Screen 2");
    w.picture(0);
    assert_eq!(w.tick(0, seen(1)), SenderAction::Open(1));
    for t in (500..=3_600_000).step_by(500) {
        assert_eq!(w.tick(t, seen(1)), SenderAction::Keep, "at {t}");
    }
    assert!(w.state(3_600_000).connected);
}

fn unlisted(handle: u32) -> Option<SenderSeen> {
    Some(SenderSeen {
        listed: false,
        ..seen(handle).unwrap()
    })
}

#[test]
fn unlisted_live_sender_keeps_its_texture() {
    // 20.11.2026: another process's Spout clean-up dropped "Arena - Screen 2" from
    // SpoutSenderNames while Arena kept sending; holding froze the wall for 4 min.
    let mut w = SenderWatch::new("Arena - Screen 2");
    w.picture(0);
    assert_eq!(
        w.tick(0, seen(0x4000_2c42)),
        SenderAction::Open(0x4000_2c42)
    );
    assert_eq!(w.tick(500, unlisted(0x4000_2c42)), SenderAction::Keep);
    let s = w.state(500);
    assert!(s.connected);
    assert!(!s.listed);
}

#[test]
fn unlisted_live_sender_is_opened() {
    let mut w = SenderWatch::new("Arena - Screen 2");
    assert_eq!(
        w.tick(0, unlisted(0x4000_2c42)),
        SenderAction::Open(0x4000_2c42)
    );
    assert!(w.state(0).connected);
}

#[test]
fn listed_again_is_reported() {
    let mut w = SenderWatch::new("Arena - Screen 2");
    w.tick(0, unlisted(0x4000_2c42));
    assert!(!w.state(0).listed);
    assert_eq!(w.tick(500, seen(0x4000_2c42)), SenderAction::Keep);
    assert!(w.state(500).listed);
}

#[test]
fn missing_mapping_holds() {
    // Arena gone: its 280 B mapping is gone too, listed or not.
    let mut w = SenderWatch::new("Arena - Screen 2");
    w.picture(0);
    w.tick(0, seen(0x4000_2c42));
    assert_eq!(w.tick(500, None), SenderAction::Hold);
    let s = w.state(500);
    assert!(!s.connected);
    assert!(!s.listed);
}

#[test]
fn state_reports_size_and_name() {
    let mut w = SenderWatch::new("Arena - Screen 2");
    w.picture(0);
    w.tick(
        0,
        Some(SenderSeen {
            handle: 1,
            width: 3840,
            height: 540,
            listed: true,
        }),
    );
    let s = w.state(0);
    assert_eq!(s.name, "Arena - Screen 2");
    assert_eq!((s.width, s.height), (3840, 540));
    assert_eq!(s.last_picture_age_ms, Some(0));
}

#[test]
fn no_picture_yet_has_no_age() {
    let mut w = SenderWatch::new("Arena - Screen 2");
    w.tick(0, None);
    assert_eq!(w.state(100).last_picture_age_ms, None);
}

#[test]
fn forget_after_failed_open_opens_again() {
    // C2: the engine could not open the handle (or a probe failed): the next check must
    // open the same handle again, not keep the closed one.
    let mut w = SenderWatch::new("Arena - Screen 2");
    assert_eq!(
        w.tick(0, seen(0x4000_2c42)),
        SenderAction::Open(0x4000_2c42)
    );
    w.forget();
    assert!(!w.state(0).connected);
    assert_eq!(
        w.tick(500, seen(0x4000_2c42)),
        SenderAction::Open(0x4000_2c42)
    );
    assert!(w.state(500).connected);
}

#[test]
fn stalled_sender_is_reopened_periodically() {
    // Spec: re-open when no new pictures come for a while although the sender is listed.
    // A static scene is harmless to re-open: the last picture stays on the wall.
    let mut w = SenderWatch::new("Arena - Screen 2");
    w.picture(0);
    w.tick(0, seen(1));
    assert_eq!(w.tick(9_000, seen(1)), SenderAction::Keep);
    assert_eq!(w.tick(10_000, seen(1)), SenderAction::Reopen(1));
    assert_eq!(w.tick(20_000, seen(1)), SenderAction::Keep);
    assert_eq!(w.tick(30_000, seen(1)), SenderAction::Reopen(1));
    // The first picture after a re-open is the reader's resample. The next one is Arena moving:
    // it resets the stall clock and the back-off.
    w.picture(30_500);
    w.tick(30_500, seen(1));
    w.picture(31_000);
    assert_eq!(w.tick(31_000, seen(1)), SenderAction::Keep);
    assert_eq!(w.tick(40_000, seen(1)), SenderAction::Keep);
    assert_eq!(w.tick(41_000, seen(1)), SenderAction::Reopen(1));
    assert!(w.state(41_000).connected);
}

#[test]
fn picture_age_counts_from_the_picture_not_the_check() {
    // Seen on the SNV dashboard: "last new picture 496 ms" at 30 pictures / s, because the age
    // only moved at the 500 ms sender check.
    let mut w = SenderWatch::new("Arena - Screen 2");
    w.tick(0, seen(1));
    w.picture(480);
    assert_eq!(w.state(500).last_picture_age_ms, Some(20));
}

/// Times of the stall re-opens of a static scene, checked every 500 ms up to `until`.
fn stall_reopens(w: &mut SenderWatch, from: u64, until: u64) -> Vec<u64> {
    (from..=until)
        .step_by(500)
        .filter(|&t| w.tick(t, seen(1)) == SenderAction::Reopen(1))
        .collect()
}

#[test]
fn static_scene_reopens_with_growing_gaps() {
    // Arena publishes no Spout frame counter (no `<name>_Count_Semaphore`, SNV 30.10.2026), so a
    // static scene cannot be told from a dead texture. The safety re-open backs off from 10 s
    // to at most 5 min instead of firing every 10 s.
    assert_eq!(STALL_REOPEN_MAX_MS, 300_000);
    let mut w = SenderWatch::new("Arena - Screen 2");
    w.picture(0);
    w.tick(0, seen(1));
    assert_eq!(
        stall_reopens(&mut w, 500, 1_000_000),
        vec![10_000, 30_000, 70_000, 150_000, 310_000, 610_000, 910_000]
    );
}

#[test]
fn a_new_handle_resets_the_back_off() {
    let mut w = SenderWatch::new("Arena - Screen 2");
    w.picture(0);
    w.tick(0, seen(1));
    assert_eq!(
        stall_reopens(&mut w, 500, 70_000),
        vec![10_000, 30_000, 70_000]
    );
    assert_eq!(w.tick(70_500, seen(2)), SenderAction::Reopen(2));
    w.tick(71_000, seen(1));
    assert_eq!(stall_reopens(&mut w, 71_500, 100_500), vec![81_000]);
}

/// Like `stall_reopens`, but the fresh sample after each re-open reads as one new picture, as
/// the Spout reader does on SNV (log 2.11.2026: a re-open every 10.5 s on a static scene).
fn stall_reopens_with_resample(w: &mut SenderWatch, from: u64, to: u64) -> Vec<u64> {
    let mut at = vec![];
    let mut resample = false;
    let mut t = from;
    while t <= to {
        if resample {
            w.picture(t);
        }
        if w.tick(t, seen(1)) == SenderAction::Reopen(1) {
            at.push(t);
            resample = true;
        } else {
            resample = false;
        }
        t += 500;
    }
    at
}

#[test]
fn the_resample_after_a_stall_reopen_keeps_the_back_off() {
    let mut w = SenderWatch::new("Arena - Screen 2");
    w.picture(0);
    w.tick(0, seen(1));
    assert_eq!(
        stall_reopens_with_resample(&mut w, 500, 160_000),
        vec![10_000, 30_000, 70_000, 150_000]
    );
}

#[test]
fn a_real_picture_after_a_stall_reopen_resets_the_back_off() {
    let mut w = SenderWatch::new("Arena - Screen 2");
    w.picture(0);
    w.tick(0, seen(1));
    assert_eq!(w.tick(10_000, seen(1)), SenderAction::Reopen(1));
    w.picture(10_500);
    w.tick(10_500, seen(1)); // the resample
    w.picture(11_000);
    w.tick(11_000, seen(1)); // Arena moves again
    assert_eq!(stall_reopens(&mut w, 11_500, 21_500), vec![21_000]);
}

#[test]
fn the_resample_does_not_refresh_the_picture_age() {
    let mut w = SenderWatch::new("Arena - Screen 2");
    w.picture(0);
    w.tick(0, seen(1));
    w.tick(10_000, seen(1));
    w.picture(10_500);
    w.tick(10_500, seen(1));
    assert_eq!(w.state(11_000).last_picture_age_ms, Some(11_000));
}

#[test]
fn a_new_handle_clears_the_pending_resample() {
    let mut w = SenderWatch::new("Arena - Screen 2");
    w.picture(0);
    w.tick(0, seen(1));
    w.tick(10_000, seen(1));
    assert_eq!(w.tick(10_500, seen(2)), SenderAction::Reopen(2));
    w.picture(11_000);
    w.tick(11_000, seen(2));
    assert_eq!(w.state(11_000).last_picture_age_ms, Some(0));
}

#[test]
fn a_failed_reopen_keeps_the_back_off() {
    let mut w = SenderWatch::new("Arena - Screen 2");
    w.picture(0);
    w.tick(0, seen(1));
    assert_eq!(w.tick(10_000, seen(1)), SenderAction::Reopen(1));
    w.forget();
    assert_eq!(w.tick(10_500, seen(1)), SenderAction::Open(1));
    w.picture(11_000); // the resample
    assert_eq!(stall_reopens(&mut w, 11_500, 31_000), vec![30_500]);
}

#[test]
fn a_new_handle_after_a_failed_reopen_resets_the_back_off() {
    let mut w = SenderWatch::new("Arena - Screen 2");
    w.picture(0);
    w.tick(0, seen(1));
    assert_eq!(w.tick(10_000, seen(1)), SenderAction::Reopen(1));
    w.forget();
    assert_eq!(w.tick(10_500, seen(2)), SenderAction::Open(2));
    w.picture(11_000);
    assert_eq!(w.state(11_000).last_picture_age_ms, Some(0));
}
