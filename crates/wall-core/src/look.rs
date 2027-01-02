//! The look of the wall: how letters are written. It is in one place and counts for every scene.

use serde::{Deserialize, Deserializer, Serialize, de::Error};
use std::collections::BTreeMap;

/// No number of a look is larger: the wall has 2580 points.
const LARGEST: f32 = 10_000.0;

/// Nobody can draw with a number that has no end, and such a one would come back with every start.
fn number<'de, D: Deserializer<'de>>(from: D) -> Result<f32, D::Error> {
    let number = f32::deserialize(from)?;
    if (-LARGEST..=LARGEST).contains(&number) {
        Ok(number)
    } else {
        Err(D::Error::custom(format!(
            "{number} nie je číslo od -{LARGEST} do {LARGEST}"
        )))
    }
}

/// Of something that is there, or not.
fn breadth<'de, D: Deserializer<'de>>(from: D) -> Result<f32, D::Error> {
    let breadth = number(from)?;
    if breadth < 0.0 {
        return Err(D::Error::custom(format!("{breadth} je menej ako nič")));
    }
    Ok(breadth)
}

/// Of letters that can be seen.
fn size<'de, D: Deserializer<'de>>(from: D) -> Result<f32, D::Error> {
    let size = number(from)?;
    if size < 1.0 {
        return Err(D::Error::custom(format!(
            "veľkosť písma {size} je menšia ako 1"
        )));
    }
    Ok(size)
}

/// Written as `#rrggbb`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(try_from = "String", into = "String")]
pub struct Colour(pub [u8; 3]);

impl TryFrom<String> for Colour {
    type Error = String;

    fn try_from(text: String) -> Result<Colour, String> {
        let digits = text.strip_prefix('#').filter(|digits| {
            digits.len() == 6 && digits.bytes().all(|digit| digit.is_ascii_hexdigit())
        });
        let number = digits.and_then(|digits| u32::from_str_radix(digits, 16).ok());
        let [_, red, green, blue] = number
            .ok_or_else(|| format!("„{text}“ nie je farba v tvare #rrggbb"))?
            .to_be_bytes();
        Ok(Colour([red, green, blue]))
    }
}

impl From<Colour> for String {
    fn from(Colour([red, green, blue]): Colour) -> String {
        format!("#{red:02x}{green:02x}{blue:02x}")
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Look {
    /// Words keep so far from the edge between two screens, unless they would get much smaller or far
    /// from each other.
    #[serde(default, deserialize_with = "number")]
    pub seam: f32,
    #[serde(default, rename = "style")]
    pub styles: BTreeMap<String, Style>,
}

/// How the letters of a text look and where they stand in its box.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Style {
    /// A file in the folder of the fonts.
    pub font: String,
    /// As large as the letters may get. A text that does not fit into its box gets smaller ones, unless it
    /// is `firm`.
    #[serde(deserialize_with = "size")]
    pub size: f32,
    #[serde(default = "white")]
    pub colour: Colour,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outline: Option<Outline>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shadow: Option<Shadow>,
    #[serde(default)]
    pub across: Across,
    #[serde(default)]
    pub down: Down,
    /// From one line to the next, in sizes of the letters.
    #[serde(default = "line", deserialize_with = "number")]
    pub line: f32,
    /// So much more room between two letters than the font gives them, in sizes of the letters.
    #[serde(
        default,
        deserialize_with = "number",
        skip_serializing_if = "is_nothing"
    )]
    pub spacing: f32,
    #[serde(default)]
    pub capitals: bool,
    /// The letters are as large as `size` says, and stand where their box says, with every space between two
    /// words: also over the gaps between the panels, and beyond the box.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub firm: bool,
}

fn white() -> Colour {
    Colour([255; 3])
}

fn is_nothing(number: &f32) -> bool {
    *number == 0.0
}

fn line() -> f32 {
    1.2
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Outline {
    #[serde(deserialize_with = "breadth")]
    pub width: f32,
    pub colour: Colour,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Shadow {
    #[serde(deserialize_with = "number")]
    pub right: f32,
    #[serde(deserialize_with = "number")]
    pub down: f32,
    #[serde(deserialize_with = "breadth")]
    pub blur: f32,
    pub colour: Colour,
    /// 0 is nothing, 1 is all of it.
    #[serde(deserialize_with = "number")]
    pub share: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum Across {
    Left,
    #[default]
    Middle,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum Down {
    Top,
    #[default]
    Middle,
    Bottom,
}
