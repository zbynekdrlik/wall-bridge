//! A colour of a composition. Arena keeps it as one number with blue in front, and beside it its parts when
//! somebody moved one of them.

use crate::value::Value;
use crate::xml::{children, said, setting};
use roxmltree::Node;
use wall_core::{Colour, Move, Of};

#[derive(Debug, Clone, PartialEq)]
pub struct Ink {
    pub colour: Colour,
    /// How much it covers, from 0 to 1.
    pub alpha: f32,
    /// Goes round the circle of colours, in parts of it.
    hue: Option<Value>,
}

impl Ink {
    pub fn read(node: Node, name: &str, usual: [u8; 3]) -> Ink {
        let number = said(node, name).and_then(|one| one.parse::<u32>().ok());
        let [alpha, blue, green, red] = match number {
            Some(number) => number.to_be_bytes(),
            None => [255, usual[2], usual[1], usual[0]],
        };
        let parts = setting(node, name).into_iter();
        let parts = parts.flat_map(|one| children(one, "Params"));
        let hue = parts.flat_map(|all| all.children());
        let hue = hue.filter(|one| one.attribute("name") == Some("Hue"));
        let hue = hue.map(|one| Value::written(one, 0.0, [0.0, 1.0])).next();
        Ink {
            colour: Colour([red, green, blue]),
            alpha: f32::from(alpha) / 255.0,
            hue: hue.filter(|hue| hue.goes.is_some()),
        }
    }

    /// Without a hue of its own there is nothing that could go round.
    pub fn is_grey(&self) -> bool {
        let [red, green, blue] = self.colour.0;
        red == green && green == blue
    }

    /// Where it is on the circle, from 0 to 1. Grey is nowhere on it.
    fn place(&self) -> f32 {
        let all = self.colour.0.map(f32::from);
        let [red, green, blue] = all;
        let most = red.max(green).max(blue);
        let range = most - red.min(green).min(blue);
        let sixth = match most {
            _ if most == red => (green - blue) / range,
            _ if most == green => (blue - red) / range + 2.0,
            _ => (red - green) / range + 4.0,
        };
        (sixth / 6.0).rem_euclid(1.0)
    }

    /// Its way round the circle, from where the colour is.
    pub fn hue(&self, of: Of) -> Option<Move> {
        let hue = self.hue.as_ref().filter(|_| !self.is_grey())?;
        let from = self.place();
        hue.moves(of, |to| (to - from) * 360.0)
    }
}

/// The colours that people have switched on in the palette of a colour.
pub fn palette(node: Node, name: &str) -> Vec<Colour> {
    let all = setting(node, name).into_iter();
    let all = all.flat_map(|one| one.descendants());
    let all = all.filter(|one| one.has_tag_name("Choice"));
    let all = all.filter(|one| one.attribute("enabled") != Some("0"));
    let number = |one: Node| one.attribute("value")?.parse::<u32>().ok();
    all.filter_map(number).map(colour).collect()
}

fn colour(number: u32) -> Colour {
    let [_, blue, green, red] = number.to_be_bytes();
    Colour([red, green, blue])
}

#[cfg(test)]
mod tests {
    use super::*;
    use roxmltree::Document;

    fn ink(text: &str) -> Ink {
        let text = format!("<a><Params>{text}</Params></a>");
        let document = Document::parse(&text).unwrap();
        Ink::read(document.root_element(), "Color", [1, 2, 3])
    }

    #[test]
    fn a_colour_has_blue_in_front_and_says_how_much_it_covers() {
        let black = ink(r#"<ParamColor name="Color" default="4278190335" value="1056964608"/>"#);
        assert_eq!(black.colour, Colour([0, 0, 0]));
        assert!((black.alpha - 0.247).abs() < 0.001 && black.is_grey());
        let usual = ink(r#"<ParamColor name="Color" default="4278190335"/>"#);
        assert_eq!((usual.colour, usual.alpha), (Colour([255, 0, 0]), 1.0));
        assert_eq!(ink("").colour, Colour([1, 2, 3]));
        assert!(!ink("").is_grey());
    }

    #[test]
    fn a_colour_goes_round_from_where_it_is() {
        let moving = |colour: u32| {
            let hue = r#"<ParamRange name="Hue" value="0.5"><DurationSource userDuration="5"/>
                <PhaseSourceTimeline><Params><ParamRange name="Max Distance" value="4"/></Params></PhaseSourceTimeline>
                <ValueRange name="startStop" min="0.5" max="0.75"/></ParamRange>"#;
            ink(&format!(
                r#"<ParamColor name="Color" value="{colour}"><Params>{hue}</Params></ParamColor>"#
            ))
        };
        let ways = |ink: &Ink| {
            let one = ink.hue(Of::TintHue).unwrap();
            (one.from.round(), one.to.round(), one.time)
        };
        // Cyan is in the middle of the circle, blue at two thirds of it, and green at one.
        assert_eq!(ways(&moving(0xffff_ff00)), (0.0, 90.0, 5.0));
        assert_eq!(ways(&moving(0xffff_0000)), (-60.0, 30.0, 5.0));
        assert_eq!(ways(&moving(0xff00_ff00)), (60.0, 150.0, 5.0));
        assert_eq!(ways(&moving(0xff00_00ff)), (180.0, 270.0, 5.0));
        // One with some of all three in it.
        assert_eq!(ways(&moving(0xff40_80ff)), (160.0, 250.0, 5.0));
        // And those between two of its corners: thirty degrees from the nearest, on each side.
        for (colour, place) in [
            (0xff00_80ff, 30.0),
            (0xff00_ff80, 90.0),
            (0xff80_ff00, 150.0),
            (0xffff_8000, 210.0),
            (0xffff_0080, 270.0),
            (0xff80_00ff, 330.0),
        ] {
            assert_eq!(ways(&moving(colour)).0, 180.0 - place, "{colour:x}");
        }
        // White has no place on it.
        assert_eq!(moving(u32::MAX).hue(Of::TintHue), None);
        assert_eq!(ink("").hue(Of::TintHue), None);
    }
}
