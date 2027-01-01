use spout_in::slots::{Slot, free, newest};

fn slots<const N: usize>(pictures: [u64; N]) -> [Slot; N] {
    pictures.map(|picture| Slot {
        picture,
        in_use: false,
    })
}

#[test]
fn an_empty_one_is_written_first() {
    assert_eq!(free(&slots([0, 0, 0]), 0), Some(0));
    assert_eq!(free(&slots([1, 0, 0]), 1), Some(1));
    assert_eq!(free(&slots([1, 2, 0]), 2), Some(2));
}

#[test]
fn then_the_oldest_is_written() {
    assert_eq!(free(&slots([4, 5, 3]), 5), Some(2));
    assert_eq!(free(&slots([4, 5, 6]), 6), Some(0));
}

#[test]
fn the_newest_one_is_kept_for_who_asks_next() {
    let mut three = slots([4, 5, 3]);
    three[0].in_use = true;
    three[2].in_use = true;
    assert_eq!(free(&three, 5), None);
    three[0].in_use = false;
    assert_eq!(free(&three, 5), Some(0));
}

#[test]
fn one_that_is_drawn_from_is_not_written() {
    let mut three = slots([4, 5, 3]);
    three[2].in_use = true;
    assert_eq!(free(&three, 5), Some(0));
}

#[test]
fn one_that_is_being_written_is_neither_shown_nor_written_again() {
    // 6 is on its way: 5 is still the newest whole one.
    let three = slots([4, 5, 6]);
    assert_eq!(newest(&three, 5), Some(1));
    assert_eq!(free(&three, 5), Some(0));
    // Both others are on their way.
    let three = slots([7, 5, 6]);
    assert_eq!(newest(&three, 5), Some(1));
    assert_eq!(free(&three, 5), None);
}

#[test]
fn there_is_no_newest_before_the_first() {
    assert_eq!(newest(&slots([0, 0, 0]), 0), None);
    assert_eq!(newest(&slots([1, 0, 0]), 0), None, "it is being written");
    assert_eq!(newest(&slots([1, 0, 0]), 1), Some(0));
    assert_eq!(newest(&[], 3), None);
}
