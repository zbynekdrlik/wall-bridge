//! The instants of Arena's last pictures (#33).

use wb_core::arrivals::{Arrival, ArrivalLog, Looks, KEPT};

fn at(qpc: i64) -> Arrival {
    Arrival {
        qpc,
        late_max_us: 1,
        exact: true,
    }
}

#[test]
fn the_newest_are_kept_oldest_first() {
    let mut l = ArrivalLog::default();
    assert!(l.arrivals().is_empty());
    for i in 0..KEPT as i64 {
        l.push("Arena", at(i));
    }
    assert_eq!(l.arrivals().len(), KEPT);
    assert_eq!(l.arrivals()[0], at(0));
    l.push("Arena", at(1_000));
    let a = l.arrivals();
    assert_eq!((a.len(), a[0], a[KEPT - 1]), (KEPT, at(1), at(1_000)));
    assert_eq!(l.sender(), "Arena");
}

#[test]
fn another_sender_starts_anew() {
    let mut l = ArrivalLog::default();
    l.push("Arena", at(1));
    l.push("Other", at(2));
    assert_eq!((l.sender(), l.arrivals()), ("Other", vec![at(2)]));
}

/// Ticks per second, as on Windows: ten a µs.
const HZ: i64 = 10_000_000;
const PAUSE_US: u64 = 3_500;

/// The next picture at `us`: how late it can be, and whether it counts as exact.
fn next(l: &mut Looks, us: i64) -> Option<(u64, bool)> {
    let a = l.new_picture(us * 10, HZ, PAUSE_US)?;
    assert_eq!(a.qpc, us * 10);
    Some((a.late_max_us, a.exact))
}

#[test]
fn a_picture_is_exact_when_no_pause_lay_before_the_look_that_found_it() {
    let mut l = Looks::default();
    l.same(10_000 * 10);
    assert_eq!(next(&mut l, 13_499), Some((3_499, true)));
    l.same(20_000 * 10);
    assert_eq!(next(&mut l, 23_500), Some((3_500, false)));
    // The look that found a picture is a look at the old one for the next.
    assert_eq!(next(&mut l, 24_500), Some((1_000, true)));
    assert_eq!(next(&mut l, 40_000), Some((15_500, false)));
}

#[test]
fn the_first_look_at_a_texture_is_no_new_picture() {
    let mut l = Looks::default();
    assert_eq!(next(&mut l, 1_000), None);
    assert_eq!(next(&mut l, 2_000), Some((1_000, true)));
    // Opened again while the picture stands still.
    l.forget();
    assert_eq!(next(&mut l, 3_000), None);
}
