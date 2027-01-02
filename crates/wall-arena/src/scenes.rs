//! A deck of Arena as a show: what people start together there is a scene here.
//!
//! A group becomes a layer, and each of its columns a scene. A layer that another one shows by itself, or
//! that goes on by itself, is a layer here too. What Arena has only for others, with its fader down, lies
//! behind all that is on the panels: nobody sees where it was.

use crate::ArenaError;
use crate::chain::{self, Seen, Troubles, is_under, longer, named, through};
use crate::deck::{self, Clip, Effect, Group};
use crate::place::{Lay, Shift};
use crate::preset::Slices;
use crate::source::{self, Letters, Router, Shown, What};
use crate::value::{Value, between};
use crate::xml::{child, children, number};
use roxmltree::{Document, Node};
use std::collections::{BTreeMap, BTreeSet};
use wall_core::{
    Blend, Element, End, Fit, Layer, Layout, Mask, Of, OfLayer, Place, Play, Scene, Show, Source,
    Way, Words, key_for,
};

/// Two that are so near to each other are at the same place, in points.
const NEAR: f32 = 2.0;
/// So many things are named in a note.
const NAMED: usize = 4;

/// What of a composition can be a show of its own.
#[derive(Debug, Clone, PartialEq)]
pub struct Deck {
    pub name: String,
    /// How many points the composition had.
    pub size: [f32; 2],
    /// What it does with all of its picture: how many times itself every number becomes, and how much more.
    pub light: [f32; 2],
    /// Its elements name their letters, which are in `letters` until somebody has the fonts.
    pub show: Show,
    pub letters: BTreeMap<String, Letters>,
    /// The names of the films and stills here, and where Arena had them.
    pub films: BTreeMap<String, String>,
    /// The pictures of other programs, by the names that they send them under.
    pub pictures: BTreeSet<String>,
    /// What is not as it was. In Slovak, for people.
    pub notes: Vec<String>,
}

/// A deck as it is in a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub name: String,
    /// The slices that it names, see [`Slices::find`].
    pub slices: BTreeSet<String>,
}

/// All decks of a composition, in their order.
pub fn decks(text: &str) -> Result<Vec<Listed>, ArenaError> {
    let text = deck::with_lines(text);
    let document = Document::parse(&text)?;
    let composition = document.root_element();
    let mut names = deck::names(composition).into_iter();
    let listed = |node: Node| Listed {
        name: names.next().unwrap_or_default().into(),
        slices: node
            .descendants()
            .flat_map(named)
            .map(String::from)
            .collect(),
    };
    let all: Vec<Listed> = children(composition, "Deck").map(listed).collect();
    match all.is_empty() {
        true => Err(ArenaError::NoDecks),
        false => Ok(all),
    }
}

/// Reads one deck for this stage. The slices are those of the preset that the deck was made with.
pub fn deck(
    text: &str,
    index: usize,
    slices: &Slices,
    stage: Option<&Layout>,
) -> Result<Deck, ArenaError> {
    let text = deck::with_lines(text);
    let document = Document::parse(&text)?;
    let composition = document.root_element();
    let node = children(composition, "Deck").nth(index);
    let node = node.ok_or(ArenaError::NoDecks)?;
    let canvas = slices.canvas.or_else(|| deck::size(composition));
    let canvas = canvas.ok_or(ArenaError::NoDecks)?;
    let names = deck::names(composition);
    let groups = deck::groups(composition);
    let layers = deck::layers(composition);
    let clips = deck::clips(node);
    let mut notes = Notes::default();
    let mut light = [1.0, 0.0];
    for effect in deck::over_all(composition) {
        match chain::over_all(&effect) {
            Some([times, more]) => light = [light[0] * times, light[1] * times + more],
            None => notes.say(
                "v Arene má celý obraz ešte efekt, je bez neho",
                effect.kind.into(),
            ),
        }
    }
    let shown = clips.iter();
    let shown = shown.filter_map(|clip| Some((clip.layer, routers(clip)?)));
    let shown: Vec<(usize, Router)> = shown.collect();
    let lanes = lanes(&groups, &layers, &clips, &shown, &mut notes);
    let mut reading = Reading {
        canvas,
        slices,
        stage,
        lanes: &lanes,
        sights: sights(&lanes, &shown),
        letters: BTreeMap::new(),
        films: BTreeMap::new(),
        pictures: BTreeSet::new(),
        notes,
    };
    let mut show = Show::default();
    for (at, lane) in lanes.iter().enumerate() {
        show.layers.push(lane.layer.clone());
        let in_it = |clip: &&Clip| lane.of.contains(&clip.layer);
        let columns: BTreeSet<usize> = clips.iter().filter(in_it).map(|clip| clip.column).collect();
        for column in columns {
            let mut ones: Vec<&Clip> = clips.iter().filter(in_it).collect();
            ones.retain(|clip| clip.column == column);
            ones.sort_by_key(|clip| clip.layer);
            let named = deck::column(node, lane.group, column).map(String::from);
            let named = named.or_else(|| ones.iter().find_map(|clip| name_of(clip)));
            let name = named.unwrap_or_else(|| format!("{} {}", lane.layer.name, column + 1));
            let mut elements = Vec::new();
            for clip in &ones {
                let layer = &layers[clip.layer];
                let group = lane.group.and_then(|at| groups.get(at));
                let after = group.map(|group| group.effects.as_slice());
                let effects = [&clip.effects, &layer.effects, after.unwrap_or_default()].concat();
                let it = Of1 {
                    clip,
                    layer,
                    effects,
                    lane,
                    scene: &name,
                };
                elements.extend(reading.elements(&it));
            }
            if elements.is_empty() {
                continue;
            }
            only_once(&mut elements);
            let scene = Scene {
                fade: commonest(ones.iter().map(|clip| layers[clip.layer].fade)),
                order: (column + 1) as u16,
                layer: lane.layer.key.clone(),
                elements,
                name: free(&name, |name| {
                    show.scenes.values().any(|one| one.name == *name)
                }),
            };
            let key = key_for(&scene.name, |key| show.scenes.contains_key(key));
            show.scenes.insert(key, scene);
        }
        // Presenter starts the clips of its verses by itself, and here nobody else would.
        let its = show.scenes.values();
        let its = its.filter(|one| one.layer == lane.layer.key);
        let first = its.min_by_key(|one| one.order);
        if first.is_some_and(|one| one.elements.iter().all(is_verse)) {
            show.layers[at].begins = true;
        }
        // What goes takes the time of its layer. The scene that it goes for says it only when all of them have
        // the same.
        let is_its = |scene: &&mut Scene| scene.layer == lane.layer.key;
        let fades = show.scenes.values_mut().filter(is_its).map(|one| one.fade);
        let fades: Vec<f32> = fades.collect();
        if fades.iter().all(|one| *one == fades[0]) {
            let its = show.scenes.values_mut().filter(is_its);
            for element in its.flat_map(|scene| &mut scene.elements) {
                element.fade = element.fade.filter(|own| *own != fades[0]);
            }
        }
    }
    // Arena puts a group together before it lays it over the rest. Where one is several layers here, those in
    // front go on mixing with the first one.
    for (at, lane) in lanes.iter().enumerate() {
        let is_shown = |one: &&Lane| one.group == lane.group && !one.layer.aside;
        let is_first = lane.group.is_some() && !lanes[..at].iter().any(|one| is_shown(&one));
        let mut its = show.scenes.values();
        let mixes = |one: &Element| one.blend != Blend::Over;
        let mixes = its.any(|one| one.layer == lane.layer.key && one.elements.iter().any(mixes));
        show.layers[at].apart = is_first && mixes;
    }
    let is_used = |layer: &Layer| show.scenes.values().any(|scene| scene.layer == layer.key);
    show.layers.retain(is_used);
    Ok(Deck {
        name: names.get(index).copied().unwrap_or_default().into(),
        size: canvas,
        light,
        show,
        letters: reading.letters,
        films: reading.films,
        pictures: reading.pictures,
        notes: reading.notes.told(),
    })
}

/// A layer of ours, and what of the composition it is made of.
struct Lane {
    layer: Layer,
    group: Option<usize>,
    /// The layers of the composition, from back to front.
    of: Vec<usize>,
}

impl Lane {
    fn is_of(&self, from: Router) -> bool {
        match from {
            Router::Group(at) => self.group == Some(at),
            Router::Layer(at) => self.of.contains(&at),
        }
    }
}

/// A clip with all that is around it.
struct Of1<'s, 'a, 'i> {
    clip: &'s Clip<'a, 'i>,
    layer: &'s deck::Layer<'a, 'i>,
    /// From its own to those of its group.
    effects: Vec<Effect<'a, 'i>>,
    lane: &'s Lane,
    scene: &'s str,
}

/// What is not as it was, and where that is.
#[derive(Default)]
struct Notes(BTreeMap<&'static str, BTreeSet<String>>);

impl Notes {
    fn say(&mut self, what: &'static str, whose: String) {
        self.0.entry(what).or_default().insert(whose);
    }

    /// Those that are about most things first.
    fn told(self) -> Vec<String> {
        let mut all: Vec<_> = self.0.into_iter().collect();
        all.sort_by_key(|(what, whose)| (std::cmp::Reverse(whose.len()), *what));
        let told = |(what, whose): (&str, BTreeSet<String>)| {
            let first: Vec<&str> = whose.iter().take(NAMED).map(String::as_str).collect();
            let more = match whose.len().saturating_sub(NAMED) {
                0 => String::new(),
                more => format!(" a ešte {more}"),
            };
            format!("{what}: {}{more}", first.join(", "))
        };
        all.into_iter().map(told).collect()
    }
}

/// What the clips show that are in this deck.
fn routers(clip: &Clip) -> Option<Router> {
    let found = source::of(clip, [1.0; 2], &mut Troubles::new())?;
    match found.what {
        What::Router(from) => Some(from),
        _ => None,
    }
}

fn lanes(
    groups: &[Group],
    layers: &[deck::Layer],
    clips: &[Clip],
    shown: &[(usize, Router)],
    notes: &mut Notes,
) -> Vec<Lane> {
    let is_shown = |from: Router| shown.iter().any(|(_, one)| *one == from);
    let has_clips = |at: &usize| clips.iter().any(|clip| clip.layer == *at);
    let group_of = |at: usize| layers[at].group.filter(|at| groups.get(*at).is_some());
    // One in no group is never put together with others.
    let is_alone = |at: usize| {
        let layer = &layers[at];
        layer.share == 0.0 || layer.every.is_some() || is_shown(Router::Layer(at))
    };
    let mut lanes: Vec<Lane> = Vec::new();
    for at in (0..layers.len()).filter(has_clips) {
        let (layer, group) = (&layers[at], group_of(at));
        let together = |lane: &&mut Lane| {
            lane.group.is_some() && lane.group == group && !lane.of.iter().any(|at| is_alone(*at))
        };
        if !is_alone(at)
            && let Some(lane) = lanes.iter_mut().find(together)
        {
            lane.of.push(at);
            lane.layer.begins |= layer.begins;
            continue;
        }
        let of_group = group.map(|at| &groups[at]);
        let name = match of_group {
            Some(group) if !is_alone(at) => plain(&group.name),
            _ => plain(&layer.name),
        };
        let name = if name.is_empty() { "Vrstva" } else { name };
        let name = free(name, |name| lanes.iter().any(|one| one.layer.name == *name));
        let is_aside = layer.share == 0.0 || of_group.is_some_and(|group| group.share == 0.0);
        let every = layer
            .every
            .map(|every| every.round().clamp(1.0, 65_535.0) as u16);
        lanes.push(Lane {
            layer: Layer {
                key: key_for(&name, |key| lanes.iter().any(|one| one.layer.key == key)),
                name,
                aside: is_aside,
                apart: false,
                begins: layer.begins,
                every,
            },
            group,
            of: vec![at],
        });
    }
    // Nobody would see those that no other one shows.
    let is_lost = |lane: &Lane| {
        let group = lane.group.is_some_and(|at| is_shown(Router::Group(at)));
        let layer = lane.of.iter().any(|at| is_shown(Router::Layer(*at)));
        lane.layer.aside && !group && !layer
    };
    for lane in lanes.iter().filter(|lane| is_lost(lane)) {
        let what = "v Arene má stiahnutý fader a žiadna iná vrstva ju neukazuje, nie je prevzatá";
        notes.say(what, format!("vrstva „{}“", lane.layer.name));
    }
    lanes.retain(|lane| !is_lost(lane));
    lanes
}

/// Which of these show something of which others, also through those that they show. Each shows itself.
fn sights(lanes: &[Lane], shown: &[(usize, Router)]) -> Vec<BTreeSet<usize>> {
    let shows = |lane: &Lane, other: &Lane| {
        let mut its = shown.iter().filter(|(at, _)| lane.of.contains(at));
        its.any(|(_, from)| other.is_of(*from))
    };
    let of = |lane: usize| {
        let (mut open, mut seen) = (vec![lane], BTreeSet::new());
        while let Some(at) = open.pop() {
            if seen.insert(at) {
                open.extend((0..lanes.len()).filter(|other| shows(&lanes[at], &lanes[*other])));
            }
        }
        seen
    };
    (0..lanes.len()).map(of).collect()
}

/// A name without the signs that Arena puts before those of layers and groups.
fn plain(name: &str) -> &str {
    let name = name.trim();
    let after = |sign: char| name.strip_prefix(sign).map(str::trim_start);
    let after = after('L').or_else(|| after('G'));
    let after = after.and_then(|name| name.strip_prefix('#'));
    after.unwrap_or(name).trim()
}

/// As people gave it. Arena gives the name of a film its whole file name.
fn name_of(clip: &Clip) -> Option<String> {
    let before = clip.name.split('#').next().unwrap_or_default();
    let name = before.replace(['\n', '\r'], " ");
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    (!name.is_empty()).then_some(name)
}

fn is_verse(element: &Element) -> bool {
    use wall_core::Words::{Verse, VerseEn, VersePlace, VersePlaceEn};
    let Source::Words(words) = &element.source else {
        return false;
    };
    matches!(words, Verse | VersePlace | VerseEn | VersePlaceEn)
}

/// The program for the verses hides it for them, by the tag in its name.
fn gives_way(clip: &Clip) -> bool {
    let mut tags = clip.name.split_whitespace();
    tags.any(|tag| ["#bible-clear", "#bibleclear"].contains(&tag))
}

/// The same name with a number behind it, when somebody has it already.
fn free(name: &str, is_taken: impl Fn(&String) -> bool) -> String {
    let numbered = (2..).map(|number| format!("{name} {number}"));
    let mut names = std::iter::once(name.to_owned()).chain(numbered);
    names
        .find(|name| !is_taken(name))
        .expect("numbers do not end")
}

fn only_once(elements: &mut [Element]) {
    for at in 1..elements.len() {
        let (before, rest) = elements.split_at_mut(at);
        rest[0].name = free(&rest[0].name, |name| {
            before.iter().any(|one| one.name == *name)
        });
    }
}

/// The one that most of them have.
fn commonest(all: impl Iterator<Item = f32>) -> f32 {
    let mut counted: Vec<(f32, usize)> = Vec::new();
    for one in all.map(|one| one.clamp(0.0, 10.0)) {
        match counted.iter_mut().find(|(other, _)| *other == one) {
            Some((_, count)) => *count += 1,
            None => counted.push((one, 1)),
        }
    }
    let most = counted.into_iter().rev().max_by_key(|(_, count)| *count);
    most.map_or(0.0, |(one, _)| one)
}

struct Reading<'s> {
    canvas: [f32; 2],
    slices: &'s Slices,
    stage: Option<&'s Layout>,
    lanes: &'s [Lane],
    /// See [`sights`].
    sights: Vec<BTreeSet<usize>>,
    letters: BTreeMap<String, Letters>,
    films: BTreeMap<String, String>,
    pictures: BTreeSet<String>,
    notes: Notes,
}

impl Reading<'_> {
    /// What a clip is here: its picture, and each text that an effect writes on it.
    fn elements(&mut self, of: &Of1) -> Vec<Element> {
        let clip = of.clip;
        let Some(size) = source::size(clip) else {
            return Vec::new();
        };
        let mut troubles = Troubles::new();
        let mut all: Vec<(Shown, usize)> = Vec::new();
        all.extend(source::of(clip, self.canvas, &mut troubles).map(|shown| (shown, 0)));
        let mut frame = size;
        for (at, effect) in of.effects.iter().enumerate() {
            let mut note = |what| {
                troubles.insert(what);
            };
            let drawn = match effect.kind {
                "TextBlock" => source::text(clip.name, effect.node, frame, self.canvas, &mut note),
                "Shaper" => source::shape(effect.node, frame, self.canvas, &mut note),
                "TransformEffect" if effect.share.is_none() => {
                    frame = self.canvas;
                    None
                }
                _ => None,
            };
            all.extend(drawn.map(|mut shown| {
                shown.share *= drawn_share(effect);
                (shown, at + 1)
            }));
        }
        let mut elements = Vec::new();
        for (mut shown, from) in all {
            if of.layer.fills && from == 0 {
                fill(&mut shown.lay, size, self.canvas);
            }
            let seen = Seen::new(shown.lay.clone());
            let mut effects = of.effects[from..].to_vec();
            effects.retain(|one| !is_under(one) || !is_opaque(&shown.what));
            let seen = through(seen, &effects, self.slices, &mut troubles);
            elements.extend(self.lay(of, &shown, seen, &mut troubles));
        }
        for what in troubles {
            let name = name_of(clip).unwrap_or_else(|| "klip bez mena".into());
            self.notes
                .say(what, format!("„{name}“ v scéne „{}“", of.scene));
        }
        elements
    }

    /// The same picture, once for each place where it is.
    fn lay(
        &mut self,
        of: &Of1,
        shown: &Shown,
        all: Vec<Seen>,
        troubles: &mut Troubles,
    ) -> Vec<Element> {
        let sources = self.sources(of, &shown.what, troubles);
        let mut elements = Vec::new();
        for (source, lane) in sources {
            let mut ones: Vec<Element> = Vec::new();
            for seen in &all {
                let Some(mut element) = self.element(of, shown, source.clone(), seen, troubles)
                else {
                    continue;
                };
                if let Some(lane) = &lane {
                    element.name = lane.clone();
                }
                // In several slices it is whole in each.
                let same = ones.iter_mut().find(|one| {
                    let one = (*one).clone();
                    let bare = |one: Element| Element {
                        on: Vec::new(),
                        each: false,
                        ..one
                    };
                    one.place.is_none() && bare(one) == bare(element.clone())
                });
                match same {
                    Some(one) => {
                        one.on.append(&mut element.on);
                        one.each = true;
                    }
                    None => ones.push(element),
                }
            }
            elements.append(&mut ones);
        }
        elements
    }

    /// What the elements of a clip show, with the name of it when it is a part of what the clip shows.
    fn sources(
        &mut self,
        of: &Of1,
        what: &What,
        troubles: &mut Troubles,
    ) -> Vec<(Source, Option<String>)> {
        let one = match what {
            What::File(path) => Source::File(self.film(path)),
            What::Ndi(name) => Source::Ndi(name.clone()),
            What::Live(name) => {
                self.pictures.insert(name.clone());
                Source::Live(name.clone())
            }
            What::Colour(colour) => Source::Colour(*colour),
            What::Gradient(gradient) => Source::Gradient(*gradient),
            What::Shape(shape) => Source::Shape(*shape),
            What::Text(text, _) => Source::Text(text.clone()),
            What::Words(words, _) => Source::Words(*words),
            What::Router(from) => return self.routed(of, *from, troubles),
        };
        vec![(one, None)]
    }

    fn routed(
        &self,
        of: &Of1,
        from: Router,
        troubles: &mut Troubles,
    ) -> Vec<(Source, Option<String>)> {
        let mut note = |what| {
            troubles.insert(what);
        };
        let own = self.lanes.iter().position(|lane| lane.of == of.lane.of);
        let found: Vec<(usize, &Lane)> = { self.lanes.iter().enumerate() }
            .filter(|(_, lane)| lane.is_of(from))
            .collect();
        if found.is_empty() {
            note("ukazuje vrstvu, v ktorej v tomto decku nič nie je");
        }
        let mut sources = Vec::new();
        for (at, lane) in found {
            if own.is_some_and(|own| self.sights[at].contains(&own)) {
                note("ukazuje vrstvu, v ktorej je vidno aj tú jeho, nie je prevzatý");
                continue;
            }
            if !lane.layer.aside && self.is_mapped() {
                note("ukazuje vrstvu, ktorá je aj na paneloch, prevzatá je tak, ako na nich visí");
            }
            let by = self.scale(lane);
            let [width, height] = self.canvas.map(|side| rounded(side * by));
            let source = Source::Layer(OfLayer {
                key: lane.layer.key.clone(),
                part: Some([0.0, 0.0, width, height]),
            });
            sources.push((source, Some(format!("vrstva {}", lane.layer.name))));
        }
        sources
    }

    /// Films were made for the whole composition, and the panels hang elsewhere.
    fn is_mapped(&self) -> bool {
        let stage = self.stage.into_iter();
        stage
            .flat_map(|one| &one.panels)
            .any(|one| one.map.is_some())
    }

    /// What no panel shows has a place of its own, as large as the stage: so people see all of it on the
    /// page too.
    fn scale(&self, lane: &Lane) -> f32 {
        match self.stage {
            Some(stage) if lane.layer.aside && self.is_mapped() => {
                let [wide, high] = [0, 1].map(|side| stage.size[side] / self.canvas[side]);
                wide.min(high).min(1.0)
            }
            _ => 1.0,
        }
    }

    /// The name that a file gets here.
    fn film(&mut self, path: &str) -> String {
        let same = self.films.iter().find(|(_, other)| *other == path);
        if let Some((name, _)) = same {
            return name.clone();
        }
        let name = path.rsplit(['\\', '/']).next().unwrap_or(path).trim();
        let (stem, end) = name.rsplit_once('.').unwrap_or((name, ""));
        let is_taken = |stem: &String| {
            let name = format!("{stem}.{end}").to_lowercase();
            self.films.keys().any(|one| one.to_lowercase() == name)
        };
        let name = format!("{}.{end}", free(stem, is_taken));
        self.films.insert(name.clone(), path.into());
        name
    }

    fn element(
        &mut self,
        of: &Of1,
        shown: &Shown,
        source: Source,
        seen: &Seen,
        troubles: &mut Troubles,
    ) -> Option<Element> {
        let by = self.scale(of.lane);
        let (is_aside, lay) = (of.lane.layer.aside, &seen.lay);
        let mut note = |what| {
            troubles.insert(what);
        };
        let opacity = Value::read(of.clip.track, "Opacity", 1.0, [0.0, 1.0]);
        let most = opacity.ends()[0].max(opacity.ends()[1]);
        let layer = of.layer.share;
        let share = shown.share * if layer > 0.0 { layer } else { 1.0 };
        // The switches of its colours. Without the one for what is clear a film covers all of its place, and those
        // that have it off have nothing clear.
        let colours = ["RScale", "GScale", "BScale"].map(|one| number(of.clip.track, one));
        let off = colours.iter().filter(|one| **one == Some(0.0)).count();
        if share <= 0.0 || off == 3 {
            return None;
        }
        if off > 0 {
            note("má vypnutú farbu, prevzatý je so všetkými");
        }
        let name = name_of(of.clip).unwrap_or_else(|| {
            match &shown.what {
                What::Text(text, _) => {
                    let mut lines = text.lines().map(str::trim);
                    lines.find(|line| !line.is_empty()).unwrap_or("text")
                }
                What::Words(words, _) => said(*words),
                What::Colour(_) => "farba",
                What::Gradient(_) => "prechod farieb",
                What::Shape(_) => "tvar",
                _ => "obraz",
            }
            .into()
        });
        let place = lay.place();
        let place = Place {
            left: rounded(place.left * by),
            top: rounded(place.top * by),
            width: rounded(place.width * by),
            height: rounded(place.height * by),
            turn: rounded(place.turn),
        };
        let mut element = Element::new(name, source, place);
        element.mapped = self.is_mapped() && !is_aside;
        if matches!(element.source, Source::File(_)) {
            element.play = plays(of.clip);
        }
        element.flip = lay.flip();
        element.blend = blend(of.clip.mode.or(of.layer.mode));
        element.fade = Some(of.layer.fade.clamp(0.0, 10.0));
        element.swells = of.layer.swells;
        element.by_turns = of.layer.by_turns;
        element.paint = seen.paint.clone();
        longer(&mut element.paint, by);
        if let Some(dark) = &mut element.paint.vignette {
            let on = lay.on_what_is_left(dark.at);
            dark.at = on.map(part);
        }
        if let Some(light) = &mut element.paint.sweep {
            let [x, y] = light.around;
            let [x, y, ..] = lay.on_what_is_left([x, y, x, y]);
            light.around = [x, y].map(part);
            light.at = rounded(light.at);
        }
        // Presenter shows this one while there is no verse, and takes half a second for it.
        if gives_way(of.clip) {
            (element.gives_way, element.change) = (true, Some(0.5));
        }
        // Who writes these pulls their faders too, and what was saved is only where they were then.
        let is_pulled = element.gives_way || matches!(element.source, Source::Words(_));
        // Somebody pulls it up when it is needed.
        element.waits = most <= 0.0 && !is_pulled;
        // A title comes until all of it is there, wherever it was then.
        let is_title = element.source == Source::Words(Words::Title);
        if most > 0.0 && !is_title {
            element.paint.share = share * most;
            let moves = opacity.moves(Of::Share, |to| to / most);
            element.moves.extend(moves);
        } else {
            element.paint.share = share;
        }
        element.moves.extend(shown.moves.clone());
        element.moves.extend(seen.moves.clone());
        let way = lay.moves().into_iter().map(|mut one| {
            if matches!(one.of, Of::Right | Of::Down) {
                (one.from, one.to) = (one.from * by, one.to * by);
            }
            one
        });
        element.moves.extend(way);
        element.mask = seen.mask.as_ref().map(|mask| Mask {
            file: self.film(&mask.file),
            fit: mask.fit,
            by: mask.by,
            inverted: false,
        });
        if let What::Text(_, letters) | What::Words(_, letters) = &shown.what {
            element.style = Some(self.style(letters, lay.long * by));
        }
        if let Source::Shape(shape) = &mut element.source {
            let outline = shape.outline.iter_mut().map(|one| &mut one.width);
            for one in outline.chain([&mut shape.rough]) {
                *one = rounded(*one * lay.long * by);
            }
        }
        shape(&mut element, shown, lay);
        if let Some(slice) = lay.slice.filter(|_| !is_aside) {
            let name = self.names(&slice.place);
            let fills = |one: &Place| one.turn == 0.0 && is_same(one, &slice.place);
            match name {
                Some(name) if fills(&place) && element.crop == [0.0; 4] && !has_way(&element) => {
                    element.place = None;
                    element.on = name;
                }
                Some(name) if slice.is_over && self.ends_there(&name) => element.on = name,
                _ if slice.is_over => note("presahuje svoj výrez, vidno ho aj vedľa neho"),
                _ => {}
            }
        } else if lay.slice.is_some_and(|slice| slice.is_over) {
            note("presahuje svoj výrez, vidno ho aj vedľa neho");
        }
        Some(element)
    }

    /// What of the stage is at the same place as a slice: that alone, and the panels that show a part of
    /// it too. None when one of them shows only a part of this, for then the place has to be said.
    fn names(&self, slice: &Place) -> Option<Vec<String>> {
        let stage = self.stage?;
        let is_mapped = self.is_mapped();
        let is_it = |place: &Place| is_same(place, slice);
        let panel = stage.panels.iter().find(|one| is_it(&one.mapped()));
        let Some(panel) = panel else {
            let place = |is_mapped| match is_mapped {
                true => |one: &wall_core::Spot| one.map,
                false => |one: &wall_core::Spot| one.place,
            };
            let mut spots = stage.spots.iter();
            let spot = spots.find(|one| place(is_mapped)(one).is_some_and(|place| is_it(&place)));
            return spot.map(|spot| vec![spot.name.clone()]);
        };
        let touches = |one: &&wall_core::Panel| {
            let place = one.mapped();
            let apart = |from: f32, long: f32, other: f32, its: f32| {
                from + long <= other + NEAR || other + its <= from + NEAR
            };
            !apart(place.left, place.width, slice.left, slice.width)
                && !apart(place.top, place.height, slice.top, slice.height)
        };
        let is_alone = !{ stage.panels.iter() }
            .filter(|one| one.name != panel.name)
            .any(|one| touches(&one));
        is_alone.then(|| vec![panel.name.clone()])
    }

    /// Nothing of an element is seen beside a panel that it is on. A spot only says where it lies.
    fn ends_there(&self, names: &[String]) -> bool {
        let stage = self.stage.into_iter();
        let mut panels = stage.flat_map(|one| &one.panels);
        panels.any(|one| names.contains(&one.name))
    }

    /// The name of these letters in the look.
    fn style(&mut self, letters: &Letters, by: f32) -> String {
        let mut letters = letters.clone();
        letters.size = rounded(letters.size * by);
        if let Some(outline) = &mut letters.outline {
            outline.width = rounded(outline.width * by);
        }
        let same = self.letters.iter().find(|(_, one)| **one == letters);
        if let Some((name, _)) = same {
            return name.clone();
        }
        let name = format!("{} {} {}", letters.font, letters.face, letters.size.round());
        let name = free(&name, |name| self.letters.contains_key(name));
        self.letters.insert(name.clone(), letters);
        name
    }
}

/// How much is seen of what an effect draws. In every mixture but the usual one all of it is there at a half.
fn drawn_share(effect: &Effect) -> f32 {
    let share = effect.share.and_then(|one| number(one, "Opacity"));
    let share = share.unwrap_or(1.0);
    match effect.mode {
        Some(_) => (2.0 * share).min(1.0),
        None => share,
    }
}

/// Nothing that is under it can ever be seen. A film that was made out of another one has both endings.
fn is_opaque(what: &What) -> bool {
    let has_no_clear = |path: &String| {
        let path = path.to_lowercase();
        [".mp4", ".jpg", ".jpeg"]
            .iter()
            .any(|end| path.contains(end))
    };
    matches!(what, What::File(path) if has_no_clear(path))
}

/// Whether they have the same sides. Arena counts them in parts of a point.
fn is_same(one: &Place, other: &Place) -> bool {
    let far = [
        one.left - other.left,
        one.top - other.top,
        one.width - other.width,
        one.height - other.height,
    ];
    far.iter().all(|far| far.abs() <= NEAR)
}

/// What makes its place another one.
fn has_way(element: &Element) -> bool {
    let is_way = |of| matches!(of, Of::Right | Of::Down | Of::Turn | Of::Size);
    element.moves.iter().any(|one| is_way(one.of))
}

/// Ten parts of a point are enough.
fn rounded(number: f32) -> f32 {
    (number * 10.0).round() / 10.0
}

/// A part of something, as exactly as anybody could see it.
fn part(number: f32) -> f32 {
    (number * 10_000.0).round() / 10_000.0
}

fn said(words: wall_core::Words) -> &'static str {
    use wall_core::Words::*;
    match words {
        Title => "názov piesne",
        Line => "riadok piesne",
        NextLine => "ďalší riadok",
        LineSk => "riadok piesne po slovensky",
        NextLineSk => "ďalší riadok po slovensky",
        Verse => "verš",
        VersePlace => "miesto verša",
        VerseEn => "verš po anglicky",
        VersePlaceEn => "miesto verša po anglicky",
        Countdown => "odpočet",
    }
}

/// Only those that Arena calls by 50 do something with what is under them when they are fully there.
fn blend(mode: Option<&str>) -> Blend {
    match mode.and_then(|mode| mode.strip_suffix("50")) {
        Some("Add") => Blend::Add,
        Some("Screen") => Blend::Screen,
        Some("Lighten") => Blend::Lighten,
        Some("Multiply") => Blend::Multiply,
        Some("Overlay") => Blend::Overlay,
        Some("SoftLight") => Blend::SoftLight,
        Some("Dodge") => Blend::Dodge,
        Some("Burn") => Blend::Burn,
        Some("Difference") => Blend::Difference,
        _ => Blend::Over,
    }
}

/// So large that nothing of the composition is beside it.
fn fill(lay: &mut Lay, size: [f32; 2], canvas: [f32; 2]) {
    let by = (canvas[0] / size[0]).max(canvas[1] / size[1]);
    lay.shift(&Shift {
        size: Value::of(by),
        ..Shift::default()
    });
    lay.open();
}

/// How a picture of another shape than its place lies there, and what of it is cut off.
fn shape(element: &mut Element, shown: &Shown, lay: &Lay) {
    let crop = lay.crop();
    let [left, top, right, bottom] = crop;
    if let Source::Gradient(gradient) = &mut element.source {
        // Its colours go from top to bottom, and what is cut off takes its part of them.
        let (from, to) = (gradient.from, gradient.to);
        gradient.from = wall_core::Colour(mixed(from.0, to.0, top));
        gradient.to = wall_core::Colour(mixed(from.0, to.0, 1.0 - bottom));
        return;
    }
    let Some(own) = shown.shape else {
        return;
    };
    let whole = [
        lay.size()[0] / (1.0 - left - right),
        lay.size()[1] / (1.0 - top - bottom),
    ];
    let lean = (whole[0] / whole[1]) / (own[0] / own[1]);
    // A shape is as wide and as high as its place anyway.
    let is_shape = matches!(element.source, Source::Shape(_));
    if !(0.99..=1.01).contains(&lean) && !is_shape {
        element.fit = Fit::Stretch;
    }
    let is_nothing = |part: f32| (0.0..0.004).contains(&part);
    let is_even = is_nothing((left - right).abs()) && is_nothing((top - bottom).abs());
    let is_one = is_nothing(left.max(right)) || is_nothing(top.max(bottom));
    // So it is cut anyway when it fills its place.
    if element.fit == Fit::Cover && is_even && is_one && !is_shape {
        return;
    }
    element.crop = crop.map(part);
}

fn mixed(from: [u8; 3], to: [u8; 3], part: f32) -> [u8; 3] {
    let mix = |at: usize| {
        let (from, to) = (f32::from(from[at]), f32::from(to[at]));
        (from + (to - from) * part).round() as u8
    };
    [mix(0), mix(1), mix(2)]
}

/// How the film of a clip plays.
fn plays(clip: &Clip) -> Play {
    let position = clip.transport.into_iter().flat_map(|one| one.descendants());
    let mut positions = position.filter(|one| one.attribute("name") == Some("Position"));
    let found = positions.next().filter(|_| is_film(clip));
    let line = found.and_then(|one| child(one, "PhaseSourceTransportTimeline"));
    let (Some(position), Some(line)) = (found, line) else {
        return Play::default();
    };
    let of = |name, usual: f32| number(line, name).unwrap_or(usual);
    let at = position.attribute("value").and_then(|at| at.parse().ok());
    let [from, to] = between(position, "startStop").unwrap_or_default();
    // They are in thousandths of a second.
    let part = Play {
        speed: thousandths(of("Speed", 1.0)),
        from: thousandths(from / 1000.0),
        to: (to > from).then(|| thousandths(to / 1000.0)),
        ..Play::default()
    };
    let way = |is_back| match is_back {
        true => Way::Backward,
        false => Way::Forward,
    };
    let (way, end) = match (of("PlayMode", 0.0) as u32, of("PlayDirection", 2.0) as u32) {
        // It stands at the picture that it was left at.
        (_, 1) => {
            return Play {
                speed: 0.0,
                from: thousandths(at.unwrap_or(0.0) / 1000.0),
                ..Play::default()
            };
        }
        // Which way it went at that moment says nothing.
        (1, _) => (Way::ThereAndBack, End::Again),
        (3, goes) => (way(goes == 0), End::Goes),
        (4, goes) => (way(goes == 0), End::Stays),
        (_, goes) => (way(goes == 0), End::Again),
    };
    Play { way, end, ..part }
}

fn thousandths(number: f32) -> f32 {
    (number * 1000.0).round() / 1000.0
}

fn is_film(clip: &Clip) -> bool {
    let source = child(clip.track, "PrimarySource").and_then(|one| child(one, "VideoSource"));
    let file = source.and_then(|one| child(one, "VideoFormatReaderSource"));
    let name = file
        .and_then(|one| one.attribute("fileName"))
        .unwrap_or_default();
    let name = name.to_lowercase();
    [".mov", ".mp4", ".avi"]
        .iter()
        .any(|end| name.ends_with(end))
}
