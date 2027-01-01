//! Where the words of a text stand: as large as they may be, inside of their box, and never on an
//! edge between two screens.

use std::ops::Range;
use wall_core::{Across, Down};

/// One size after the other is tried, each this much of the one before.
const STEP: f32 = 0.97;
/// Smaller letters nobody reads.
const LEAST: f32 = 4.0;
/// Rows are made even when there are at most this many. In a longer text only the last one is short.
const EVEN: usize = 4;

/// The widths of a word, in sizes of the letters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Word {
    /// From its start to where the next thing may begin.
    pub width: f32,
    /// Where the first and the last point of it are, from its start.
    pub ink: [f32; 2],
}

/// The heights of a font, in sizes of the letters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Heights {
    pub capital: f32,
    /// From the line up to the highest accent, and down to the lowest tail.
    pub above: f32,
    pub below: f32,
    /// The room between two words.
    pub space: f32,
}

/// Where a text may be, and how it is set there.
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    /// From and to, from left to right: no point of a letter lies in one of these.
    pub gaps: Vec<[f32; 2]>,
    pub size: f32,
    /// From one line to the next, in sizes of the letters.
    pub line: f32,
    /// So far the letters reach over their ink on each side.
    pub outline: f32,
    pub across: Across,
    pub down: Down,
}

/// How a text stands.
#[derive(Debug, Clone, PartialEq)]
pub struct Set {
    pub size: f32,
    /// Where each word starts: from the left, and the line that it stands on.
    pub words: Vec<[f32; 2]>,
}

/// Sets the words of some lines. A line that is too long goes on in the next row. `None` when they do
/// not even fit with the smallest letters.
pub fn set(lines: &[Vec<Word>], heights: &Heights, frame: &Frame) -> Option<Set> {
    let mut size = frame.size;
    while size >= LEAST {
        let try_it = Try {
            size,
            heights,
            frame,
            fields: frame.fields(),
        };
        if let Some(set) = try_it.set(lines) {
            return Some(set);
        }
        size *= STEP;
    }
    None
}

impl Frame {
    /// The free parts between the gaps, from left to right.
    fn fields(&self) -> Vec<[f32; 2]> {
        let mut from = self.left;
        let mut fields = Vec::new();
        for [begin, end] in &self.gaps {
            fields.push([from, begin.min(self.right)]);
            from = from.max(*end);
        }
        fields.push([from, self.right]);
        fields.retain(|[from, to]| from < to);
        fields
    }
}

/// One size that is tried.
struct Try<'a> {
    size: f32,
    heights: &'a Heights,
    frame: &'a Frame,
    fields: Vec<[f32; 2]>,
}

impl Try<'_> {
    fn set(&self, lines: &[Vec<Word>]) -> Option<Set> {
        let wide = f32::INFINITY;
        let mut rows = Vec::new();
        for line in lines {
            let breaks = self.breaks(line, wide);
            let breaks = match breaks.len() {
                2..=EVEN => self.even(line, breaks),
                _ => breaks,
            };
            rows.extend(breaks.into_iter().map(|row| &line[row]));
        }
        let frame = self.frame;
        let pitch = frame.line * self.size;
        let rest = pitch * (rows.len().max(1) - 1) as f32;
        let above = self.heights.above * self.size + frame.outline;
        let below = self.heights.below * self.size + frame.outline;
        let (highest, lowest) = (frame.top + above, frame.bottom - below - rest);
        if highest > lowest {
            return None;
        }
        // The line of the first row.
        let first = match frame.down {
            Down::Top => highest,
            Down::Bottom => lowest,
            // Accents and tails do not count: they would move the line up and down.
            Down::Middle => {
                let middle = (frame.top + frame.bottom) / 2.0;
                let first = middle - rest / 2.0 + self.heights.capital * self.size / 2.0;
                first.clamp(highest, lowest)
            }
        };
        let mut words = Vec::new();
        for (number, row) in rows.iter().enumerate() {
            let line = first + pitch * number as f32;
            words.extend(self.row(row)?.into_iter().map(|x| [x, line]));
        }
        Some(Set {
            size: self.size,
            words,
        })
    }

    /// Cuts a line into rows, each as long as it can be. A word that is too long alone has a row too.
    fn breaks(&self, line: &[Word], widest: f32) -> Vec<Range<usize>> {
        let fits = |row: &[Word]| self.width(row) <= widest && self.row(row).is_some();
        let mut rows = Vec::new();
        let mut start = 0;
        for end in 2..=line.len() {
            let row = &line[start..end];
            if row.len() > 1 && !fits(row) {
                rows.push(start..end - 1);
                start = end - 1;
            }
        }
        rows.push(start..line.len());
        rows
    }

    /// As many rows, about as long as each other: a single word below a long row looks like a mistake.
    fn even(&self, line: &[Word], rows: Vec<Range<usize>>) -> Vec<Range<usize>> {
        let mut best = rows;
        let (mut low, mut high) = (0.0, self.width(line));
        for _ in 0..12 {
            let middle = (low + high) / 2.0;
            let rows = self.breaks(line, middle);
            if rows.len() <= best.len() {
                (best, high) = (rows, middle);
            } else {
                low = middle;
            }
        }
        best
    }

    /// How wide the words are beside each other.
    fn width(&self, row: &[Word]) -> f32 {
        let words: f32 = row.iter().map(|word| word.width).sum();
        (words + self.heights.space * row.len().saturating_sub(1) as f32) * self.size
    }

    /// Where the words of a row start. Those that a gap would go through make room for it, with as
    /// little moving as it takes: some stay before the gap and the others go behind it.
    fn row(&self, row: &[Word]) -> Option<Vec<f32>> {
        let frame = self.frame;
        let free = frame.right - frame.left - self.width(row);
        let mut x = frame.left
            + match frame.across {
                Across::Left => 0.0,
                Across::Middle => free / 2.0,
                Across::Right => free,
            };
        let starts = row.iter().map(|word| {
            let start = x;
            x += (word.width + self.heights.space) * self.size;
            start
        });
        let starts: Vec<f32> = starts.collect();
        // How far some words have to move into a field.
        let moved = |words: Range<usize>, [from, to]: [f32; 2]| {
            let (first, last) = (words.start, words.end - 1);
            let begin = starts[first] + row[first].ink[0] * self.size - frame.outline;
            let end = starts[last] + row[last].ink[1] * self.size + frame.outline;
            let (least, most) = (from - begin, to - end);
            (least <= most).then(|| 0.0_f32.clamp(least, most))
        };
        // The best way to put the first words into the fields so far: what it costs, and how far each
        // word moves.
        let mut ways: Vec<Option<(f32, Vec<f32>)>> = vec![None; row.len() + 1];
        ways[0] = Some((0.0, Vec::new()));
        for field in &self.fields {
            let before = ways.clone();
            for (end, best) in ways.iter_mut().enumerate() {
                for (start, way) in before.iter().enumerate().take(end) {
                    let by = moved(start..end, *field);
                    let (Some((cost, moves)), Some(by)) = (way, by) else {
                        continue;
                    };
                    let cost = cost + by * by * (end - start) as f32;
                    if best.as_ref().is_none_or(|(best, _)| cost < *best) {
                        let more = std::iter::repeat_n(by, end - start);
                        *best = Some((cost, moves.iter().copied().chain(more).collect()));
                    }
                }
            }
        }
        let (_, moves) = ways.pop()??;
        Some((starts.iter().zip(moves)).map(|(x, by)| x + by).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEIGHTS: Heights = Heights {
        capital: 0.8,
        above: 1.0,
        below: 0.2,
        space: 0.5,
    };
    const ONE: Word = Word {
        width: 2.0,
        ink: [0.0, 2.0],
    };

    fn frame(right: f32, bottom: f32) -> Frame {
        Frame {
            left: 0.0,
            top: 0.0,
            right,
            bottom,
            gaps: Vec::new(),
            size: 10.0,
            line: 1.5,
            outline: 0.0,
            across: Across::Left,
            down: Down::Top,
        }
    }

    fn words(widths: &[f32]) -> Vec<Word> {
        let word = |width: &f32| Word {
            width: *width,
            ink: [0.0, *width],
        };
        widths.iter().map(word).collect()
    }

    #[test]
    fn a_short_text_has_the_size_of_its_style_and_stands_where_it_says() {
        for (across, x) in [
            (Across::Left, 0.0),
            (Across::Middle, 27.5),
            (Across::Right, 55.0),
        ] {
            for (down, y) in [
                (Down::Top, 10.0),
                (Down::Middle, 54.0),
                (Down::Bottom, 98.0),
            ] {
                let frame = Frame {
                    across,
                    down,
                    ..frame(100.0, 100.0)
                };
                let set = set(&[vec![ONE, ONE]], &HEIGHTS, &frame).unwrap();
                assert_eq!(set.size, 10.0);
                assert_eq!(set.words, [[x, y], [x + 25.0, y]], "{across:?} {down:?}");
            }
        }
    }

    #[test]
    fn a_line_that_is_too_long_goes_on_in_the_next_row_and_rows_are_even() {
        // Three go into a row; two and two look better than three and one.
        let set_of = |count| set(&[vec![ONE; count]], &HEIGHTS, &frame(70.0, 100.0)).unwrap();
        assert_eq!(
            set_of(4).words,
            [[0.0, 10.0], [25.0, 10.0], [0.0, 25.0], [25.0, 25.0]]
        );
        assert_eq!(set_of(4).size, 10.0);
        // In many rows only the last one is short.
        let lines: Vec<f32> = set_of(16).words.iter().map(|[_, y]| *y).collect();
        let last = lines[15];
        assert_eq!(lines.iter().filter(|y| **y == last).count(), 1, "{lines:?}");
    }

    #[test]
    fn a_long_word_does_not_make_the_other_rows_uneven() {
        let line = words(&[6.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0]);
        let set = set(&[line], &HEIGHTS, &frame(65.0, 100.0)).unwrap();
        let rows: Vec<f32> = set.words.iter().map(|[_, y]| *y).collect();
        assert_eq!(rows, [10.0, 25.0, 25.0, 25.0, 40.0, 40.0, 40.0]);
    }

    #[test]
    fn rows_stand_around_the_middle_and_the_outline_has_its_room() {
        let lines = vec![vec![ONE]; 3];
        for (down, first) in [
            (Down::Top, 23.0),
            (Down::Middle, 49.0),
            (Down::Bottom, 75.0),
        ] {
            let frame = Frame {
                top: 10.0,
                outline: 3.0,
                down,
                ..frame(100.0, 110.0)
            };
            let set = set(&lines, &HEIGHTS, &frame).unwrap();
            let rows = set.words.iter().map(|[_, y]| *y);
            assert_eq!(
                rows.collect::<Vec<_>>(),
                [first, first + 15.0, first + 30.0]
            );
        }
        // A letter and its accent and tail have just the room that they need.
        let set = set(&[vec![ONE]], &HEIGHTS, &frame(100.0, 12.0)).unwrap();
        assert_eq!((set.size, set.words), (10.0, vec![[0.0, 10.0]]));
    }

    #[test]
    fn a_box_may_begin_anywhere() {
        for (across, x) in [
            (Across::Left, 20.0),
            (Across::Middle, 50.0),
            (Across::Right, 80.0),
        ] {
            let frame = Frame {
                left: 20.0,
                across,
                ..frame(100.0, 100.0)
            };
            let set = set(&[vec![ONE]], &HEIGHTS, &frame).unwrap();
            assert_eq!(set.words, [[x, 10.0]], "{across:?}");
        }
    }

    #[test]
    fn lines_of_the_writer_stay_also_an_empty_one() {
        let lines = [vec![ONE], vec![], vec![ONE]];
        let set = set(&lines, &HEIGHTS, &frame(100.0, 100.0)).unwrap();
        assert_eq!(set.words, [[0.0, 10.0], [0.0, 40.0]]);
    }

    #[test]
    fn letters_get_smaller_until_all_fit() {
        // Too wide: an endless word of 20 sizes in 100 points.
        let wide = set(&[words(&[20.0])], &HEIGHTS, &frame(100.0, 100.0)).unwrap();
        assert!((4.8..=5.0).contains(&wide.size), "{}", wide.size);
        // Too high: three lines need 1.2 and two times 1.5.
        let high = set(&vec![vec![ONE]; 3], &HEIGHTS, &frame(100.0, 21.0)).unwrap();
        assert!((4.85..=5.0).contains(&high.size), "{}", high.size);
        assert_eq!(set(&[words(&[30.0])], &HEIGHTS, &frame(100.0, 100.0)), None);
        // The outline needs its room as well.
        let frame = Frame {
            outline: 10.0,
            ..frame(100.0, 100.0)
        };
        let outlined = set(&[words(&[16.0])], &HEIGHTS, &frame).unwrap();
        assert!((4.85..=5.0).contains(&outlined.size), "{}", outlined.size);
        assert!((outlined.words[0][0] - 10.0).abs() < 1e-3);
    }

    /// Every word, from its first to its last point.
    fn ends(set: &Set, line: &[Word]) -> Vec<[f32; 2]> {
        (set.words.iter().zip(line))
            .map(|([x, _], word)| word.ink.map(|end| x + end * set.size))
            .collect()
    }

    #[test]
    fn no_word_stands_on_an_edge_between_two_screens() {
        let line = words(&[2.0, 5.0, 1.0, 3.0, 4.0, 2.0]);
        for across in [Across::Left, Across::Middle, Across::Right] {
            for begin in 0..290 {
                let begin = begin as f32;
                let frame = Frame {
                    gaps: vec![[begin, begin + 10.0], [begin + 100.0, begin + 110.0]],
                    across,
                    ..frame(300.0, 100.0)
                };
                let set = set(std::slice::from_ref(&line), &HEIGHTS, &frame).unwrap();
                for [from, to] in ends(&set, &line) {
                    assert!(from >= -1e-3 && to <= 300.0 + 1e-3);
                    for [begin, end] in &frame.gaps {
                        let is_free = to <= begin + 1e-3 || from >= end - 1e-3;
                        assert!(is_free, "{across:?} {begin}: {from} to {to}");
                    }
                }
            }
        }
    }

    #[test]
    fn words_move_as_little_as_they_can_for_an_edge() {
        let gap = |begin: f32| Frame {
            gaps: vec![[begin, begin + 4.0]],
            ..frame(100.0, 100.0)
        };
        // They stand from 0 to 20 and from 25 to 45, and each keeps its place when nothing is in its way.
        let starts = |frame: &Frame| {
            let set = set(&[vec![ONE, ONE]], &HEIGHTS, frame).unwrap();
            [set.words[0][0], set.words[1][0]]
        };
        assert_eq!(starts(&gap(20.5)), [0.0, 25.0]);
        assert_eq!(starts(&gap(24.0)), [0.0, 28.0]);
        // Only the word behind the edge moves, not the one before it.
        assert_eq!(starts(&gap(30.0)), [0.0, 34.0]);
        // There is no room before it: all go behind it.
        assert_eq!(starts(&gap(10.0)), [14.0, 39.0]);
        // In the middle the shorter way counts.
        let middle = Frame {
            across: Across::Middle,
            ..gap(48.0)
        };
        assert_eq!(starts(&middle), [27.5, 52.5]);
        let middle = Frame {
            gaps: vec![[44.0, 48.0]],
            ..middle
        };
        assert_eq!(starts(&middle), [24.0, 52.5]);
    }

    #[test]
    fn many_words_move_less_gladly_than_one() {
        // Two words from 27.5 to 72.5. Both could go 8.5 to the left, or the second one 12 to the right.
        let frame = Frame {
            gaps: vec![[64.0, 64.5]],
            across: Across::Middle,
            ..frame(100.0, 100.0)
        };
        let set = set(&[vec![ONE, ONE]], &HEIGHTS, &frame).unwrap();
        assert_eq!([set.words[0][0], set.words[1][0]], [27.5, 64.5]);
    }

    #[test]
    fn a_word_in_the_middle_of_an_edge_goes_to_the_left() {
        let frame = Frame {
            gaps: vec![[48.0, 52.0]],
            across: Across::Middle,
            ..frame(100.0, 100.0)
        };
        let set = set(&[vec![ONE]], &HEIGHTS, &frame).unwrap();
        assert_eq!(set.words, [[28.0, 10.0]]);
    }

    #[test]
    fn ink_that_leans_over_its_width_counts() {
        let italic = Word {
            width: 2.0,
            ink: [-0.3, 2.4],
        };
        let set = set(&[vec![italic]], &HEIGHTS, &frame(100.0, 100.0)).unwrap();
        assert!((set.words[0][0] - 3.0).abs() < 1e-4);
    }

    #[test]
    fn nothing_to_write_is_nothing() {
        let none = set(&[], &HEIGHTS, &frame(100.0, 100.0)).unwrap();
        assert!(none.words.is_empty());
    }
}
