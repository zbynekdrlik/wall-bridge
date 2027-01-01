//! The look of the wall: how letters are written. It is in one place and counts for every scene.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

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
    #[serde(default)]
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
    /// As large as the letters may get. A text that does not fit into its box gets smaller ones.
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
    #[serde(default = "line")]
    pub line: f32,
    #[serde(default)]
    pub capitals: bool,
}

fn white() -> Colour {
    Colour([255; 3])
}

fn line() -> f32 {
    1.2
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Outline {
    pub width: f32,
    pub colour: Colour,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Shadow {
    pub right: f32,
    pub down: f32,
    pub blur: f32,
    pub colour: Colour,
    /// 0 is nothing, 1 is all of it.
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
