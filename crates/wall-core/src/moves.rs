//! What of an element changes by itself as long as it is there.

use crate::{Colour, Gradient, Paint, Place, Shadow};
use serde::{Deserialize, Serialize};

/// A move that is faster than this can only flicker, in seconds.
const SHORTEST: f32 = 0.05;
/// A day, in seconds.
const LONGEST: f32 = 86_400.0;
/// No number of a move is farther from nothing.
const FARTHEST: f32 = 10_000.0;
/// Nothing is made more than so many times brighter, larger and so on.
const MOST: f32 = 100.0;

/// Something of an element goes from one number to another. What the element has itself stays as it is:
/// the number is added to it, or it is taken so many times. Several moves of one thing come together.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Move {
    pub of: Of,
    pub from: f32,
    pub to: f32,
    /// So many seconds it takes from the one to the other.
    pub time: f32,
    #[serde(default, skip_serializing_if = "is_usual")]
    pub how: How,
    /// It begins and ends slowly.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub smooth: bool,
}

/// What a move changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Of {
    /// How much of it is seen: so many times.
    Share,
    /// Around its middle: so many times.
    Size,
    /// By so many points.
    Right,
    /// By so many points.
    Down,
    /// By so many degrees, with the clock.
    Turn,
    /// By so many degrees.
    Hue,
    /// So many times.
    Brightness,
    /// So many times.
    Contrast,
    /// So many times.
    Saturation,
    /// By so many points.
    Blur,
    /// Of the colour that it is painted with, by so many degrees.
    TintHue,
    /// The way that its gradient goes, by so many degrees.
    GradientTurn,
    /// The shadow goes around it, by so many degrees.
    ShadowTurn,
    /// Of the colour of its shadow, by so many degrees.
    ShadowHue,
}

/// What a move does when it has come to its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum How {
    /// It begins anew.
    #[default]
    Again,
    /// It goes back, and then comes again.
    Back,
    /// It stays there.
    Once,
}

fn is_usual(how: &How) -> bool {
    *how == How::default()
}

impl Of {
    /// As the page offers them.
    pub const ALL: [Of; 14] = [
        Of::Share,
        Of::Size,
        Of::Right,
        Of::Down,
        Of::Turn,
        Of::Hue,
        Of::Brightness,
        Of::Contrast,
        Of::Saturation,
        Of::Blur,
        Of::TintHue,
        Of::GradientTurn,
        Of::ShadowTurn,
        Of::ShadowHue,
    ];

    /// The number says how many times, and not how much more.
    pub fn is_times(self) -> bool {
        use Of::{Brightness, Contrast, Saturation, Share, Size};
        matches!(self, Share | Size | Brightness | Contrast | Saturation)
    }
}

impl Move {
    /// How far it is, so many seconds after the element came.
    fn at(&self, gone: f64) -> f32 {
        let rounds = gone.max(0.0) / f64::from(self.time);
        let part = match self.how {
            How::Again => rounds.fract(),
            How::Back => 1.0 - (1.0 - rounds % 2.0).abs(),
            How::Once => rounds.min(1.0),
        };
        let part = match self.smooth {
            true => part * part * (3.0 - 2.0 * part),
            false => part,
        };
        self.from + (self.to - self.from) * part as f32
    }

    pub(crate) fn can_be_drawn(&self) -> bool {
        let numbers = match self.of.is_times() {
            true => 0.0..=MOST,
            false => -FARTHEST..=FARTHEST,
        };
        (SHORTEST..=LONGEST).contains(&self.time)
            && [self.from, self.to].iter().all(|to| numbers.contains(to))
    }
}

/// What all moves of an element have made of it at a moment. By default nothing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Moved([f32; Of::ALL.len()]);

impl Default for Moved {
    fn default() -> Moved {
        Moved(Of::ALL.map(|of| if of.is_times() { 1.0 } else { 0.0 }))
    }
}

impl Moved {
    /// So many seconds after the element came.
    pub fn at(moves: &[Move], gone: f64) -> Moved {
        let mut moved = Moved::default();
        for one in moves {
            let (now, by) = (&mut moved.0[one.of as usize], one.at(gone));
            match one.of.is_times() {
                true => *now *= by,
                false => *now += by,
            }
        }
        moved
    }

    fn get(&self, of: Of) -> f32 {
        self.0[of as usize]
    }

    /// How much is seen of it, of what would be seen without the moves.
    pub fn share(&self) -> f32 {
        self.get(Of::Share)
    }

    /// How large it is around its middle.
    pub fn size(&self) -> f32 {
        self.get(Of::Size)
    }

    /// Where its place is now. Its size is not looked at.
    pub fn place(&self, place: &Place) -> Place {
        Place {
            left: place.left + self.get(Of::Right),
            top: place.top + self.get(Of::Down),
            turn: place.turn + self.get(Of::Turn),
            ..*place
        }
    }

    /// Its look now, without its shadow.
    pub fn paint(&self, paint: &Paint) -> Paint {
        Paint {
            hue: paint.hue + self.get(Of::Hue),
            brightness: paint.brightness * self.get(Of::Brightness),
            contrast: paint.contrast * self.get(Of::Contrast),
            saturation: paint.saturation * self.get(Of::Saturation),
            blur: (paint.blur + self.get(Of::Blur)).max(0.0),
            tint: paint.tint.map(|tint| tint.turned(self.get(Of::TintHue))),
            ..*paint
        }
    }

    /// Its shadow now, which may be that of its letters.
    pub fn shadow(&self, shadow: &Shadow) -> Shadow {
        let (sin, cos) = self.get(Of::ShadowTurn).to_radians().sin_cos();
        Shadow {
            right: shadow.right * cos - shadow.down * sin,
            down: shadow.right * sin + shadow.down * cos,
            colour: shadow.colour.turned(self.get(Of::ShadowHue)),
            ..*shadow
        }
    }

    pub fn gradient(&self, gradient: &Gradient) -> Gradient {
        Gradient {
            turn: gradient.turn + self.get(Of::GradientTurn),
            ..*gradient
        }
    }
}

impl Colour {
    /// Goes round the circle of the hues, in degrees: 120 makes green of red. The largest and the smallest
    /// of its numbers stay.
    fn turned(self, by: f32) -> Colour {
        let all = self.0.map(f32::from);
        let [red, green, blue] = all;
        let (least, most) = (
            all.iter().copied().fold(255.0, f32::min),
            all.iter().copied().fold(0.0, f32::max),
        );
        let range = most - least;
        if range == 0.0 || by == 0.0 {
            return self;
        }
        let hue = match most {
            _ if most == red => (green - blue) / range,
            _ if most == green => (blue - red) / range + 2.0,
            _ => (red - green) / range + 4.0,
        };
        // On each third of the circle one of them is the largest.
        let number = |from: f32| {
            let at = (hue + by / 60.0 + from).rem_euclid(6.0);
            (least + range * ((at - 3.0).abs() - 1.0).clamp(0.0, 1.0)).round() as u8
        };
        Colour([number(0.0), number(4.0), number(2.0)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(of: Of, [from, to]: [f32; 2], time: f32, how: How) -> Move {
        Move {
            of,
            from,
            to,
            time,
            how,
            smooth: false,
        }
    }

    fn rights(how: How, smooth: bool, moments: &[f64]) -> Vec<f32> {
        let one = Move {
            smooth,
            ..one(Of::Right, [10.0, 50.0], 4.0, how)
        };
        let at = |gone: &f64| Moved::at(&[one], *gone).get(Of::Right);
        moments.iter().map(at).collect()
    }

    #[test]
    fn a_move_begins_anew_or_goes_back_or_stays() {
        let moments = [-1.0, 0.0, 1.0, 3.0, 4.0, 5.0, 8.0, 9.0];
        let again = rights(How::Again, false, &moments);
        assert_eq!(again, [10.0, 10.0, 20.0, 40.0, 10.0, 20.0, 10.0, 20.0]);
        let back = rights(How::Back, false, &moments);
        assert_eq!(back, [10.0, 10.0, 20.0, 40.0, 50.0, 40.0, 10.0, 20.0]);
        let once = rights(How::Once, false, &moments);
        assert_eq!(once, [10.0, 10.0, 20.0, 40.0, 50.0, 50.0, 50.0, 50.0]);
    }

    #[test]
    fn a_smooth_one_begins_and_ends_slowly() {
        let back = rights(How::Back, true, &[0.0, 1.0, 2.0, 3.0, 4.0, 5.0]);
        assert_eq!(back, [10.0, 16.25, 30.0, 43.75, 50.0, 43.75]);
    }

    /// The program runs for days, and then a moment is as fine as at the beginning.
    #[test]
    fn a_move_is_as_fine_after_days() {
        let long = 40_000_000.0;
        let found = rights(How::Again, false, &[long, long + 0.01]);
        assert!((found[1] - found[0] - 0.1).abs() < 0.001, "{found:?}");
    }

    #[test]
    fn several_of_one_thing_come_together() {
        let moves = [
            one(Of::Right, [0.0, 10.0], 1.0, How::Once),
            one(Of::Right, [5.0, 5.0], 1.0, How::Once),
            one(Of::Size, [1.0, 2.0], 1.0, How::Once),
            one(Of::Size, [0.5, 0.5], 1.0, How::Once),
            one(Of::Share, [0.5, 0.0], 1.0, How::Once),
        ];
        let moved = Moved::at(&moves, 0.5);
        assert_eq!(moved.get(Of::Right), 10.0);
        assert_eq!((moved.size(), moved.share()), (0.75, 0.25));
        assert_eq!(Moved::at(&[], 9.0), Moved::default());
    }

    #[test]
    fn each_changes_what_it_says() {
        let paint = Paint {
            hue: 10.0,
            brightness: 0.5,
            contrast: 0.5,
            saturation: 0.5,
            blur: 3.0,
            tint: Some(Colour([255, 0, 0])),
            ..Paint::default()
        };
        let place = Place {
            turn: 5.0,
            ..Place::from([1.0, 2.0, 30.0, 40.0])
        };
        let gradient = Gradient {
            from: Colour([0; 3]),
            to: Colour([255; 3]),
            turn: 90.0,
            round: false,
        };
        let shadow = Shadow {
            right: 4.0,
            down: 0.0,
            blur: 2.0,
            colour: Colour([255, 0, 0]),
            share: 0.5,
        };
        let all = |moved: Moved| {
            let (
                Place {
                    left,
                    top,
                    width,
                    height,
                    turn,
                },
                paint,
            ) = (moved.place(&place), moved.paint(&paint));
            let Colour(tint) = paint.tint.unwrap();
            let shadow = moved.shadow(&shadow);
            let Colour(colour) = shadow.colour;
            let round = |number: f32| (number * 1000.0).round() / 1000.0;
            vec![
                moved.share(),
                moved.size(),
                left,
                top,
                turn,
                paint.hue,
                paint.brightness,
                paint.contrast,
                paint.saturation,
                paint.blur,
                f32::from(tint[1]),
                moved.gradient(&gradient).turn,
                round(shadow.down),
                f32::from(colour[1]),
                // These nothing changes.
                width,
                height,
                shadow.blur,
                shadow.share,
            ]
        };
        let usual = all(Moved::default());
        let first = [
            1.0, 1.0, 1.0, 2.0, 5.0, 10.0, 0.5, 0.5, 0.5, 3.0, 0.0, 90.0, 0.0, 0.0,
        ];
        assert_eq!(usual[..14], first);
        for (at, of) in Of::ALL.into_iter().enumerate() {
            let by = if of.is_times() { 1.5 } else { 120.0 };
            let moved = Moved::at(&[one(of, [by, by], 1.0, How::Again)], 0.0);
            let mut meant = usual.clone();
            meant[at] = match of {
                Of::TintHue | Of::ShadowHue => 255.0,
                Of::ShadowTurn => 3.464,
                _ if of.is_times() => usual[at] * 1.5,
                _ => usual[at] + 120.0,
            };
            assert_eq!(all(moved), meant, "{of:?}");
        }
        // There is nothing sharper than sharp.
        let sharper = Moved::at(&[one(Of::Blur, [-9.0; 2], 1.0, How::Again)], 0.0);
        assert_eq!(sharper.paint(&paint).blur, 0.0);
    }

    #[test]
    fn a_colour_goes_round_the_circle() {
        let turned = |colour, by| Colour(colour).turned(by).0;
        let (red, green, blue) = ([200, 0, 0], [0, 200, 0], [0, 0, 200]);
        assert_eq!(
            [120.0, 240.0, 360.0].map(|by| turned(red, by)),
            [green, blue, red]
        );
        assert_eq!([120.0, -120.0].map(|by| turned(green, by)), [blue, red]);
        assert_eq!(
            [60.0, 120.0].map(|by| turned(blue, by)),
            [[200, 0, 200], red]
        );
        assert_eq!(turned([200, 100, 50], 0.0), [200, 100, 50]);
        assert_eq!(turned([200, 100, 50], 180.0), [50, 150, 200]);
        assert_eq!(turned([90; 3], 50.0), [90; 3]);
        // A third of the circle makes of each number that of the next colour.
        for [red, green, blue] in [[200, 100, 50], [50, 200, 100], [50, 100, 200]] {
            assert_eq!(turned([red, green, blue], 120.0), [blue, red, green]);
        }
    }

    #[test]
    fn a_shadow_goes_around_with_the_clock() {
        let shadow = Shadow {
            right: 3.0,
            down: 4.0,
            blur: 0.0,
            colour: Colour([0; 3]),
            share: 1.0,
        };
        for (by, right, down) in [(0.0, 3.0, 4.0), (90.0, -4.0, 3.0), (180.0, -3.0, -4.0)] {
            let moved = Moved::at(&[one(Of::ShadowTurn, [by; 2], 1.0, How::Once)], 0.0);
            let found = moved.shadow(&shadow);
            let far = (found.right - right).abs() + (found.down - down).abs();
            assert!(far < 1e-4, "{by}: {found:?}");
        }
    }

    #[test]
    fn what_cannot_be_drawn_is_found() {
        let can = |of, from, to, time| one(of, [from, to], time, How::Again).can_be_drawn();
        assert!(can(Of::Right, -10_000.0, 10_000.0, 0.05));
        assert!(can(Of::Share, 0.0, 100.0, 86_400.0));
        assert!(!can(Of::Right, -10_001.0, 0.0, 1.0));
        assert!(!can(Of::Right, 0.0, f32::NAN, 1.0));
        assert!(!can(Of::Share, 0.0, 101.0, 1.0) && !can(Of::Size, -0.1, 1.0, 1.0));
        for time in [0.0, 0.04, 86_401.0, f32::NAN] {
            assert!(!can(Of::Hue, 0.0, 1.0, time), "{time}");
        }
    }
}
