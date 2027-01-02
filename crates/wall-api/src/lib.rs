//! What the program of the wall says to its page and to other programs, and what they ask it for.

#[cfg(feature = "schema")]
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use wall_core::{Change, Day, Days, Layer, Layout, Look, Scene};
use wstack_state::{Api, Never};

/// Of the page and of this interface, when the settings of the computer say nothing else.
pub const PORT: u16 = 8930;

/// The door of the wall, see `wstack_state`.
pub enum Wall {}

impl Api for Wall {
    const NAME: &'static str = "wall";
    type State = State;
    type Command = Command;
    type Warning = Never;
    type Code = Code;
    type Told = Never;
    type Ask = Never;
}

/// All there is to know. What is prepared is in it as it is in the files, and everybody works out with
/// `wall_core` what it means for a day.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub rev: u64,
    /// Of the program.
    pub version: String,
    /// The key of the show that all of this is of.
    pub show: String,
    /// That of the one which has the wall. What is on the wall is only known to that one.
    pub wall: String,
    /// All there are, that of the hall first.
    pub shows: Vec<Show>,
    /// Nothing is drawn or sent until somebody turns it on again.
    pub is_off: bool,
    /// Instead of the scene every panel shows its name.
    pub is_test: bool,
    /// Of the scenes in no layer the one on the wall. None when none was started yet.
    pub on: Option<On>,
    /// Of those the key of one that was started and comes as soon as its films are open.
    pub coming: Option<String>,
    /// What is on the wall in every layer, from back to front. The first one has the scenes that are in
    /// none: it has no key and no name, and the same `on` and `coming` as above.
    pub layers: Vec<Playing>,
    /// As they come in a service.
    pub scenes: Vec<Named>,
    /// What people chose for each day.
    pub days: Days,
    /// The panels that are played on, and the outputs that feed them.
    pub stage: Layout,
    pub look: Look,
    /// The films and stills that can be chosen.
    pub media: Vec<String>,
    /// The files of letters that a style can have.
    pub fonts: Vec<String>,
    /// What other programs give as pictures, by the names that these have in the scenes.
    pub pictures: Vec<String>,
    /// What somebody sends to the page, until it can be chosen.
    pub arriving: Vec<Arriving>,
    /// What is not as it should be. Empty when all is well.
    pub troubles: Vec<Trouble>,
    /// What of a show that was made in another program is not as it was there, until somebody has read it.
    /// In Slovak.
    pub notes: Vec<String>,
    pub output: Output,
}

impl wstack_state::State for State {
    fn rev(&self) -> u64 {
        self.rev
    }
}

/// Scenes, a stage and days of their own, for an event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Show {
    /// The name of its folder. Its page and its interface are under `/show/<key>/`.
    pub key: String,
    pub name: String,
    /// It is put away: nobody needs it now.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub away: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct On {
    /// The key of the scene.
    pub scene: String,
    /// It is as it was prepared for this day.
    pub day: Day,
    /// Something of it was changed since it came. The wall gets that with `again`.
    pub is_behind: bool,
}

/// A layer and what is in it now.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct Playing {
    pub key: String,
    pub name: String,
    /// No panel shows it, only elements of other layers do.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub aside: bool,
    /// What its elements do with what is under them they do only with each other.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub apart: bool,
    /// Its first scene comes by itself when somebody turns the wall on and nothing was in the layer.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub begins: bool,
    /// After so many seconds its next scene comes by itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub every: Option<u16>,
    pub on: Option<On>,
    pub coming: Option<String>,
    /// Where its fader is, from 0 to 1.
    pub share: f32,
    /// Where the faders of elements are that somebody has moved since the scene came, by their names.
    pub faded: BTreeMap<String, f32>,
}

/// A scene and its key, which is the name of its file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct Named {
    pub key: String,
    pub scene: Scene,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct Trouble {
    /// A file, or an element of the wall.
    pub place: String,
    /// In Slovak, for people.
    pub what: String,
}

/// A film or a still on its way into the menu.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct Arriving {
    pub file: String,
    pub step: Step,
    /// So much of this step is done, from 0 to 1.
    pub part: f32,
    /// In Slovak, for people: why it will not come.
    pub trouble: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum Step {
    /// Its parts come from the page.
    Coming,
    /// It is made into what the card can read, or waits for that.
    Converting,
}

/// How the pictures went out in the last ten seconds.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct Output {
    pub pictures: u32,
    /// So many more there should have been.
    pub missed: u32,
    /// 99 of 100 pictures were drawn and back from the card in this time.
    pub p99_ms: f32,
    pub memory_mb: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(tag = "name", content = "args", rename_all = "camelCase")]
pub enum Command {
    /// Puts a scene on the wall, as it is prepared for a day. Without one it is the nearest day from
    /// today on that something is prepared for.
    Start {
        scene: String,
        day: Option<Day>,
    },
    /// Puts on the wall what was changed since its scenes came.
    Again {},
    /// Takes the scene of a layer off the wall, in the time of that scene when there is no other.
    Clear {
        /// The key of the layer. Without one it is the scene that is in none.
        #[serde(default)]
        layer: String,
        /// In seconds.
        time: Option<f32>,
    },
    /// Moves the fader of a layer, or that of an element of the scene in it. The one of an element counts
    /// until the next scene comes there.
    Fade {
        #[serde(default)]
        layer: String,
        /// The name of the element. Without one it is the whole layer.
        element: Option<String>,
        /// From 0 to 1.
        to: f32,
        /// In seconds.
        #[serde(default)]
        time: f32,
    },
    /// Shows the name and the points of every panel on it, until a scene is started or this is turned off.
    Test {
        on: bool,
    },
    /// Turns the wall on or off. It stays so over a restart.
    Turn {
        on: bool,
    },
    /// Gives the wall to this show. What was on it last comes back. When the stage is the same as that of the
    /// show before, its scenes come in their time, and with another one the wall is dark for a moment.
    Take {},
    /// Makes another show: a copy of this one without its days, or one that has only its styles of letters.
    NewShow {
        /// Small letters without accents, digits and `-`. It stays when the show gets another name.
        key: String,
        name: String,
        copy: bool,
    },
    NameShow {
        key: String,
        name: String,
    },
    /// Puts a show away that nobody needs now, or takes it back. All of it stays as it is.
    PutAway {
        key: String,
        away: bool,
    },
    /// Takes the notes of this show away. Somebody has read them.
    NotesRead {},
    /// Chooses a film or a text of a scene for a day. The wall stays as it is.
    Choose {
        day: Day,
        scene: String,
        element: String,
        value: String,
        /// What was seen there before: so nobody takes away what somebody else has just written.
        was: Option<String>,
    },
    /// Changes scenes and styles of letters, makes new ones and takes some away: all of it or nothing. The
    /// wall stays as it is.
    Change(Change),
    /// Changes the stage, also under a scene that is on it. With other outputs the wall is dark for a
    /// moment.
    Stage {
        to: Box<Layout>,
        was: Box<Layout>,
        /// The new names of panels, spots, groups and arrangements, and the name that each of them had. All
        /// scenes know them by the new ones then.
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        renamed: BTreeMap<String, String>,
    },
}

/// A scene that may not be saved, with the look that it is to have: for a picture of it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct Draft {
    pub scene: Scene,
    /// What is in the layers that it shows, as the scene says it is in its own. Without it those scenes
    /// that are there: of each of the layers the first one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub behind: Option<Vec<Scene>>,
    pub look: Look,
    /// A stage that may not be saved either. Without it the scene is on the one that is there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<Box<Layout>>,
    /// As it is so many seconds after it came, for who looks how it moves. Without it nothing moves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<f32>,
}

/// A stage that was made in another program.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct Preset {
    pub stage: Layout,
    /// What of it could not be taken over. In Slovak, for people.
    pub notes: Vec<String>,
}

/// What Resolume Arena has on the computer, without the ends of the files. Nothing when it is not there.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct ArenaHas {
    pub compositions: Vec<String>,
    /// Of the Advanced Output.
    pub presets: Vec<String>,
}

/// A deck of a composition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct ArenaDeck {
    pub name: String,
    /// The preset that has most of the slices which are used in it. None when no preset has any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
}

/// A new show that is made out of a deck of Arena, with its films and its fonts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct FromArena {
    /// Small letters without accents, digits and `-`. It stays when the show gets another name.
    pub key: String,
    pub name: String,
    pub composition: String,
    /// Which of its decks, counted from 0: two can have the same name.
    pub deck: usize,
    /// The stage that it was made for. Without one it has that of the show which is asked, when that is as
    /// large as the composition.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
}

/// Why something was not done.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Code {
    BadRequest,
    ForeignPage,
    NotFound,
    NotSupported,
    Unavailable,
    /// The wall is off.
    Off,
    /// Another show has the wall.
    NoWall,
    /// Somebody else has changed it meanwhile.
    Changed,
    /// It cannot be like this. The message says why, in Slovak.
    Unfit,
    /// The file could not be written.
    NotSaved,
    #[serde(other)]
    Unknown,
}

impl wstack_state::Code for Code {
    const BAD_REQUEST: Code = Code::BadRequest;
    const NOT_SUPPORTED: Code = Code::NotSupported;
    const UNAVAILABLE: Code = Code::Unavailable;

    fn status(self) -> u16 {
        match self {
            Code::NotFound => 404,
            Code::Changed | Code::Off | Code::NoWall => 409,
            Code::Unfit => 422,
            _ => 500,
        }
    }
}

impl State {
    pub fn has_wall(&self) -> bool {
        self.show == self.wall
    }

    /// The layers as they are made, without what is in them.
    pub fn made(&self) -> Vec<Layer> {
        let layers = self.layers.iter().filter(|one| !one.key.is_empty());
        let layers = layers.map(|one| Layer {
            key: one.key.clone(),
            name: one.name.clone(),
            aside: one.aside,
            apart: one.apart,
            begins: one.begins,
            every: one.every,
        });
        layers.collect()
    }

    /// The keys of the scenes that are on the wall, from back to front.
    pub fn on_the_wall(&self) -> impl Iterator<Item = &String> {
        let on = self.layers.iter().filter_map(|layer| layer.on.as_ref());
        on.map(|on| &on.scene)
    }

    /// As it is on the wall, when it is there.
    pub fn on(&self, scene: &str) -> Option<&On> {
        let mut on = self.layers.iter().filter_map(|layer| layer.on.as_ref());
        on.find(|on| on.scene == scene)
    }
}
