//! What a clip shows, before its effects.

use crate::chain::Troubles;
use crate::colour::Ink;
use crate::deck::Clip;
use crate::place::{Lay, Shift};
use crate::value::Value;
use crate::xml::{child, children, number, param, said};
use roxmltree::Node;
use wall_core::{Across, Colour, Down, Form, Gradient, Move, Of, Outline, Shape, Words};

/// The size of a font for letters of size 1, in points.
const LETTER: f32 = 128.0;
/// The outline of a letter of size 1, in points.
const OUTLINE: f32 = 6.0;
/// How far the edge of a shape goes in at the most, in parts of how far its sides are from its middle, when
/// all of the noise counts.
const ROUGH: f32 = 0.31;

#[derive(Debug, Clone)]
pub struct Shown {
    pub what: What,
    pub lay: Lay,
    /// As wide and high as it was made. None when it has no shape of its own.
    pub shape: Option<[f32; 2]>,
    pub share: f32,
    pub moves: Vec<Move>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum What {
    /// As Arena knows it.
    File(String),
    Ndi(String),
    /// The name under which another program sends it.
    Live(String),
    /// A layer or a group of the composition.
    Router(Router),
    Colour(Colour),
    Gradient(Gradient),
    Shape(Shape),
    Text(String, Letters),
    Words(Words, Letters),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Router {
    Group(usize),
    Layer(usize),
}

/// How letters look. The font is known by its name here and not by its file.
#[derive(Debug, Clone, PartialEq)]
pub struct Letters {
    pub font: String,
    /// Bold, Italic and so on, in the words of the font.
    pub face: String,
    /// The size of the font, in points.
    pub size: f32,
    /// So much more from one line to the next than the font has, in lines.
    pub gap: f32,
    /// So much more from one letter to the next than the font has, in sizes.
    pub spacing: f32,
    pub colour: Colour,
    pub outline: Option<Outline>,
    pub across: Across,
    pub down: Down,
    /// The program that writes the text makes all letters of it large.
    pub capitals: bool,
}

/// The size that a clip has, whatever its picture has.
pub fn size(clip: &Clip) -> Option<[f32; 2]> {
    let source = source(clip)?;
    let of = |name, other| {
        let side = number(clip.track, name).or_else(|| source.attribute(other)?.parse().ok());
        side.filter(|side| *side > 0.0)
    };
    Some([of("Width", "width")?, of("Height", "height")?])
}

fn source<'a, 'i>(clip: &Clip<'a, 'i>) -> Option<Node<'a, 'i>> {
    child(child(clip.track, "PrimarySource")?, "VideoSource")
}

/// The picture of a clip. None when it has none of its own, or when it cannot be taken over.
pub fn of(clip: &Clip, canvas: [f32; 2], troubles: &mut Troubles) -> Option<Shown> {
    let source = source(clip)?;
    let frame = size(clip)?;
    let mut note = |what| {
        troubles.insert(what);
    };
    let shown = |what: What| {
        let side = |name| source.attribute(name)?.parse::<f32>().ok();
        let own = side("width").zip(side("height"));
        Shown {
            what,
            lay: Lay::new(frame, [0.0; 2], frame, canvas),
            shape: own.map(|(width, height)| [width, height]),
            share: 1.0,
            moves: Vec::new(),
        }
    };
    let within = |tag, name| child(source, tag)?.attribute(name);
    match source.attribute("type")? {
        "VideoFormatReaderSource" => {
            let file = within("VideoFormatReaderSource", "fileName")?;
            Some(shown(What::File(file.into())))
        }
        "NDIVideoSource" => {
            let name = of_any(source, "NDIVideoInfo", "sourceName")?;
            Some(shown(What::Ndi(name.into())))
        }
        "SpoutVideoSource" => {
            let name = of_any(source, "SpoutInfo", "serverName")?;
            Some(shown(What::Live(name.into())))
        }
        "CompositionRouterVideoSource" => {
            let from = param(source, "Input").and_then(router)?;
            let mut shown = shown(What::Router(from));
            shown.shape = Some(canvas);
            Some(shown)
        }
        "CaptureDeviceVideoSource" => {
            let Some(card) = of_any(source, "CaptureSource", "deviceId") else {
                note("má zdroj, ktorý sa nedá prevziať");
                return None;
            };
            note("ukazuje kameru alebo počítač cez kartu, vyber mu zdroj v sieti");
            let card = card.strip_prefix("DeckLink_").unwrap_or(card);
            Some(shown(What::Ndi(format!("karta {card}"))))
        }
        "GeneratorVideoSource" => {
            let node = child(source, "RenderPass")?;
            match node.attribute("type")? {
                "BlockTextGenerator" | "TextGenerator" => {
                    text(clip.name, node, frame, canvas, &mut note)
                }
                "SolidColor" => {
                    let ink = Ink::read(node, "Color", [255, 0, 0]);
                    let mut shown = shown(What::Colour(ink.colour));
                    shown.shape = None;
                    shown.share = ink.alpha;
                    Some(shown)
                }
                "Gradient" => {
                    let from = Ink::read(node, "Color 1", [255, 0, 0]);
                    let to = Ink::read(node, "Color 2", [255, 128, 0]);
                    let mut shown = shown(What::Gradient(Gradient {
                        from: from.colour,
                        to: to.colour,
                        turn: 90.0,
                        round: false,
                    }));
                    shown.shape = None;
                    shown.share = from.alpha.max(to.alpha);
                    // White and grey stay as they are when all colours go round.
                    let hue = from.hue(Of::Hue).or_else(|| to.hue(Of::Hue));
                    shown.moves = hue.into_iter().collect();
                    Some(shown)
                }
                // Nothing of its own: an effect writes into it.
                "Blank" => None,
                "ShaperGenerator" => shape(node, frame, canvas, &mut note),
                _ => {
                    note("kreslí vzor Areny (čiary, drôty), nie je prevzatý");
                    None
                }
            }
        }
        _ => {
            note("má zdroj, ktorý sa nedá prevziať");
            None
        }
    }
}

/// Wherever in a source Arena has put it.
fn of_any<'a>(source: Node<'a, '_>, tag: &str, name: &str) -> Option<&'a str> {
    let mut all = source.descendants();
    all.find(|one| one.has_tag_name(tag))?.attribute(name)
}

/// Arena counts both from one.
fn router(input: &str) -> Option<Router> {
    let (kind, at) = input.split_once(':')?;
    let at = at.parse::<usize>().ok()?.checked_sub(1)?;
    match kind {
        "1" => Some(Router::Group(at)),
        "3" => Some(Router::Layer(at)),
        _ => None,
    }
}

/// The shape of a clip, or of an effect that draws it over the picture. It lies in the middle of its frame.
pub fn shape(
    node: Node,
    frame: [f32; 2],
    canvas: [f32; 2],
    note: &mut dyn FnMut(&'static str),
) -> Option<Shown> {
    let of = |name, usual: f32| number(node, name).unwrap_or(usual);
    let form = match of("Type", 0.0) as u32 {
        0 => Form::Ellipse,
        2 => Form::Hexagon,
        3 => Form::Box,
        _ => {
            note("má tvar, ktorý tu nie je (prstenec, hviezda, šípka), je bez neho");
            return None;
        }
    };
    // So far its sides are from its middle.
    let reach = of("Size", 0.25) * frame[0] * of("Scale", 1.0);
    let full = Ink::read(node, "Color", [255; 3]);
    let edge = Ink::read(node, "Outline Color", [29, 208, 255]);
    let width = reach * of("Outline", 0.1);
    let has_outline = (0.1..).contains(&width) && edge.alpha > 0.0;
    let hue = full.hue(Of::Hue).or_else(|| edge.hue(Of::Hue));
    let shown = |what, size, shape, share| Shown {
        what,
        lay: Lay::new(size, [0.0; 2], frame, canvas),
        shape,
        share,
        moves: hue.into_iter().collect(),
    };
    // Nothing but the colour of a box that is larger than its frame is seen.
    let is_all = form == Form::Box && !has_outline && frame.iter().all(|side| 2.0 * reach >= *side);
    if is_all {
        return Some(shown(What::Colour(full.colour), frame, None, full.alpha));
    }
    let size = match form {
        Form::Hexagon => [reach * 4.0 / 3.0_f32.sqrt(), reach * 2.0],
        _ => [reach * 2.0; 2],
    };
    let shape = Shape {
        form,
        colour: (full.alpha > 0.0).then_some(full.colour),
        round: 0.0,
        outline: has_outline.then_some(Outline {
            width,
            colour: edge.colour,
        }),
        rough: ROUGH * of("Noise Amount", 0.0).abs() * reach,
    };
    let share = match has_outline {
        true => full.alpha.max(edge.alpha),
        false => full.alpha,
    };
    let mut shown = shown(What::Shape(shape), size, Some(size), share);
    let [right, bottom] = frame.map(|side| side / 2.0);
    if let Err(what) = shown.lay.cut([-right, -bottom, right, bottom]) {
        note(what);
    }
    (reach > 0.0).then_some(shown)
}

/// What a name says about who writes the text.
enum Writer {
    People,
    /// What it writes, and whether in capitals.
    Program(Words, bool),
    /// The second of two that take turns: here one does both.
    Second,
    Unknown,
}

fn writer(name: &str) -> Writer {
    let Some((before, tag)) = name.split_once('#') else {
        return Writer::People;
    };
    let tag = tag.split_whitespace().next().unwrap_or_default();
    let mut capitals = false;
    let words = match tag {
        "timer" => Words::Countdown,
        "sp-title" => Words::Title,
        "sp-subs" => Words::Line,
        "sp-subs-next" => Words::NextLine,
        "sp-subssk" => Words::LineSk,
        "sp-subssk-next" => Words::NextLineSk,
        "bible-a" => Words::Verse,
        "bible-reference-a" => Words::VersePlace,
        "bible-b" | "bible-reference-b" => return Writer::Second,
        // It only hides this one.
        "bible-clear" | "bibleclear" => return Writer::People,
        // ProPresenter wrote verses so: the lines of a slide by their numbers, into one of two. In some
        // names these two stand the other way round, and after them what it does with the text.
        tag => {
            let parts: Vec<&str> = tag.split('-').collect();
            let (line, which) = match parts[..] {
                ["pab", line, which] => (line, which),
                ["pab", which, line, _, ..] => {
                    capitals = parts[3..].contains(&"uc");
                    (line, which)
                }
                _ => return Writer::Unknown,
            };
            let is_verse =
                before.contains("vers") || before.contains("miesto") || before.is_empty();
            match (line, which) {
                (_, "b") if is_verse => return Writer::Second,
                ("1", "a") if is_verse => Words::VersePlace,
                ("2", "a") if is_verse => Words::Verse,
                ("3", "a") if is_verse => Words::VersePlaceEn,
                ("4", "a") if is_verse => Words::VerseEn,
                _ => return Writer::Unknown,
            }
        }
    };
    Writer::Program(words, capitals)
}

/// Whether one of its numbers goes from somewhere to somewhere else.
fn moves(node: Node) -> bool {
    let mut all = children(node, "Params").flat_map(|all| all.children());
    all.any(|one| {
        let [from, to] = Value::written(one, 0.0, [0.0; 2]).ends();
        from != to
    })
}

/// The text of a clip, or of an effect that writes on it. It lies in the middle of its frame.
pub fn text(
    name: &str,
    node: Node,
    frame: [f32; 2],
    canvas: [f32; 2],
    note: &mut dyn FnMut(&'static str),
) -> Option<Shown> {
    let of = |name, usual: f32| number(node, name).unwrap_or(usual);
    let is_plain = node.attribute("type") == Some("TextGenerator");
    let text = param(node, "Text").unwrap_or_default();
    let words = match writer(name) {
        Writer::Second => return None,
        Writer::Unknown => {
            note("text písal iný program, tu sa píše ručne");
            None
        }
        Writer::People if text.trim().is_empty() => return None,
        Writer::People => None,
        Writer::Program(words, capitals) => Some((words, capitals)),
    };
    let times = of("Size", 1.0) * of("Scale", 1.0);
    let (across, down) = match is_plain {
        // All of it is in the middle, and its lines are only aligned to each other.
        true => (Across::Middle, Down::Middle),
        false => (
            match of("Alignment", 1.0) as u32 {
                0 => Across::Left,
                1 => Across::Middle,
                _ => Across::Right,
            },
            match of("AlignmentVertically", 1.0) as u32 {
                0 => Down::Top,
                1 => Down::Middle,
                _ => Down::Bottom,
            },
        ),
    };
    // What each letter does after the one before it. All of them lie beside their place when nothing moves.
    let by_one = of("Animated", 0.0) == 1.0;
    if by_one && moves(node) {
        note("má písmená, ktoré sa hýbu po jednom, prevzaté stoja");
    }
    let aside = |name| match by_one {
        true => Value::read(node, name, 0.0, [0.0; 2]).rest(),
        false => 0.0,
    };
    let ink = Ink::read(node, "Color", [255; 3]);
    let border = Ink::read(node, "Outline Color", [255, 0, 0]);
    let wide = OUTLINE * of("Outline Width", 0.0) * times;
    let outline = (wide >= 0.1 && border.alpha > 0.0).then_some(Outline {
        width: wide,
        colour: border.colour,
    });
    let beside = [
        of("Position X", 0.0) + aside("Animated Position X"),
        of("Position Y", 0.0) + aside("Animated Position Y"),
    ];
    let wide = if is_plain {
        frame[0]
    } else {
        of("Line Width", canvas[0])
    };
    let mut lay = Lay::letters([wide.max(1.0), frame[1]], beside, frame, canvas);
    let turn = of("Rotation", 0.0).to_degrees();
    if turn != 0.0 {
        lay.shift(&Shift {
            turn: Value::of(turn),
            ..Shift::default()
        });
    }
    let seen = Value::read(node, "Opacity", 1.0, [0.0, 1.0]);
    let letters = Letters {
        font: said(node, "Font").unwrap_or("Arial").into(),
        face: said(node, "Style").unwrap_or("Bold").into(),
        size: LETTER * times,
        gap: of("Spacing Y", 0.0) / 100.0,
        // In points for letters of size 1.
        spacing: of("Spacing X", 0.0) / LETTER,
        colour: ink.colour,
        outline,
        across,
        down,
        capitals: words.is_some_and(|(_, capitals)| capitals),
    };
    let what = match words {
        Some((words, _)) => What::Words(words, letters),
        None => What::Text(text.into(), letters),
    };
    Some(Shown {
        what,
        lay,
        shape: None,
        share: ink.alpha * seen.ends()[0].max(seen.ends()[1]),
        moves: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_says_who_writes_the_text() {
        let of = |name| match writer(name) {
            Writer::People => "people".to_owned(),
            Writer::Second => "second".into(),
            Writer::Unknown => "unknown".into(),
            Writer::Program(words, false) => format!("{words:?}"),
            Writer::Program(words, true) => format!("{words:?} in capitals"),
        };
        for (name, wanted) in [
            ("VITAJTE", "people"),
            ("#timer", "Countdown"),
            ("Odpočet #timer malý", "Countdown"),
            ("#sp-subs", "Line"),
            ("#sp-subssk", "LineSk"),
            ("#bible-a", "Verse"),
            ("#bible-reference-a", "VersePlace"),
            ("#bible-b", "second"),
            ("NAZOV #bible-clear", "people"),
            ("#bibleclear", "people"),
            ("miesto #pab-1-a", "VersePlace"),
            ("vers #pab-2-a", "Verse"),
            ("miesto #pab-3-a", "VersePlaceEn"),
            ("vers #pab-4-a", "VerseEn"),
            ("vers #pab-2-b", "second"),
            ("#pab-2-a", "Verse"),
            ("#pab-5-a", "unknown"),
            ("#pab-A", "unknown"),
            ("OZNAMY #pab", "unknown"),
            ("#pab-a-1-uc-rd-rc", "VersePlace in capitals"),
            ("#pab-a-2-uc-re-rd-rc", "Verse in capitals"),
            ("#pab-a-2-re", "Verse"),
            ("#pab-b-1-uc-rd-rc", "second"),
            ("#pab-c-1-uc", "unknown"),
        ] {
            assert_eq!(of(name), wanted, "{name}");
        }
    }

    #[test]
    fn a_router_names_a_group_or_a_layer() {
        assert_eq!(router("1:1"), Some(Router::Group(0)));
        assert_eq!(router("3:24"), Some(Router::Layer(23)));
        assert_eq!(router("0:1"), None);
        assert_eq!(router("3:0"), None);
        assert_eq!(router("3"), None);
    }
}
