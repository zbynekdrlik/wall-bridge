//! What somebody does to scenes and styles, without the page around it.

use crate::board::place::around;
use crate::edit::Work;
use crate::words::free;
use std::collections::{BTreeMap, BTreeSet};
use wall_api::{Command, State};
use wall_core::{
    Change, Colour, Days, Element, Layout, Place, Scene, Show, Source, Style, Words, in_order,
    key_for,
};

/// From one scene to the next, when they get their order anew.
const STEP: u16 = 10;
/// A copy lies so far beside what it is a copy of.
const BESIDE: f32 = 20.0;

/// The new names of things, and those that they had before.
type Names = BTreeMap<String, String>;

#[derive(Debug, Clone, Default)]
pub struct Making {
    pub show: Show,
    /// By the key of the scene: since it was saved last.
    renamed: BTreeMap<String, Names>,
}

/// The names that things had are nothing that could be saved by itself.
impl PartialEq for Making {
    fn eq(&self, other: &Making) -> bool {
        self.show == other.show
    }
}

/// How something lies on the stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lies {
    /// Where somebody has put it.
    Free,
    /// One picture over all that it is on.
    Over,
    /// Whole in each panel.
    Each,
}

/// What can be put into a scene.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Film,
    Text,
    Colour,
    Live,
    Words,
}

/// How something is called that had this name.
fn name_now<'a>(names: &'a Names, was: &'a str) -> &'a str {
    let mut names = names.iter();
    names
        .find(|(_, before)| *before == was)
        .map_or(was, |(now, _)| now)
}

/// The names of `now` for who knows only those of `was`.
fn names_since(now: &Names, was: &Names) -> Names {
    let first: BTreeSet<&String> = now.values().chain(was.values()).collect();
    let both = first
        .into_iter()
        .map(|first| [name_now(now, first), name_now(was, first)]);
    let others = both.filter(|[now, was]| now != was);
    others.map(|one| one.map(str::to_owned).into()).collect()
}

/// Takes from one into another what is called so, also that there is none.
fn take<T: Clone>(to: &mut BTreeMap<String, T>, from: &BTreeMap<String, T>, name: &str) {
    match from.get(name) {
        Some(one) => drop(to.insert(name.into(), one.clone())),
        None => drop(to.remove(name)),
    }
}

/// The names of what is there in one of these and not the same in the others.
fn same<T: PartialEq>(
    all: [&BTreeMap<String, T>; 2],
    [one, other]: [&BTreeMap<String, T>; 2],
) -> Vec<String> {
    let names: BTreeSet<&String> = all.into_iter().flat_map(BTreeMap::keys).collect();
    let same = names
        .into_iter()
        .filter(|name| one.get(*name) == other.get(*name));
    same.cloned().collect()
}

impl Work for Making {
    /// The element at this place of the scene that is shown.
    type Id = usize;
    const CHANGED: &'static str = "Scénu alebo štýl medzitým zmenil niekto iný";

    fn told(state: &State) -> Making {
        let scenes = state.scenes.iter();
        let scenes = scenes.map(|one| (one.key.clone(), one.scene.clone()));
        Making {
            show: Show {
                scenes: scenes.collect(),
                look: state.look.clone(),
            },
            renamed: BTreeMap::new(),
        }
    }

    fn ask(&self, was: &Making) -> Command {
        Command::Change(Change {
            renamed: self.renamed.clone(),
            ..self.show.since(&was.show)
        })
    }

    fn wrong(&self, was: &Making, state: &State) -> Vec<String> {
        let wrong = self.show.worse(&was.show, &state.stage).into_iter();
        let wrong = wrong.map(|(key, wrong)| {
            let name = &self.show.scenes[key].name;
            format!("{}: {wrong}", if name.is_empty() { key } else { name })
        });
        wrong.collect()
    }

    fn is_at_once(_: &State) -> bool {
        false
    }

    /// Every scene and every style is a part.
    fn take(&mut self, from: &Making, one: &Making, other: &Making) {
        let [scenes, others] = [one, other].map(|one| &one.show.scenes);
        for key in same([&self.show.scenes, &from.show.scenes], [scenes, others]) {
            take(&mut self.show.scenes, &from.show.scenes, &key);
            take(&mut self.renamed, &from.renamed, &key);
        }
        let [styles, others] = [one, other].map(|one| &one.show.look.styles);
        let all = [&self.show.look.styles, &from.show.look.styles];
        for name in same(all, [styles, others]) {
            take(&mut self.show.look.styles, &from.show.look.styles, &name);
        }
        self.show.look.seam = from.show.look.seam;
    }

    fn go_on(&mut self, saved: &Making) {
        let none = Names::new();
        let keys: BTreeSet<&String> = self.renamed.keys().chain(saved.renamed.keys()).collect();
        let names = keys.into_iter().map(|key| {
            let [now, was] = [&self.renamed, &saved.renamed].map(|all| all.get(key));
            let names = names_since(now.unwrap_or(&none), was.unwrap_or(&none));
            (key.clone(), names)
        });
        self.renamed = names.filter(|(_, names)| !names.is_empty()).collect();
    }
}

impl Making {
    pub fn keys(&self) -> Vec<String> {
        let scenes = in_order(&self.show.scenes).into_iter();
        scenes.map(|(key, _)| key.to_owned()).collect()
    }

    pub fn scene(&self, key: &str) -> Option<&Scene> {
        self.show.scenes.get(key)
    }

    pub fn element(&self, key: &str, index: usize) -> Option<&Element> {
        self.scene(key)?.elements.get(index)
    }

    pub fn element_mut(&mut self, key: &str, index: usize) -> Option<&mut Element> {
        self.show.scenes.get_mut(key)?.elements.get_mut(index)
    }

    /// What people chose for the days, by the names that the elements have here.
    pub fn days(&self, days: &Days) -> Days {
        let mut days = days.clone();
        for (key, names) in &self.renamed {
            days.rename(key, names);
        }
        days
    }

    /// How the server calls an element.
    pub fn saved_name(&self, key: &str, name: &str) -> String {
        let was = self.renamed.get(key).and_then(|names| names.get(name));
        was.map_or(name, |was| was).to_owned()
    }

    /// Gives a scene its place among the others: where it stands in `keys`.
    fn settle(&mut self, keys: &[String], key: &str) {
        let Some(at) = keys.iter().position(|one| one == key) else {
            return;
        };
        let scenes = &mut self.show.scenes;
        let order = |at: usize| {
            keys.get(at)
                .and_then(|key| scenes.get(key))
                .map(|one| one.order)
        };
        let before = at.checked_sub(1).and_then(order);
        let after = order(at + 1);
        let between = match (before, after) {
            (Some(before), Some(after)) => before
                .checked_add(1)
                .filter(|next| *next < after)
                .map(|_| before + (after - before) / 2),
            (Some(before), None) => before.checked_add(STEP),
            (None, Some(after)) => (after > 0).then_some(after / 2),
            (None, None) => Some(STEP),
        };
        if let (Some(between), Some(scene)) = (between, scenes.get_mut(key)) {
            scene.order = between;
            return;
        }
        // There is no room between its neighbours.
        let orders = (1..).map(|number: u16| number.saturating_mul(STEP));
        for (key, order) in keys.iter().zip(orders) {
            if let Some(scene) = scenes.get_mut(key) {
                scene.order = order;
            }
        }
    }

    /// Puts a scene after another one, or at the end, and gives its key.
    fn put_scene(
        &mut self,
        scene: Scene,
        after: Option<&str>,
        is_taken: impl Fn(&str) -> bool,
    ) -> String {
        let key = key_for(&scene.name, |key| {
            self.show.scenes.contains_key(key) || is_taken(key)
        });
        let mut keys = self.keys();
        let at = keys.iter().position(|one| Some(one.as_str()) == after);
        keys.insert(at.map_or(keys.len(), |at| at + 1), key.clone());
        self.show.scenes.insert(key.clone(), scene);
        self.settle(&keys, &key);
        key
    }

    fn free_name(&self, name: &str) -> String {
        let scenes = &self.show.scenes;
        free(name, |name| scenes.values().any(|scene| scene.name == name))
    }

    /// An empty one. `is_taken` says of a key whether something else has it still.
    pub fn add_scene(&mut self, is_taken: impl Fn(&str) -> bool) -> String {
        let scene = Scene {
            name: self.free_name("Nová scéna"),
            fade: 1.5,
            order: 0,
            elements: Vec::new(),
        };
        self.put_scene(scene, None, is_taken)
    }

    /// The same once more, right after it. `usual` gives what people see of it.
    pub fn copy_scene(
        &mut self,
        key: &str,
        usual: impl FnOnce(&Scene) -> Scene,
        is_taken: impl Fn(&str) -> bool,
    ) -> Option<String> {
        let mut scene = usual(self.scene(key)?);
        scene.name = self.free_name(&format!("{} kópia", scene.name));
        Some(self.put_scene(scene, Some(key), is_taken))
    }

    pub fn remove_scene(&mut self, key: &str) {
        self.show.scenes.remove(key);
        self.renamed.remove(key);
    }

    /// A scene changes its place with its neighbour.
    pub fn go(&mut self, key: &str, is_later: bool) {
        let mut keys = self.keys();
        let at = keys.iter().position(|one| one == key);
        let to = at.and_then(|at| match is_later {
            true => Some(at + 1).filter(|to| *to < keys.len()),
            false => at.checked_sub(1),
        });
        if let (Some(at), Some(to)) = (at, to) {
            keys.swap(at, to);
            self.settle(&keys, key);
        }
    }

    /// Puts something new into a scene. Pictures lie under all letters, and letters above everything.
    pub fn add(&mut self, key: &str, kind: Kind, state: &State) -> usize {
        let stage = &state.stage;
        let [width, height] = stage.size;
        let whole = Place::from([0.0, 0.0, width, height]);
        let first = |all: &[String]| all.first().cloned().unwrap_or_default();
        let (name, source, place) = match kind {
            Kind::Film => ("film", Source::File(first(&state.media)), whole),
            Kind::Live => ("obraz", Source::Live(first(&state.pictures)), whole),
            Kind::Colour => (
                "farba",
                Source::Colour(Colour([42, 75, 208])),
                middle(stage),
            ),
            Kind::Text => ("text", Source::Text("Text".into()), within(middle(stage))),
            Kind::Words => ("verš", Source::Words(Words::Verse), within(middle(stage))),
        };
        let has_letters = matches!(kind, Kind::Text | Kind::Words);
        let style = has_letters.then(|| self.some_style(&state.fonts));
        let Some(scene) = self.show.scenes.get_mut(key) else {
            return 0;
        };
        let at = match has_letters {
            true => scene.elements.len(),
            false => {
                let first = scene.elements.iter().position(|one| one.style.is_some());
                first.unwrap_or(scene.elements.len())
            }
        };
        let element = Element {
            style,
            ..Element::new(free_element(scene, name), source, place)
        };
        scene.elements.insert(at, element);
        at
    }

    /// Any style, and a new one when there is none.
    fn some_style(&mut self, fonts: &[String]) -> String {
        let styles = &mut self.show.look.styles;
        if let Some(name) = styles.keys().next() {
            return name.clone();
        }
        styles.insert("písmo".into(), plain(fonts));
        "písmo".into()
    }

    pub fn copy(&mut self, key: &str, index: usize) -> Option<usize> {
        let scene = self.show.scenes.get_mut(key)?;
        let mut new = scene.elements.get(index)?.clone();
        new.name = free_element(scene, &new.name);
        if let Some(place) = &mut new.place {
            place.left += BESIDE;
            place.top += BESIDE;
        }
        scene.elements.insert(index + 1, new);
        Some(index + 1)
    }

    pub fn remove(&mut self, key: &str, index: usize) {
        if let Some(scene) = self.show.scenes.get_mut(key)
            && index < scene.elements.len()
        {
            scene.elements.remove(index);
        }
    }

    /// Changes its place with the one over or under it, and gives its new number.
    pub fn raise(&mut self, key: &str, index: usize, is_up: bool) -> usize {
        let Some(scene) = self.show.scenes.get_mut(key) else {
            return index;
        };
        let to = match is_up {
            true => index + 1,
            false => index.saturating_sub(1),
        };
        if index.max(to) >= scene.elements.len() {
            return index;
        }
        scene.elements.swap(index, to);
        to
    }

    /// Others know it by its new name too. Nothing happens when the name is none, or another one has it.
    pub fn rename(&mut self, key: &str, index: usize, to: &str) {
        let Some(scene) = self.show.scenes.get_mut(key) else {
            return;
        };
        let is_taken = scene.elements.iter().any(|one| one.name == to);
        let Some(element) = scene.elements.get_mut(index) else {
            return;
        };
        if to.is_empty() || is_taken {
            return;
        }
        let was = std::mem::replace(&mut element.name, to.into());
        for element in &mut scene.elements {
            if let Source::FilmOf(of) = &mut element.source
                && *of == was
            {
                to.clone_into(of);
            }
        }
        let names = self.renamed.entry(key.into()).or_default();
        let first = names.remove(&was).unwrap_or(was);
        if first != to {
            names.insert(to.into(), first);
        } else if names.is_empty() {
            self.renamed.remove(key);
        }
    }

    /// One like this under another name. False when that is none, or there is such a one.
    pub fn add_style(&mut self, name: &str, like: &str, fonts: &[String]) -> bool {
        let styles = &mut self.show.look.styles;
        if name.is_empty() || styles.contains_key(name) {
            return false;
        }
        let style = styles.get(like).cloned();
        styles.insert(name.into(), style.unwrap_or_else(|| plain(fonts)));
        true
    }

    /// The names of the scenes that have letters of this style.
    pub fn users(&self, style: &str) -> Vec<String> {
        let scenes = in_order(&self.show.scenes).into_iter();
        let users = scenes.filter(|(_, scene)| {
            let mut elements = scene.elements.iter();
            elements.any(|one| one.style.as_deref() == Some(style))
        });
        users.map(|(_, scene)| scene.name.clone()).collect()
    }
}

fn plain(fonts: &[String]) -> Style {
    Style {
        font: fonts.first().cloned().unwrap_or_default(),
        size: 90.0,
        colour: Colour([255; 3]),
        outline: None,
        shadow: None,
        across: Default::default(),
        down: Default::default(),
        line: 1.2,
        capitals: false,
    }
}

fn free_element(scene: &Scene, name: &str) -> String {
    free(name, |name| {
        scene.elements.iter().any(|one| one.name == name)
    })
}

/// The panel in the middle of the stage, or all of it when nothing hangs there.
fn middle(stage: &Layout) -> Place {
    let [x, y] = stage.size.map(|side| side / 2.0);
    let is_there = |place: &&Place| {
        (place.left..=place.left + place.width).contains(&x)
            && (place.top..=place.top + place.height).contains(&y)
    };
    let mut places = stage.panels.iter().map(|panel| &panel.place);
    let whole = Place::from([0.0, 0.0, 2.0 * x, 2.0 * y]);
    places.find(is_there).copied().unwrap_or(whole)
}

/// A little smaller on all sides, so that letters do not touch the edge.
fn within(place: Place) -> Place {
    let rim = (place.width.min(place.height) / 16.0).round();
    let sides = [place.width, place.height].map(|side| (side - 2.0 * rim).max(1.0));
    around(place, sides)
}

pub fn lies(element: &Element) -> Lies {
    match (element.place, element.each) {
        (Some(_), _) => Lies::Free,
        (None, false) => Lies::Over,
        (None, true) => Lies::Each,
    }
}

/// Where an element would be.
fn laid(element: &Element, stage: &Layout) -> Vec<Place> {
    let alone = Scene {
        name: String::new(),
        fade: 0.0,
        order: 0,
        elements: vec![element.clone()],
    };
    stage.lay(&alone).iter().map(|one| one.place).collect()
}

/// The box that it has on the stage. None when it lies in the map of films.
pub fn seen(element: &Element, stage: &Layout) -> Option<Place> {
    let is_in_map = |name: &String| {
        let spot = stage.spots.iter().find(|spot| spot.name == *name);
        spot.is_some_and(|spot| spot.place.is_none())
    };
    if element.mapped || element.place.is_none() && element.on.iter().any(is_in_map) {
        return None;
    }
    element.place.or_else(|| bounds(laid(element, stage)))
}

/// The box around all of these.
pub fn bounds(places: impl IntoIterator<Item = Place>) -> Option<Place> {
    places.into_iter().reduce(|one, other| one.around(&other))
}

/// What an element has for itself: all that it is on, or the whole stage.
fn room(element: &Element, stage: &Layout) -> Place {
    let [width, height] = stage.size;
    let over = Element {
        place: None,
        each: false,
        ..element.clone()
    };
    bounds(laid(&over, stage)).unwrap_or(Place::from([0.0, 0.0, width, height]))
}

/// As large as it is, in the middle of what it has.
pub fn centre(element: &mut Element, stage: &Layout) {
    let room = room(element, stage);
    if let Some(place) = &mut element.place {
        place.left = room.left + (room.width - place.width) / 2.0;
        place.top = room.top + (room.height - place.height) / 2.0;
    }
}

/// Over all that it has.
pub fn fill(element: &mut Element, stage: &Layout) {
    element.place = Some(room(element, stage));
}

/// So many times as large, around its middle.
pub fn grow(element: &mut Element, by: f32) {
    if let Some(place) = &mut element.place {
        let sides = [place.width, place.height].map(|side| (side * by).round().max(1.0));
        *place = around(*place, sides);
    }
}

/// It lies otherwise from now on, and is seen where it was as far as that can be.
pub fn lie(element: &mut Element, how: Lies, stage: &Layout) {
    let [width, height] = stage.size;
    let whole = Place::from([0.0, 0.0, width, height]);
    if how == Lies::Free {
        let place = element.place.or_else(|| bounds(laid(element, stage)));
        (element.place, element.each) = (Some(place.unwrap_or(whole)), false);
        return;
    }
    if element.on.is_empty() {
        element.on = stage.panels.iter().map(|one| one.name.clone()).collect();
    }
    (element.place, element.each) = (None, how == Lies::Each);
}

/// It is on every panel from now on.
pub fn show_everywhere(element: &mut Element, stage: &Layout) {
    if element.place.is_none() {
        lie(element, Lies::Free, stage);
    }
    element.on.clear();
}

/// It is on this too from now on, or not any more.
pub fn show_on(element: &mut Element, name: &str, stage: &Layout) {
    let before = element.on.len();
    if element.on.iter().any(|one| one == name) {
        if before == 1 {
            show_everywhere(element, stage);
        }
        element.on.retain(|one| one != name);
    } else {
        element.on.push(name.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wall_api::Named;
    use wall_core::{Day, Prepared, Spot};

    fn four(place: Option<Place>) -> Option<[f32; 4]> {
        place.map(|is| [is.left, is.top, is.width, is.height])
    }

    fn film(name: &str) -> Element {
        let place = Place::from([0.0, 0.0, 2580.0, 360.0]);
        Element::new(name, Source::File(format!("{name}.mov")), place)
    }

    fn scene(name: &str, order: u16, elements: &[&str]) -> Scene {
        Scene {
            name: name.into(),
            fade: 1.0,
            order,
            elements: elements.iter().map(|name| film(name)).collect(),
        }
    }

    /// What the server has: two scenes, and a style.
    fn state() -> State {
        let named = |key: &str, scene| Named {
            key: key.into(),
            scene,
        };
        let mut state = State {
            scenes: vec![
                named("a", scene("A", 10, &["film", "pruh"])),
                named("b", scene("B", 20, &["film"])),
            ],
            media: vec!["more.mov".into()],
            fonts: vec!["Anton.ttf".into()],
            ..State::default()
        };
        state
            .look
            .styles
            .insert("nadpis".into(), plain(&state.fonts));
        state
    }

    fn making() -> Making {
        Making::told(&state())
    }

    fn change(now: &Making, was: &Making) -> Change {
        match now.ask(was) {
            Command::Change(change) => change,
            other => panic!("{other:?}"),
        }
    }

    fn names(now: &Making, key: &str) -> Vec<String> {
        let scene = now.scene(key).unwrap();
        scene.elements.iter().map(|one| one.name.clone()).collect()
    }

    #[test]
    fn a_scene_others_change_is_seen_and_what_is_changed_here_stays() {
        let (mut now, was) = (making(), making());
        now.rename("a", 0, "pozadie");
        now.add_style("veľké", "nadpis", &[]);
        let mut theirs = was.clone();
        theirs.show.scenes.get_mut("b").unwrap().name = "Iná".into();
        theirs.show.scenes.remove("a");
        theirs.show.scenes.insert("c".into(), scene("C", 5, &[]));
        theirs.show.look.styles.remove("nadpis");
        theirs.show.look.seam = 7.0;
        let is = now.clone();
        now.take(&theirs, &is, &was);
        assert_eq!(now.keys(), ["c", "a", "b"]);
        assert_eq!(now.scene("b").unwrap().name, "Iná");
        assert_eq!(names(&now, "a"), ["pozadie", "pruh"]);
        assert_eq!(now.saved_name("a", "pozadie"), "film");
        assert!(now.show.look.styles.keys().eq(["veľké"]));
        assert_eq!(now.show.look.seam, 7.0);
    }

    #[test]
    fn what_was_chosen_for_a_day_goes_with_a_new_name() {
        let was = making();
        let mut now = was.clone();
        now.rename("a", 0, "pozadie");
        now.rename("a", 0, "pozadie");
        for name in ["", "pruh"] {
            now.rename("a", 0, name);
        }
        let asked = change(&now, &was).renamed;
        assert_eq!(asked["a"], Names::from([("pozadie".into(), "film".into())]));
        let day: Day = "2027-01-03".parse().unwrap();
        let chosen = BTreeMap::from([("film".to_owned(), "more.mov".to_owned())]);
        let days = [(day, Prepared([("a".to_owned(), chosen)].into()))];
        let days: Days = days.into_iter().collect();
        let days = now.days(&days);
        let value = days.chosen(day, "a", "pozadie").map(|one| one.value);
        assert_eq!(value, Some("more.mov"));
        // Back to the name that it had is no new name.
        now.rename("a", 0, "film");
        assert!(now.renamed.is_empty());
    }

    #[test]
    fn two_names_can_change_places() {
        let was = making();
        let mut now = was.clone();
        now.rename("a", 0, "x");
        now.rename("a", 1, "film");
        now.rename("a", 0, "pruh");
        let both = [("film", "pruh"), ("pruh", "film")];
        let both = both.map(|(now, was)| (now.to_owned(), was.to_owned()));
        assert_eq!(change(&now, &was).renamed["a"], Names::from(both));
    }

    #[test]
    fn a_step_back_over_a_save_gives_the_old_name_back() {
        let before = making();
        let mut sent = before.clone();
        sent.rename("a", 0, "pozadie");
        let mut later = sent.clone();
        later.rename("a", 0, "nebo");
        let (mut back, mut same) = (before, sent.clone());
        for one in [&mut later, &mut back, &mut same] {
            one.go_on(&sent);
        }
        let of = |now: &str, was: &str| Names::from([(now.to_owned(), was.to_owned())]);
        assert_eq!(later.renamed["a"], of("nebo", "pozadie"));
        assert_eq!(back.renamed["a"], of("film", "pozadie"));
        assert!(same.renamed.is_empty());
    }

    #[test]
    fn the_same_film_is_known_by_its_new_name() {
        let mut now = making();
        now.element_mut("a", 1).unwrap().source = Source::FilmOf("film".into());
        now.rename("a", 0, "pozadie");
        let source = &now.element("a", 1).unwrap().source;
        assert_eq!(*source, Source::FilmOf("pozadie".into()));
        now.rename("a", 9, "nič");
        now.rename("nie je", 0, "nič");
        assert_eq!(names(&now, "a"), ["pozadie", "pruh"]);
    }

    #[test]
    fn scenes_are_made_copied_moved_and_taken_away() {
        let mut now = making();
        let new = now.add_scene(|key| key == "nova-scena");
        assert_eq!(new, "nova-scena-2");
        let second = now.add_scene(|_| false);
        assert_eq!(now.scene(&second).unwrap().name, "Nová scéna 2");
        now.remove_scene(&second);
        // The copy has what people see in the other one.
        let usual = |scene: &Scene| Scene {
            fade: 9.0,
            ..scene.clone()
        };
        let copy = now.copy_scene("a", usual, |_| false).unwrap();
        assert_eq!(copy, "a-kopia");
        let is = now.scene(&copy).unwrap();
        assert_eq!((is.name.as_str(), is.fade), ("A kópia", 9.0));
        assert_eq!(now.copy_scene("nie je", Scene::clone, |_| false), None);
        assert_eq!(now.keys(), ["a", "a-kopia", "b", "nova-scena-2"]);
        now.go("a", true);
        now.go("nova-scena-2", false);
        assert_eq!(now.keys(), ["a-kopia", "a", "nova-scena-2", "b"]);
        // Nobody is before the first and after the last, and who is not there goes nowhere.
        for (key, is_later) in [("a-kopia", false), ("b", true), ("nie je", true)] {
            now.go(key, is_later);
        }
        assert_eq!(now.keys(), ["a-kopia", "a", "nova-scena-2", "b"]);
        // The others keep their numbers as long as there is room.
        assert_eq!(now.scene("b").unwrap().order, 20);
    }

    #[test]
    fn scenes_get_new_numbers_when_there_is_no_room_between_them() {
        let mut now = making();
        let orders = |now: &Making| {
            let scenes = in_order(&now.show.scenes).into_iter();
            scenes
                .map(|(key, scene)| (key.to_owned(), scene.order))
                .collect::<Vec<_>>()
        };
        let of = |all: &[(&str, u16)]| -> Vec<_> {
            all.iter()
                .map(|(key, order)| ((*key).to_owned(), *order))
                .collect()
        };
        now.show.scenes.insert("c".into(), scene("C", 21, &[]));
        now.go("a", true);
        assert_eq!(orders(&now), of(&[("b", 10), ("a", 20), ("c", 30)]));
        now.show.scenes.get_mut("c").unwrap().order = u16::MAX;
        now.go("a", true);
        assert_eq!(orders(&now), of(&[("b", 10), ("c", 20), ("a", 30)]));
        now.go("c", false);
        assert_eq!(orders(&now), of(&[("c", 5), ("b", 10), ("a", 30)]));
    }

    #[test]
    fn what_is_added_can_be_saved_as_it_is() {
        let (mut now, was, state) = (making(), making(), state());
        let add = |now: &mut Making, kind| now.add("b", kind, &state);
        assert_eq!(add(&mut now, Kind::Text), 1);
        // A picture goes under the letters, and over the other pictures.
        assert_eq!(add(&mut now, Kind::Colour), 1);
        assert_eq!(add(&mut now, Kind::Film), 2);
        assert_eq!(add(&mut now, Kind::Words), 4);
        assert_eq!(add(&mut now, Kind::Live), 3);
        assert_eq!(
            names(&now, "b"),
            ["film", "farba", "film 2", "obraz", "text", "verš"]
        );
        assert_eq!(now.wrong(&was, &state), [""; 0]);
        let source = |at| now.element("b", at).unwrap().source.clone();
        assert_eq!(source(2), Source::File("more.mov".into()));
        let place = |at| four(now.element("b", at).unwrap().place);
        assert_eq!(place(1), Some([860.0, 0.0, 860.0, 360.0]));
        // Its rim is a sixteenth of the lower side.
        assert_eq!(place(4), Some([883.0, 23.0, 814.0, 314.0]));
        assert_eq!(
            now.element("b", 4).unwrap().style.as_deref(),
            Some("nadpis")
        );
        assert_eq!(now.users("nadpis"), ["B"]);
        assert_eq!(now.users("iný"), [""; 0]);
        assert_eq!(now.add("nie je", Kind::Film, &state), 0);
        // With no style there is a new one.
        now.show.look.styles.clear();
        add(&mut now, Kind::Text);
        assert_eq!(now.show.look.styles["písmo"].font, "Anton.ttf");
    }

    #[test]
    fn elements_are_copied_raised_and_taken_away() {
        let mut now = making();
        assert_eq!(now.copy("a", 0), Some(1));
        assert_eq!(names(&now, "a"), ["film", "film 2", "pruh"]);
        let place = four(now.element("a", 1).unwrap().place);
        assert_eq!(place, Some([20.0, 20.0, 2580.0, 360.0]));
        assert_eq!((now.copy("a", 9), now.copy("nie je", 0)), (None, None));
        assert_eq!(now.raise("a", 0, true), 1);
        assert_eq!(names(&now, "a"), ["film 2", "film", "pruh"]);
        assert_eq!([now.raise("a", 2, true), now.raise("a", 0, false)], [2, 0]);
        assert_eq!(now.raise("a", 2, false), 1);
        assert_eq!(now.raise("nie je", 2, false), 2);
        assert_eq!(names(&now, "a"), ["film 2", "pruh", "film"]);
        now.remove("a", 1);
        now.remove("a", 2);
        now.remove("nie je", 0);
        assert_eq!(names(&now, "a"), ["film 2", "film"]);
    }

    #[test]
    fn what_cannot_be_saved_is_told_with_the_name_of_its_scene() {
        let (mut now, was) = (making(), making());
        now.element_mut("a", 1).unwrap().name = "film".into();
        assert_eq!(now.wrong(&was, &state()), ["A: dva prvky sa volajú „film“"]);
        now.show.scenes.get_mut("a").unwrap().name.clear();
        let wrong = now.wrong(&was, &state());
        assert!(wrong.iter().all(|one| one.starts_with("a: ")), "{wrong:?}");
    }

    #[test]
    fn a_style_has_a_name_of_its_own() {
        let mut now = making();
        now.show.look.styles.get_mut("nadpis").unwrap().size = 33.0;
        for name in ["", "nadpis"] {
            assert!(!now.add_style(name, "nadpis", &[]), "{name}");
        }
        assert!(now.add_style("veľké", "nadpis", &[]));
        assert!(now.add_style("iné", "nie je", &["B.ttf".into()]));
        let style = |name: &str| &now.show.look.styles[name];
        assert_eq!((style("veľké").size, &*style("iné").font), (33.0, "B.ttf"));
    }

    #[test]
    fn an_element_lies_where_it_was_when_it_lies_otherwise() {
        let stage = Layout::default();
        let mut one = film("film");
        assert_eq!(lies(&one), Lies::Free);
        lie(&mut one, Lies::Each, &stage);
        assert_eq!(one.on, ["vľavo", "stred", "vpravo"]);
        assert_eq!((lies(&one), one.place), (Lies::Each, None));
        assert_eq!(four(seen(&one, &stage)), Some([0.0, 0.0, 2580.0, 360.0]));
        show_on(&mut one, "vľavo", &stage);
        lie(&mut one, Lies::Over, &stage);
        assert_eq!(one.on, ["stred", "vpravo"]);
        assert_eq!(lies(&one), Lies::Over);
        show_on(&mut one, "vpravo", &stage);
        // It cannot be on nothing.
        show_on(&mut one, "stred", &stage);
        assert!(one.on.is_empty());
        assert_eq!(four(one.place), Some([860.0, 0.0, 860.0, 360.0]));
        // A place of its own may be seen on one panel only.
        show_on(&mut one, "vpravo", &stage);
        assert_eq!(
            (lies(&one), &*one.on),
            (Lies::Free, &["vpravo".to_owned()][..])
        );
        show_everywhere(&mut one, &stage);
        assert_eq!(four(one.place), Some([860.0, 0.0, 860.0, 360.0]));
        assert!(one.on.is_empty());
    }

    #[test]
    fn an_element_is_put_in_the_middle_of_what_it_is_on() {
        let stage = Layout::default();
        let mut one = film("film");
        one.place = Some(Place {
            turn: 30.0,
            ..Place::from([5.0, 6.0, 100.0, 50.0])
        });
        grow(&mut one, 2.0);
        assert_eq!(four(one.place), Some([-45.0, -19.0, 200.0, 100.0]));
        centre(&mut one, &stage);
        assert_eq!(four(one.place), Some([1190.0, 130.0, 200.0, 100.0]));
        assert_eq!(one.place.unwrap().turn, 30.0);
        one.on = vec!["vpravo".into()];
        centre(&mut one, &stage);
        assert_eq!(four(one.place), Some([2050.0, 130.0, 200.0, 100.0]));
        fill(&mut one, &stage);
        assert_eq!(four(one.place), Some([1720.0, 0.0, 860.0, 360.0]));
        grow(&mut one, 0.0);
        assert_eq!(four(one.place), Some([2149.5, 179.5, 1.0, 1.0]));
        one.place = None;
        centre(&mut one, &stage);
        grow(&mut one, 2.0);
        assert_eq!(one.place, None);
    }

    #[test]
    fn what_lies_in_the_map_of_films_has_no_box_on_the_stage() {
        let mut stage = Layout::default();
        stage.spots.push(Spot {
            name: "logo".into(),
            place: None,
            map: Some(Place::from([0.0, 0.0, 5.0, 5.0])),
        });
        let mut one = film("film");
        assert!(seen(&one, &stage).is_some());
        one.mapped = true;
        assert_eq!(seen(&one, &stage), None);
        let mut other = film("iný");
        (other.place, other.on) = (None, vec!["logo".into()]);
        assert_eq!(seen(&other, &stage), None);
    }

    #[test]
    fn something_new_is_in_the_panel_in_the_middle() {
        let mut stage = Layout::default();
        stage.panels.remove(1);
        assert_eq!(four(Some(middle(&stage))), Some([0.0, 0.0, 2580.0, 360.0]));
        let small = within(Place::from([0.0, 0.0, 1.0, 1.0]));
        assert_eq!(four(Some(small)), Some([0.0, 0.0, 1.0, 1.0]));
    }
}
