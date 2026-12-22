//! The instants of Arena's last pictures (#33).

use std::time::{Duration, Instant};
use wb_core::arrivals::{Arrival, ArrivalLog, Look, Looks, KEPT};

fn at(qpc: i64) -> Arrival {
    Arrival {
        qpc,
        late_max_us: 1,
        read_us: 0,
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

const PAUSE_US: u64 = 3_500;

/// Looks of one opening, in µs since the start of the test.
struct Texture {
    start: Instant,
    opening: u64,
    looks: Looks,
}

impl Texture {
    fn new() -> Self {
        Self {
            start: Instant::now(),
            opening: 1,
            looks: Looks::default(),
        }
    }

    fn look(&self, asked: u64, read: u64) -> Look {
        Look {
            opening: self.opening,
            asked: self.start + Duration::from_micros(asked),
            read: self.start + Duration::from_micros(read),
        }
    }

    fn same(&mut self, asked: u64) {
        self.looks.same(self.look(asked, asked + 100));
    }

    /// The next picture: `late_max_us`, `read_us` and `exact`.
    fn next(&mut self, asked: u64, read: u64) -> Option<(u64, u64, bool)> {
        let a = self
            .looks
            .new_picture(self.look(asked, read), 77, PAUSE_US)?;
        assert_eq!(a.qpc, 77);
        Some((a.late_max_us, a.read_us, a.exact))
    }
}

#[test]
fn a_picture_is_exact_when_no_pause_lay_before_the_look_that_found_it() {
    let mut t = Texture::new();
    t.same(10_000);
    assert_eq!(t.next(13_499, 13_499), Some((3_499, 0, true)));
    t.same(20_000);
    assert_eq!(t.next(23_500, 23_500), Some((3_500, 0, false)));
    // The look that found a picture is a look at the old one for the next.
    assert_eq!(t.next(24_500, 24_500), Some((1_000, 0, true)));
    assert_eq!(t.next(40_000, 40_000), Some((15_500, 0, false)));
}

/// The answer to a look is read at one of the next looks, so on SNV it is always 2.6 to 5.1 ms
/// old (22.12.2026, 0.2.35 called none of 128 pictures exact). Only a busy GPU makes it older.
#[test]
fn only_an_answer_later_than_two_pauses_is_not_exact() {
    let mut t = Texture::new();
    t.same(10_000);
    assert_eq!(t.next(12_000, 18_999), Some((2_000, 6_999, true)));
    t.same(20_000);
    assert_eq!(t.next(22_000, 29_000), Some((2_000, 7_000, false)));
}

#[test]
fn the_first_look_at_a_texture_is_no_new_picture() {
    let mut t = Texture::new();
    assert_eq!(t.next(1_000, 1_100), None);
    assert_eq!(t.next(2_000, 2_100), Some((1_000, 100, true)));
    // Opened again while the picture stands still.
    t.opening = 2;
    assert_eq!(t.next(3_000, 3_100), None);
    assert_eq!(t.next(4_000, 4_100), Some((1_000, 100, true)));
}
