//! The instants of Arena's last pictures (#33).

use wb_core::arrivals::{Arrival, ArrivalLog, KEPT};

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
