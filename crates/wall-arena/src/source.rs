//! What a clip shows, before its effects.

use crate::chain::Troubles;
use crate::colour::Ink;
use crate::deck::Clip;
use crate::place::{Lay, Shift};
use crate::value::Value;
use crate::xml::{child, number, param, said};
use roxmltree::Node;
use wall_core::{Across, Colour, Down, Gradient, Move, Of, Outline, Words};

/// A letter of size 1 is so many points high, with what is above and below it.
const LETTER: f32 = 144.0;
/// From one line to the next, in heights of the letters. Each font has its own, and most are near this.
const LINE: f32 = 1.05;
/// The outline of a letter of size 1, in points.
const OUTLINE: f32 = 6.0;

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
    Text(String, Letters),
    Words(Words, Letters),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Router {
    Group(usize),
    Layer(usize),
}

/// How letters look. The font is known by its name here and not by its file, and its numbers are needed to
/// know how large its letters are.
#[derive(Debug, Clone, PartialEq)]
pub struct Letters {
    pub font: String,
    /// Bold, Italic and so on, in the words of the font.
    pub face: String,
    /// From the top of the highest letter to the bottom of the lowest one, in points.
    pub height: f32,
    /// So much more from one line to the next than the font has, in heights.
    pub gap: f32,
    pub colour: Colour,
    pub outline: Option<Outline>,
    pub across: Across,
    pub down: Down,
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
    let mut note = |what| *troubles.entry(what).or_default() += 1;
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
            note("ukazuje kameru alebo počítač cez kartu, treba ho pridať ručne");
            None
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
                    shown.moves = match [from.is_grey(), to.is_grey()] {
                        [_, true] => from.hue(Of::Hue),
                        [true, _] => to.hue(Of::Hue),
                        _ => from.hue(Of::Hue).or_else(|| to.hue(Of::Hue)),
                    }
                    .into_iter()
                    .collect();
                    Some(shown)
                }
                // Nothing of its own: an effect writes into it.
                "Blank" => None,
                "ShaperGenerator" => {
                    note("kreslí tvar (Shaper), nie je prevzatý");
                    None
                }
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

/// What a name says about who writes the text.
enum Writer {
    People,
    Program(Words),
    /// The second of two that take turns: here one does both.
    Second,
    Unknown,
}

fn writer(name: &str) -> Writer {
    let Some((before, tag)) = name.split_once('#') else {
        return Writer::People;
    };
    let tag = tag.split_whitespace().next().unwrap_or_default();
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
        // ProPresenter wrote verses so: the lines of a slide by their numbers, into one of two.
        tag => {
            let mut parts = tag.split('-');
            let of = [parts.next(), parts.next(), parts.next(), parts.next()];
            let [Some("pab"), Some(line), Some(which), None] = of else {
                return Writer::Unknown;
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
    Writer::Program(words)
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
    let words = match writer(name) {
        Writer::Second => return None,
        Writer::Unknown => {
            note("má text z iného programu, ktorý tu nie je napojený");
            return None;
        }
        Writer::People => None,
        Writer::Program(words) => Some(words),
    };
    let text = param(node, "Text").unwrap_or_default();
    if words.is_none() && text.trim().is_empty() {
        return None;
    }
    let times = of("Size", 1.0) * of("Scale", 1.0);
    let height = LETTER * times;
    let gap = of("Spacing Y", 0.0) / 100.0;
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
    if of("Animated", 0.0) == 1.0 {
        note("má písmená, ktoré prichádzajú po jednom, prevzatý je celý text naraz");
    }
    if (of("Spacing X", 0.0) * of("Size", 1.0)).abs() > height / 20.0 {
        note("má iné medzery medzi písmenami");
    }
    let ink = Ink::read(node, "Color", [255; 3]);
    let border = Ink::read(node, "Outline Color", [255, 0, 0]);
    let wide = OUTLINE * of("Outline Width", 0.0) * times;
    let outline = (wide > 0.1 && border.alpha > 0.0).then_some(Outline {
        width: wide,
        colour: border.colour,
    });
    // Empty lines of a text move the others away from them. The last one is none.
    let lines: Vec<&str> = text.split('\n').map(str::trim).collect();
    let is_empty = |line: &&&str| line.is_empty();
    let before = lines.iter().take_while(is_empty).count();
    let after = lines.iter().rev().take_while(is_empty).count();
    let [before, after] = [before as f32, after.saturating_sub(1) as f32];
    let by = match down {
        _ if words.is_some() => 0.0,
        Down::Top => before,
        Down::Middle => (before - after) / 2.0,
        Down::Bottom => -after,
    };
    let beside = [
        of("Position X", 0.0),
        of("Position Y", 0.0) + by * height * (LINE + gap),
    ];
    let wide = if is_plain {
        frame[0]
    } else {
        of("Line Width", 1920.0)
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
        height,
        gap,
        colour: ink.colour,
        outline,
        across,
        down,
    };
    let what = match words {
        Some(words) => What::Words(words, letters),
        None => What::Text(text.trim_matches(['\n', ' ']).into(), letters),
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
            Writer::Program(words) => format!("{words:?}"),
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
            ("miesto #pab-1-a", "VersePlace"),
            ("vers #pab-2-a", "Verse"),
            ("miesto #pab-3-a", "VersePlaceEn"),
            ("vers #pab-4-a", "VerseEn"),
            ("vers #pab-2-b", "second"),
            ("#pab-2-a", "Verse"),
            ("#pab-5-a", "unknown"),
            ("#pab-A", "unknown"),
            ("OZNAMY #pab", "unknown"),
            ("#pab-a-1-uc-rd-rc", "unknown"),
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
