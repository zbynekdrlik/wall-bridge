//! Where a picture lies in the composition, after all that Arena does to its place. Arena counts from the
//! middle of the composition, and every effect has a frame: first the size of the clip, and after the
//! clip has come to its place the whole composition. Nothing is seen outside of it.

use crate::value::{Goes, Value};
use wall_core::{Flip, Move, Of, Place, Vignette};

/// So many points make no difference.
const NEAR: f32 = 1.5;
/// A way around a point that turns by fewer degrees is as good as straight.
const STRAIGHT: f32 = 30.0;
/// And so many when two of them come together.
const TWICE: f32 = 3.0;
/// As many degrees.
const LEVEL: f32 = 0.05;
/// A way around a point is made of so many straight parts.
const STEPS: usize = 32;

#[derive(Debug, Clone, PartialEq)]
pub struct Lay {
    /// The size of the composition.
    canvas: [f32; 2],
    frame: [f32; 2],
    /// Away from the middle of the composition.
    middle: [f32; 2],
    size: [f32; 2],
    /// In degrees, with the clock.
    turn: f32,
    flip: [bool; 2],
    /// Of its own picture: left, top, right, bottom.
    crop: [f32; 4],
    /// So many times as large as it was at the beginning. Lengths that were said before go with it.
    pub long: f32,
    /// What is beyond a frame goes.
    is_cut: bool,
    sways: Vec<Sway>,
    /// Nothing of it is seen.
    pub is_gone: bool,
    /// The slice that it was taken to, when nothing moved it after that.
    pub slice: Option<Slice>,
}

/// What a movement does to the place. All of it is beside what the place is without it.
#[derive(Debug, Clone, PartialEq)]
struct Sway {
    goes: Goes,
    /// At the beginning and at the end.
    by: [[f32; 2]; 2],
    turn: [f32; 2],
    size: [f32; 2],
}

/// Where a picture was taken to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slice {
    /// Which one of the preset.
    pub at: usize,
    pub place: Place,
    /// It was too large or went beyond, and could not be cut where the slice ends.
    pub is_over: bool,
}

/// What a Transform of Arena says.
#[derive(Debug, Clone, PartialEq)]
pub struct Shift {
    pub by: [Value; 2],
    /// So many times as large.
    pub size: Value,
    /// And its two sides besides.
    pub sides: [Value; 2],
    pub turn: Value,
    /// Added before it turns.
    pub anchor: [Value; 2],
}

impl Default for Shift {
    fn default() -> Shift {
        let [nothing, one] = [Value::of(0.0), Value::of(1.0)];
        Shift {
            by: [nothing.clone(), nothing.clone()],
            size: one.clone(),
            sides: [one.clone(), one],
            turn: nothing.clone(),
            anchor: [nothing.clone(), nothing],
        }
    }
}

/// The same at one moment.
#[derive(Clone, Copy)]
struct Still {
    by: [f32; 2],
    size: f32,
    sides: [f32; 2],
    turn: f32,
    anchor: [f32; 2],
}

impl Shift {
    fn all(&self) -> [&Value; 8] {
        let ([x, y], [wide, high]) = (&self.by, &self.sides);
        let [left, top] = &self.anchor;
        [x, y, &self.size, wide, high, &self.turn, left, top]
    }

    /// Where each of them is when `at` says so for the one that moves.
    fn still(&self, at: impl Fn(usize, &Value) -> f32) -> Still {
        let all = self.all();
        let at = |index: usize| at(index, all[index]);
        Still {
            by: [at(0), at(1)],
            size: at(2),
            sides: [at(3), at(4)],
            turn: at(5),
            anchor: [at(6), at(7)],
        }
    }
}

/// A number of a Transform when nothing of it moves. One that only begins without a size is as large as it
/// gets.
fn rest(index: usize, value: &Value) -> f32 {
    match index {
        2..=4 if value.rest() == 0.0 => value.ends()[1],
        _ => value.rest(),
    }
}

impl Still {
    fn scale(&self) -> [f32; 2] {
        self.sides.map(|side| side * self.size)
    }

    fn to(&self, point: [f32; 2]) -> [f32; 2] {
        let point = pairs(point, self.scale(), |side, by| side * by);
        let point = turned(pairs(point, self.anchor, |side, by| side + by), self.turn);
        pairs(point, self.by, |side, by| side + by)
    }
}

fn turned([x, y]: [f32; 2], degrees: f32) -> [f32; 2] {
    let (sin, cos) = degrees.to_radians().sin_cos();
    [x * cos - y * sin, x * sin + y * cos]
}

fn pairs(one: [f32; 2], other: [f32; 2], by: impl Fn(f32, f32) -> f32) -> [f32; 2] {
    [by(one[0], other[0]), by(one[1], other[1])]
}

/// How many quarters it is turned by, when it is no other turn.
fn quarters(turn: f32) -> Option<usize> {
    let quarters = (turn / 90.0).round();
    let is_it = (..LEVEL).contains(&(turn - quarters * 90.0).abs());
    is_it.then_some(quarters.rem_euclid(4.0) as usize)
}

/// Left, top, right and bottom of a box of this size around the middle.
fn around([width, height]: [f32; 2]) -> [f32; 4] {
    [-width / 2.0, -height / 2.0, width / 2.0, height / 2.0]
}

impl Lay {
    /// In the middle, as large as it is. It may lie beside the middle of its clip, as letters do.
    pub fn new(size: [f32; 2], beside: [f32; 2], frame: [f32; 2], canvas: [f32; 2]) -> Lay {
        Lay {
            canvas,
            frame,
            middle: beside,
            size,
            turn: 0.0,
            flip: [false; 2],
            crop: [0.0; 4],
            long: 1.0,
            is_cut: true,
            sways: Vec::new(),
            is_gone: false,
            slice: None,
        }
    }

    /// A box with letters in it. They are not cut: what is beyond a frame is only the empty rest of the box.
    pub fn letters(size: [f32; 2], beside: [f32; 2], frame: [f32; 2], canvas: [f32; 2]) -> Lay {
        Lay {
            is_cut: false,
            ..Lay::new(size, beside, frame, canvas)
        }
    }

    /// From here on the whole composition is the frame.
    pub fn open(&mut self) {
        self.frame = self.canvas;
    }

    pub fn frame(&self) -> [f32; 2] {
        self.frame
    }

    /// Says what could not be done as Arena does it.
    pub fn shift(&mut self, shift: &Shift) -> Option<&'static str> {
        let base = shift.still(rest);
        let does_nothing = |value: &Value, index: usize| {
            let usual = if (2..=4).contains(&index) { 1.0 } else { 0.0 };
            value.goes.is_none() && value.now == usual
        };
        let all = shift.all();
        if (0..all.len()).all(|index| does_nothing(all[index], index)) {
            return None;
        }
        let mut trouble = self.cut_by_its_frame().err();
        self.slice = None;
        let scale = base.scale();
        if !scale.iter().all(|side| (1e-3..).contains(&side.abs())) {
            self.is_gone = true;
            return None;
        }
        for side in [0, 1] {
            if scale[side].is_sign_negative() {
                self.mirror(side);
            }
        }
        let base = Still {
            size: base.size.abs(),
            sides: base.sides.map(f32::abs),
            ..base
        };
        let scale = base.scale();
        let from = self.middle;
        self.middle = base.to(from);
        for sway in &mut self.sways {
            let to = |by| turned(pairs(by, scale, |side, by| side * by), base.turn);
            sway.by = sway.by.map(to);
        }
        for (index, value) in all.into_iter().enumerate() {
            let Some(goes) = &value.goes else {
                continue;
            };
            let at = |to: f32| {
                shift.still(|other, value| match other {
                    _ if other == index => to,
                    2..=4 => rest(other, value).abs(),
                    _ => rest(other, value),
                })
            };
            let ends = value.ends().map(at);
            let away = |still: &Still| pairs(still.to(from), self.middle, |to, is| to - is);
            let sway = Sway {
                goes: goes.clone(),
                by: [away(&ends[0]), away(&ends[1])],
                turn: [0, 1].map(|end| ends[end].turn - base.turn),
                size: [0, 1].map(|end| {
                    let [wide, high] = pairs(ends[end].scale(), scale, |to, is| (to / is).abs());
                    (wide * high).sqrt()
                }),
            };
            let pivot = pairs(from, scale, |side, by| side * by);
            let pivot = pairs(pivot, base.anchor, |side, by| side + by);
            let far = pivot[0].hypot(pivot[1]);
            let turns = (sway.turn[1] - sway.turn[0]).abs();
            if index == 5 && (NEAR..).contains(&far) && (STRAIGHT..).contains(&turns) {
                self.around_a_point(pivot, &value.ends(), base.by, goes);
                let by = [[0.0; 2]; 2];
                self.sways.push(Sway { by, ..sway });
            } else {
                self.sways.push(sway);
            }
        }
        match quarters(self.turn) {
            Some(quarter) => {
                let scale = match quarter % 2 {
                    0 => scale,
                    _ => [scale[1], scale[0]],
                };
                self.size = pairs(self.size, scale, |side, by| side * by);
            }
            None => {
                let by = (scale[0] * scale[1]).sqrt();
                if (0.02 * by..).contains(&(scale[0] - scale[1]).abs()) {
                    trouble = Some("je skosený, prevzatý je rovno");
                }
                self.size = self.size.map(|side| side * by);
            }
        }
        self.long *= (scale[0] * scale[1]).sqrt();
        self.turn += base.turn;
        trouble
    }

    /// It goes around a point far from its own middle, which is no straight way.
    fn around_a_point(&mut self, pivot: [f32; 2], ends: &[f32; 2], by: [f32; 2], goes: &Goes) {
        let steps: Vec<(f32, [f32; 2])> = (0..=STEPS)
            .map(|step| {
                let time = step as f32 / STEPS as f32;
                let turn = ends[0] + (ends[1] - ends[0]) * goes.way(time);
                let point = pairs(turned(pivot, turn), by, |side, by| side + by);
                (time, pairs(point, self.middle, |to, is| to - is))
            })
            .collect();
        for side in [0, 1] {
            let all = steps.iter().map(|(_, by)| by[side]);
            let least = all.clone().fold(f32::INFINITY, f32::min);
            let most = all.fold(f32::NEG_INFINITY, f32::max);
            if !(NEAR..).contains(&(most - least)) {
                continue;
            }
            let way = |by: f32| ((by - least) / (most - least)).clamp(0.0, 1.0);
            let path = steps.iter().map(|(time, by)| [*time, way(by[side])]);
            let at = |to: f32| if side == 0 { [to, 0.0] } else { [0.0, to] };
            self.sways.push(Sway {
                goes: goes.along(path.collect()),
                by: [at(least), at(most)],
                turn: [0.0; 2],
                size: [1.0; 2],
            });
        }
    }

    /// As in a mirror that stands in the middle of the frame: 0 is across, 1 is down.
    pub fn mirror(&mut self, side: usize) {
        self.middle[side] = -self.middle[side];
        self.turn = -self.turn;
        self.flip[side] = !self.flip[side];
        for sway in &mut self.sways {
            sway.by.iter_mut().for_each(|by| by[side] = -by[side]);
            sway.turn = sway.turn.map(|turn| -turn);
        }
        self.slice = None;
    }

    /// What is right of a line, and the same as in a mirror left of it. The line is in parts of the width of the
    /// frame, and not beyond its middle. Beside it both show the same, so one goes a point below the other.
    pub fn folded(mut self, at: f32) -> Result<[Lay; 2], &'static str> {
        let [width, height] = self.frame;
        let line = (at - 0.5) * width;
        let [left, top, right, bottom] = around([width, height]);
        let mut other = self.clone();
        other.mirror(0);
        other.middle[0] += 2.0 * line;
        other.cut([left, top, line + 1.0, bottom])?;
        self.slice = None;
        self.cut([line, top, right, bottom])?;
        Ok([other, self])
    }

    /// The box that it never leaves, from the middle of the composition.
    fn reach(&self) -> [f32; 4] {
        let most = |of: fn(&Sway) -> [f32; 2]| -> f32 {
            let all = self.sways.iter().map(|one| of(one)[0].max(of(one)[1]));
            all.product()
        };
        let size = most(|one| one.size);
        let does_turn = self.sways.iter().any(|one| one.turn != [0.0; 2]);
        let size = self.size.map(|side| side * size.max(1e-3));
        let [wide, high] = if does_turn {
            [size[0].hypot(size[1]); 2]
        } else {
            let (sin, cos) = self.turn.to_radians().sin_cos();
            let [sin, cos] = [sin.abs(), cos.abs()];
            [size[0] * cos + size[1] * sin, size[0] * sin + size[1] * cos]
        };
        let mut reach = around([wide, high]);
        for side in [0, 1] {
            reach[side] += self.middle[side];
            reach[side + 2] += self.middle[side];
            for sway in &self.sways {
                let ends = [sway.by[0][side], sway.by[1][side]];
                reach[side] += ends[0].min(ends[1]).min(0.0);
                reach[side + 2] += ends[0].max(ends[1]).max(0.0);
            }
        }
        reach
    }

    /// Nothing of it is left beyond its frame.
    pub fn cut_by_its_frame(&mut self) -> Result<(), &'static str> {
        self.cut(around(self.frame))
    }

    /// Only what is in this box is left: left, top, right, bottom from the middle of the composition.
    pub fn cut(&mut self, to: [f32; 4]) -> Result<(), &'static str> {
        let reach = self.reach();
        let is_in = |side: usize| reach[side] >= to[side] - NEAR;
        let ends_in = |side: usize| reach[side + 2] <= to[side + 2] + NEAR;
        if (0..2).all(|side| is_in(side) && ends_in(side)) {
            return Ok(());
        }
        let is_beside = |side: usize| reach[side] >= to[side + 2] || reach[side + 2] <= to[side];
        if is_beside(0) || is_beside(1) {
            self.is_gone = true;
            return Ok(());
        }
        if !self.is_cut {
            return Ok(());
        }
        let quarter = quarters(self.turn).filter(|_| self.sways.is_empty());
        let Some(quarter) = quarter else {
            return Err("presahuje svoj výrez a v ňom sa hýbe alebo je otočený");
        };
        let sides = [reach[2] - reach[0], reach[3] - reach[1]];
        let rest = [
            1.0 - self.crop[0] - self.crop[2],
            1.0 - self.crop[1] - self.crop[3],
        ];
        let mut left = reach;
        for (side, end) in left.iter_mut().enumerate() {
            let is_first = side < 2;
            let gone = match is_first {
                true => (to[side] - *end).max(0.0),
                false => (*end - to[side]).max(0.0),
            };
            *end += if is_first { gone } else { -gone };
            // Which side of its own picture that is.
            let mut own = (side + 4 - quarter) % 4;
            if self.flip[own % 2] {
                own = (own + 2) % 4;
            }
            self.crop[own] += gone / sides[side % 2] * rest[own % 2];
        }
        self.middle = [(left[0] + left[2]) / 2.0, (left[1] + left[3]) / 2.0];
        let size = [left[2] - left[0], left[3] - left[1]];
        self.size = match quarter % 2 {
            0 => size,
            _ => [size[1], size[0]],
        };
        Ok(())
    }

    /// Takes it, with its frame around it, to a slice, and cuts it there.
    pub fn onto(&mut self, at: usize, slice: &Place, scaling: u32) -> Option<&'static str> {
        let mut trouble = self.cut_by_its_frame().err();
        let by = pairs([slice.width, slice.height], self.frame, |side, all| {
            side / all
        });
        let by = match scaling {
            1 => Some([by[0].min(by[1]); 2]),
            2 => Some([by[0].max(by[1]); 2]),
            3 => Some(by),
            _ => None,
        };
        let middle = [
            slice.left + (slice.width - self.canvas[0]) / 2.0,
            slice.top + (slice.height - self.canvas[1]) / 2.0,
        ];
        if let Some(sides) = by {
            let shift = Shift {
                by: middle.map(Value::of),
                sides: sides.map(Value::of),
                ..Shift::default()
            };
            trouble = self.shift(&shift).or(trouble);
        }
        let [width, height] = [slice.width, slice.height];
        let [left, top] = [middle[0] - width / 2.0, middle[1] - height / 2.0];
        let is_over = self.cut([left, top, left + width, top + height]).is_err();
        self.frame = self.canvas;
        self.slice = Some(Slice {
            at,
            place: *slice,
            is_over,
        });
        trouble
    }

    /// Left, top, width and height in the composition, and the turn around its middle.
    pub fn place(&self) -> Place {
        let [width, height] = self.size;
        Place {
            left: self.canvas[0] / 2.0 + self.middle[0] - width / 2.0,
            top: self.canvas[1] / 2.0 + self.middle[1] - height / 2.0,
            width,
            height,
            turn: match self.turn.abs() {
                0.0..LEVEL => 0.0,
                _ => self.turn,
            },
        }
    }

    pub fn size(&self) -> [f32; 2] {
        self.size
    }

    pub fn flip(&self) -> Flip {
        Flip::new(self.flip[0], self.flip[1])
    }

    pub fn crop(&self) -> [f32; 4] {
        self.crop
    }

    /// Where the sides of its frame are on its own picture, in parts of all of it. When they are not along those
    /// of the picture or do not stay there, they are its own.
    pub fn framed(&self) -> [f32; 4] {
        if quarters(self.turn).is_none() || !self.sways.is_empty() {
            return Vignette::SIDES;
        }
        let [left, top, right, bottom] = around(self.frame);
        let (one, other) = (self.own([left, top]), self.own([right, bottom]));
        let [first, last] = [pairs(one, other, f32::min), pairs(one, other, f32::max)];
        [first[0], first[1], last[0], last[1]]
    }

    /// Where the middle of its frame is on its own picture, in parts of all of it.
    pub fn middle(&self) -> [f32; 2] {
        self.own([0.0; 2])
    }

    /// Where a point of its frame is on its own picture, in parts of all of it.
    fn own(&self, at: [f32; 2]) -> [f32; 2] {
        let at = turned(pairs(at, self.middle, |side, by| side - by), -self.turn);
        [0, 1].map(|side| {
            let [first, last] = [self.crop[side], self.crop[side + 2]];
            let part = at[side] / self.size[side];
            let part = 0.5 + if self.flip[side] { -part } else { part };
            first + part * (1.0 - first - last)
        })
    }

    /// The same sides on what is left of the picture, as it is seen.
    pub fn on_what_is_left(&self, sides: [f32; 4]) -> [f32; 4] {
        let on = |at: usize| {
            let (side, is_first) = (at % 2, at < 2);
            // In a mirror its left is that of the right one.
            let own = if self.flip[side] == is_first {
                side + 2
            } else {
                side
            };
            let [first, last] = [self.crop[side], self.crop[side + 2]];
            let part = (sides[own] - first) / (1.0 - first - last);
            if self.flip[side] { 1.0 - part } else { part }
        };
        [0, 1, 2, 3].map(on)
    }

    /// Whether its picture covers all of its frame and nothing of it moves.
    pub fn fills_its_frame(&self) -> bool {
        let (reach, frame) = (self.reach(), around(self.frame));
        let is_near = |(one, other): (&f32, &f32)| (one - other).abs() <= TWICE;
        self.sways.is_empty() && reach.iter().zip(&frame).all(is_near)
    }

    pub fn moves(&self) -> Vec<Move> {
        let of = |sway: &Sway| {
            let [from, to] = sway.by;
            let by = [
                (Of::Right, [from[0], to[0]], NEAR / 5.0, 0.0),
                (Of::Down, [from[1], to[1]], NEAR / 5.0, 0.0),
                (Of::Turn, sway.turn, LEVEL / 5.0, 0.0),
                (Of::Size, sway.size, 1e-3, 1.0),
            ];
            let is_any = |&(_, ends, least, usual): &(Of, [f32; 2], f32, f32)| {
                ends.iter()
                    .any(|end| (least..).contains(&(end - usual).abs()))
            };
            let moves = by.into_iter().filter(is_any);
            let moves = moves.map(|(of, [from, to], ..)| sway.goes.moves(of, from, to));
            moves.collect::<Vec<_>>()
        };
        self.sways.iter().flat_map(of).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wall_core::How;

    const CANVAS: [f32; 2] = [1000.0, 400.0];

    fn lay() -> Lay {
        Lay::new([200.0, 100.0], [0.0; 2], CANVAS, CANVAS)
    }

    fn by(by: [f32; 2]) -> Shift {
        Shift {
            by: by.map(Value::of),
            ..Shift::default()
        }
    }

    fn sized(size: f32) -> Shift {
        Shift {
            size: Value::of(size),
            ..Shift::default()
        }
    }

    fn turn(turn: f32) -> Shift {
        Shift {
            turn: Value::of(turn),
            ..Shift::default()
        }
    }

    fn swaying(from: f32, to: f32) -> Value {
        Value {
            now: from,
            goes: Some(Goes::new(from, to, 4.0, How::Back)),
        }
    }

    fn is_at(lay: &Lay, place: [f32; 4], turn: f32) {
        let it = lay.place();
        let found = [it.left, it.top, it.width, it.height, it.turn];
        let wanted = [place[0], place[1], place[2], place[3], turn];
        let far = found.iter().zip(wanted);
        let far = far.map(|(one, other)| (one - other).abs());
        assert!(
            far.fold(0.0, f32::max) < 0.01,
            "{found:?} and not {wanted:?}"
        );
    }

    fn crops(lay: &Lay, wanted: [f32; 4]) {
        let crop = lay.crop();
        let far = crop.iter().zip(wanted);
        let far = far.map(|(one, other)| (one - other).abs());
        assert!(
            far.fold(0.0, f32::max) < 1e-4,
            "{crop:?} and not {wanted:?}"
        );
    }

    #[test]
    fn a_picture_is_in_the_middle_until_something_moves_it() {
        let mut lay = lay();
        is_at(&lay, [400.0, 150.0, 200.0, 100.0], 0.0);
        assert_eq!(lay.shift(&by([30.0, -20.0])), None);
        is_at(&lay, [430.0, 130.0, 200.0, 100.0], 0.0);
        // The next one makes the whole composition smaller, with the picture where it is now.
        lay.shift(&Shift {
            by: [30.0, -20.0].map(Value::of),
            ..sized(0.5)
        });
        is_at(&lay, [495.0, 145.0, 100.0, 50.0], 0.0);
        assert_eq!(lay.long, 0.5);
        // A quarter with the clock: what was on the right is below.
        let mut lay = self::lay();
        lay.shift(&by([100.0, 0.0]));
        lay.shift(&turn(90.0));
        is_at(&lay, [400.0, 250.0, 200.0, 100.0], 90.0);
        // So the sides change when it gets wider after that.
        let sides = [Value::of(2.0), Value::of(1.0)];
        lay.shift(&Shift {
            sides,
            ..Shift::default()
        });
        is_at(&lay, [400.0, 200.0, 200.0, 200.0], 90.0);
    }

    #[test]
    fn what_a_picture_turns_around_is_not_made_larger_with_it() {
        let mut lay = lay();
        let anchor = [100.0, 50.0].map(Value::of);
        lay.shift(&Shift {
            anchor: anchor.clone(),
            ..sized(2.0)
        });
        is_at(&lay, [400.0, 150.0, 400.0, 200.0], 0.0);
        let mut lay = self::lay();
        lay.shift(&Shift {
            anchor,
            ..turn(90.0)
        });
        is_at(&lay, [350.0, 250.0, 200.0, 100.0], 90.0);
    }

    #[test]
    fn what_grows_beyond_a_box_cannot_be_cut_there() {
        let mut lay = lay();
        lay.shift(&Shift {
            size: swaying(1.0, 3.0),
            ..Shift::default()
        });
        assert_eq!(lay.cut([-310.0, -160.0, 310.0, 160.0]), Ok(()));
        assert!(lay.cut([-290.0, -160.0, 290.0, 160.0]).is_err());
    }

    #[test]
    fn what_is_beyond_the_frame_is_gone_when_the_frame_moves() {
        let mut lay = lay();
        lay.shift(&by([450.0, 0.0]));
        // A quarter of it is beyond the right side, and nobody asks as long as the frame stays.
        crops(&lay, [0.0; 4]);
        lay.shift(&by([-450.0, 0.0]));
        is_at(&lay, [400.0, 150.0, 150.0, 100.0], 0.0);
        crops(&lay, [0.0, 0.0, 0.25, 0.0]);
        // Mirrored it is the other side of its own picture.
        let mut lay = self::lay();
        lay.mirror(0);
        lay.shift(&by([450.0, 0.0]));
        lay.shift(&by([-450.0, 0.0]));
        crops(&lay, [0.25, 0.0, 0.0, 0.0]);
        // Turned by a quarter its left is at the top.
        let mut lay = self::lay();
        lay.shift(&turn(90.0));
        lay.shift(&by([0.0, -150.0]));
        lay.shift(&by([0.0, 150.0]));
        crops(&lay, [0.25, 0.0, 0.0, 0.0]);
        is_at(&lay, [425.0, 175.0, 150.0, 100.0], 90.0);
        // And all of it can be beyond.
        lay.shift(&by([0.0, -1000.0]));
        assert!(!lay.is_gone);
        lay.shift(&by([0.0, 1000.0]));
        assert!(lay.is_gone);
    }

    #[test]
    fn a_mirror_stands_in_the_middle_of_the_frame() {
        let mut lay = lay();
        lay.shift(&by([30.0, -20.0]));
        lay.shift(&turn(10.0));
        let before = lay.place();
        lay.mirror(0);
        let place = lay.place();
        let right = before.left + before.width;
        assert!((place.left - (1000.0 - right)).abs() < 0.01);
        assert_eq!((place.top, place.turn), (before.top, -10.0));
        assert_eq!(lay.flip(), Flip::Across);
        lay.mirror(1);
        assert_eq!((lay.flip(), lay.place().turn), (Flip::Both, 10.0));
        // What turns goes the other way round.
        let mut lay = self::lay();
        lay.shift(&Shift {
            turn: swaying(0.0, 20.0),
            ..Shift::default()
        });
        lay.mirror(0);
        assert_eq!(lay.place().turn, -10.0);
        assert_eq!(ways(&lay), [(Of::Turn, 10.0, -10.0)]);
    }

    #[test]
    fn a_size_below_zero_is_a_mirror() {
        let mirrored = |size: f32, sides: [f32; 2]| Shift {
            sides: sides.map(Value::of),
            ..sized(size)
        };
        let mut lay = lay();
        lay.shift(&by([100.0, 50.0]));
        lay.shift(&mirrored(1.0, [-2.0, 1.0]));
        is_at(&lay, [100.0, 200.0, 400.0, 100.0], 0.0);
        assert_eq!(lay.flip(), Flip::Across);
        // Twice is not at all.
        let mut lay = self::lay();
        lay.shift(&by([100.0, 50.0]));
        lay.shift(&mirrored(-1.0, [-2.0, 1.0]));
        is_at(&lay, [500.0, 100.0, 400.0, 100.0], 0.0);
        assert_eq!(lay.flip(), Flip::Down);
        // And what moves with it lies there too.
        let mut lay = self::lay();
        lay.shift(&by([100.0, 0.0]));
        lay.shift(&Shift {
            by: [swaying(0.0, 40.0), Value::of(0.0)],
            ..mirrored(1.0, [-1.0, 1.0])
        });
        is_at(&lay, [320.0, 150.0, 200.0, 100.0], 0.0);
        assert_eq!(ways(&lay), [(Of::Right, -20.0, 20.0)]);
    }

    #[test]
    fn what_does_nothing_leaves_all_as_it_is() {
        let slice = Place::from([600.0, 0.0, 300.0, 300.0]);
        let mut lay = lay();
        lay.onto(3, &slice, 1);
        lay.shift(&Shift::default());
        assert!(lay.slice.is_some());
        // Nothing of it is cut, also when it is beyond the frame.
        let mut lay = self::lay();
        lay.shift(&by([450.0, 0.0]));
        lay.shift(&Shift::default());
        crops(&lay, [0.0; 4]);
    }

    #[test]
    fn a_hair_is_no_turn_and_nothing_beyond_the_edge() {
        let mut lay = lay();
        lay.shift(&turn(LEVEL / 2.0));
        assert_eq!(lay.place().turn, 0.0);
        let mut lay = Lay::new(CANVAS, [0.0; 2], CANVAS, CANVAS);
        lay.shift(&Shift {
            by: [swaying(0.0, NEAR), swaying(0.0, NEAR)],
            ..Shift::default()
        });
        assert_eq!(lay.cut(around(CANVAS)), Ok(()));
    }

    #[test]
    fn a_picture_goes_to_a_slice_with_its_frame_around_it() {
        let slice = Place::from([600.0, 0.0, 300.0, 300.0]);
        let onto = |scaling| {
            let mut lay = lay();
            assert_eq!(lay.onto(7, &slice, scaling), None);
            assert!(lay.slice.is_some_and(|one| one.at == 7 && !one.is_over));
            lay
        };
        // All of the frame is in it: 1000 points across become 300.
        is_at(&onto(1), [720.0, 135.0, 60.0, 30.0], 0.0);
        // The frame fills it: 400 points down become 300.
        is_at(&onto(2), [675.0, 112.5, 150.0, 75.0], 0.0);
        is_at(&onto(3), [720.0, 112.5, 60.0, 75.0], 0.0);
        // It stays where it was, and nothing is seen beside the slice.
        for scaling in [0, 4] {
            let mut lay = lay();
            lay.onto(0, &slice, scaling);
            assert!(lay.is_gone);
        }
        let mut lay = lay();
        lay.shift(&by([150.0, 0.0]));
        lay.onto(0, &slice, 4);
        is_at(&lay, [600.0, 150.0, 150.0, 100.0], 0.0);
        crops(&lay, [0.25, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn a_picture_that_is_larger_than_its_slice_is_cut_there() {
        let slice = Place::from([600.0, 0.0, 300.0, 300.0]);
        let mut lay = Lay::new(CANVAS, [0.0; 2], CANVAS, CANVAS);
        assert!(lay.fills_its_frame());
        lay.onto(0, &slice, 2);
        is_at(&lay, [600.0, 0.0, 300.0, 300.0], 0.0);
        crops(&lay, [0.3, 0.0, 0.3, 0.0]);
        // One that moves cannot be, so its slice says so.
        let mut lay = Lay::new(CANVAS, [0.0; 2], CANVAS, CANVAS);
        lay.shift(&Shift {
            size: swaying(1.0, 1.2),
            ..Shift::default()
        });
        assert!(lay.onto(0, &slice, 4).is_some());
        assert!(lay.slice.unwrap().is_over);
        // And what moves it after that makes it forget the slice.
        lay.mirror(0);
        assert_eq!(lay.slice, None);
    }

    /// What it does, and from where to where.
    fn ways(lay: &Lay) -> Vec<(Of, f32, f32)> {
        let moves = lay.moves().into_iter();
        let round = |by: f32| (by * 100.0).round() / 100.0;
        moves
            .map(|one| (one.of, round(one.from), round(one.to)))
            .collect()
    }

    #[test]
    fn what_goes_there_and_back_lies_in_the_middle_of_its_way() {
        let mut lay = lay();
        lay.shift(&Shift {
            by: [swaying(0.0, 40.0), Value::of(0.0)],
            ..Shift::default()
        });
        is_at(&lay, [420.0, 150.0, 200.0, 100.0], 0.0);
        assert_eq!(ways(&lay), [(Of::Right, -20.0, 20.0)]);
        // What comes after that is done to the way too.
        lay.shift(&Shift {
            turn: Value::of(90.0),
            ..sized(0.5)
        });
        assert_eq!(ways(&lay), [(Of::Down, -10.0, 10.0)]);
        lay.mirror(1);
        assert_eq!(ways(&lay), [(Of::Down, 10.0, -10.0)]);
    }

    #[test]
    fn what_moves_reaches_as_far_as_its_way() {
        let mut lay = lay();
        lay.shift(&Shift {
            by: [swaying(-60.0, 40.0), swaying(-30.0, 20.0)],
            ..Shift::default()
        });
        assert_eq!(lay.reach(), [-160.0, -80.0, 140.0, 70.0]);
        let mut lay = self::lay();
        lay.shift(&by([100.0, 50.0]));
        assert_eq!(lay.reach(), [0.0, 0.0, 200.0, 100.0]);
    }

    #[test]
    fn what_is_turned_cannot_be_made_wider_than_high() {
        let mut lay = lay();
        lay.shift(&turn(30.0));
        let trouble = lay.shift(&Shift {
            sides: [2.0, 4.5].map(Value::of),
            ..Shift::default()
        });
        assert_eq!(trouble, Some("je skosený, prevzatý je rovno"));
        is_at(&lay, [200.0, 50.0, 600.0, 300.0], 30.0);
        // A little of it nobody sees.
        let mut lay = self::lay();
        lay.shift(&turn(30.0));
        let hardly = lay.shift(&Shift {
            sides: [10.0, 10.1].map(Value::of),
            ..Shift::default()
        });
        assert_eq!(hardly, None);
    }

    #[test]
    fn a_way_of_a_point_is_one_too() {
        let mut lay = lay();
        lay.shift(&Shift {
            by: [swaying(-0.5, 0.5), swaying(-0.5, 0.5)],
            ..Shift::default()
        });
        assert_eq!(ways(&lay), [(Of::Right, -0.5, 0.5), (Of::Down, -0.5, 0.5)]);
        let mut lay = self::lay();
        lay.shift(&Shift {
            turn: swaying(-LEVEL / 2.0, LEVEL / 2.0),
            ..Shift::default()
        });
        assert_eq!(lay.moves().len(), 1);
    }

    #[test]
    fn what_gets_larger_beside_the_middle_moves_away_from_it() {
        let mut lay = lay();
        lay.shift(&by([100.0, 0.0]));
        lay.shift(&Shift {
            size: swaying(0.8, 1.2),
            ..Shift::default()
        });
        is_at(&lay, [500.0, 150.0, 200.0, 100.0], 0.0);
        let wanted = [(Of::Right, -20.0, 20.0), (Of::Size, 0.8, 1.2)];
        assert_eq!(ways(&lay), wanted);
    }

    #[test]
    fn a_picture_goes_around_a_point_that_is_not_its_middle() {
        let mut lay = lay();
        lay.shift(&by([100.0, 0.0]));
        let goes = Goes::new(0.0, 360.0, 4.0, How::Again);
        lay.shift(&Shift {
            turn: Value {
                now: 0.0,
                goes: Some(goes),
            },
            ..Shift::default()
        });
        // At the beginning, and after each quarter of the time.
        let moves = lay.moves();
        let round = |by: f32| by.round() + 0.0;
        let at = |gone: f64| {
            let it = wall_core::Moved::at(&moves, gone).place(&lay.place());
            [round(it.left), round(it.top), round(it.turn)]
        };
        assert_eq!(at(0.0), [500.0, 150.0, 0.0]);
        assert_eq!(at(1.0), [400.0, 250.0, 90.0]);
        assert_eq!(at(2.0), [300.0, 150.0, 180.0]);
        assert_eq!(at(3.0), [400.0, 50.0, 270.0]);
        // The point that it goes around can lie elsewhere too.
        let mut lay = self::lay();
        lay.shift(&by([100.0, 0.0]));
        lay.shift(&Shift {
            turn: Value {
                now: 0.0,
                goes: Some(Goes::new(0.0, 360.0, 4.0, How::Again)),
            },
            ..by([30.0, 10.0])
        });
        let wanted = [
            (Of::Right, -200.0, 0.0),
            (Of::Down, -100.0, 100.0),
            (Of::Turn, 0.0, 360.0),
        ];
        is_at(&lay, [530.0, 160.0, 200.0, 100.0], 0.0);
        assert_eq!(ways(&lay), wanted);
        // And it can turn around another point of its own, and get larger.
        let mut lay = self::lay();
        lay.shift(&by([100.0, 0.0]));
        lay.shift(&Shift {
            turn: Value {
                now: 0.0,
                goes: Some(Goes::new(0.0, 360.0, 4.0, How::Again)),
            },
            anchor: [50.0, 0.0].map(Value::of),
            ..sized(2.0)
        });
        let wanted = [
            (Of::Right, -500.0, 0.0),
            (Of::Down, -250.0, 250.0),
            (Of::Turn, 0.0, 360.0),
        ];
        is_at(&lay, [550.0, 100.0, 400.0, 200.0], 0.0);
        assert_eq!(ways(&lay), wanted);
        // By a few degrees the way is as good as straight.
        let mut lay = self::lay();
        lay.shift(&by([100.0, 0.0]));
        lay.shift(&Shift {
            turn: swaying(-5.0, 5.0),
            ..Shift::default()
        });
        let wanted = [
            (Of::Right, -0.38, -0.38),
            (Of::Down, -8.72, 8.72),
            (Of::Turn, -5.0, 5.0),
        ];
        assert_eq!(ways(&lay), wanted);
        // Less than a point to one side is not worth a way of its own.
        let mut lay = self::lay();
        lay.shift(&by([20.0, 0.0]));
        lay.shift(&Shift {
            turn: swaying(-16.0, 16.0),
            ..Shift::default()
        });
        let wanted = [(Of::Down, -5.51, 5.51), (Of::Turn, -16.0, 16.0)];
        assert_eq!(ways(&lay), wanted);
    }

    #[test]
    fn a_picture_without_a_size_is_not_there() {
        let mut lay = lay();
        lay.shift(&sized(0.0));
        assert!(lay.is_gone);
        // One that only begins so is as large as it gets.
        let mut lay = self::lay();
        lay.shift(&Shift {
            size: Value {
                now: 0.0,
                goes: Some(Goes::new(0.0, 2.0, 4.0, How::Once)),
            },
            ..Shift::default()
        });
        is_at(&lay, [300.0, 100.0, 400.0, 200.0], 0.0);
        assert_eq!(ways(&lay), [(Of::Size, 0.0, 1.0)]);
    }
}
