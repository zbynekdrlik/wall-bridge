//! What people make: scenes and styles of letters, which are changed together.

use crate::{Colour, Days, Element, Layout, Lies, Look, Scene, Source, Style, Words, Wrong};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The scenes by their keys, and the look of all of them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Show {
    pub scenes: BTreeMap<String, Scene>,
    pub look: Look,
    /// From back to front. The scenes that are in none lie under them.
    pub layers: Vec<Layer>,
}

/// Scenes of different layers are on the wall at the same time, one of each.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Layer {
    /// It stays when the layer gets another name, so its scenes know it by this.
    pub key: String,
    pub name: String,
    /// No panel shows it. It is there for the elements of other layers that show its picture.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub aside: bool,
    /// What its elements do with what is under them, as to add their light, they do only with each other.
    /// Then it lies over the other layers as one picture.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub apart: bool,
    /// Its first scene comes by itself when somebody turns the wall on, or gives it to this show, and
    /// nothing was in the layer before. So it does when the program begins with a layer that is new to it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub begins: bool,
    /// After so many seconds its next scene comes by itself, and after the last one the first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub every: Option<u16>,
}

impl Layer {
    pub fn lies(&self) -> Lies {
        match (self.aside, self.apart) {
            (true, _) => Lies::Aside,
            (_, true) => Lies::Apart,
            _ => Lies::Open,
        }
    }
}

/// Where a layer is among these, from back to front. The scenes that are in none are behind them all.
fn depth(layers: &[Layer], key: &str) -> Option<usize> {
    if key.is_empty() {
        return Some(0);
    }
    let at = layers.iter().position(|layer| layer.key == key);
    at.map(|at| at + 1)
}

/// The layers that a scene shows, by where they are among these.
fn shown<'a>(scene: &'a Scene, layers: &'a [Layer]) -> impl Iterator<Item = usize> + 'a {
    scene.elements.iter().filter_map(|one| match &one.source {
        Source::Layer(of) => depth(layers, &of.key),
        _ => None,
    })
}

/// What has to be drawn for the picture of this scene alone: of each layer that is shown in it, and in
/// those, the first of these scenes. From back to front.
pub fn behind<'a>(
    scene: &Scene,
    layers: &[Layer],
    scenes: &[(&'a str, &'a Scene)],
) -> Vec<(&'a str, &'a Scene)> {
    let mut found: BTreeMap<usize, (&str, &Scene)> = BTreeMap::new();
    let depth_of = |scene: &Scene| depth(layers, Layer::of(layers, scene)).unwrap_or(0);
    let own = depth_of(scene);
    let mut open = vec![scene];
    while let Some(scene) = open.pop() {
        for at in shown(scene, layers).filter(|at| *at != own) {
            let first = scenes.iter().find(|(_, scene)| depth_of(scene) == at);
            if let Some((key, scene)) = first.filter(|_| !found.contains_key(&at)) {
                found.insert(at, (key, scene));
                open.push(scene);
            }
        }
    }
    found.into_values().collect()
}

impl Layer {
    /// The key of the one of these in which a scene comes. When it is not among them it is none, so the
    /// scene is under all.
    pub fn of<'a>(layers: &[Layer], scene: &'a Scene) -> &'a str {
        let is_there = layers.iter().any(|layer| layer.key == scene.layer);
        if is_there { &scene.layer } else { "" }
    }

    /// Why there cannot be these layers. In Slovak, for people.
    pub fn wrong(layers: &[Layer]) -> Option<String> {
        let mut keys = BTreeSet::new();
        let mut names = BTreeSet::new();
        layers.iter().find_map(
            |Layer {
                 key, name, every, ..
             }| {
                if !is_key(key) {
                    Some(format!("vrstva nemôže mať kľúč „{key}“"))
                } else if name.trim().is_empty() {
                    Some("vrstva nemá meno".into())
                } else if !keys.insert(key) {
                    Some(format!("dve vrstvy majú kľúč „{key}“"))
                } else if !names.insert(name) {
                    Some(format!("dve vrstvy sa volajú „{name}“"))
                } else if *every == Some(0) {
                    Some(format!("vrstva „{name}“ nemôže ísť ďalej po 0 sekundách"))
                } else {
                    None
                }
            },
        )
    }
}

/// Another scene or style in the place of what was there. Without `to` it is taken away, and without `was`
/// it is a new one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Swap<T> {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<T>,
    /// What was seen there before: so nobody takes away what somebody else has just made.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub was: Option<T>,
}

/// Changes of a show, which are done together.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(default, deny_unknown_fields)]
pub struct Change {
    /// By their keys.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub scenes: BTreeMap<String, Swap<Scene>>,
    /// By their names.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub styles: BTreeMap<String, Swap<Style>>,
    /// By the key of the scene, the new names of elements and the name that each of them had. What people
    /// chose for one of them stays with it.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub renamed: BTreeMap<String, BTreeMap<String, String>>,
    /// All the layers, when there are to be others.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layers: Option<Swap<Vec<Layer>>>,
}

impl Change {
    pub fn is_empty(&self) -> bool {
        *self == Change::default()
    }
}

fn changes<T: Clone + PartialEq>(
    now: &BTreeMap<String, T>,
    was: &BTreeMap<String, T>,
) -> BTreeMap<String, Swap<T>> {
    let names = was.keys().chain(now.keys());
    let swaps = names.filter_map(|name| {
        let [to, was] = [now, was].map(|all| all.get(name).cloned());
        (to != was).then(|| (name.clone(), Swap { to, was }))
    });
    swaps.collect()
}

fn change<T: Clone + PartialEq>(
    all: &mut BTreeMap<String, T>,
    swaps: &BTreeMap<String, Swap<T>>,
) -> Result<(), String> {
    for (name, Swap { to, was }) in swaps {
        let now = all.get(name);
        // It may be so already.
        if now != was.as_ref() && now != to.as_ref() {
            return Err(name.clone());
        }
        match to {
            Some(to) => drop(all.insert(name.clone(), to.clone())),
            None => drop(all.remove(name)),
        }
    }
    Ok(())
}

/// The scenes as they come in a service.
pub fn in_order(scenes: &BTreeMap<String, Scene>) -> Vec<(&str, &Scene)> {
    let mut scenes: Vec<_> = scenes.iter().collect();
    scenes.sort_by_key(|(key, scene)| (scene.order, *key));
    let scenes = scenes.into_iter().map(|(key, scene)| (key.as_str(), scene));
    scenes.collect()
}

impl Show {
    /// What makes this one out of what was there.
    pub fn since(&self, was: &Show) -> Change {
        let some = |layers: &Vec<Layer>| (!layers.is_empty()).then(|| layers.clone());
        let layers = (self.layers != was.layers).then(|| Swap {
            to: some(&self.layers),
            was: some(&was.layers),
        });
        Change {
            layers,
            scenes: changes(&self.scenes, &was.scenes),
            styles: changes(&self.look.styles, &was.look.styles),
            renamed: BTreeMap::new(),
        }
    }

    /// With these changes. Without any of them when something is not as it was seen: then it is the key or
    /// the name of that.
    pub fn with(&self, by: &Change) -> Result<Show, String> {
        let mut show = self.clone();
        change(&mut show.scenes, &by.scenes)?;
        change(&mut show.look.styles, &by.styles)?;
        if let Some(Swap { to, was }) = &by.layers {
            let [to, was] = [to, was].map(|layers| layers.as_deref().unwrap_or_default());
            if self.layers != was && self.layers != to {
                return Err("vrstvy".into());
            }
            show.layers = to.to_vec();
        }
        Ok(show)
    }

    /// All that cannot be right in one of its scenes.
    pub fn check(&self, scene: &Scene, layout: &Layout) -> Vec<Wrong> {
        let mut wrong = scene.check(&self.look, layout);
        if Layer::of(&self.layers, scene) != scene.layer {
            wrong.push(Wrong::Layer(scene.layer.clone()));
        }
        for element in &scene.elements {
            let Source::Layer(of) = &element.source else {
                continue;
            };
            let named = self.layers.iter().find(|one| one.key == of.key);
            let layer = named.map_or(&of.key, |one| &one.name).clone();
            let name = element.name.clone();
            if depth(&self.layers, &of.key).is_none() {
                wrong.push(Wrong::Unknown(name, layer));
            } else if self.shows(&of.key, Layer::of(&self.layers, scene)) {
                wrong.push(Wrong::Round(name, layer));
            }
        }
        wrong
    }

    /// Whether something of `other` is seen in the layer `key`, also through those that it shows. Every layer
    /// shows itself.
    pub fn shows(&self, key: &str, other: &str) -> bool {
        let [Some(from), Some(to)] = [key, other].map(|key| depth(&self.layers, key)) else {
            return false;
        };
        let depth_of = |scene: &Scene| depth(&self.layers, Layer::of(&self.layers, scene));
        let (mut open, mut seen) = (vec![from], BTreeSet::new());
        while let Some(at) = open.pop() {
            if at == to {
                return true;
            }
            if seen.insert(at) {
                let its = self.scenes.values();
                let its = its.filter(|scene| depth_of(scene) == Some(at));
                open.extend(its.flat_map(|scene| shown(scene, &self.layers)));
            }
        }
        false
    }

    /// What is wrong in its scenes and was not wrong before, each with the key of the scene.
    pub fn worse(&self, was: &Show, layout: &Layout) -> Vec<(&str, Wrong)> {
        let of = |(key, scene): (&'_ String, &Scene)| {
            let before = was.scenes.get(key);
            let before = before.map_or_else(Vec::new, |before| was.check(before, layout));
            let mut now = self.check(scene, layout);
            now.retain(|wrong| !before.contains(wrong));
            now
        };
        let scenes = self.scenes.iter();
        let wrong = scenes.flat_map(|(key, scene)| {
            let all = of((key, scene)).into_iter();
            all.map(|wrong| (key.as_str(), wrong))
        });
        wrong.collect()
    }
}

/// The longest key.
const LONG: usize = 60;
/// Windows has no files of these names, whatever they end with.
const DEVICES: [&str; 4] = ["con", "prn", "aux", "nul"];

/// Whether a scene that is made here can have this key: it is the name of its file, and a part of addresses.
pub fn is_key(key: &str) -> bool {
    let is_numbered = |name: &str| {
        let number = key.strip_prefix(name);
        number.is_some_and(|number| number.len() == 1 && number != "0")
    };
    let fits =
        |letter: u8| letter.is_ascii_lowercase() || letter.is_ascii_digit() || letter == b'-';
    (1..=LONG).contains(&key.len())
        && key.bytes().all(fits)
        && !key.starts_with('-')
        && !DEVICES.contains(&key)
        && !["com", "lpt"].into_iter().any(is_numbered)
}

/// A letter without what is above or below it.
fn plain(letter: char) -> Option<char> {
    Some(match letter {
        'a'..='z' | '0'..='9' => letter,
        'á' | 'ä' | 'à' | 'â' => 'a',
        'č' | 'ć' | 'ç' => 'c',
        'ď' => 'd',
        'é' | 'ě' | 'ë' | 'è' => 'e',
        'í' | 'î' | 'ï' => 'i',
        'ĺ' | 'ľ' | 'ł' => 'l',
        'ň' | 'ń' => 'n',
        'ó' | 'ô' | 'ö' | 'ő' => 'o',
        'ŕ' | 'ř' => 'r',
        'š' | 'ś' | 'ß' => 's',
        'ť' => 't',
        'ú' | 'ů' | 'ü' | 'ű' => 'u',
        'ý' => 'y',
        'ž' | 'ź' | 'ż' => 'z',
        _ => return None,
    })
}

/// A key for a new scene of this name, which no other one has.
pub fn key_for(name: &str, is_taken: impl Fn(&str) -> bool) -> String {
    let lower = name.to_lowercase();
    let letters: String = lower.chars().map(|one| plain(one).unwrap_or(' ')).collect();
    let mut key = letters.split_whitespace().collect::<Vec<_>>().join("-");
    // Room for a number behind it.
    key.truncate(LONG - 8);
    let key = key.trim_end_matches('-');
    let key = if is_key(key) {
        key.to_owned()
    } else {
        format!("scena {key}").trim().replace(' ', "-")
    };
    let numbered = (2..10_000).map(|number| format!("{key}-{number}"));
    let mut keys = std::iter::once(key.clone()).chain(numbered);
    let free = keys.find(|key| !is_taken(key));
    free.expect("there are not ten thousand scenes of one name")
}

impl Words {
    pub const ALL: [Words; 10] = [
        Words::Title,
        Words::Line,
        Words::NextLine,
        Words::LineSk,
        Words::NextLineSk,
        Words::Verse,
        Words::VersePlace,
        Words::VerseEn,
        Words::VersePlaceEn,
        Words::Countdown,
    ];

    /// What stands for it in a picture while nobody says anything.
    pub fn sample(self) -> &'static str {
        match self {
            Words::Title => "Názov piesne",
            Words::Line => "The line that is sung now",
            Words::NextLine => "The line that comes after it",
            Words::LineSk => "Riadok, ktorý sa práve spieva",
            Words::NextLineSk => "Riadok, ktorý príde po ňom",
            Words::Verse => {
                "Lebo tak miloval Boh svet, že dal svojho jednorodeného Syna, aby nezahynul niktorý, \
                 kto verí v neho, ale mal večný život."
            }
            Words::VersePlace => "Ján 3:16",
            Words::VerseEn => {
                "For God so loved the world, that he gave his only begotten Son, that whosoever \
                 believeth in him should not perish, but have everlasting life."
            }
            Words::VersePlaceEn => "John 3:16",
            Words::Countdown => "05:00",
        }
    }

    /// In how many seconds one of them turns into the next one, as the program that says them does it in Arena.
    /// None when it takes as long as its element needs to come.
    pub fn change(self) -> Option<f32> {
        match self {
            Words::Line | Words::NextLine | Words::LineSk | Words::NextLineSk => Some(0.0),
            Words::Title => Some(1.0),
            Words::Countdown => Some(0.0),
            Words::Verse | Words::VersePlace | Words::VerseEn | Words::VersePlaceEn => None,
        }
    }

    /// Those that are on the wall at the same time as this one.
    fn is_with(self, other: Words) -> bool {
        let of = |words: Words| match words {
            Words::Countdown => 0,
            Words::Verse | Words::VersePlace | Words::VerseEn | Words::VersePlaceEn => 1,
            _ => 2,
        };
        of(self) == of(other)
    }
}

/// Stands for the picture of another program.
const FIELD: Colour = Colour([52, 58, 92]);

/// Gives it its new name, when it has one: by each new name there is the one before.
pub(crate) fn rename(name: &mut String, names: &BTreeMap<String, String>) {
    if let Some((new, _)) = names.iter().find(|(_, was)| *was == name) {
        name.clone_from(new);
    }
}

impl Element {
    /// See [`Scene::rename_places`].
    pub(crate) fn rename_places(&mut self, names: &BTreeMap<String, String>) {
        for place in self.on.iter_mut().chain(&mut self.arranged) {
            rename(place, names);
        }
    }
}

impl Scene {
    /// Panels, spots, groups and arrangements of the stage are called otherwise: by each new name the one
    /// that it had.
    pub fn rename_places(&mut self, names: &BTreeMap<String, String>) {
        for element in &mut self.elements {
            element.rename_places(names);
        }
    }

    /// How it is while somebody changes this element: what other programs give has something in its place,
    /// but only what is there together with that element. The rest is left out, because nobody knows when
    /// it will be there. A text that says nothing shows its name, or nobody could see where it is.
    pub fn sample(&self, chosen: Option<&str>) -> Scene {
        let chosen = self.elements.iter().find(|one| Some(&*one.name) == chosen);
        let words = chosen.and_then(|one| match one.source {
            Source::Words(words) => Some(words),
            _ => None,
        });
        let is_chosen = |one: &Element| chosen.is_some_and(|chosen| chosen.name == one.name);
        let is_verse = words.is_some_and(|words| words.is_with(Words::Verse));
        let elements = self.elements.iter().filter_map(|one| {
            let source = match &one.source {
                Source::Words(other) if words.is_some_and(|words| words.is_with(*other)) => {
                    Source::Text(other.sample().into())
                }
                Source::Words(_) => return None,
                Source::Live(_) | Source::Ndi(_) if is_chosen(one) => Source::Colour(FIELD),
                Source::Live(_) | Source::Ndi(_) => return None,
                _ if one.gives_way && is_verse => return None,
                Source::Text(text) if text.trim().is_empty() && is_chosen(one) => {
                    Source::Text(one.name.clone())
                }
                source => source.clone(),
            };
            Some(Element {
                source,
                ..one.clone()
            })
        });
        Scene {
            elements: elements.collect(),
            ..self.clone()
        }
    }
}

impl Days {
    /// Elements of this scene have other names: what was chosen for them goes with them. Gives the days
    /// that are different now.
    pub fn rename(&mut self, scene: &str, names: &BTreeMap<String, String>) -> Vec<crate::Day> {
        let mut days = Vec::new();
        for (day, prepared) in &mut self.0 {
            let Some(chosen) = prepared.0.get_mut(scene) else {
                continue;
            };
            let was = chosen.clone();
            // Two of them may have changed their names with each other. And what is there by the new name
            // stays when nothing is by the old one: then this was done before.
            for name in names.values() {
                chosen.remove(name);
            }
            let moved = names
                .iter()
                .filter_map(|(new, old)| Some((new, was.get(old)?)));
            chosen.extend(moved.map(|(new, value)| (new.clone(), value.clone())));
            if *chosen != was {
                days.push(*day);
            }
        }
        days
    }
}
