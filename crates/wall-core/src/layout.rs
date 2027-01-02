//! The stage that is played on: its LED panels, which may hang apart, and the outputs that feed them.
//!
//! A scene is laid on the stage, and each panel shows the part of it that lies behind the panel. So a
//! picture goes on behind a gap, and nothing is drawn there.

use crate::show::rename;
use crate::{Arrangement, CANVAS, Element, Place, SCREEN, Scene, Tone};
use serde::{Deserialize, Serialize, Serializer};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// All outputs lie beside each other in one picture of the card, which has at most so many points a side.
pub const LARGEST: u32 = 8192;
/// What the page gets of a stage that no output shows as a whole fits into this.
const VIEW: [f32; 2] = [1290.0, 720.0];
/// Boxes of people who measured by hand touch each other when they are so near, in points.
const NEAR: f32 = 0.5;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Layout {
    /// Of the stage, in its own points: any measure will do that is the same everywhere.
    pub size: [f32; 2],
    #[serde(default, rename = "output")]
    pub outputs: Vec<Output>,
    #[serde(default, rename = "panel")]
    pub panels: Vec<Panel>,
    #[serde(default, rename = "spot", skip_serializing_if = "Vec::is_empty")]
    pub spots: Vec<Spot>,
    /// Panels and spots that one name stands for.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub groups: BTreeMap<String, Vec<String>>,
    /// Ways to lie on it that an element can take by name.
    #[serde(default, rename = "arrangement", skip_serializing_if = "Vec::is_empty")]
    pub arrangements: Vec<Arrangement>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backdrop: Option<Backdrop>,
}

/// A photo or a drawing of the stage. It lies behind the panels where people look at all of the stage, and
/// no panel shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Backdrop {
    /// From the folder of the films and pictures.
    pub file: String,
    /// Left, top, width, height on the stage, which it fills. Without it that is all of the stage.
    #[serde(default, with = "maybe_four", skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "schema", schemars(with = "Option<[f32; 4]>"))]
    pub place: Option<Place>,
    /// 1 as it is, 0 nothing of it.
    #[serde(
        default = "whole",
        skip_serializing_if = "is_whole",
        serialize_with = "write_plain"
    )]
    pub brightness: f32,
}

/// A picture that leaves the computer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Output {
    pub name: String,
    pub size: [u32; 2],
    /// It shows the whole stage with every panel at its place, for people.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub overview: bool,
    /// How its colours are changed, after those of its panels. What an overview shows stays as it is.
    #[serde(default, skip_serializing_if = "Tone::is_usual")]
    pub tone: Tone,
}

impl Output {
    /// Whether whoever has this one can go on with the other: it has the same name and as many points.
    fn is_as(&self, other: &Output) -> bool {
        let of = |output: &Output| (output.size, output.overview);
        self.name == other.name && of(self) == of(other)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Panel {
    pub name: String,
    /// Where it hangs: left, top, width, height on the stage.
    #[serde(with = "four")]
    #[cfg_attr(feature = "schema", schemars(with = "[f32; 4]"))]
    pub place: Place,
    /// Which part of a film is for it, when the film was made for a map of the panels and not for the
    /// stage.
    #[serde(default, with = "maybe_four", skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "schema", schemars(with = "Option<[f32; 4]>"))]
    pub map: Option<Place>,
    /// Where its points are in the outputs. It may be in more than one.
    #[serde(default)]
    pub to: Vec<To>,
    /// How its colours are changed. An overview shows it as the scene is.
    #[serde(default, skip_serializing_if = "Tone::is_usual")]
    pub tone: Tone,
    /// The outlines of what has lights, when that is not all of it: in parts of its width and height, from
    /// 0 to 1. An outline within another one is a hole.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        serialize_with = "write_lines"
    )]
    pub shape: Vec<Vec<[f32; 2]>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct To {
    /// The name of the output.
    pub output: String,
    /// Left, top, width, height in it.
    #[serde(with = "four")]
    #[cfg_attr(feature = "schema", schemars(with = "[f32; 4]"))]
    pub at: Place,
    /// How the panel hangs: turned so far with the clock.
    #[serde(default, skip_serializing_if = "Turn::is_none")]
    pub turn: Turn,
}

/// In degrees, from 0 up to 360. A quarter more or less is how a panel hangs, and the rest how far askew.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(try_from = "f32", into = "f64")]
#[cfg_attr(feature = "schema", schemars(with = "f32"))]
pub struct Turn(f32);

impl Turn {
    pub const NONE: Turn = Turn(0.0);

    /// None when it is no number.
    pub fn new(degrees: f32) -> Option<Turn> {
        let degrees = degrees.is_finite().then(|| degrees.rem_euclid(360.0))?;
        // A little less than nothing is rounded to a whole one.
        Some(Turn(if degrees < 360.0 { degrees } else { 0.0 }))
    }

    pub fn is_none(&self) -> bool {
        *self == Turn::NONE
    }

    pub fn degrees(self) -> f32 {
        self.0
    }

    /// The nearest number of quarters, 0 to 3.
    pub fn quarters(self) -> usize {
        (self.0 / 90.0).round() as usize % 4
    }

    /// The sides of what is so large on the stage, for who looks at the panel as it was made.
    pub fn sides(self, [width, height]: [f32; 2]) -> [f32; 2] {
        if self.quarters() % 2 == 1 {
            [height, width]
        } else {
            [width, height]
        }
    }
}

impl From<Turn> for f64 {
    fn from(turn: Turn) -> f64 {
        plain(turn.0)
    }
}

impl TryFrom<f32> for Turn {
    type Error = &'static str;

    fn try_from(degrees: f32) -> Result<Turn, &'static str> {
        Turn::new(degrees).ok_or("a turn has to be a number of degrees")
    }
}

/// A place with a name that is no panel: where a logo or a verse goes. It has one of the two.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Spot {
    pub name: String,
    #[serde(default, with = "maybe_four", skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "schema", schemars(with = "Option<[f32; 4]>"))]
    pub place: Option<Place>,
    /// In the map of films, see [`Panel::map`].
    #[serde(default, with = "maybe_four", skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "schema", schemars(with = "Option<[f32; 4]>"))]
    pub map: Option<Place>,
}

pub(crate) fn whole() -> f32 {
    1.0
}

pub(crate) fn is_whole(number: &f32) -> bool {
    *number == 1.0
}

/// As a person writes it: 0.8 and not 0.800000011920929, which is the same number of this type.
pub(crate) fn plain(number: f32) -> f64 {
    let text = number.to_string();
    text.parse().unwrap_or(f64::from(number))
}

pub(crate) fn write_plain<S: Serializer>(number: &f32, to: S) -> Result<S::Ok, S::Error> {
    plain(*number).serialize(to)
}

fn write_lines<S: Serializer>(lines: &[Vec<[f32; 2]>], to: S) -> Result<S::Ok, S::Error> {
    let lines = lines.iter();
    let lines = lines.map(|line| line.iter().map(|one| one.map(plain)).collect::<Vec<_>>());
    lines.collect::<Vec<_>>().serialize(to)
}

/// A place without a turn, as its four numbers.
mod four {
    use crate::Place;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(is: &Place, to: S) -> Result<S::Ok, S::Error> {
        [is.left, is.top, is.width, is.height]
            .map(super::plain)
            .serialize(to)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Place, D::Error> {
        <[f32; 4]>::deserialize(from).map(Place::from)
    }
}

mod maybe_four {
    use crate::Place;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(is: &Option<Place>, to: S) -> Result<S::Ok, S::Error> {
        let four = is.map(|is| [is.left, is.top, is.width, is.height]);
        four.map(|four| four.map(super::plain)).serialize(to)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Place>, D::Error> {
        Ok(Option::<[f32; 4]>::deserialize(from)?.map(Place::from))
    }
}

/// The wall of the hall: three screens beside each other in one output.
impl Default for Layout {
    fn default() -> Layout {
        let [width, height] = CANVAS;
        let output = "stena";
        let screen = |(name, number): (&str, f32)| {
            let place = Place::from([number * SCREEN, 0.0, SCREEN, height]);
            Panel {
                name: name.into(),
                place,
                map: None,
                to: vec![To {
                    output: output.into(),
                    at: place,
                    turn: Turn::NONE,
                }],
                tone: Tone::USUAL,
                shape: Vec::new(),
            }
        };
        Layout {
            size: CANVAS,
            outputs: vec![Output {
                name: output.into(),
                size: [width as u32, height as u32],
                overview: false,
                tone: Tone::USUAL,
            }],
            panels: [("vľavo", 0.0), ("stred", 1.0), ("vpravo", 2.0)]
                .map(screen)
                .into(),
            spots: Vec::new(),
            groups: BTreeMap::new(),
            arrangements: Vec::new(),
            backdrop: None,
        }
    }
}

/// What is wrong with a stage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unfit {
    Size,
    NoOutputs,
    /// An output is called nothing.
    NoName,
    /// Two panels, spots or groups have this name.
    Twice(String),
    OutputTwice(String),
    OutputSize(String),
    /// All outputs together have so many points.
    Large([u32; 2]),
    /// The panel or spot has no size, or something in it is no number.
    Place(String),
    /// The panel goes into an output that there is not.
    NoOutput(String, String),
    /// Nothing of the panel lies in its output.
    Beside(String, String),
    /// The colours of the panel or the output are changed by numbers that cannot be.
    Tone(String),
    Shape(String),
    /// The group has a name in it that is no panel and no spot.
    Member(String, String),
    /// The arrangement has no part.
    NoPart(String),
    /// The arrangement is to be on this, which the stage has not.
    On(String, String),
    /// The photo has no name, no size, or a brightness that is none.
    Backdrop,
}

impl fmt::Display for Unfit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unfit::Size => write!(f, "pódium nemá rozmer"),
            Unfit::NoOutputs => write!(f, "pódium nemá výstup"),
            Unfit::NoName => write!(f, "výstup nemá meno"),
            Unfit::Twice(name) => write!(f, "meno „{name}“ je na pódiu dvakrát"),
            Unfit::OutputTwice(name) => write!(f, "dva výstupy sa volajú „{name}“"),
            Unfit::OutputSize(name) => {
                write!(f, "výstup „{name}“ musí mať 1 až {LARGEST} bodov na stranu")
            }
            Unfit::Large([width, height]) => write!(
                f,
                "výstupy majú spolu {width} × {height} bodov, najviac môžu mať {LARGEST} na stranu"
            ),
            Unfit::Place(name) => write!(f, "„{name}“ nemá miesto na pódiu"),
            Unfit::NoOutput(name, output) => {
                write!(
                    f,
                    "panel „{name}“ ide do výstupu „{output}“, ktorý tu nie je"
                )
            }
            Unfit::Beside(name, output) => {
                write!(f, "panel „{name}“ je celý mimo výstupu „{output}“")
            }
            Unfit::Tone(name) => write!(
                f,
                "„{name}“ musí mať jas a kontrast 0 až 2 a červenú, zelenú a modrú −1 až 1"
            ),
            Unfit::Shape(name) => {
                write!(f, "obrys panela „{name}“ musí mať aspoň tri body od 0 do 1")
            }
            Unfit::Member(group, name) => {
                write!(f, "v skupine „{group}“ je „{name}“, čo na pódiu nie je")
            }
            Unfit::NoPart(name) => write!(f, "rozloženie „{name}“ nemá ani jednu časť"),
            Unfit::On(name, on) => {
                write!(
                    f,
                    "rozloženie „{name}“ má byť na „{on}“, čo na pódiu nie je"
                )
            }
            Unfit::Backdrop => write!(f, "fotka pódia nemá súbor, rozmer alebo jas od 0 do 1"),
        }
    }
}

impl std::error::Error for Unfit {}

/// An element where it is on this stage.
#[derive(Debug, Clone, PartialEq)]
pub struct Laid {
    /// When it is whole in each of several panels, the name has that of the panel in it too.
    pub element: Element,
    /// How it is called in its scene.
    pub of: String,
    pub place: Place,
    /// The place is in the map of films and not on the stage.
    pub is_mapped: bool,
    /// The panels that show it. Empty: all of them.
    pub on: Vec<String>,
    pub lies: Lies,
}

/// How a layer lies on the wall.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lies {
    /// Each of its elements does what it does with all that is under it.
    #[default]
    Open,
    /// They do it only with each other, and what comes out lies over the layers under it.
    Apart,
    /// No panel shows it. So its elements are wherever they lie, also beside the panels.
    Aside,
}

impl Laid {
    /// See [`Scene::rename_places`].
    pub(crate) fn rename_places(&mut self, names: &BTreeMap<String, String>) {
        for on in &mut self.on {
            rename(on, names);
        }
        let element = &mut self.element;
        element.rename_places(names);
        let is_it = |(_, was): &(&String, &String)| element.name.ends_with(&format!(" · {was}"));
        if let Some((new, was)) = names.iter().find(is_it).filter(|_| element.each) {
            let last = element.name.len() - was.len();
            element.name.replace_range(last.., new);
        }
    }
}

/// What of a panel lies in the picture of all outputs: what is in `from` is drawn in `to`. For one that
/// hangs turned everything is turned back before, around the middle of the panel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Window<'a> {
    pub panel: &'a Panel,
    pub from: Place,
    /// The same part of a film that was made for the map.
    pub map: Place,
    /// On whole points.
    pub to: Place,
    pub turn: Turn,
    /// Of the panel, and of its output.
    pub tones: [Tone; 2],
    /// For people, in an output that shows all of the stage.
    pub is_overview: bool,
}

/// A name that an element can be on.
enum Spread<'a> {
    Panel(&'a Panel),
    Spot(&'a Spot),
}

impl Spread<'_> {
    fn name(&self) -> &str {
        match self {
            Spread::Panel(panel) => &panel.name,
            Spread::Spot(spot) => &spot.name,
        }
    }

    fn place(&self, is_mapped: bool) -> Option<Place> {
        match self {
            Spread::Panel(panel) if is_mapped => Some(panel.mapped()),
            Spread::Panel(panel) => Some(panel.place),
            Spread::Spot(spot) if is_mapped => spot.map,
            Spread::Spot(spot) => spot.place,
        }
    }
}

impl Panel {
    /// Its part of a film that was made for the map. Without one the map is the stage.
    pub fn mapped(&self) -> Place {
        self.map.unwrap_or(self.place)
    }
}

/// Outputs below each other, and in another column where one would end below `high`.
fn columns(outputs: &[Output], high: u32) -> impl Iterator<Item = ([u32; 2], &Output)> {
    let [mut left, mut top, mut wide] = [0_u32; 3];
    outputs.iter().map(move |output| {
        let [width, height] = output.size;
        // At the top of a column nothing is `wide` yet, so one that is too high for any stays there.
        if top.saturating_add(height) > high {
            left = left.saturating_add(wide);
            [top, wide] = [0, 0];
        }
        let begin = [left, top];
        top = top.saturating_add(height);
        wide = wide.max(width);
        (begin, output)
    })
}

/// See [`Layout::points`].
fn points<'a>(places: impl Iterator<Item = ([u32; 2], &'a Output)>) -> [u32; 2] {
    places.fold([0, 0], |[right, bottom], ([left, top], output)| {
        let [width, height] = output.size;
        let end = top.saturating_add(height);
        let end = end.saturating_add(u32::from(left > 0));
        [right.max(left.saturating_add(width)), bottom.max(end)]
    })
}

/// What of a place lies within this size, and which part of it that is: left, top, right and bottom from
/// 0 to 1. None when nothing does.
fn inside(at: &Place, [width, height]: [f32; 2]) -> Option<(Place, [f32; 4])> {
    let [left, top] = [at.left.max(0.0), at.top.max(0.0)];
    let right = (at.left + at.width).min(width);
    let bottom = (at.top + at.height).min(height);
    let part = [
        (left - at.left) / at.width,
        (top - at.top) / at.height,
        (right - at.left) / at.width,
        (bottom - at.top) / at.height,
    ];
    let place = Place::from([left, top, right - left, bottom - top]);
    place.has_size().then_some((place, part))
}

impl Layout {
    /// The points of all outputs together. Behind one that does not begin at the left edge there is a row
    /// more: NDI reads whole rows from where the picture begins.
    pub fn points(&self) -> [u32; 2] {
        points(self.places())
    }

    /// Whether the outputs are the same ones, so that the pictures go on through a change to the other
    /// stage. How their colours are changed may be another.
    pub fn goes_on_as(&self, other: &Layout) -> bool {
        let mut both = self.outputs.iter().zip(&other.outputs);
        self.outputs.len() == other.outputs.len() && both.all(|(one, other)| one.is_as(other))
    }

    /// So many points a film has across that was made for the map. 0 without a map.
    pub fn map_width(&self) -> u32 {
        let maps = self.panels.iter().filter_map(|panel| panel.map);
        let ends = maps.map(|map| (map.left + map.width).ceil() as u32);
        ends.max().unwrap_or(0)
    }

    /// The outputs, and where each one begins in the picture: below each other, and in as many columns as
    /// make it the smallest.
    pub fn places(&self) -> impl Iterator<Item = ([u32; 2], &Output)> {
        let ends = self.outputs.iter().scan(0_u32, |end, output| {
            *end = end.saturating_add(output.size[1]);
            Some(*end)
        });
        let size = |high: &u32| {
            let [width, height] = points(columns(&self.outputs, *high));
            let area = u64::from(width) * u64::from(height);
            // One that is too large only when there is no other.
            (width.max(height) > LARGEST, area)
        };
        // The first of those that are the same has the fewest columns.
        let ends: Vec<u32> = ends.collect();
        // One row less than there can be, see [`Layout::points`].
        let high = ends.into_iter().rev().chain([LARGEST - 1]);
        let high = high.min_by_key(size);
        columns(&self.outputs, high.unwrap_or(0))
    }

    /// What is drawn where in the picture of all outputs.
    pub fn windows(&self) -> Vec<Window<'_>> {
        let mut windows = Vec::new();
        for (begin, output) in self.places() {
            let begin = begin.map(|side| side as f32);
            let size = output.size.map(|side| side as f32);
            let (scale, edge) = self.seen_in(output);
            for panel in &self.panels {
                let of_it = panel.to.iter().filter(|to| to.output == output.name);
                let tones = [panel.tone, output.tone];
                let of_it = of_it.map(|to| (to.at, to.turn, tones, false));
                let mut places: Vec<_> = of_it.collect();
                if output.overview {
                    let at = Place::from([
                        edge[0] + panel.place.left * scale,
                        edge[1] + panel.place.top * scale,
                        panel.place.width * scale,
                        panel.place.height * scale,
                    ]);
                    places.push((at, Turn::NONE, [Tone::USUAL; 2], true));
                }
                windows.extend(
                    places
                        .into_iter()
                        .filter_map(|(at, turn, tones, is_overview)| {
                            let (to, part) = inside(&at.on_points(), size)?;
                            Some(Window {
                                panel,
                                from: panel.place.upright(turn).part(part),
                                map: panel.mapped().upright(turn).part(part),
                                to: Place {
                                    left: to.left + begin[0],
                                    top: to.top + begin[1],
                                    ..to
                                },
                                turn,
                                tones,
                                is_overview,
                            })
                        }),
                );
            }
        }
        windows
    }

    /// How the panels lie in a picture of this size that has a part of the stage.
    pub fn within(&self, part: &Place, size: [f32; 2]) -> Vec<Window<'_>> {
        let scale = [size[0] / part.width, size[1] / part.height];
        let windows = self.panels.iter().filter_map(|panel| {
            let at = Place::from([
                (panel.place.left - part.left) * scale[0],
                (panel.place.top - part.top) * scale[1],
                panel.place.width * scale[0],
                panel.place.height * scale[1],
            ]);
            let (to, seen) = inside(&at.on_points(), size)?;
            Some(Window {
                panel,
                from: panel.place.part(seen),
                map: panel.mapped().part(seen),
                to,
                turn: Turn::NONE,
                tones: [Tone::USUAL; 2],
                is_overview: true,
            })
        });
        windows.collect()
    }

    /// The output that shows all of the stage and nothing beside it, and where it begins: an overview of
    /// the same shape, or one that is the stage point by point.
    pub fn whole(&self) -> Option<([u32; 2], &Output)> {
        let is_whole = |(_, output): &([u32; 2], &Output)| {
            let is_there = |panel: &Panel| {
                let is_it =
                    |to: &To| to.output == output.name && to.at == panel.place && to.turn.is_none();
                panel.to.iter().any(is_it)
            };
            output.size.map(|side| side as f32) == self.size && self.panels.iter().all(is_there)
        };
        let is_full = |(_, output): &([u32; 2], &Output)| {
            let [width, height] = output.size.map(|side| side as f32);
            let shape = self.size[0] / self.size[1];
            // To a point: its sides are whole numbers.
            let is_near =
                (width / shape - height).abs() < 1.0 || (height * shape - width).abs() < 1.0;
            output.overview && is_near
        };
        let overview = self.places().find(is_full);
        // What goes to panels has no photo behind them.
        let whole = || self.places().find(is_whole);
        overview.or_else(|| whole().filter(|_| self.backdrop.is_none()))
    }

    /// An output without a name that shows all of the stage and goes nowhere: a picture for the page.
    fn overview(&self) -> Output {
        let [width, height] = self.size;
        let scale = (VIEW[0] / width).min(VIEW[1] / height);
        Output {
            name: String::new(),
            size: self.size.map(|side| ((side * scale).round() as u32).max(1)),
            overview: true,
            tone: Tone::USUAL,
        }
    }

    /// As it is drawn: the same outputs, and behind them one for the page when none of them shows all of
    /// the stage.
    pub fn drawn(&self) -> Layout {
        let more = self.whole().is_none().then(|| self.overview());
        let outputs = self.outputs.iter().cloned().chain(more);
        Layout {
            outputs: outputs.collect(),
            ..self.clone()
        }
    }

    /// A stage of this size that is one panel, for a picture that is looked at alone.
    pub fn plain(size: [f32; 2]) -> Layout {
        let all = Place::from([0.0, 0.0, size[0], size[1]]);
        let panel = Panel {
            name: String::new(),
            place: all,
            map: None,
            to: Vec::new(),
            tone: Tone::USUAL,
            shape: Vec::new(),
        };
        Layout {
            size,
            outputs: Vec::new(),
            panels: vec![panel],
            spots: Vec::new(),
            groups: BTreeMap::new(),
            arrangements: Vec::new(),
            backdrop: None,
        }
    }

    /// The same stage with only the output that shows all of it.
    pub fn view(&self) -> Layout {
        let whole = self.whole().map(|(_, output)| output.clone());
        Layout {
            outputs: vec![whole.unwrap_or_else(|| self.overview())],
            ..self.clone()
        }
    }

    /// Where the photo of the stage is drawn, and what part of the stage it is for: once in every output
    /// that shows all of it.
    pub fn backdrops(&self) -> Vec<(Place, Place)> {
        let outputs = self.places().filter(|(_, output)| output.overview);
        let outputs = outputs.filter(|_| self.backdrop.is_some());
        let all = outputs.map(|(begin, output)| {
            let [left, top] = begin.map(|side| side as f32);
            let (scale, edge) = self.seen_in(output);
            let [width, height] = self.size.map(|side| side * scale);
            let to = Place::from([left + edge[0], top + edge[1], width, height]);
            (
                Place::from([0.0, 0.0, self.size[0], self.size[1]]),
                to.on_points(),
            )
        });
        all.collect()
    }

    /// How large the stage is in an output that shows all of it, and where it begins there: as large as
    /// it fits, in the middle.
    fn seen_in(&self, output: &Output) -> (f32, [f32; 2]) {
        let size = output.size.map(|side| side as f32);
        let scale = (size[0] / self.size[0]).min(size[1] / self.size[1]);
        let edge = [0, 1].map(|side| (size[side] - self.size[side] * scale) / 2.0);
        (scale, edge)
    }

    fn named<'a>(&'a self, name: &str) -> Option<Spread<'a>> {
        let panel = self.panels.iter().find(|panel| panel.name == name);
        let spot = || self.spots.iter().find(|spot| spot.name == name);
        panel
            .map(Spread::Panel)
            .or_else(|| spot().map(Spread::Spot))
    }

    /// Whether an element can be on this.
    pub fn has(&self, name: &str) -> bool {
        self.groups.contains_key(name) || self.named(name).is_some()
    }

    /// Everything that an element can be on: groups, panels and spots.
    pub fn names(&self) -> Vec<String> {
        let panels = self.panels.iter().map(|one| &one.name);
        let spots = self.spots.iter().map(|one| &one.name);
        let all = self.groups.keys().chain(panels).chain(spots);
        all.cloned().collect()
    }

    /// Whether an element can lie as this.
    pub fn has_arrangement(&self, name: &str) -> bool {
        self.arrangements.iter().any(|one| one.name == name)
    }

    /// The panels and spots of these names, each of them once.
    fn spreads(&self, names: &[String]) -> Vec<Spread<'_>> {
        let members = names.iter().flat_map(|name| match self.groups.get(name) {
            Some(members) => members.iter().collect(),
            None => vec![name],
        });
        let mut seen = BTreeSet::new();
        members
            .filter(|name| seen.insert(name.as_str()))
            .filter_map(|name| self.named(name))
            .collect()
    }

    /// Where the elements of a scene are. Left out is one that is only on what this stage has not.
    pub fn lay(&self, scene: &Scene) -> Vec<Laid> {
        scene
            .elements
            .iter()
            .flat_map(|one| self.put(one))
            .collect()
    }

    pub(crate) fn put(&self, element: &Element) -> Vec<Laid> {
        if let Some(name) = &element.arranged {
            return self.arrange(element, name);
        }
        let spreads = self.spreads(&element.on);
        let of = &element.name;
        let laid = |element: Element, place: Place, is_mapped: bool, on: &[&Spread]| {
            // On a spot it is seen wherever there is a panel.
            let is_everywhere = on.iter().any(|one| matches!(one, Spread::Spot(_)));
            let names = on.iter().map(|one| one.name().to_string());
            Laid {
                of: of.clone(),
                element,
                place,
                is_mapped,
                on: names.filter(|_| !is_everywhere).collect(),
                lies: Lies::Open,
            }
        };
        if let Some(place) = element.place {
            if !element.on.is_empty() && spreads.is_empty() {
                return Vec::new();
            }
            let on: Vec<_> = spreads.iter().collect();
            return vec![laid(element.clone(), place, element.mapped, &on)];
        }
        // A spot that is only in the map takes the others there too.
        let is_mapped =
            |ones: &[&Spread]| element.mapped || ones.iter().any(|one| one.place(false).is_none());
        if element.each {
            let one = |one: &Spread| {
                let is_mapped = is_mapped(&[one]);
                let mut element = element.clone();
                element.name = format!("{} · {}", element.name, one.name());
                Some(laid(element, one.place(is_mapped)?, is_mapped, &[one]))
            };
            return spreads.iter().filter_map(one).collect();
        }
        let on: Vec<_> = spreads.iter().collect();
        let is_mapped = is_mapped(&on);
        let places = on.iter().filter_map(|one| one.place(is_mapped));
        let around = places.reduce(|one, other| one.around(&other));
        let laid = around.map(|around| laid(element.clone(), around, is_mapped, &on));
        laid.into_iter().collect()
    }

    /// The panels that show it, and where: on the stage, or in the map when it is laid there.
    fn shown_on<'a>(&'a self, laid: &'a Laid) -> impl Iterator<Item = (&'a Panel, Place)> {
        let panels = self.panels.iter();
        let panels = panels.filter(|one| laid.on.is_empty() || laid.on.contains(&one.name));
        panels.map(|one| match laid.is_mapped {
            true => (one, one.mapped()),
            false => (one, one.place),
        })
    }

    /// How many points of an output one point of this element has at most.
    pub fn grain(&self, laid: &Laid) -> f32 {
        let scales = self.shown_on(laid).flat_map(|(panel, place)| {
            let scale = move |to: &To| {
                let [width, height] = to.turn.sides([place.width, place.height]);
                (to.at.width / width).max(to.at.height / height)
            };
            panel.to.iter().map(scale)
        });
        // An overview is for people, and never finer than what the panels show.
        scales.reduce(f32::max).unwrap_or(1.0)
    }

    /// The box around all panels that show it: no letter is beside it.
    pub fn bounds(&self, laid: &Laid) -> Option<Place> {
        let places = self.shown_on(laid).map(|(_, place)| place);
        places.reduce(|one, other| one.around(&other))
    }

    /// Where between the panels nothing of it is seen from top to bottom: from and to, across. Panels that
    /// touch have a gap of no width there.
    pub fn gaps(&self, laid: &Laid) -> Vec<[f32; 2]> {
        let (top, bottom) = (laid.place.top, laid.place.top + laid.place.height);
        let is_beside = |place: &Place| place.top < bottom && place.top + place.height > top;
        let mut sides: Vec<[f32; 2]> = (self.shown_on(laid))
            .map(|(_, place)| place)
            .filter(is_beside)
            .map(|place| [place.left, place.left + place.width])
            .collect();
        sides.sort_by(|one, other| one[0].total_cmp(&other[0]));
        let mut gaps = Vec::new();
        let mut sides = sides.into_iter();
        let Some([_, mut right]) = sides.next() else {
            return gaps;
        };
        for [from, to] in sides {
            if from > right - NEAR {
                gaps.push([right.min(from), from.max(right)]);
            }
            right = right.max(to);
        }
        gaps
    }

    /// All that cannot be right in it.
    pub fn check(&self) -> Vec<Unfit> {
        let mut wrong = Vec::new();
        if !self.size.iter().all(|side| side.is_finite() && *side > 0.0) {
            wrong.push(Unfit::Size);
        }
        let mut names = BTreeSet::new();
        if self.outputs.is_empty() {
            wrong.push(Unfit::NoOutputs);
        }
        for output in &self.outputs {
            if output.name.is_empty() {
                wrong.push(Unfit::NoName);
            }
            if !names.insert(&output.name) {
                wrong.push(Unfit::OutputTwice(output.name.clone()));
            }
            if !output.size.iter().all(|side| (1..=LARGEST).contains(side)) {
                wrong.push(Unfit::OutputSize(output.name.clone()));
            }
            if !output.tone.is_right() {
                wrong.push(Unfit::Tone(output.name.clone()));
            }
        }
        // Also the one for the page has to fit.
        let points = self.drawn().points();
        if points.iter().any(|side| *side > LARGEST) {
            wrong.push(Unfit::Large(points));
        }
        let panels = self.panels.iter().map(|panel| &panel.name);
        let spots = self.spots.iter().map(|spot| &spot.name);
        let mut names = BTreeSet::new();
        let arrangements = self.arrangements.iter().map(|one| &one.name);
        let all = panels.chain(spots).chain(self.groups.keys());
        for name in all.chain(arrangements) {
            if !names.insert(name) {
                wrong.push(Unfit::Twice(name.clone()));
            }
        }
        for panel in &self.panels {
            self.check_panel(panel, &mut wrong);
        }
        for spot in &self.spots {
            let places = [spot.place, spot.map];
            let is_somewhere = places.iter().flatten().count() == 1;
            if !(is_somewhere && places.iter().flatten().all(Place::has_size)) {
                wrong.push(Unfit::Place(spot.name.clone()));
            }
        }
        for (group, members) in &self.groups {
            let missing = members.iter().filter(|name| self.named(name).is_none());
            wrong.extend(missing.map(|name| Unfit::Member(group.clone(), name.clone())));
        }
        for Arrangement { name, parts } in &self.arrangements {
            if parts.is_empty() {
                wrong.push(Unfit::NoPart(name.clone()));
            }
            let missing = parts.iter().flat_map(|part| &part.on);
            let missing = missing.filter(|on| !self.has(on));
            wrong.extend(missing.map(|on| Unfit::On(name.clone(), on.clone())));
            let mut places = parts.iter().filter_map(|part| part.place);
            if !places.all(|place| place.has_size()) {
                wrong.push(Unfit::Place(name.clone()));
            }
        }
        let is_right = |one: &Backdrop| {
            let is_named = !one.file.trim().is_empty();
            let has_size = one.place.is_none_or(|place| place.has_size());
            is_named && has_size && (0.0..=1.0).contains(&one.brightness)
        };
        if !self.backdrop.as_ref().is_none_or(is_right) {
            wrong.push(Unfit::Backdrop);
        }
        wrong
    }

    /// The panels of which a part lies beside an output, each with the name of that output. Nobody sees
    /// that part.
    pub fn cut(&self) -> Vec<(&str, &str)> {
        let size = |to: &To| {
            let output = self.outputs.iter().find(|one| one.name == to.output);
            output.map(|output| output.size.map(|side| side as f32))
        };
        let is_cut = |to: &&To| {
            let inside = size(to).and_then(|size| inside(&to.at.on_points(), size));
            inside.is_some_and(|(_, part)| part != [0.0, 0.0, 1.0, 1.0])
        };
        let panels = self.panels.iter().flat_map(|panel| {
            let cut = panel.to.iter().filter(is_cut);
            cut.map(|to| (panel.name.as_str(), to.output.as_str()))
        });
        panels.collect()
    }

    fn check_panel(&self, panel: &Panel, wrong: &mut Vec<Unfit>) {
        let name = || panel.name.clone();
        let ats = panel.to.iter().map(|to| &to.at);
        let mut places = [&panel.place].into_iter().chain(&panel.map).chain(ats);
        if !places.all(Place::has_size) {
            wrong.push(Unfit::Place(name()));
        }
        for to in &panel.to {
            let Some(output) = self.outputs.iter().find(|one| one.name == to.output) else {
                wrong.push(Unfit::NoOutput(name(), to.output.clone()));
                continue;
            };
            if inside(&to.at.on_points(), output.size.map(|side| side as f32)).is_none() {
                wrong.push(Unfit::Beside(name(), to.output.clone()));
            }
        }
        if !panel.tone.is_right() {
            wrong.push(Unfit::Tone(name()));
        }
        let is_part = |[x, y]: &[f32; 2]| (0.0..=1.0).contains(x) && (0.0..=1.0).contains(y);
        let is_outline = |line: &Vec<[f32; 2]>| line.len() >= 3 && line.iter().all(is_part);
        if !panel.shape.iter().all(is_outline) {
            wrong.push(Unfit::Shape(name()));
        }
    }
}
