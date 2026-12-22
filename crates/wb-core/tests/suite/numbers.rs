//! "Show numbers on the outputs" (#40).
use wb_core::numbers::{picture, Request, Step, Turn, BACKGROUND, DIGIT, SHOW_MS};

/// The picture as text, one character for each `step` pixels.
fn drawn(number: usize, w: usize, h: usize, step: usize) -> Vec<String> {
    let p = picture(number, w, h);
    assert_eq!(p.len(), w * h * 4);
    (0..h)
        .step_by(step)
        .map(|y| {
            (0..w)
                .step_by(step)
                .map(|x| match &p[(y * w + x) * 4..][..4] {
                    c if c == DIGIT => '#',
                    c if c == BACKGROUND => '.',
                    c => panic!("colour {c:?}"),
                })
                .collect()
        })
        .collect()
}

#[test]
fn each_number_is_drawn_with_a_margin_around() {
    assert_eq!(
        drawn(1, 7, 9, 1),
        [
            ".......", "...#...", "..##...", "...#...", "...#...", "...#...", "...#...", "..###..",
            "......."
        ]
    );
    assert_eq!(
        drawn(2, 7, 9, 1),
        [
            ".......", "..###..", ".#...#.", ".....#.", "....#..", "...#...", "..#....", ".#####.",
            "......."
        ]
    );
    assert_eq!(
        drawn(3, 7, 9, 1),
        [
            ".......", ".#####.", "....#..", "...#...", "....#..", ".....#.", ".#...#.", "..###..",
            "......."
        ]
    );
    assert_eq!(
        drawn(4, 7, 9, 1),
        [
            ".......", "....#..", "...##..", "..#.#..", ".#..#..", ".#####.", "....#..", "....#..",
            "......."
        ]
    );
}

#[test]
fn a_number_grows_with_the_output_and_stays_in_the_middle() {
    // Cells of 10 px, limited by the height; 25 free pixels on the left.
    let wide = drawn(1, 100, 90, 5);
    assert_eq!(wide.len(), 18);
    assert_eq!(wide[2], ".........##.........");
    assert_eq!(wide[3], ".........##.........");
    assert_eq!(wide[14], ".......######.......");
    assert_eq!(wide[16], "....................");
    // Limited by the width: rows of 10 px from y = 65.
    let tall = drawn(4, 70, 200, 10);
    assert_eq!(tall[6], ".......");
    assert_eq!(tall[7], "....#..");
    assert_eq!(tall[11], ".#####.");
    assert_eq!(tall[13], "....#..");
    assert_eq!(tall[14], ".......");
}

#[test]
fn an_output_too_small_for_a_digit_is_plain() {
    assert_eq!(drawn(3, 4, 2, 1), ["....", "...."]);
}

fn ask(cards: &[&str]) -> Request {
    Request {
        cards: cards.iter().map(|c| c.to_string()).collect(),
        asked_ms: 1_000,
    }
}

#[test]
fn an_output_shows_the_number_of_its_card() {
    let r = ask(&["LED0002_1C", "", "LED0001_1C"]);
    assert_eq!(r.number_for("LED0002_1C", 1_000), Some(1));
    assert_eq!(r.number_for("LED0001_1C", 1_000), Some(3));
    // A preset may name a display by a part of its id.
    assert_eq!(r.number_for("LED0001", 1_000), Some(3));
    assert_eq!(r.number_for("NVS1234", 1_000), None);
    // The card drives four outputs.
    let many = ask(&["a", "b", "c", "d", "e"]);
    assert_eq!(many.number_for("d", 1_000), Some(4));
    assert_eq!(many.number_for("e", 1_000), None);
}

#[test]
fn an_old_request_counts_no_more() {
    let r = ask(&["LED0001"]);
    assert_eq!(r.number_for("LED0001", 999 + SHOW_MS), Some(1));
    assert_eq!(r.number_for("LED0001", 1_000 + SHOW_MS), None);
}

#[test]
fn a_number_is_shown_for_five_seconds_and_the_picture_returns() {
    assert_eq!(SHOW_MS, 5_000);
    let mut t = Turn::new(1_000);
    assert_eq!(t.on_vblank(1_016, false), Step::Normal);
    // The time starts when the number is there.
    assert_eq!(t.on_vblank(1_500, true), Step::Show);
    assert_eq!(t.on_vblank(1_516, false), Step::Hold);
    assert_eq!(t.on_vblank(6_499, false), Step::Hold);
    assert_eq!(t.on_vblank(6_500, false), Step::Restore);
}

#[test]
fn a_number_that_never_gets_ready_is_dropped() {
    let mut t = Turn::new(1_000);
    assert_eq!(t.on_vblank(5_999, false), Step::Normal);
    assert_eq!(t.on_vblank(6_000, true), Step::Drop);
}

#[test]
fn a_second_press_keeps_the_number_on_for_longer() {
    let mut t = Turn::new(0);
    assert_eq!(t.on_vblank(100, true), Step::Show);
    t.again(4_000);
    assert_eq!(t.on_vblank(8_999, false), Step::Hold);
    let mut late = t.clone();
    assert_eq!(late.on_vblank(9_000, false), Step::Restore);
    // The new number may be another one.
    assert_eq!(t.on_vblank(8_999, true), Step::Show);
    assert_eq!(t.on_vblank(13_998, false), Step::Hold);
    assert_eq!(t.on_vblank(13_999, false), Step::Restore);
}
