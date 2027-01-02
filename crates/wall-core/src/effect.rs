//! How an element lies on what is under it, and what is done with its picture.

use crate::{Colour, Fit, Outline};
use serde::{Deserialize, Serialize};

/// Nothing of a shape is wider than so many points.
const WIDEST: f32 = 10_000.0;

/// What an element does with what is under it. At a share of 1 it does so with all of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub enum Blend {
    /// Covers it.
    #[default]
    Over,
    /// Its light comes to it.
    Add,
    /// The same, but it never becomes lighter than white, and gently.
    Screen,
    /// The lighter one of both is seen, in every colour.
    Lighten,
    /// It becomes darker: white changes nothing.
    Multiply,
    /// What is dark becomes darker and what is light lighter.
    Overlay,
    /// The same, but gently.
    SoftLight,
    Dodge,
    Burn,
    /// How far both are from each other.
    Difference,
}

impl Blend {
    pub const ALL: [Blend; 10] = [
        Blend::Over,
        Blend::Add,
        Blend::Screen,
        Blend::Lighten,
        Blend::Multiply,
        Blend::Overlay,
        Blend::SoftLight,
        Blend::Dodge,
        Blend::Burn,
        Blend::Difference,
    ];
}

/// Seen as in a mirror, around the middle of its place. What it does to an element it does to its mask too.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum Flip {
    #[default]
    None,
    /// Left is right.
    Across,
    /// Top is bottom.
    Down,
    Both,
}

impl Flip {
    pub fn new(across: bool, down: bool) -> Flip {
        match (across, down) {
            (false, false) => Flip::None,
            (true, false) => Flip::Across,
            (false, true) => Flip::Down,
            (true, true) => Flip::Both,
        }
    }

    pub fn across(self) -> bool {
        matches!(self, Flip::Across | Flip::Both)
    }

    pub fn down(self) -> bool {
        matches!(self, Flip::Down | Flip::Both)
    }

    /// One after the other: twice the same is as it was.
    pub(crate) fn and(self, other: Flip) -> Flip {
        let across = self.across() != other.across();
        Flip::new(across, self.down() != other.down())
    }
}

/// What of a mask lets an element be seen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum MaskBy {
    /// How bright it is, where it covers something.
    #[default]
    Light,
    /// How much it covers, whatever its colour is.
    Cover,
}

/// Another picture over an element: the element is seen where this one is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Mask {
    /// A film or a still, from the folder of the media.
    pub file: String,
    /// How it lies in the place of the element.
    #[serde(default, skip_serializing_if = "is_usual")]
    pub fit: Fit,
    #[serde(default, skip_serializing_if = "is_usual")]
    pub by: MaskBy,
    /// The element is seen where it would not be, and not seen where it would.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub inverted: bool,
}

/// One colour that becomes another one.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Gradient {
    pub from: Colour,
    pub to: Colour,
    /// Which way, in degrees with the clock: at 0 from left to right.
    #[serde(default, skip_serializing_if = "is_level")]
    pub turn: f32,
    /// From the middle to all sides instead.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub round: bool,
}

/// What a shape is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum Form {
    #[default]
    Box,
    /// A circle in a place that is as wide as high.
    Ellipse,
    /// With a corner on the left and one on the right. All its sides are the same in a place that is 1.155
    /// times as wide as high.
    Hexagon,
}

/// A shape as large as its place.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Shape {
    pub form: Form,
    /// What is in it. Without one only its outline is seen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<Colour>,
    /// How round the corners of a box are, in points.
    #[serde(default, skip_serializing_if = "is_usual")]
    pub round: f32,
    /// Along the inner side of its edge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outline: Option<Outline>,
    /// Its edge is as if scratched: along strokes it goes in by up to so many points, and always another way.
    #[serde(default, skip_serializing_if = "is_usual")]
    pub rough: f32,
}

impl Shape {
    /// Something of it is seen, and its numbers can be drawn.
    pub(crate) fn can_be_drawn(&self) -> bool {
        let is_size = |one: f32| (0.0..=WIDEST).contains(&one);
        let width = self.outline.map_or(0.0, |one| one.width);
        let is_seen = self.colour.is_some() || width > 0.0;
        is_seen && [self.round, self.rough, width].into_iter().all(is_size)
    }
}

/// The picture of a layer that lies behind, once more: all that is in it now, as much of it as its fader
/// lets through.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct OfLayer {
    /// Of the layer. Empty: the scenes that are in none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub key: String,
    /// Left, top, width and height on the stage. Without it all of the stage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<[f32; 4]>,
}

fn is_level(turn: &f32) -> bool {
    *turn == 0.0
}

pub(crate) fn is_usual<T: Default + PartialEq>(is: &T) -> bool {
    *is == T::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirrored_twice_is_as_it_was() {
        let all = [Flip::None, Flip::Across, Flip::Down, Flip::Both];
        for one in all {
            assert_eq!(one.and(one), Flip::None);
            assert_eq!(one.and(Flip::None), one);
            assert_eq!(Flip::new(one.across(), one.down()), one);
        }
        assert_eq!(Flip::Across.and(Flip::Down), Flip::Both);
        assert_eq!(Flip::Both.and(Flip::Down), Flip::Across);
    }
}
