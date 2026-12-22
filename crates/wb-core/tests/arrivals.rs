//! The instants of Arena's last pictures (#33).

use wb_core::arrivals::{Arrival, ArrivalLog, Looks, KEPT};

fn at(qpc: i64) -> Arrival {
    Arrival { qpc, exact: true }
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

/// Ticks per second: one tick is a µs.
const HZ: i64 = 1_000_000;

#[test]
fn a_picture_is_exact_only_right_after_a_look_at_the_old_one() {
    let mut l = Looks::default();
    l.same(10_000);
    let a = l.new_picture(12_000, HZ).unwrap();
    assert_eq!((a.qpc, a.exact), (12_000, true));
    // One tick more than the longest polling step: a pause before the vblank, or waits for the
    // sender's lock, lie between the two looks.
    l.same(20_000);
    assert!(!l.new_picture(22_001, HZ).unwrap().exact);
    // The look that found a picture is a look at the old one for the next.
    assert!(l.new_picture(23_000, HZ).unwrap().exact);
    assert!(!l.new_picture(40_000, HZ).unwrap().exact);
}

#[test]
fn the_first_look_at_a_texture_is_no_new_picture() {
    let mut l = Looks::default();
    assert_eq!(l.new_picture(1_000, HZ), None);
    assert!(l.new_picture(2_000, HZ).unwrap().exact);
    // Opened again while the picture stands still.
    l.forget();
    assert_eq!(l.new_picture(3_000, HZ), None);
}
