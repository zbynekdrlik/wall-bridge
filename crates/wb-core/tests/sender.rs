use wb_core::sender::{SenderAction, SenderSeen, SenderWatch};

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
        // Never a loss, and never a re-open of the same handle (#34).
        assert_eq!(w.tick(t, seen(0x4000_2c42)), SenderAction::Keep, "at {t}");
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
fn picture_age_counts_from_the_picture_not_the_check() {
    // Seen on the SNV dashboard: "last new picture 496 ms" at 30 pictures / s, because the age
    // only moved at the 500 ms sender check.
    let mut w = SenderWatch::new("Arena - Screen 2");
    w.tick(0, seen(1));
    w.picture(480);
    assert_eq!(w.state(500).last_picture_age_ms, Some(20));
}

#[test]
fn the_resample_after_a_forget_does_not_refresh_the_picture_age() {
    // A failed open or probe drops the handle; opening the same one again resets the
    // reader's samples, so its first probe reads as one new picture that is not Arena moving.
    let mut w = SenderWatch::new("Arena - Screen 2");
    w.picture(0);
    w.tick(0, seen(1));
    w.forget();
    assert_eq!(w.tick(10_000, seen(1)), SenderAction::Open(1));
    w.picture(10_500); // the resample
    assert_eq!(w.state(11_000).last_picture_age_ms, Some(11_000));
    w.picture(11_000); // Arena moves
    assert_eq!(w.state(11_000).last_picture_age_ms, Some(0));
}

#[test]
fn a_new_handle_after_a_forget_counts_its_first_picture() {
    let mut w = SenderWatch::new("Arena - Screen 2");
    w.picture(0);
    w.tick(0, seen(1));
    w.forget();
    assert_eq!(w.tick(10_500, seen(2)), SenderAction::Open(2));
    w.picture(11_000);
    assert_eq!(w.state(11_000).last_picture_age_ms, Some(0));
}

/// Times at which a handle that fails on every open is opened again, checked every 500 ms.
fn failing_opens(w: &mut SenderWatch, from: u64, until: u64) -> Vec<u64> {
    (from..=until)
        .step_by(500)
        .filter(|&t| {
            let a = w.tick(t, seen(1));
            if a == SenderAction::Open(1) {
                w.forget(); // the open or the first probe fails again
                true
            } else {
                false
            }
        })
        .collect()
}

#[test]
fn a_handle_that_keeps_failing_is_opened_with_growing_gaps() {
    // Review of #34: each open of Arena's texture costs 33 MB of GPU memory for good. A failure
    // that repeats on the same handle must not open it at every 500 ms check.
    let mut w = SenderWatch::new("Arena - Screen 2");
    assert_eq!(w.tick(0, seen(1)), SenderAction::Open(1));
    w.forget();
    assert_eq!(
        failing_opens(&mut w, 500, 1_000_000),
        vec![500, 1_500, 3_500, 7_500, 15_500, 31_500, 63_500, 127_500, 255_500, 511_500, 811_500]
    );
}

#[test]
fn a_real_picture_resets_the_failure_back_off() {
    let mut w = SenderWatch::new("Arena - Screen 2");
    w.tick(0, seen(1));
    w.forget();
    assert_eq!(
        failing_opens(&mut w, 500, 8_000),
        vec![500, 1_500, 3_500, 7_500]
    );
    assert_eq!(w.tick(15_500, seen(1)), SenderAction::Open(1));
    w.picture(16_000); // the resample
    w.picture(16_500); // Arena moves: the open works
    w.forget(); // a later, unrelated failure
    assert_eq!(w.tick(17_000, seen(1)), SenderAction::Open(1));
}

#[test]
fn a_new_handle_is_opened_at_once_during_the_failure_back_off() {
    let mut w = SenderWatch::new("Arena - Screen 2");
    w.tick(0, seen(1));
    w.forget();
    assert_eq!(failing_opens(&mut w, 500, 4_000), vec![500, 1_500, 3_500]);
    assert_eq!(w.tick(4_000, seen(2)), SenderAction::Open(2));
}

#[test]
fn the_same_handle_after_a_hold_is_opened_at_once() {
    // An Arena restart removes the sender mapping (Hold); the texture behind a handle value
    // that comes back is a new one, so it is opened even when the value repeats.
    let mut w = SenderWatch::new("Arena - Screen 2");
    w.picture(0);
    w.tick(0, seen(1));
    w.forget();
    assert_eq!(failing_opens(&mut w, 500, 2_000), vec![500, 1_500]);
    assert_eq!(w.tick(2_000, None), SenderAction::Hold);
    assert_eq!(w.tick(2_500, seen(1)), SenderAction::Open(1));
    w.picture(3_000);
    assert_eq!(w.state(3_000).last_picture_age_ms, Some(0));
}
