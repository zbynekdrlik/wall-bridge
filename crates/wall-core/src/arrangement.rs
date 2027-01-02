//! Ways to lie on a stage, by name: one picture can be there several times, each over other panels.

use crate::effect::is_usual;
use crate::{Element, Flip, Laid, Layout, Place};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Arrangement {
    pub name: String,
    /// An element is there once for each of them.
    #[serde(default, rename = "part")]
    #[cfg_attr(feature = "schema", schemars(with = "Vec<Written>"))]
    pub parts: Vec<Part>,
}

/// Once the whole picture.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(try_from = "Written", into = "Written")]
pub struct Part {
    /// The panels, spots and groups that show it. Empty: all panels.
    pub on: Vec<String>,
    /// On the stage. Without one it fills the box around what it is on.
    pub place: Option<Place>,
    /// An element that is mirrored itself is as it was then.
    pub flip: Flip,
}

/// A part as it is in the file.
#[derive(Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "schema", schemars(rename = "Part"))]
#[serde(deny_unknown_fields)]
struct Written {
    /// Panels, spots and groups of the stage. Without them every panel shows it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    on: Vec<String>,
    /// Left, top, width, height on the stage. Without it the picture fills the box around what it is `on`.
    #[serde(skip_serializing_if = "Option::is_none")]
    place: Option<[f32; 4]>,
    /// In degrees, with the clock, around the middle of its place.
    #[serde(default, skip_serializing_if = "is_zero")]
    turn: f32,
    /// Seen as in a mirror.
    #[serde(default, skip_serializing_if = "is_usual")]
    flip: Flip,
}

fn is_zero(number: &f32) -> bool {
    *number == 0.0
}

impl TryFrom<Written> for Part {
    type Error = &'static str;

    fn try_from(is: Written) -> Result<Part, &'static str> {
        if is.place.is_none() && is.turn != 0.0 {
            return Err("časť rozloženia má turn, ale nemá place");
        }
        let turned = |place| Place {
            turn: is.turn,
            ..Place::from(place)
        };
        Ok(Part {
            on: is.on,
            place: is.place.map(turned),
            flip: is.flip,
        })
    }
}

impl From<Part> for Written {
    fn from(is: Part) -> Written {
        Written {
            on: is.on,
            place: (is.place).map(|is| [is.left, is.top, is.width, is.height]),
            turn: is.place.map_or(0.0, |is| is.turn),
            flip: is.flip,
        }
    }
}

impl Layout {
    /// An element that takes the arrangement of this name: once for each part. The first one keeps its
    /// name, so that it turns into an element of the next scene that lies in one place.
    pub(crate) fn arrange(&self, element: &Element, name: &str) -> Vec<Laid> {
        let found = self.arrangements.iter().find(|one| one.name == name);
        let parts = found
            .into_iter()
            .flat_map(|one| one.parts.iter().enumerate());
        let parts = parts.flat_map(|(number, part)| {
            let mut one = element.clone();
            if number > 0 {
                one.name = format!("{} · {}", element.name, number + 1);
            }
            one.arranged = None;
            (one.place, one.on) = (part.place, part.on.clone());
            one.flip = element.flip.and(part.flip);
            if one.place.is_none() && one.on.is_empty() {
                one.on = self.panels.iter().map(|panel| panel.name.clone()).collect();
            }
            let laid = self.put(&one).into_iter();
            laid.map(|laid| Laid {
                of: element.name.clone(),
                ..laid
            })
        });
        parts.collect()
    }
}
