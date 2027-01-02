//! Where the words of a text stand: as large as they may be, inside of their box, and not on an edge
//! between two screens where that can be done without harm.

use std::ops::Range;
use wall_core::{Across, Down};

/// One size after the other is tried, each this much of the one before.
const STEP: f32 = 0.97;
/// So many sizes at most: from five times the height of the wall down to the least.
const SIZES: i32 = 200;
/// Smaller letters nobody reads.
const LEAST: f32 = 4.0;
/// Rows are made even when there are at most this many. In a longer text only the last one is short.
const EVEN: usize = 4;
/// Letters get this much smaller at most to keep off the gaps. A word on an edge is better than that.
const SMALLER: f32 = 0.75;
/// So many lengths of a row are tried to keep it off the gaps, each a word less than the one before.
const LENGTHS: usize = 5;
/// Beside a gap there is no more room between two words than this, in sizes of the letters.
const HOLE: f32 = 0.7;
/// A word goes this far at most, in sizes of the letters.
const FAR: f32 = 1.5;
/// So many words more or less than usual may stand before a gap.
const NEAR: usize = 2;
/// How gladly words stay together, against staying where they are.
const TOGETHER: f32 = 4.0;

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
    /// From and to, from left to right: where letters should not be.
    pub gaps: Vec<[f32; 2]>,
    pub size: f32,
    /// From one line to the next, in sizes of the letters.
    pub line: f32,
    /// So far the letters reach over their ink on each side.
    pub outline: f32,
    pub across: Across,
    pub down: Down,
    /// Nothing but this counts: the letters have this size and go beyond the frame when they have to.
    pub firm: bool,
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
    let fields = frame.fields();
    let sizes = |largest: f32, least: f32| {
        let sizes = (0..SIZES).map(move |number| largest * STEP.powi(number));
        sizes.take_while(move |size| *size >= least)
    };
    let of = |size: f32, lengths: usize| {
        let it = Try {
            size,
            lengths,
            heights,
            frame,
            fields: &fields,
        };
        it.set(lines)
    };
    if frame.firm {
        return of(frame.size, 1).map(|(set, _)| set);
    }
    let (mut best, mut on_gaps) = sizes(frame.size, LEAST).find_map(|size| of(size, 1))?;
    // The largest letters with which the fewest rows are on a gap.
    for size in sizes(best.size, best.size * SMALLER) {
        if on_gaps == 0 {
            break;
        }
        if let Some((set, number)) = of(size, LENGTHS).filter(|(_, number)| *number < on_gaps) {
            (best, on_gaps) = (set, number);
        }
    }
    Some(best)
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
    /// So many lengths of a row are tried.
    lengths: usize,
    heights: &'a Heights,
    frame: &'a Frame,
    fields: &'a [[f32; 2]],
}

impl Try<'_> {
    /// Says also how many rows have a word on a gap.
    fn set(&self, lines: &[Vec<Word>]) -> Option<(Set, usize)> {
        let wide = f32::INFINITY;
        let mut rows = Vec::new();
        for line in lines {
            let breaks = self.breaks(line, wide);
            let breaks = match breaks.len() {
                2..=EVEN if !self.frame.firm => self.even(line, breaks),
                _ => breaks,
            };
            rows.extend(breaks);
        }
        let frame = self.frame;
        let pitch = frame.line * self.size;
        let rest = pitch * (rows.len().max(1) - 1) as f32;
        let above = self.heights.above * self.size + frame.outline;
        let below = self.heights.below * self.size + frame.outline;
        let (highest, lowest) = (frame.top + above, frame.bottom - below - rest);
        if highest > lowest && !frame.firm {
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
                match frame.firm {
                    true => first,
                    false => first.clamp(highest, lowest),
                }
            }
        };
        let (mut words, mut on_gaps) = (Vec::new(), 0);
        for (number, row) in rows.iter().enumerate() {
            let line = first + pitch * number as f32;
            let starts = match self.beside(row) {
                Some(starts) => starts,
                None => {
                    on_gaps += 1;
                    self.within(row)?
                }
            };
            words.extend(starts.into_iter().map(|x| [x, line]));
        }
        let size = self.size;
        Some((Set { size, words }, on_gaps))
    }

    /// Cuts a line into rows, each as long as it can be, or a little shorter when that keeps it off the
    /// gaps. A word that is too long alone has a row too.
    fn breaks<'a>(&self, line: &'a [Word], widest: f32) -> Vec<&'a [Word]> {
        let mut rows = Vec::new();
        let mut rest = line;
        loop {
            let fits = |count: &usize| {
                let row = &rest[..*count];
                self.width(row) <= widest && self.within(row).is_some()
            };
            let most = (2..=rest.len()).take_while(fits).last();
            let most = most.unwrap_or(1).min(rest.len());
            let mut lengths = (1..=most).rev().take(self.lengths);
            let count = lengths.find(|count| self.beside(&rest[..*count]).is_some());
            let (row, others) = rest.split_at(count.unwrap_or(most));
            rows.push(row);
            rest = others;
            if rest.is_empty() {
                return rows;
            }
        }
    }

    /// As many rows, about as long as each other: a single word below a long row looks like a mistake.
    fn even<'a>(&self, line: &'a [Word], rows: Vec<&'a [Word]>) -> Vec<&'a [Word]> {
        let on_gaps =
            |rows: &[&[Word]]| (rows.iter().filter(|row| self.beside(row).is_none())).count();
        let most = (rows.len(), on_gaps(&rows));
        let mut best = rows;
        let (mut low, mut high) = (0.0, self.width(line));
        for _ in 0..12 {
            let middle = (low + high) / 2.0;
            let rows = self.breaks(line, middle);
            if rows.len() <= most.0 && on_gaps(&rows) <= most.1 {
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

    /// Where the words of a row start, whatever the gaps are. `None` when it is too long.
    fn within(&self, row: &[Word]) -> Option<Vec<f32>> {
        let (starts, inks) = self.usual(row);
        let all = [self.frame.left, self.frame.right];
        if self.frame.firm {
            return (self.width(row) <= all[1] - all[0]).then_some(starts);
        }
        let (_, moves) = self.moves(&[all], &inks, &[0, row.len()])?;
        Some(moved(&starts, &moves))
    }

    /// Where the words of a row start. Where a gap would go through a word, some stay before it and the
    /// others go behind it, near to each other. `None` when that is not possible.
    fn beside(&self, row: &[Word]) -> Option<Vec<f32>> {
        let (starts, inks) = self.usual(row);
        if self.frame.firm {
            return Some(starts);
        }
        // So many words stand before each gap when nothing moves.
        let mut ways = vec![vec![0]];
        for two in self.fields.windows(2) {
            let middle = two[0][1] + two[1][0];
            let usual = inks.partition_point(|[from, to]| middle.total_cmp(&(from + to)).is_gt());
            let near = usual.saturating_sub(NEAR)..=(usual + NEAR).min(row.len());
            let longer = ways.iter().flat_map(|way| {
                let least = way[way.len() - 1];
                let ends = near.clone().filter(move |end| *end >= least);
                ends.map(|end| way.iter().copied().chain([end]).collect())
            });
            ways = longer.collect();
        }
        let ways = ways.into_iter().filter_map(|mut way| {
            way.push(row.len());
            self.moves(self.fields, &inks, &way)
        });
        let (_, moves) = ways.min_by(|a, b| a.0.total_cmp(&b.0))?;
        Some(moved(&starts, &moves))
    }

    /// Where the words of a row start and what they cover when nothing moves.
    fn usual(&self, row: &[Word]) -> (Vec<f32>, Vec<[f32; 2]>) {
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
        let inks = (starts.iter().zip(row)).map(|(start, word)| {
            let [from, to] = word.ink.map(|end| start + end * self.size);
            [from - frame.outline, to + frame.outline]
        });
        let inks = inks.collect();
        (starts, inks)
    }

    /// How far each word moves when those from one number of `way` to the next stand in one of `fields`
    /// together, and how bad that looks.
    fn moves(
        &self,
        fields: &[[f32; 2]],
        inks: &[[f32; 2]],
        way: &[usize],
    ) -> Option<(f32, Vec<f32>)> {
        struct Group {
            words: Range<usize>,
            field: usize,
            /// It may move from this to that.
            least: f32,
            most: f32,
            /// At the margin: what comes after it makes room for it.
            is_held: bool,
            by: f32,
        }
        let mut groups = Vec::new();
        for (field, two) in way.windows(2).enumerate() {
            let words = two[0]..two[1];
            if words.is_empty() {
                continue;
            }
            let [from, to] = *fields.get(field)?;
            let (least, most) = (from - inks[words.start][0], to - inks[words.end - 1][1]);
            if least > most {
                return None;
            }
            let is_held = match self.frame.across {
                Across::Left => words.start == 0,
                Across::Middle => false,
                Across::Right => words.end == inks.len(),
            };
            groups.push(Group {
                field,
                least,
                most,
                is_held,
                by: 0.0_f32.clamp(least, most),
                words,
            });
        }
        // Each in turn goes where it is best for it between the others.
        for _ in 0..30 {
            for number in 0..groups.len() {
                let before = number.checked_sub(1).map(|before| groups[before].by);
                let beside = [before, groups.get(number + 1).map(|after| after.by)];
                let beside = beside.iter().flatten();
                let (pull, count) = beside.fold((0.0, 0.0), |(pull, count), by| {
                    (pull + by * TOGETHER, count + TOGETHER)
                });
                let group = &mut groups[number];
                if !group.is_held {
                    let by = pull / (group.words.len() as f32 + count);
                    group.by = by.clamp(group.least, group.most);
                }
            }
        }
        let mut cost = 0.0;
        for group in &groups {
            if fields.len() > 1 && group.by.abs() > FAR * self.size {
                return None;
            }
            cost += group.words.len() as f32 * group.by * group.by;
        }
        for two in groups.windows(2) {
            let (one, next) = (&two[0], &two[1]);
            let wider = next.by - one.by;
            let room = inks[next.words.start][0] - inks[one.words.end - 1][1] + wider;
            let gap = fields[one.field + 1][0] - fields[one.field][1];
            if room > gap + HOLE * self.size {
                return None;
            }
            cost += TOGETHER * wider * wider;
        }
        let moves = groups.iter();
        let moves = moves.flat_map(|group| std::iter::repeat_n(group.by, group.words.len()));
        Some((cost, moves.collect()))
    }
}

fn moved(starts: &[f32], moves: &[f32]) -> Vec<f32> {
    starts.iter().zip(moves).map(|(x, by)| x + by).collect()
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
            firm: false,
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

    /// They were set elsewhere, and have to stand here as they did there.
    #[test]
    fn firm_letters_keep_their_size_and_their_rows_and_go_over_everything() {
        let firm = |right, bottom| Frame {
            firm: true,
            ..frame(right, bottom)
        };
        let words_of = |lines: &[Vec<Word>], frame: &Frame| {
            let set = set(lines, &HEIGHTS, frame).unwrap();
            assert_eq!(set.size, 10.0);
            set.words
        };
        // Three go into a row, and the fourth one stays alone.
        let found = words_of(&[vec![ONE; 4]], &firm(70.0, 100.0));
        assert_eq!(
            found,
            [[0.0, 10.0], [25.0, 10.0], [50.0, 10.0], [0.0, 25.0]]
        );
        // Wherever the box begins.
        let beside = Frame {
            left: 30.0,
            ..firm(100.0, 100.0)
        };
        assert_eq!(
            words_of(&[vec![ONE; 4]], &beside),
            [[30.0, 10.0], [55.0, 10.0], [80.0, 10.0], [30.0, 25.0]]
        );
        // A row can be just as wide as its box.
        assert_eq!(
            words_of(&[vec![ONE; 2]], &firm(45.0, 100.0))[1],
            [25.0, 10.0]
        );
        // Around the middle, and from the lower edge up, rows go beyond a low box.
        let rows = vec![vec![ONE]; 3];
        for (down, first) in [
            (Down::Top, 10.0),
            (Down::Middle, 10.0 - 15.0 + 4.0),
            (Down::Bottom, 20.0 - 2.0 - 30.0),
        ] {
            let frame = Frame {
                down,
                ..firm(70.0, 20.0)
            };
            let found = words_of(&rows, &frame);
            let wanted = [first, first + 15.0, first + 30.0].map(|y| [0.0, y]);
            assert_eq!(found, wanted, "{down:?}");
        }
        // Nothing moves for an edge between two screens.
        let gaps = Frame {
            gaps: vec![[5.0, 15.0]],
            ..firm(100.0, 100.0)
        };
        assert_eq!(words_of(&[vec![ONE]], &gaps), [[0.0, 10.0]]);
    }

    /// Every word, from its first to its last point.
    fn ends(set: &Set, line: &[Word]) -> Vec<[f32; 2]> {
        (set.words.iter().zip(line))
            .map(|([x, _], word)| word.ink.map(|end| x + end * set.size))
            .collect()
    }

    #[test]
    fn hardly_a_word_stands_on_an_edge_between_two_screens() {
        let line = words(&[2.0, 5.0, 1.0, 3.0, 4.0, 2.0]);
        let mut on_edges = 0;
        for across in [Across::Left, Across::Middle, Across::Right] {
            for begin in 0..290 {
                let begin = begin as f32;
                let frame = Frame {
                    gaps: vec![[begin, begin + 10.0], [begin + 100.0, begin + 110.0]],
                    across,
                    ..frame(300.0, 100.0)
                };
                let set = set(std::slice::from_ref(&line), &HEIGHTS, &frame).unwrap();
                let ends = ends(&set, &line);
                assert!(ends[0][0] >= -1e-3 && ends[5][1] <= 300.0 + 1e-3);
                let is_free = |[from, to]: &[f32; 2]| {
                    let mut gaps = frame.gaps.iter();
                    gaps.all(|[begin, end]| *to <= begin + 1e-3 || *from >= end - 1e-3)
                };
                if !ends.iter().all(is_free) {
                    on_edges += 1;
                    // Nothing else changes when that does not help.
                    let gaps = Vec::new();
                    let usual = Frame { gaps, ..frame };
                    let usual = super::set(std::slice::from_ref(&line), &HEIGHTS, &usual);
                    assert_eq!(Some(set), usual);
                }
            }
        }
        // Of 870: in the middle of the long words, and near to the margin.
        assert!(on_edges < 120, "{on_edges}");
    }

    #[test]
    fn a_long_text_over_the_whole_wall_keeps_off_its_edges() {
        let heights = Heights {
            space: 0.2,
            ..HEIGHTS
        };
        let (mut rows, mut on_edges) = (0, 0);
        for count in (8..100).step_by(4) {
            // As long as the words of a verse.
            let widths = (0..count).map(|number| [0.8, 2.1, 1.3, 2.9, 0.4, 1.7, 1.1][number % 7]);
            let line = words(&widths.collect::<Vec<_>>());
            let frame = Frame {
                gaps: vec![[848.0, 872.0], [1708.0, 1732.0]],
                size: 90.0,
                across: Across::Middle,
                ..frame(2580.0, 360.0)
            };
            let set = set(std::slice::from_ref(&line), &heights, &frame).unwrap();
            let inks = ends(&set, &line);
            let on_edge = inks.iter().zip(&set.words).filter(|(ink, _)| {
                let mut gaps = frame.gaps.iter();
                gaps.any(|[begin, end]| ink[1] > begin + 1e-2 && ink[0] < end - 1e-2)
            });
            let mut of_edges: Vec<f32> = on_edge.map(|(_, [_, y])| *y).collect();
            of_edges.dedup();
            on_edges += of_edges.len();
            let mut lines: Vec<f32> = set.words.iter().map(|[_, y]| *y).collect();
            lines.dedup();
            rows += lines.len();
        }
        assert!(rows > 60 && on_edges == 0, "{on_edges} of {rows}");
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
        // Only the word behind the edge moves, not the one at the margin.
        assert_eq!(starts(&gap(25.5)), [0.0, 29.5]);
        // There is no room before it: all go behind it.
        assert_eq!(starts(&gap(10.0)), [14.0, 39.0]);
        // In the middle the words move together, and only as far as they must.
        let middle = Frame {
            across: Across::Middle,
            ..gap(48.0)
        };
        assert_eq!(starts(&middle), [27.5, 52.5]);
        let middle = Frame {
            gaps: vec![[44.0, 48.0]],
            ..middle
        };
        let [first, second] = starts(&middle);
        assert!(first == 24.0 && (second - 49.7).abs() < 1e-3, "{second}");
    }

    /// Of letters of 10 points, in two fields of a wide box.
    fn moves_of(
        across: Across,
        fields: [[f32; 2]; 2],
        inks: &[[f32; 2]],
        way: [usize; 3],
    ) -> Option<(f32, Vec<f32>)> {
        let frame = Frame {
            across,
            ..frame(300.0, 100.0)
        };
        let it = Try {
            size: 10.0,
            lengths: 1,
            heights: &HEIGHTS,
            frame: &frame,
            fields: &fields,
        };
        it.moves(&fields, inks, &way)
    }

    fn moves(fields: [[f32; 2]; 2], inks: &[[f32; 2]], way: [usize; 3]) -> Option<(f32, Vec<f32>)> {
        moves_of(Across::Middle, fields, inks, way)
    }

    #[test]
    fn each_move_and_each_wider_room_has_its_price() {
        // The third word has to go 4 points, and the two before it go a part of the way.
        let inks = [[0.0, 5.0], [8.0, 20.0], [30.0, 50.0]];
        let (cost, by) = moves([[0.0, 24.0], [34.0, 100.0]], &inks, [0, 2, 3]).unwrap();
        let with = TOGETHER * 4.0 / (2.0 + TOGETHER);
        assert!(
            (by[0] - with).abs() < 1e-3 && by[0] == by[1] && by[2] == 4.0,
            "{by:?}"
        );
        let wanted = 2.0 * with.powi(2) + 16.0 + TOGETHER * (4.0 - with).powi(2);
        assert!((cost - wanted).abs() < 1e-3, "{cost}, not {wanted}");
        // At the margin they stay where they are.
        let held = moves_of(Across::Left, [[0.0, 24.0], [34.0, 100.0]], &inks, [0, 2, 3]);
        assert_eq!(held, Some((16.0 + TOGETHER * 16.0, vec![0.0, 0.0, 4.0])));
    }

    #[test]
    fn as_far_as_a_word_may_go_and_as_wide_as_a_hole_may_be_is_still_good() {
        let inks = [[0.0, 20.0], [30.0, 50.0]];
        let far = 30.0 + FAR * 10.0;
        let to = |from: f32| moves([[0.0, 24.0], [from, 100.0]], &inks, [0, 1, 2]);
        assert_eq!(to(far).unwrap().1[1], FAR * 10.0);
        assert_eq!(to(far + 0.1), None);

        let apart = |from: f32| {
            let inks = [[0.0, 20.0], [from, 60.0]];
            moves([[0.0, 24.0], [34.0, 100.0]], &inks, [0, 1, 2])
        };
        let widest = 20.0 + 10.0 + HOLE * 10.0;
        assert_eq!(apart(widest), Some((0.0, vec![0.0, 0.0])));
        assert_eq!(apart(widest + 0.1), None);
    }

    #[test]
    fn a_word_goes_before_a_gap_where_usually_none_is() {
        // From 27 to 33 and from 38 to 58: the second one stays at the margin, and behind the gap there
        // is no room for both.
        let frame = Frame {
            gaps: vec![[26.0, 32.0]],
            across: Across::Right,
            ..frame(58.0, 100.0)
        };
        let it = Try {
            size: 10.0,
            lengths: 1,
            heights: &HEIGHTS,
            frame: &frame,
            fields: &frame.fields(),
        };
        assert_eq!(it.beside(&words(&[0.6, 2.0])), Some(vec![20.0, 38.0]));
    }

    #[test]
    fn words_stay_together_rather_than_one_going_far() {
        // Two words from 27.5 to 72.5. Both could go 8.5 to the left, or the second one 12 to the right.
        let frame = Frame {
            gaps: vec![[64.0, 64.5]],
            across: Across::Middle,
            ..frame(100.0, 100.0)
        };
        let set = set(&[vec![ONE, ONE]], &HEIGHTS, &frame).unwrap();
        assert_eq!([set.words[0][0], set.words[1][0]], [19.0, 44.0]);
    }

    /// Three words of 50, 30 and 60 points in a box with an edge at 100.
    fn beside_an_edge(across: Across, size: f32) -> (Set, Vec<[f32; 2]>) {
        let line = words(&[5.0, 3.0, 6.0]);
        let frame = Frame {
            gaps: vec![[95.0, 105.0]],
            size,
            across,
            ..frame(300.0, 100.0)
        };
        let set = set(std::slice::from_ref(&line), &HEIGHTS, &frame).unwrap();
        let ends = ends(&set, &line);
        (set, ends)
    }

    #[test]
    fn there_is_no_hole_beside_an_edge() {
        for across in [Across::Left, Across::Middle, Across::Right] {
            for size in [6.0, 8.0, 10.0, 12.0, 14.0] {
                let (set, ends) = beside_an_edge(across, size);
                assert!(set.size >= 0.75 * size - 1e-3, "{across:?} {size}: {set:?}");
                for two in ends.windows(2) {
                    let room = two[1][0] - two[0][1];
                    let most = 10.0 + 0.7 * set.size + 1e-3;
                    assert!(room <= most, "{across:?} {size}: {ends:?}");
                }
            }
        }
    }

    #[test]
    fn a_word_that_cannot_keep_off_an_edge_stays_as_it_is() {
        // It is longer than what is free on both sides.
        let frame = Frame {
            gaps: vec![[70.0, 74.0]],
            across: Across::Middle,
            ..frame(100.0, 100.0)
        };
        let set_of = |width| set(&[words(&[width])], &HEIGHTS, &frame).unwrap();
        let long = set_of(10.0);
        assert_eq!((long.size, long.words), (10.0, vec![[0.0, 10.0]]));
        // A little smaller is enough for this one.
        let shorter = set_of(8.0);
        assert!((7.75..=8.0).contains(&shorter.size), "{shorter:?}");
        let [from, _] = shorter.words[0];
        assert!(from + 8.0 * shorter.size <= 70.0 + 1e-3);
    }

    #[test]
    fn a_word_in_the_middle_of_an_edge_goes_beside_it() {
        let frame = Frame {
            gaps: vec![[48.0, 52.0]],
            across: Across::Middle,
            ..frame(100.0, 100.0)
        };
        let set = set(&[vec![ONE]], &HEIGHTS, &frame).unwrap();
        assert_eq!(set.words, [[52.0, 10.0]]);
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
    fn a_gap_at_the_margin_leaves_no_field_beside_it() {
        let gaps = vec![[0.0, 5.0], [40.0, 45.0], [95.0, 100.0]];
        let frame = Frame {
            gaps,
            ..frame(100.0, 100.0)
        };
        assert_eq!(frame.fields(), [[5.0, 40.0], [45.0, 95.0]]);
    }

    #[test]
    fn the_largest_and_the_smallest_letters_are_tried() {
        let of = |size: f32, right: f32, bottom: f32| {
            let frame = Frame {
                size,
                ..frame(right, bottom)
            };
            set(&[vec![ONE]], &HEIGHTS, &frame).map(|set| set.size)
        };
        assert_eq!(of(LEAST, 8.0, 360.0), Some(LEAST));
        assert_eq!(of(LEAST, 7.9, 360.0), None);
        // A style with letters that are much too large for the wall.
        let size = of(1500.0, 2580.0, 10.0).unwrap();
        assert!((8.0..=8.34).contains(&size), "{size}");
    }

    #[test]
    fn nothing_to_write_is_nothing() {
        let none = set(&[], &HEIGHTS, &frame(100.0, 100.0)).unwrap();
        assert!(none.words.is_empty());
    }
}
