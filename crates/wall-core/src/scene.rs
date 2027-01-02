//! A scene: a name, and what is on the wall in it.

use crate::effect::is_usual;
use crate::{
    Blend, Colour, Flip, Gradient, Layout, Look, Mask, Move, OfLayer, Paint, Play, Shape, Turn,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fmt;

/// The longest time that a change may take, in seconds.
const LONGEST: f32 = 10.0;
/// So much of a side of a picture can be cut off.
pub const CROPPED: f32 = 0.99;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Scene {
    pub name: String,
    /// How long it takes until it is there, in seconds.
    #[serde(default = "fade")]
    pub fade: f32,
    /// Where it stands among the scenes: the lowest first, as they come in a service.
    #[serde(default = "last")]
    pub order: u16,
    /// The key of the layer that it is in: it takes the place of the scene that is on there, and nothing of
    /// the other layers changes. Without one it is under all of them.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub layer: String,
    /// From back to front.
    #[serde(default, rename = "element")]
    #[cfg_attr(feature = "schema", schemars(with = "Vec<Written>"))]
    pub elements: Vec<Element>,
}

impl Default for Scene {
    fn default() -> Scene {
        Scene {
            name: String::new(),
            fade: fade(),
            order: last(),
            layer: String::new(),
            elements: Vec::new(),
        }
    }
}

fn fade() -> f32 {
    1.5
}

fn last() -> u16 {
    u16::MAX
}

/// Something on the wall.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Written", into = "Written")]
pub struct Element {
    /// The elements of two scenes with the same name are one after the other on the same spot: one
    /// turns into the other, and goes on as it is when nothing about it is different.
    pub name: String,
    pub source: Source,
    /// When it is a film.
    pub play: Play,
    /// On the stage. Without one it fills the box around what it is on.
    pub place: Option<Place>,
    /// Its place is in the map of films, see [`crate::Panel::map`].
    pub mapped: bool,
    /// The panels, spots and groups of the stage that show it. Empty: all panels.
    pub on: Vec<String>,
    /// It is whole in each of those, and not one picture over all of them.
    pub each: bool,
    /// It lies as the arrangement of this name on the stage says, and has nothing of the four above.
    pub arranged: Option<String>,
    /// So much of its picture is cut off on the left, at the top, on the right and at the bottom, in parts
    /// of it from 0 to 1. What is left is the picture that lies in the place.
    pub crop: [f32; 4],
    pub fit: Fit,
    pub flip: Flip,
    /// What it does with what is under it.
    pub blend: Blend,
    pub mask: Option<Mask>,
    /// Of the look, for words.
    pub style: Option<String>,
    pub paint: Paint,
    /// What of it changes by itself as long as it is there.
    pub moves: Vec<Move>,
    /// People choose its film or its text for a day.
    pub prepared: bool,
    /// It goes while a verse is there, and comes back.
    pub gives_way: bool,
    /// It is there with its scene, but nobody sees it until somebody pulls its fader up.
    pub waits: bool,
    /// Instead of the time of the scene.
    pub fade: Option<f32>,
    /// In how many seconds its words turn into the next ones, and in how many it makes room for a verse.
    /// Without it words change as in [`Words::change`], and everything else in the time of a change of it.
    pub change: Option<f32>,
    /// It does not mix with the one before it on its spot: that one goes first. Each of them is larger
    /// the less it is seen.
    pub swells: bool,
    /// As [`Element::swells`], without growing, and its words do the same: a verse goes before the next one
    /// comes.
    pub by_turns: bool,
}

impl Element {
    /// On every panel, as it is.
    pub fn new(name: impl Into<String>, source: Source, place: Place) -> Element {
        Element {
            name: name.into(),
            source,
            play: Play::default(),
            place: Some(place),
            mapped: false,
            on: Vec::new(),
            each: false,
            arranged: None,
            crop: [0.0; 4],
            fit: Fit::default(),
            flip: Flip::default(),
            blend: Blend::default(),
            mask: None,
            style: None,
            paint: Paint::default(),
            moves: Vec::new(),
            prepared: false,
            gives_way: false,
            waits: false,
            fade: None,
            change: None,
            swells: false,
            by_turns: false,
        }
    }

    /// In how many seconds its words turn into others, or it makes room for a verse. None when that takes as
    /// long as it needs to come.
    pub fn says_in(&self) -> Option<f32> {
        let usual = match self.source {
            Source::Words(words) => words.change(),
            _ => None,
        };
        self.change.or(usual)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    /// A film or a still, from the folder of the media.
    File(String),
    /// The same as the element of this name, also when people choose another film for that one.
    FilmOf(String),
    Text(String),
    Colour(Colour),
    Gradient(Gradient),
    Shape(Shape),
    /// What is in another layer.
    Layer(OfLayer),
    /// The picture of another program, by the name that it has here.
    Live(String),
    /// A source of NDI in the network, by its whole name: `COMPUTER (source)`.
    Ndi(String),
    /// Words that another program gives.
    Words(Words),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Words {
    /// The name of the song that SongPlayer plays.
    Title,
    Line,
    NextLine,
    LineSk,
    NextLineSk,
    /// From Presenter.
    Verse,
    VersePlace,
    VerseEn,
    VersePlaceEn,
    Countdown,
}

/// It may lie partly outside the canvas: so a film is shown larger.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
    /// In degrees, with the clock, around its middle.
    pub turn: f32,
}

/// Left, top, width, height.
impl From<[f32; 4]> for Place {
    fn from([left, top, width, height]: [f32; 4]) -> Place {
        Place {
            left,
            top,
            width,
            height,
            turn: 0.0,
        }
    }
}

impl Place {
    pub(crate) fn has_size(&self) -> bool {
        let Place {
            left,
            top,
            width,
            height,
            turn,
        } = *self;
        let mut all = [left, top, width, height, turn].into_iter();
        all.all(f32::is_finite) && width > 0.0 && height > 0.0
    }

    /// Its edges on the nearest whole points.
    pub(crate) fn on_points(&self) -> Place {
        let [left, top] = [self.left, self.top].map(f32::round);
        let right = (self.left + self.width).round();
        let bottom = (self.top + self.height).round();
        Place::from([left, top, right - left, bottom - top])
    }

    /// As it lies when it is turned back around its middle by the quarters of this, and what is less than
    /// a quarter does not matter for the box.
    pub(crate) fn upright(&self, turn: Turn) -> Place {
        let [width, height] = turn.sides([self.width, self.height]);
        Place {
            left: self.left + (self.width - width) / 2.0,
            top: self.top + (self.height - height) / 2.0,
            width,
            height,
            turn: self.turn,
        }
    }

    /// A part of it: left, top, right and bottom from 0 to 1. All of it is the same place to the bit.
    pub(crate) fn part(&self, [left, top, right, bottom]: [f32; 4]) -> Place {
        Place {
            left: self.left + left * self.width,
            top: self.top + top * self.height,
            width: (right - left) * self.width,
            height: (bottom - top) * self.height,
            turn: self.turn,
        }
    }

    /// The box around both, without their turns.
    pub fn around(&self, other: &Place) -> Place {
        let side = |from: f32, long: f32, other: f32, its: f32| {
            let first = from.min(other);
            [first, (from + long).max(other + its) - first]
        };
        let [left, width] = side(self.left, self.width, other.left, other.width);
        let [top, height] = side(self.top, self.height, other.top, other.height);
        Place::from([left, top, width, height])
    }
}

/// What is done with a picture that has another shape than its place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum Fit {
    /// It fills the place, and what is too much is cut off on both sides.
    #[default]
    Cover,
    /// All of it is seen, in the middle of the place.
    Whole,
    /// It fills the place and all of it is seen, so it is wider or higher than it was made.
    Stretch,
}

fn is_zero(number: &f32) -> bool {
    *number == 0.0
}

/// An element as it is in the file: one of `file` to `words` says what it is.
#[derive(Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "schema", schemars(rename = "Element"))]
#[serde(deny_unknown_fields)]
struct Written {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    film_of: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    colour: Option<Colour>,
    #[serde(skip_serializing_if = "Option::is_none")]
    gradient: Option<Gradient>,
    #[serde(skip_serializing_if = "Option::is_none")]
    shape: Option<Shape>,
    #[serde(skip_serializing_if = "Option::is_none")]
    layer: Option<OfLayer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    live: Option<String>,
    /// The whole name of a source of NDI in the network: `COMPUTER (source)`.
    #[serde(skip_serializing_if = "Option::is_none")]
    ndi: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    words: Option<Words>,
    #[serde(skip_serializing_if = "Option::is_none")]
    style: Option<String>,
    /// Left, top, width, height on the stage. Without it the element fills the box around what it is `on`.
    #[serde(skip_serializing_if = "Option::is_none")]
    place: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    mapped: bool,
    /// Panels, spots and groups of the stage. Without them every panel shows it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    on: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    each: bool,
    /// The name of an arrangement of the stage, in the place of `place`, `mapped`, `on` and `each`.
    #[serde(skip_serializing_if = "Option::is_none")]
    arranged: Option<String>,
    #[serde(default, skip_serializing_if = "is_zero")]
    turn: f32,
    /// How much of its picture is cut off on the left, at the top, on the right and at the bottom, from 0
    /// to 1. What is left is the picture that lies in the place.
    #[serde(default, skip_serializing_if = "is_usual")]
    crop: [f32; 4],
    #[serde(default, skip_serializing_if = "is_usual")]
    fit: Fit,
    /// Seen as in a mirror.
    #[serde(default, skip_serializing_if = "is_usual")]
    flip: Flip,
    /// What it does with what is under it.
    #[serde(default, skip_serializing_if = "is_usual")]
    blend: Blend,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    prepared: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    gives_way: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    waits: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    fade: Option<f32>,
    /// In how many seconds its words turn into the next ones, and in how many it makes room for a verse.
    /// Without it a line of a song and a clock change at once, the title of a song in a second, and everything
    /// else in the time of its fade.
    #[serde(skip_serializing_if = "Option::is_none")]
    change: Option<f32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    swells: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    by_turns: bool,
    #[serde(default, skip_serializing_if = "is_usual")]
    paint: Paint,
    #[serde(skip_serializing_if = "Option::is_none")]
    mask: Option<Mask>,
    /// How its film plays.
    #[serde(default, skip_serializing_if = "is_usual")]
    play: Play,
    /// What of it changes by itself as long as it is there.
    #[serde(default, rename = "move", skip_serializing_if = "Vec::is_empty")]
    moves: Vec<Move>,
}

impl TryFrom<Written> for Element {
    type Error = String;

    fn try_from(is: Written) -> Result<Element, String> {
        let found = [
            is.file.map(|file| ("file", Source::File(file))),
            is.film_of.map(|name| ("film_of", Source::FilmOf(name))),
            is.text.map(|text| ("text", Source::Text(text))),
            is.colour.map(|colour| ("colour", Source::Colour(colour))),
            (is.gradient).map(|gradient| ("gradient", Source::Gradient(gradient))),
            is.shape.map(|shape| ("shape", Source::Shape(shape))),
            is.layer.map(|of| ("layer", Source::Layer(of))),
            is.live.map(|live| ("live", Source::Live(live))),
            is.ndi.map(|name| ("ndi", Source::Ndi(name))),
            is.words.map(|words| ("words", Source::Words(words))),
        ];
        let mut found: Vec<_> = found.into_iter().flatten().collect();
        let source = match found.len() {
            1 => found.remove(0).1,
            0 => {
                let choice =
                    "file, film_of, text, colour, gradient, shape, layer, live, ndi, words";
                return Err(format!("prvku „{}“ chýba jedno z: {choice}", is.name));
            }
            _ => {
                let names: Vec<_> = found.iter().map(|(name, _)| *name).collect();
                let names = names.join(", ");
                return Err(format!("prvok „{}“ má naraz: {names}", is.name));
            }
        };
        let is_laid = is.place.is_some() || is.mapped || !is.on.is_empty() || is.each;
        if is.arranged.is_some() && is_laid {
            let what = "má arranged, tak nemôže mať aj place, mapped, on alebo each";
            return Err(format!("prvok „{}“ {what}", is.name));
        }
        if is.place.is_none() && is.on.is_empty() && is.arranged.is_none() {
            return Err(format!("prvku „{}“ chýba place alebo on", is.name));
        }
        // Without a place there is nothing to turn: it would leave what it has to fill.
        if is.place.is_none() && is.turn != 0.0 {
            return Err(format!("prvok „{}“ má turn, ale nemá place", is.name));
        }
        let turned = |place| Place {
            turn: is.turn,
            ..Place::from(place)
        };
        Ok(Element {
            name: is.name,
            source,
            play: is.play,
            place: is.place.map(turned),
            mapped: is.mapped,
            on: is.on,
            each: is.each,
            arranged: is.arranged,
            crop: is.crop,
            fit: is.fit,
            flip: is.flip,
            blend: is.blend,
            mask: is.mask,
            style: is.style,
            paint: is.paint,
            moves: is.moves,
            prepared: is.prepared,
            gives_way: is.gives_way,
            waits: is.waits,
            fade: is.fade,
            change: is.change,
            swells: is.swells,
            by_turns: is.by_turns,
        })
    }
}

impl From<Element> for Written {
    fn from(is: Element) -> Written {
        let mut written = Written {
            name: is.name,
            file: None,
            film_of: None,
            text: None,
            colour: None,
            gradient: None,
            shape: None,
            layer: None,
            live: None,
            ndi: None,
            words: None,
            style: is.style,
            place: (is.place).map(|is| [is.left, is.top, is.width, is.height]),
            mapped: is.mapped,
            on: is.on,
            each: is.each,
            arranged: is.arranged,
            turn: is.place.map_or(0.0, |is| is.turn),
            crop: is.crop,
            fit: is.fit,
            flip: is.flip,
            blend: is.blend,
            prepared: is.prepared,
            gives_way: is.gives_way,
            waits: is.waits,
            fade: is.fade,
            change: is.change,
            swells: is.swells,
            by_turns: is.by_turns,
            paint: is.paint,
            mask: is.mask,
            play: is.play,
            moves: is.moves,
        };
        match is.source {
            Source::File(file) => written.file = Some(file),
            Source::FilmOf(name) => written.film_of = Some(name),
            Source::Text(text) => written.text = Some(text),
            Source::Colour(colour) => written.colour = Some(colour),
            Source::Gradient(gradient) => written.gradient = Some(gradient),
            Source::Shape(shape) => written.shape = Some(shape),
            Source::Layer(of) => written.layer = Some(of),
            Source::Live(live) => written.live = Some(live),
            Source::Ndi(name) => written.ndi = Some(name),
            Source::Words(words) => written.words = Some(words),
        }
        written
    }
}

/// What is wrong with a scene. Where there is a name first, it is that of the element.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wrong {
    /// Nobody could find the scene, or an element of it.
    NoName,
    /// It is in this layer, which is not there.
    Layer(String),
    /// It is to show what is in this layer, which is not there.
    Unknown(String, String),
    /// It is to show what is in this layer, and that is its own or shows its own.
    Round(String, String),
    Nameless,
    Twice(String),
    /// It has no size, or something in it is no number.
    Place(String),
    /// It is to be on this, which the stage has not.
    On(String, String),
    /// It is to be whole in each of several, and has a place of its own.
    Each(String),
    /// It is to lie as this arrangement, which the stage has not.
    Arranged(String, String),
    NoStyle(String),
    Style(String, String),
    /// Nobody can choose anything for it.
    Prepared(String),
    /// It is to show the film of this other one, which has none.
    NoFilm(String, String),
    /// It is to show a source of the network, and has no name of one.
    NoSender(String),
    /// Of the scene, when no element is named.
    Fade(Option<String>),
    Share(String),
    /// One of its numbers is none that can be drawn with.
    Paint(String),
    /// One of its moves has such a number.
    Move(String),
    /// Its film is to play as none can.
    Play(String),
}

impl fmt::Display for Wrong {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Wrong::NoName => write!(f, "scéna nemá meno"),
            Wrong::Layer(key) => write!(f, "scéna je vo vrstve „{key}“, ktorá nie je"),
            Wrong::Unknown(name, layer) => write!(
                f,
                "prvok „{name}“ má ukazovať vrstvu „{layer}“, ktorá nie je"
            ),
            Wrong::Round(name, layer) => write!(
                f,
                "prvok „{name}“ má ukazovať vrstvu „{layer}“, v ktorej je vidno aj tú jeho: šlo by to \
                 dookola"
            ),
            Wrong::Nameless => write!(f, "jeden z prvkov nemá meno"),
            Wrong::Twice(name) => write!(f, "dva prvky sa volajú „{name}“"),
            Wrong::Place(name) => write!(f, "prvok „{name}“ nemá miesto na stene"),
            Wrong::On(name, on) => {
                write!(f, "prvok „{name}“ má byť na „{on}“, čo na pódiu nie je")
            }
            Wrong::Each(name) => write!(
                f,
                "prvok „{name}“ má byť na každom paneli zvlášť, tak nemôže mať svoje miesto"
            ),
            Wrong::Arranged(name, arranged) => {
                write!(
                    f,
                    "prvok „{name}“ má rozloženie „{arranged}“, ktoré pódium nemá"
                )
            }
            Wrong::NoStyle(name) => write!(f, "prvku „{name}“ chýba štýl písma"),
            Wrong::Style(name, style) => {
                write!(
                    f,
                    "prvok „{name}“ má štýl „{style}“, ktorý vo vzhľade nie je"
                )
            }
            Wrong::Prepared(name) => {
                write!(
                    f,
                    "prvok „{name}“ sa nedá pripravovať, nie je to súbor ani text"
                )
            }
            Wrong::NoFilm(name, of) => {
                write!(
                    f,
                    "prvok „{name}“ má mať film prvku „{of}“, ktorý film nemá"
                )
            }
            Wrong::NoSender(name) => {
                write!(f, "prvku „{name}“ chýba meno zdroja v sieti")
            }
            Wrong::Fade(None) => write!(f, "prechod scény musí mať 0 až {LONGEST} sekúnd"),
            Wrong::Fade(Some(name)) => {
                write!(f, "prechod prvku „{name}“ musí mať 0 až {LONGEST} sekúnd")
            }
            Wrong::Share(name) => write!(f, "viditeľnosť prvku „{name}“ musí byť 0 až 1"),
            Wrong::Paint(name) => {
                write!(
                    f,
                    "prvok „{name}“ má vo vzhľade číslo, s ktorým sa nedá kresliť"
                )
            }
            Wrong::Move(name) => {
                write!(f, "prvok „{name}“ má pohyb, ktorý sa nedá nakresliť")
            }
            Wrong::Play(name) => {
                write!(f, "prvok „{name}“ má prehrávanie, aké film nemôže mať")
            }
        }
    }
}

impl std::error::Error for Wrong {}

impl Scene {
    /// The element of this name, when it has a film or a still of its own.
    pub(crate) fn film(&self, name: &str) -> Option<&Element> {
        let mut elements = self.elements.iter();
        elements.find(|one| one.name == name && matches!(one.source, Source::File(_)))
    }

    /// All that cannot be right in it.
    pub fn check(&self, look: &Look, layout: &Layout) -> Vec<Wrong> {
        let in_time = |fade: f32| (0.0..=LONGEST).contains(&fade);
        let mut wrong = Vec::new();
        if self.name.trim().is_empty() {
            wrong.push(Wrong::NoName);
        }
        if !in_time(self.fade) {
            wrong.push(Wrong::Fade(None));
        }
        let mut names = HashSet::new();
        for element in &self.elements {
            let name = || element.name.clone();
            if element.name.trim().is_empty() {
                wrong.push(Wrong::Nameless);
            } else if !names.insert(&element.name) {
                wrong.push(Wrong::Twice(name()));
            }
            let missing = element.on.iter().filter(|on| !layout.has(on));
            let missing: Vec<_> = missing.map(|on| Wrong::On(name(), on.clone())).collect();
            let arranged = element.arranged.as_ref();
            let arranged = arranged.filter(|name| !layout.has_arrangement(name));
            if let Some(arranged) = arranged {
                wrong.push(Wrong::Arranged(name(), arranged.clone()));
            } else if element.each && element.place.is_some() {
                wrong.push(Wrong::Each(name()));
            } else if missing.is_empty() {
                let laid = layout.put(element);
                if laid.is_empty() || !laid.iter().all(|one| one.place.has_size()) {
                    wrong.push(Wrong::Place(name()));
                }
            }
            wrong.extend(missing);
            let has_letters = matches!(element.source, Source::Text(_) | Source::Words(_));
            match &element.style {
                None if has_letters => wrong.push(Wrong::NoStyle(name())),
                Some(style) if !look.styles.contains_key(style) => {
                    wrong.push(Wrong::Style(name(), style.clone()));
                }
                _ => {}
            }
            let can_be_chosen = matches!(element.source, Source::File(_) | Source::Text(_));
            if element.prepared && !can_be_chosen {
                wrong.push(Wrong::Prepared(name()));
            }
            if let Source::FilmOf(of) = &element.source
                && self.film(of).is_none()
            {
                wrong.push(Wrong::NoFilm(name(), of.clone()));
            }
            if matches!(&element.source, Source::Ndi(of) if of.trim().is_empty()) {
                wrong.push(Wrong::NoSender(name()));
            }
            if ![element.fade, element.change]
                .into_iter()
                .flatten()
                .all(in_time)
            {
                wrong.push(Wrong::Fade(Some(name())));
            }
            if !(0.0..=1.0).contains(&element.paint.share) {
                wrong.push(Wrong::Share(name()));
            }
            let is_askew = match &element.source {
                Source::Gradient(one) => !one.turn.is_finite(),
                Source::Shape(one) => !one.can_be_drawn(),
                Source::Layer(OfLayer { part, .. }) => {
                    part.is_some_and(|part| !Place::from(part).has_size())
                }
                _ => false,
            };
            let [left, top, right, bottom] = element.crop;
            let is_cropped_away = [[left, right], [top, bottom]]
                .iter()
                .any(|[one, other]| !(*one >= 0.0 && *other >= 0.0 && one + other <= CROPPED));
            if is_askew || is_cropped_away || !element.paint.can_be_drawn() {
                wrong.push(Wrong::Paint(name()));
            }
            if !element.moves.iter().all(Move::can_be_drawn) {
                wrong.push(Wrong::Move(name()));
            }
            if !element.play.can_be_played() {
                wrong.push(Wrong::Play(name()));
            }
        }
        wrong
    }
}
