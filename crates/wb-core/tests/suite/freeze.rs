//! The last picture stays after an Arena crash until the new Arena plays (#48).

use wb_core::freeze::{End, Freeze, Keep, Shows, Start, Step, Word, PLAYS_AFTER_MS};
use wb_core::scene::{ArenaId, Decision, Why, DECIDE_WITHIN_MS};
use wb_core::spout_wire::Content;

const OLD: ArenaId = ArenaId {
    pid: 1,
    started_ms: 10,
};
const NEW: ArenaId = ArenaId {
    pid: 2,
    started_ms: 60_000,
};
const NEWER: ArenaId = ArenaId {
    pid: 3,
    started_ms: 90_000,
};
const LOST: u64 = 50_000;
const BACK: u64 = 70_000;

fn word(looked_ms: u64, arena: ArenaId, start: Start) -> Option<Word> {
    Some(Word {
        looked_ms,
        arena: Some(arena),
        start,
    })
}

/// A new picture, at `BACK`, on its way through the pacer to the output.
fn show(f: &mut Freeze, c: Content) -> Step {
    f.picture(c, BACK);
    f.on_vblank(true)
}

fn plays(f: &Freeze) -> bool {
    f.playing(BACK + PLAYS_AFTER_MS).is_some()
}

/// Shows a picture of the old Arena on a 4 Hz display.
fn live() -> Freeze {
    let mut f = Freeze::new(4.0, None, 0);
    assert_eq!(f.lost(0, false), None);
    assert_eq!(f.opened(7, 1_000, false), None);
    assert_eq!(show(&mut f, Content::Image), Step::Normal);
    assert_eq!(
        f.check(2_000, word(1_500, OLD, Start::NoCrash), true, true),
        None
    );
    assert_eq!((f.shows(), f.since_ms()), (Shows::Live, None));
    f
}

/// Its Arena is gone.
fn held() -> Freeze {
    let mut f = live();
    assert_eq!(f.lost(LOST, true), Some(Keep::Live));
    assert_eq!((f.shows(), f.since_ms()), (Shows::Frozen, Some(LOST)));
    f
}

/// A new Arena sends black.
fn back() -> Freeze {
    let mut f = held();
    assert_eq!(f.opened(8, BACK, true), None);
    assert_eq!(show(&mut f, Content::Black), Step::Hold);
    f
}

/// The crash is judged and the scene plays.
fn fading() -> Freeze {
    let mut f = back();
    assert_eq!(show(&mut f, Content::Image), Step::Hold);
    let w = word(BACK + 1, NEW, Start::AfterCrash);
    assert_eq!(f.check(BACK + 2, w, true, plays(&f)), Some(End::Plays));
    f
}

#[test]
fn after_a_crash_black_is_not_shown_and_the_scene_fades_in() {
    let mut f = back();
    // The watch looks at the crash, connects the scene and says so.
    for start in [Start::Pending, Start::AfterCrash] {
        assert_eq!(
            f.check(BACK + 5, word(BACK + 4, NEW, start), true, plays(&f)),
            None
        );
        assert_eq!(f.on_vblank(false), Step::Hold);
    }
    let w = word(BACK + 9, NEW, Start::AfterCrash);
    // A short flash of a picture is not a scene, and black starts the wait anew.
    for (c, at) in [
        (Content::Image, 10),
        (Content::Black, 60),
        (Content::Solid, 200),
    ] {
        f.picture(c, BACK + at);
        assert_eq!(f.on_vblank(true), Step::Hold);
        assert_eq!(f.playing(BACK + at + PLAYS_AFTER_MS - 1), None);
    }
    f.picture(Content::Image, BACK + 250);
    assert_eq!(f.on_vblank(true), Step::Hold);
    assert_eq!(f.check(BACK + 299, w, true, false), None);
    assert_eq!(f.playing(BACK + 200 + PLAYS_AFTER_MS), Some(8));
    assert_eq!(f.check(BACK + 300, w, true, true), Some(End::Plays));
    assert_eq!((f.shows(), f.since_ms()), (Shows::Frozen, Some(LOST)));

    // One step at each refresh, with or without a new picture.
    assert_eq!(f.on_vblank(true), Step::Blend(0.25));
    assert_eq!((f.shows(), f.since_ms()), (Shows::Blend, Some(LOST)));
    assert_eq!(f.on_vblank(false), Step::Blend(0.5));
    assert_eq!(f.check(BACK + 301, w, true, true), None);
    assert_eq!(f.on_vblank(true), Step::Blend(0.75));
    assert_eq!(f.on_vblank(false), Step::Restore);
    assert_eq!((f.shows(), f.since_ms()), (Shows::Live, None));
    assert_eq!(f.on_vblank(true), Step::Normal);
}

#[test]
fn a_fade_takes_one_second_of_refreshes() {
    for (hz, steps) in [(59.978, 60), (50.0, 50), (0.0, 1)] {
        let mut f = Freeze::new(hz, Some(7), 0);
        assert_eq!(show(&mut f, Content::Image), Step::Normal);
        let _ = f.opened(8, 10, true);
        show(&mut f, Content::Image);
        assert_eq!(f.check(20, None, false, true), Some(End::PlaysUnjudged));
        let n = (1..=100).find(|_| f.on_vblank(false) == Step::Restore);
        assert_eq!(n, Some(steps), "{hz} Hz");
    }
}

/// A still picture is new only once.
#[test]
fn a_scene_that_stands_still_fades_in_after_one_picture() {
    let mut f = back();
    assert_eq!(show(&mut f, Content::Image), Step::Hold);
    let w = word(BACK + 9, NEW, Start::AfterCrash);
    assert_eq!(f.check(BACK + 200, w, true, plays(&f)), Some(End::Plays));
}

#[test]
fn a_scene_that_is_half_built_is_not_faded_in() {
    let mut f = back();
    show(&mut f, Content::Image);
    let pending = word(BACK + 4, NEW, Start::Pending);
    assert_eq!(f.check(BACK + 5, pending, true, true), None);
    // The pictures before the word count.
    let done = word(BACK + 6, NEW, Start::AfterCrash);
    assert_eq!(f.check(BACK + 7, done, true, true), Some(End::Plays));
}

#[test]
fn a_normal_start_or_a_switched_output_is_live_at_once_without_a_fade() {
    for (arena, start, end) in [
        (NEW, Start::NoCrash, End::NoCrash),
        // Whatever is known about its start.
        (OLD, Start::AfterCrash, End::SameArena),
        (OLD, Start::Pending, End::SameArena),
    ] {
        // Black is on already.
        let mut f = back();
        assert_eq!(
            f.check(BACK + 2, word(BACK + 1, arena, start), true, false),
            Some(end)
        );
        assert_eq!((f.shows(), f.since_ms()), (Shows::Live, None));
        assert_eq!(f.on_vblank(false), Step::Restore);
        assert_eq!(f.on_vblank(false), Step::Normal);

        // No picture has come yet: the old one stays until then.
        let mut f = held();
        let _ = f.opened(8, BACK, true);
        assert_eq!(
            f.check(BACK + 2, word(BACK + 1, arena, start), true, false),
            Some(end)
        );
        assert_eq!((f.shows(), f.since_ms()), (Shows::Frozen, None));
        assert_eq!(f.on_vblank(false), Step::Normal);
        assert_eq!(f.shows(), Shows::Frozen);
        assert_eq!(show(&mut f, Content::Black), Step::Normal);
        assert_eq!(f.shows(), Shows::Live);
    }
}

#[test]
fn a_look_from_before_the_return_does_not_count() {
    let mut f = back();
    for start in [Start::NoCrash, Start::AfterCrash] {
        for arena in [OLD, NEW] {
            for looked in [BACK - 1, BACK] {
                assert_eq!(
                    f.check(BACK + 900, word(looked, arena, start), true, true),
                    None
                );
            }
        }
    }
    assert_eq!(f.check(BACK + 900, None, true, true), None);
    // Nor does any look while the sender is away.
    let mut f = held();
    assert_eq!(
        f.check(LOST + 9, word(LOST + 5, OLD, Start::NoCrash), true, true),
        None
    );
    assert_eq!(
        f.check(LOST + 2 * DECIDE_WITHIN_MS, None, false, true),
        None
    );
    assert_eq!(f.since_ms(), Some(LOST));
}

#[test]
fn no_arena_at_the_look_after_the_return_is_no_word() {
    let mut f = back();
    let none = Some(Word {
        looked_ms: BACK + 1,
        arena: None,
        start: Start::NoCrash,
    });
    assert_eq!(f.check(BACK + 2, none, true, true), None);
    // The sender of another program: no Arena ran, and none runs now.
    let mut f = Freeze::new(4.0, None, 0);
    let _ = f.opened(7, 1_000, false);
    show(&mut f, Content::Image);
    let quiet = |looked_ms| {
        Some(Word {
            looked_ms,
            arena: None,
            start: Start::Pending,
        })
    };
    assert_eq!(f.check(2_000, quiet(1_500), true, true), None);
    assert_eq!(f.lost(LOST, true), Some(Keep::Live));
    let _ = f.opened(8, BACK, true);
    assert_eq!(
        f.check(BACK + 2, quiet(BACK + 1), true, false),
        Some(End::SameArena)
    );
}

#[test]
fn without_a_word_only_a_picture_that_is_not_black_counts() {
    // The scene reconnect is off in the config.
    let mut f = back();
    assert_eq!(f.check(BACK + 1, None, false, false), None);
    show(&mut f, Content::Image);
    assert_eq!(
        f.check(BACK + 1, None, false, plays(&f)),
        Some(End::PlaysUnjudged)
    );

    // Nobody has said anything for 5 minutes, or the crash is still being judged.
    for w in [None, word(BACK + 9, NEW, Start::Pending)] {
        let mut f = back();
        let late = BACK + DECIDE_WITHIN_MS;
        assert_eq!(f.check(late - 1, w, true, true), None);
        assert_eq!(f.check(late, w, true, false), None);
        assert_eq!(f.check(late, w, true, true), Some(End::PlaysUnjudged));
        assert_eq!(f.on_vblank(false), Step::Blend(0.25));
    }
}

/// Two outputs with slices of one sender: the one that is black on purpose follows the other.
#[test]
fn a_black_slice_follows_the_others_of_its_sender() {
    let (mut a, mut b) = (back(), held());
    let _ = b.opened(8, BACK + 400, true);
    show(&mut a, Content::Image);
    assert_eq!(a.playing(BACK + PLAYS_AFTER_MS), b.open());
    let w = word(BACK + 500, NEW, Start::AfterCrash);
    // Its own first picture has to be there: the fade needs a live side.
    assert_eq!(b.check(BACK + 501, w, true, true), None);
    // One that the pacer still had from before is none, nor one that waits in the pacer.
    b.on_vblank(true);
    assert_eq!(b.check(BACK + 501, w, true, true), None);
    b.picture(Content::Black, BACK + 501);
    b.on_vblank(false);
    assert_eq!(b.check(BACK + 501, w, true, true), None);
    b.on_vblank(true);
    assert_eq!(b.playing(u64::MAX), None);
    assert_eq!(b.check(BACK + 501, w, true, true), Some(End::Plays));
    // A sender that is gone plays nothing.
    let _ = a.lost(BACK + 600, true);
    assert_eq!((a.playing(u64::MAX), a.open()), (None, None));
}

#[test]
fn a_person_gets_the_live_picture_at_once() {
    let mut f = live();
    assert!(!f.show_live());

    let mut f = back();
    assert!(f.show_live());
    assert!(!f.show_live());
    assert_eq!(f.since_ms(), None);
    assert_eq!(f.on_vblank(false), Step::Restore);

    // From then on the new Arena is the one of the picture: switching its output is no crash.
    assert_eq!(
        f.check(BACK + 2, word(BACK + 1, NEW, Start::Pending), true, false),
        None
    );
    assert_eq!(f.lost(BACK + 100, true), Some(Keep::Live));
    let _ = f.opened(9, BACK + 200, true);
    let w = word(BACK + 201, NEW, Start::AfterCrash);
    assert_eq!(f.check(BACK + 202, w, true, false), Some(End::SameArena));

    let mut f = fading();
    f.on_vblank(true);
    assert!(f.show_live());
    assert_eq!(f.on_vblank(false), Step::Restore);

    // While the sender is away: what comes back is shown, black or not.
    let mut f = held();
    assert!(f.show_live());
    assert_eq!(f.lost(LOST + 500, true), None);
    assert_eq!((f.shows(), f.since_ms()), (Shows::Frozen, None));
    assert_eq!(f.opened(8, BACK, true), None);
    assert_eq!(show(&mut f, Content::Black), Step::Normal);
    // The next loss freezes again.
    assert_eq!(f.lost(BACK + 500, true), Some(Keep::Live));
    // The Arena of the picture is the new one, not yet named by a look.
    let _ = f.opened(9, BACK + 600, true);
    assert_eq!(
        f.check(
            BACK + 702,
            word(BACK + 701, OLD, Start::Pending),
            true,
            false
        ),
        None
    );
}

#[test]
fn a_sender_lost_again_keeps_what_is_shown() {
    // During the freeze, by a second crash before the first was judged.
    let mut f = back();
    show(&mut f, Content::Image);
    assert_eq!(f.lost(BACK + 100, true), None);
    assert_eq!((f.shows(), f.since_ms()), (Shows::Frozen, Some(LOST)));
    assert_eq!(f.opened(9, BACK + 9_000, true), None);
    let w = word(BACK + 9_001, NEWER, Start::AfterCrash);
    // The pictures of the Arena in between do not count.
    assert_eq!(f.playing(u64::MAX), None);
    assert_eq!(f.check(BACK + 9_002, w, true, true), None);
    show(&mut f, Content::Image);
    assert_eq!(f.check(BACK + 9_002, w, true, true), Some(End::Plays));

    // During the fade the blend is what the hall sees.
    let mut f = fading();
    f.on_vblank(true);
    assert_eq!(f.lost(BACK + 100, true), Some(Keep::Blend));
    assert_eq!((f.shows(), f.since_ms()), (Shows::Frozen, Some(LOST)));
    assert_eq!(f.on_vblank(false), Step::Hold);
    // Before its first step the frozen picture is still the one shown.
    assert_eq!(fading().lost(BACK + 100, true), None);
}

#[test]
fn a_loss_right_after_the_release_keeps_the_right_picture() {
    let no_crash = word(BACK + 1, NEW, Start::NoCrash);
    let mut f = back();
    let _ = f.check(BACK + 2, no_crash, true, false);
    assert_eq!(f.lost(BACK + 3, true), Some(Keep::Live));
    assert_eq!(f.since_ms(), Some(BACK + 3));
    // Without a picture since the return the frozen one is still on the output.
    let mut f = held();
    let _ = f.opened(8, BACK, true);
    let _ = f.check(BACK + 2, no_crash, true, false);
    assert_eq!(f.lost(BACK + 3, true), None);
    assert_eq!((f.shows(), f.since_ms()), (Shows::Frozen, Some(BACK + 3)));
}

/// After the fade the new Arena is the known one, however it started.
#[test]
fn an_output_switched_after_a_crash_is_live_at_once() {
    let mut f = fading();
    assert!((0..4).any(|_| f.on_vblank(false) == Step::Restore));
    assert_eq!(f.lost(BACK + 5_000, true), Some(Keep::Live));
    let _ = f.opened(9, BACK + 6_000, true);
    let w = word(BACK + 6_001, NEW, Start::AfterCrash);
    assert_eq!(f.check(BACK + 6_002, w, true, false), Some(End::SameArena));
}

#[test]
fn another_texture_without_a_loss_in_between_is_a_loss() {
    let mut f = live();
    // The same one again after a failed probe is not.
    assert_eq!(f.opened(7, 3_000, true), None);
    assert_eq!(f.since_ms(), None);
    assert_eq!(f.opened(8, BACK, true), Some(Keep::Live));
    assert_eq!(f.since_ms(), Some(BACK));
    assert_eq!(f.open(), Some(8));
    // Known since the first look, not since the last: the new Arena is another one.
    let w = word(BACK + 1, NEW, Start::Pending);
    assert_eq!(f.check(BACK + 2, w, true, true), None);
}

#[test]
fn an_output_that_showed_nothing_has_nothing_to_freeze() {
    let mut f = Freeze::new(60.0, None, 0);
    let _ = f.opened(7, 1_000, false);
    assert_eq!(f.lost(2_000, false), None);
    assert_eq!((f.shows(), f.since_ms()), (Shows::Live, None));
    // Its display was opened again while the sender is open.
    let mut f = Freeze::new(60.0, Some(7), 5_000);
    assert_eq!(f.open(), Some(7));
    assert_eq!(f.opened(7, 6_000, true), None);
    show(&mut f, Content::Image);
    assert_eq!(f.lost(7_000, true), Some(Keep::Live));
}

#[test]
fn the_decision_of_the_scene_watch_as_a_start() {
    assert_eq!(Start::of(Decision::Wait), Start::Pending);
    assert_eq!(Start::of(Decision::Reconnect), Start::AfterCrash);
    for why in [Why::NormalStart, Why::QuitCrash, Why::TooLate] {
        assert_eq!(Start::of(Decision::Nothing(why)), Start::NoCrash);
    }
    for why in [
        Why::SeveralCrashes,
        Why::RestartedAgain,
        Why::NoLog,
        Why::UnknownTime,
        Why::NotSettled,
        Why::NothingPlayed,
        Why::NotLoaded,
        Why::ClipConnected,
    ] {
        assert_eq!(Start::of(Decision::Nothing(why)), Start::AfterCrash);
    }
}
