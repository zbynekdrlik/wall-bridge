//! The frozen picture after an Arena crash (#48), between the scene watch, the page and the
//! output workers.

use wb_core::freeze::{Start, Word};
use wb_service::freeze::Board;

#[test]
fn the_outputs_of_one_sender_know_of_each_other_by_its_texture() {
    let b = Board::default();
    assert!(!b.plays(0));
    b.set_playing(2, Some(7));
    assert!(b.plays(7));
    assert!(!b.plays(8));
    assert!(!b.plays(0));
    b.set_playing(2, None);
    assert!(!b.plays(7));
}

#[test]
fn the_last_word_and_the_presses_are_kept() {
    let b = Board::default();
    assert_eq!((b.word(), b.watched(), b.live_asked()), (None, false, 0));
    for looked_ms in [5, 9] {
        let w = Word {
            looked_ms,
            arena: None,
            start: Start::Pending,
        };
        b.say(w);
        assert_eq!(b.word(), Some(w));
    }
    b.watching();
    b.show_live();
    assert_eq!((b.watched(), b.live_asked()), (true, 1));
}
