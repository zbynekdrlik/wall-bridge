//! How a film plays.

use crate::effect::is_usual;
use serde::{Deserialize, Serialize};

/// A day, in seconds.
const LONGEST: f32 = 86_400.0;

/// What of a film plays, how fast and which way. Without anything it is all of it, as it was made, round
/// and round.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields, default)]
pub struct Play {
    /// So many times as fast as it was made. With 0 its first picture stands.
    #[serde(skip_serializing_if = "is_one")]
    pub speed: f32,
    /// Only what comes after so many seconds of the film.
    #[serde(skip_serializing_if = "is_usual")]
    pub from: f32,
    /// And only what comes before so many. Without it it goes to the end of the film.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<f32>,
    #[serde(skip_serializing_if = "is_usual")]
    pub way: Way,
    #[serde(skip_serializing_if = "is_usual")]
    pub end: End,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Way {
    #[default]
    Forward,
    Backward,
    /// To its end, and the same way back.
    ThereAndBack,
}

/// What comes after its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum End {
    #[default]
    Again,
    /// Its last picture stays.
    Stays,
    /// Nothing of it is seen any more.
    Goes,
}

impl Default for Play {
    fn default() -> Play {
        Play {
            speed: 1.0,
            from: 0.0,
            to: None,
            way: Way::default(),
            end: End::default(),
        }
    }
}

fn is_one(number: &f32) -> bool {
    *number == 1.0
}

impl Play {
    /// Nobody can see a film that is faster than so many times as it was made, and the disk cannot follow it.
    pub const FASTEST: f32 = 10.0;

    /// The same for another film, which has nothing at the seconds of this one.
    pub fn of_another(self) -> Play {
        Play {
            from: 0.0,
            to: None,
            ..self
        }
    }

    /// The time of what plays so many seconds after it began: `last` is one at which its last picture is
    /// on, and `long` is how long it takes. None when it has gone.
    pub fn time(&self, passed: f64, last: f64, long: f64) -> Option<f64> {
        let time = passed * f64::from(self.speed);
        match self.end {
            End::Again => Some(time),
            End::Stays => Some(time.min(last)),
            End::Goes => (time < long).then_some(time),
        }
    }

    pub(crate) fn can_be_played(&self) -> bool {
        let Play {
            speed, from, to, ..
        } = self;
        let is_in = (0.0..=Play::FASTEST).contains(speed) && (0.0..=LONGEST).contains(from);
        is_in && to.is_none_or(|to| (*from..=LONGEST).contains(&to))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_film_is_as_far_as_its_speed_says() {
        let at = |play: Play, passed| play.time(passed, 9.9, 10.0);
        let plain = Play::default();
        assert_eq!(at(plain, 12.0), Some(12.0));
        let slow = Play {
            speed: 0.5,
            ..plain
        };
        assert_eq!(at(slow, 12.0), Some(6.0));
        let stands = Play {
            speed: 0.0,
            ..plain
        };
        assert_eq!(at(stands, 12.0), Some(0.0));
        let [stays, goes] = [End::Stays, End::Goes].map(|end| Play { end, ..slow });
        assert_eq!([at(stays, 12.0), at(stays, 30.0)], [Some(6.0), Some(9.9)]);
        let found = [12.0, 20.0, 30.0].map(|passed| at(goes, passed));
        assert_eq!(found, [Some(6.0), None, None]);
    }

    #[test]
    fn another_film_plays_the_same_way_but_all_of_it() {
        let play = Play {
            speed: 2.0,
            from: 1.0,
            to: Some(2.0),
            way: Way::ThereAndBack,
            end: End::Stays,
        };
        let all = Play {
            from: 0.0,
            to: None,
            ..play
        };
        assert_eq!(play.of_another(), all);
    }

    #[test]
    fn a_part_without_a_length_or_a_film_without_a_way_cannot_be_played() {
        let of = |speed, from, to| {
            let way = Way::default();
            let play = Play {
                speed,
                from,
                to,
                way,
                end: End::Again,
            };
            play.can_be_played()
        };
        assert!(of(1.0, 0.0, None) && of(0.0, 3.0, Some(3.0)) && of(10.0, 0.0, Some(86_400.0)));
        assert!(!of(-1.0, 0.0, None) && !of(10.1, 0.0, None) && !of(f32::NAN, 0.0, None));
        assert!(!of(1.0, -1.0, None) && !of(1.0, 86_401.0, None) && !of(1.0, f32::NAN, None));
        assert!(!of(1.0, 3.0, Some(2.9)) && !of(1.0, 3.0, Some(f32::INFINITY)));
    }
}
