//! How an element is painted.

use crate::effect::is_usual;
use crate::{Colour, Shadow};
use serde::{Deserialize, Serialize};

/// So many times as bright, as full of contrast or of colour an element can be.
const MOST: f32 = 10.0;
/// The light of what is bright can be so many times as strong. Much less than that is white already.
const BRIGHTEST: f32 = 1_000.0;
/// The widest blur or soft edge, in points of the stage.
const FARTHEST: f32 = 10_000.0;
/// A palette has from two to so many colours.
pub const COLOURS: usize = 9;

/// How an element is painted. Nothing is changed by default.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(default, deny_unknown_fields)]
pub struct Paint {
    /// How much of it is seen, 0 to 1.
    #[serde(skip_serializing_if = "is_one")]
    pub share: f32,
    /// How far every colour goes round the circle, in degrees: 120 makes green of red.
    #[serde(skip_serializing_if = "is_usual")]
    pub hue: f32,
    /// How vivid every colour is, so many times: it becomes neither lighter nor darker by that, and 0 is grey.
    #[serde(skip_serializing_if = "is_one")]
    pub vivid: f32,
    /// How much more colour what is pale gets, and the more the paler it is: 1 is the most, 0 nothing. With less
    /// than 0 it loses colour, and what is full of it the most.
    #[serde(skip_serializing_if = "is_usual")]
    pub vibrance: f32,
    /// How much of red, green and blue is turned into its opposite, each from 0 to 1.
    #[serde(skip_serializing_if = "is_usual")]
    pub invert: [f32; 3],
    #[serde(skip_serializing_if = "is_one")]
    pub brightness: f32,
    #[serde(skip_serializing_if = "is_one")]
    pub contrast: f32,
    #[serde(skip_serializing_if = "is_one")]
    pub saturation: f32,
    #[serde(skip_serializing_if = "is_usual")]
    pub blur: f32,
    /// What is blurred, coarse or shines goes on beyond its edges. It is for a picture that lies on another
    /// one; a film that fills the wall would become dark at its edges. Letters always do it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub spills: bool,
    /// How far each edge goes to nothing: left, top, right, bottom.
    #[serde(skip_serializing_if = "is_usual")]
    pub soft: [f32; 4],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tint: Option<Colour>,
    /// From two to nine colours instead of its own: what is black in it has the first one, what is white the
    /// last one, and the others lie at equal distances between them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub palette: Vec<Colour>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clear: Option<Clear>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bloom: Option<Bloom>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub coarse: Option<Coarse>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grain: Option<Grain>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vignette: Option<Vignette>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sweep: Option<Sweep>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shadow: Option<Shadow>,
    /// Under it and its shadow, of both of them together.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub second_shadow: Option<Shadow>,
}

impl Default for Paint {
    fn default() -> Paint {
        Paint {
            share: 1.0,
            hue: 0.0,
            vivid: 1.0,
            vibrance: 0.0,
            invert: [0.0; 3],
            brightness: 1.0,
            contrast: 1.0,
            saturation: 1.0,
            blur: 0.0,
            spills: false,
            soft: [0.0; 4],
            tint: None,
            palette: Vec::new(),
            clear: None,
            bloom: None,
            coarse: None,
            grain: None,
            vignette: None,
            sweep: None,
            shadow: None,
            second_shadow: None,
        }
    }
}

/// What is dark in a picture is not seen, as if it was made on glass and not on black.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Clear {
    /// What is so bright is not seen at all: 0 is black and 1 is white. When it is the larger one of both,
    /// what is bright is not seen, and with less than 0 something is seen of all.
    pub from: f32,
    /// And from here on everything is seen.
    pub to: f32,
}

/// What is bright shines.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Bloom {
    /// What is brighter than this, from 0 to 1.
    pub from: f32,
    /// How far its light goes, in points of the stage.
    pub blur: f32,
    /// How strong it is. It can be more than 1.
    pub share: f32,
}

/// Blurred in a grid that is seen.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Coarse {
    /// So far each point goes to both sides, in points of the stage.
    pub across: f32,
    /// And up and down.
    pub down: f32,
    /// How far the points of the grid are from each other, in points of the stage.
    pub step: f32,
    /// How much those far away count: from 0, nothing, to 1.
    pub width: f32,
}

/// Every point of it lies where it does not belong, by chance and every time anew.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Grain {
    /// So far at the most, in points of the stage.
    pub across: f32,
    pub down: f32,
    /// How much of its colour it loses, from 0 to 1.
    #[serde(default, skip_serializing_if = "is_usual")]
    pub grey: f32,
    /// How much lighter it becomes: with 1 twice to three times as light.
    #[serde(default, skip_serializing_if = "is_usual")]
    pub light: f32,
}

/// Darker from `from` to `to`; 0 is the middle, 1 the middle of the sides.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Vignette {
    pub from: f32,
    pub to: f32,
    pub share: f32,
    /// What is under it is seen there, instead of black.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub clears: bool,
    /// Without it this is an oval. With it, it goes along the sides and has round corners: 0.6 is usual, and the
    /// smaller the number, the closer it keeps to the sides. Then `from` can be less than 0, and the middle is
    /// darker too.
    #[serde(default, skip_serializing_if = "is_usual")]
    pub corners: f32,
    /// Where its sides are: left, top, right and bottom, in parts of what is seen of the picture. They lie
    /// beyond it when the picture was larger and is cut.
    #[serde(default = "sides", skip_serializing_if = "are_its_sides")]
    pub at: [f32; 4],
}

impl Vignette {
    /// Those of the picture itself.
    pub const SIDES: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
}

/// It is seen behind an edge that goes round like the hand of a clock, and less and less behind that. What
/// is not seen is black.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Sweep {
    /// Where the edge is, in degrees with the clock: 0 is to the right of the middle. A move lets it go round.
    #[serde(default, skip_serializing_if = "is_usual")]
    pub at: f32,
    /// How long it is seen after the edge has passed: 0 is nearly nothing, and 1 nearly all the way round.
    pub trail: f32,
    /// So much of its light is added to that everywhere, from 0 to 1.
    #[serde(default, skip_serializing_if = "is_usual")]
    pub least: f32,
    /// What the edge goes around, in parts of what is seen of the picture, from its left and its top. It lies
    /// beyond it when the picture was larger and is cut.
    #[serde(default = "middle", skip_serializing_if = "is_its_middle")]
    pub around: [f32; 2],
}

impl Sweep {
    /// That of the picture itself.
    pub const MIDDLE: [f32; 2] = [0.5, 0.5];
}

fn middle() -> [f32; 2] {
    Sweep::MIDDLE
}

fn is_its_middle(around: &[f32; 2]) -> bool {
    *around == Sweep::MIDDLE
}

fn sides() -> [f32; 4] {
    Vignette::SIDES
}

fn are_its_sides(at: &[f32; 4]) -> bool {
    *at == Vignette::SIDES
}

impl Paint {
    /// No number of it is without an end or beyond all reason. How much is seen is not looked at.
    pub(crate) fn can_be_drawn(&self) -> bool {
        let Paint {
            share: _,
            hue,
            vivid,
            vibrance,
            invert,
            brightness,
            contrast,
            saturation,
            blur,
            spills: _,
            soft,
            tint: _,
            palette,
            clear,
            bloom,
            coarse,
            grain,
            vignette,
            sweep,
            shadow,
            second_shadow,
        } = self;
        let all = |numbers: &[f32], from: f32, to: f32| {
            let mut numbers = numbers.iter();
            numbers.all(|number| (from..=to).contains(number))
        };
        let part = |number: f32| all(&[number], 0.0, 1.0);
        let long = |numbers: &[f32]| all(numbers, 0.0, FARTHEST);
        let times = |numbers: &[f32]| all(numbers, 0.0, MOST);
        hue.is_finite()
            && all(invert, 0.0, 1.0)
            && all(&[*vibrance], -1.0, 1.0)
            && times(&[*vivid, *brightness, *contrast, *saturation])
            && long(&[*blur])
            && long(soft)
            && (palette.is_empty() || (2..=COLOURS).contains(&palette.len()))
            && clear.is_none_or(|one| all(&[one.from, one.to], -BRIGHTEST, BRIGHTEST))
            && bloom.is_none_or(|one| {
                part(one.from) && long(&[one.blur]) && all(&[one.share], 0.0, BRIGHTEST)
            })
            && coarse.is_none_or(|one| long(&[one.across, one.down, one.step]) && part(one.width))
            && grain.is_none_or(|one| {
                long(&[one.across, one.down]) && part(one.grey) && times(&[one.light])
            })
            && vignette.is_none_or(|one| {
                let least = if one.corners > 0.0 { -BRIGHTEST } else { 0.0 };
                all(&[one.from, one.to], least, BRIGHTEST)
                    && times(&[one.share, one.corners])
                    && all(&one.at, -BRIGHTEST, BRIGHTEST)
            })
            && sweep.is_none_or(|one| {
                one.at.is_finite()
                    && part(one.trail)
                    && part(one.least)
                    && all(&one.around, -BRIGHTEST, BRIGHTEST)
            })
            && shadow.iter().chain(second_shadow).all(|one| {
                let way = [one.right, one.down];
                times(&[one.share]) && long(&[one.blur]) && all(&way, -FARTHEST, FARTHEST)
            })
    }
}

fn is_one(number: &f32) -> bool {
    *number == 1.0
}
