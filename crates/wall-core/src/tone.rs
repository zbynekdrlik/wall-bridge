//! How the colours are changed on the way to the lights: an LED wall and a television beside it do not
//! look alike when they get the same.
//!
//! Counted as in Arena, where such numbers come from: a panel gets its colours before its brightness, and
//! an output after it.

use crate::layout::{is_whole, plain, whole, write_plain};
use serde::{Deserialize, Serialize, Serializer};

/// The numbers of a panel or an output.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Tone {
    /// Everything is multiplied by it: 1 as it is, 0 black, 2 twice as light.
    #[serde(
        default = "whole",
        skip_serializing_if = "is_whole",
        serialize_with = "write_plain"
    )]
    pub brightness: f32,
    /// How far everything is from the middle grey: 1 as it is, 0 nothing but that grey, 2 twice as far.
    #[serde(
        default = "whole",
        skip_serializing_if = "is_whole",
        serialize_with = "write_plain"
    )]
    pub contrast: f32,
    /// Is added to red, green and blue, from -1 to 1.
    #[serde(
        default,
        skip_serializing_if = "is_nothing",
        serialize_with = "write_three"
    )]
    pub colour: [f32; 3],
}

fn is_nothing(colour: &[f32; 3]) -> bool {
    *colour == [0.0; 3]
}

fn write_three<S: Serializer>(three: &[f32; 3], to: S) -> Result<S::Ok, S::Error> {
    three.map(plain).serialize(to)
}

impl Tone {
    /// Everything stays as it is.
    pub const USUAL: Tone = Tone {
        brightness: 1.0,
        contrast: 1.0,
        colour: [0.0; 3],
    };

    pub fn is_usual(&self) -> bool {
        *self == Tone::USUAL
    }

    /// The tone of an output whose picture has become so many times as light and got so much more before it
    /// comes there.
    pub fn after(self, times: f32, more: f32) -> Tone {
        // What came to all of it is less contrast of a lighter picture.
        let less = 1.0 - 2.0 * more * self.brightness;
        if less <= 0.0 {
            return Tone {
                brightness: 2.0,
                ..self
            };
        }
        Tone {
            brightness: (times * self.brightness / less).clamp(0.0, 2.0),
            contrast: (self.contrast * less).clamp(0.0, 2.0),
            ..self
        }
    }

    /// Whether these are numbers that Arena can have too.
    pub(crate) fn is_right(&self) -> bool {
        let by = [self.brightness, self.contrast];
        by.iter().all(|by| (0.0..=2.0).contains(by))
            && self.colour.iter().all(|more| (-1.0..=1.0).contains(more))
    }
}

impl Default for Tone {
    fn default() -> Tone {
        Tone::USUAL
    }
}

/// Each of red, green and blue is multiplied and gets something more, and what is below black or above
/// white then is black or white.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Step {
    pub times: [f32; 3],
    pub plus: [f32; 3],
}

impl Step {
    const NOTHING: Step = Step {
        times: [1.0; 3],
        plus: [0.0; 3],
    };

    /// Both as one. None when something is beyond black or white between them, which is lost there.
    fn then(&self, next: &Step) -> Option<Step> {
        let ends = [0, 1, 2].map(|one| [self.plus[one], self.times[one] + self.plus[one]]);
        let is_kept = ends.iter().flatten().all(|end| (0.0..=1.0).contains(end));
        is_kept.then(|| Step {
            times: [0, 1, 2].map(|one| self.times[one] * next.times[one]),
            plus: [0, 1, 2].map(|one| self.plus[one] * next.times[one] + next.plus[one]),
        })
    }
}

/// What is done after each other with a panel in an output. Nothing when both are as usual.
pub fn steps(panel: Tone, output: Tone) -> Vec<Step> {
    let light = |tone: Tone| tone.brightness * tone.contrast;
    let middle = |tone: Tone| (1.0 - tone.contrast) / 2.0;
    let all = [
        Step {
            times: [light(panel); 3],
            plus: panel.colour.map(|more| more * light(panel) + middle(panel)),
        },
        Step {
            times: [light(output); 3],
            plus: [middle(output); 3],
        },
        Step {
            plus: output.colour,
            ..Step::NOTHING
        },
    ];
    let mut steps: Vec<Step> = Vec::new();
    for step in all.into_iter().filter(|step| *step != Step::NOTHING) {
        match steps.last_mut() {
            Some(last) => match last.then(&step) {
                Some(both) => *last = both,
                None => steps.push(step),
            },
            None => steps.push(step),
        }
    }
    steps
}
