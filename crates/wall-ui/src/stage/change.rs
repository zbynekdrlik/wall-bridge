//! What somebody does to a stage, without the page around it.

use crate::edit::Work;
use crate::make::{same_place, seen};
use crate::names::{Names, Places, call, lose, name_before, names_since, of_what_is_there};
use crate::words::free;
use std::ops::{Deref, DerefMut};
use wall_api::{Command, State};
use wall_core::{
    Arrangement, Colour, Element, Layout, Output, Panel, Part, Place, Source, Spot, To, Tone, Turn,
};

/// A stage while somebody lays it out.
#[derive(Debug, Clone)]
pub struct Laying {
    stage: Layout,
    /// Of what scenes know by its name: since it was saved last.
    renamed: Names,
    /// What had these names then.
    places: Places,
}

/// The names that things had are nothing that could be saved by itself.
impl PartialEq for Laying {
    fn eq(&self, other: &Laying) -> bool {
        self.stage == other.stage
    }
}

impl Default for Laying {
    fn default() -> Laying {
        Layout::default().into()
    }
}

impl From<Layout> for Laying {
    fn from(stage: Layout) -> Laying {
        Laying {
            places: Places::of(&stage),
            stage,
            renamed: Names::new(),
        }
    }
}

impl Deref for Laying {
    type Target = Layout;

    fn deref(&self) -> &Layout {
        &self.stage
    }
}

impl DerefMut for Laying {
    fn deref_mut(&mut self) -> &mut Layout {
        &mut self.stage
    }
}

impl Laying {
    /// How scenes that are saved call something. None when that is another thing there.
    pub fn saved_name(&self, name: &str) -> Option<String> {
        name_before(&self.renamed, name)
    }
}

/// It has no parts: two people who lay it out at the same time have to agree.
impl Work for Laying {
    type Id = Id;
    const CHANGED: &'static str = "Pódium medzitým zmenil niekto iný";

    fn told(state: &State) -> Laying {
        state.stage.clone().into()
    }

    fn ask(&self, was: &Laying) -> Command {
        Command::Stage {
            to: Box::new(self.stage.clone()),
            was: Box::new(was.stage.clone()),
            renamed: of_what_is_there(&self.renamed),
        }
    }

    fn wrong(&self, _: &Laying, _: &State) -> Vec<String> {
        self.check().iter().map(ToString::to_string).collect()
    }

    /// While the panels show their test picture people look at them.
    fn is_at_once(state: &State) -> bool {
        state.is_test
    }

    fn at_once(&self, _: &Laying, _: &State) -> Laying {
        self.clone()
    }

    fn still(&self, id: &Id, before: &Laying) -> Option<Id> {
        let panels = |of: &Laying| names(of.panels.iter().map(|one| &one.name));
        let panel = |at| same_place(at, &panels(self), &panels(before));
        match *id {
            Id::Panel(at) => panel(at).map(Id::Panel),
            Id::Spot(at) => {
                let spots = |of: &Laying| names(of.spots.iter().map(|one| &one.name));
                same_place(at, &spots(self), &spots(before)).map(Id::Spot)
            }
            Id::Photo => self.backdrop.as_ref().map(|_| Id::Photo),
            Id::Part(at, part) => {
                let all = |of: &Laying| names(of.arrangements.iter().map(|one| &one.name));
                let at = same_place(at, &all(self), &all(before))?;
                let last = self.arrangements[at].parts.len().checked_sub(1)?;
                Some(Id::Part(at, part.min(last)))
            }
            Id::To(at, to) => {
                let at = panel(at)?;
                let is_there = to < self.panels[at].to.len();
                Some(if is_there {
                    Id::To(at, to)
                } else {
                    Id::Panel(at)
                })
            }
        }
    }

    fn take(&mut self, from: &Laying, one: &Laying, other: &Laying) {
        if one.stage == other.stage {
            self.clone_from(from);
        }
    }

    fn go_on(&mut self, saved: &Laying) {
        // What others did before it was saved, and then that.
        for names in [&saved.places.since(&self.places), &saved.renamed] {
            self.renamed = names_since(&self.renamed, names);
        }
        self.places = Places::of(&saved.stage);
    }
}

fn names<'a>(all: impl Iterator<Item = &'a String>) -> Vec<String> {
    all.cloned().collect()
}

/// Something on a picture of the stage or of an output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Id {
    Panel(usize),
    Spot(usize),
    /// The points of a panel in an output: which panel, and which of its places there.
    To(usize, usize),
    /// Which arrangement, and which of its parts.
    Part(usize, usize),
    /// The photo behind the stage.
    Photo,
}

impl Id {
    pub fn panel(self) -> Option<usize> {
        match self {
            Id::Panel(panel) | Id::To(panel, _) => Some(panel),
            Id::Spot(_) | Id::Part(..) | Id::Photo => None,
        }
    }
}

fn part(stage: &Layout, at: usize, part: usize) -> Option<&Part> {
    stage.arrangements.get(at)?.parts.get(part)
}

/// Where a part of an arrangement is on the stage. None when it lies in the map of films.
fn lies(stage: &Layout, part: &Part) -> Option<Place> {
    let [width, height] = stage.size;
    let whole = Place::from([0.0, 0.0, width, height]);
    let mut alone = Element::new("", Source::Colour(Colour([0; 3])), whole);
    (alone.place, alone.on) = (part.place, part.on.clone());
    if alone.place.is_none() && alone.on.is_empty() {
        alone.on = names(stage.panels.iter().map(|one| &one.name));
    }
    seen(&alone, stage)
}

/// None when it is not there any more.
pub fn place(stage: &Layout, id: Id) -> Option<Place> {
    match id {
        Id::Panel(panel) => Some(stage.panels.get(panel)?.place),
        Id::Spot(spot) => {
            let spot = stage.spots.get(spot)?;
            spot.place.or(spot.map)
        }
        Id::To(panel, to) => Some(stage.panels.get(panel)?.to.get(to)?.at),
        Id::Part(at, number) => lies(stage, part(stage, at, number)?),
        Id::Photo => stage.backdrop.as_ref()?.place,
    }
}

pub fn put(stage: &mut Layout, id: Id, place: Place) {
    match id {
        Id::Panel(panel) => {
            if let Some(panel) = stage.panels.get_mut(panel) {
                panel.place = place;
            }
        }
        Id::Spot(spot) => {
            if let Some(spot) = stage.spots.get_mut(spot) {
                // It has one of the two.
                let its = spot.place.as_mut().or(spot.map.as_mut());
                its.into_iter().for_each(|its| *its = place);
            }
        }
        Id::To(panel, to) => {
            let panel = stage.panels.get_mut(panel);
            if let Some(to) = panel.and_then(|panel| panel.to.get_mut(to)) {
                to.at = place;
            }
        }
        Id::Part(at, part) => {
            let arrangement = stage.arrangements.get_mut(at);
            if let Some(part) = arrangement.and_then(|one| one.parts.get_mut(part)) {
                part.place = Some(place);
            }
        }
        Id::Photo => {
            if let Some(photo) = &mut stage.backdrop {
                photo.place = Some(place);
            }
        }
    }
}

/// How the panel hangs, of which these are the points.
pub fn turn(stage: &Layout, panel: usize, to: usize) -> Turn {
    let to = stage.panels.get(panel).and_then(|panel| panel.to.get(to));
    to.map_or(Turn::NONE, |to| to.turn)
}

/// It hangs turned by so much with the clock.
pub fn hang(stage: &mut Layout, panel: usize, to: usize, degrees: f32) {
    let panel = stage.panels.get_mut(panel);
    let to = panel.and_then(|panel| panel.to.get_mut(to));
    if let (Some(to), Some(turn)) = (to, Turn::new(degrees)) {
        to.turn = turn;
    }
}

pub fn name(stage: &Layout, id: Id) -> Option<&str> {
    match id {
        Id::Spot(spot) => stage.spots.get(spot).map(|spot| spot.name.as_str()),
        Id::Part(at, _) => stage.arrangements.get(at).map(|one| one.name.as_str()),
        Id::Photo => None,
        Id::Panel(panel) | Id::To(panel, _) => {
            (stage.panels.get(panel)).map(|panel| panel.name.as_str())
        }
    }
}

fn is_taken(stage: &Layout, name: &str) -> bool {
    stage.groups.contains_key(name)
        || stage.panels.iter().any(|panel| panel.name == name)
        || stage.spots.iter().any(|spot| spot.name == name)
        || stage.arrangements.iter().any(|one| one.name == name)
}

/// Groups, arrangements and scenes know it by its new name too. False when the name is none, or another one
/// has it.
pub fn rename(stage: &mut Laying, id: Id, to: &str) -> bool {
    let Some(was) = name(stage, id).map(str::to_owned) else {
        return false;
    };
    if to.is_empty() || (to != was && is_taken(stage, to)) {
        return false;
    }
    if to == was {
        return true;
    }
    for member in stage.groups.values_mut().flatten() {
        if *member == was {
            to.clone_into(member);
        }
    }
    for part in stage.arrangements.iter_mut().flat_map(|one| &mut one.parts) {
        for on in part.on.iter_mut().filter(|on| **on == was) {
            to.clone_into(on);
        }
    }
    match id {
        Id::Spot(spot) => to.clone_into(&mut stage.spots[spot].name),
        Id::Panel(panel) | Id::To(panel, _) => to.clone_into(&mut stage.panels[panel].name),
        Id::Part(at, _) => to.clone_into(&mut stage.arrangements[at].name),
        Id::Photo => {}
    }
    call(&mut stage.renamed, was, to);
    true
}

/// Nothing of this name is there any more. What was only on that is nowhere.
fn forget(stage: &mut Layout, gone: &str) {
    for one in &mut stage.arrangements {
        one.parts.retain_mut(|part| {
            let was_on = part.on.len();
            part.on.retain(|on| on != gone);
            was_on == 0 || !part.on.is_empty()
        });
    }
    stage.arrangements.retain(|one| !one.parts.is_empty());
    for members in stage.groups.values_mut() {
        members.retain(|member| member != gone);
    }
    let empty = (stage.groups.iter()).find(|(_, members)| members.is_empty());
    if let Some(group) = empty.map(|(group, _)| group.clone()) {
        stage.groups.remove(&group);
        forget(stage, &group);
    }
}

/// Of an arrangement it is one part, and with its last one it is gone.
pub fn remove(stage: &mut Laying, id: Id) {
    let gone = name(stage, id).map(str::to_owned);
    let before = Places::of(stage);
    match id {
        Id::Panel(panel) if gone.is_some() => drop(stage.panels.remove(panel)),
        Id::Spot(spot) if gone.is_some() => drop(stage.spots.remove(spot)),
        Id::To(panel, to) => {
            let panel = stage.panels.get_mut(panel);
            if let Some(panel) = panel.filter(|panel| to < panel.to.len()) {
                panel.to.remove(to);
            }
            return;
        }
        Id::Part(at, part) => {
            let arrangement = stage.arrangements.get_mut(at);
            if let Some(one) = arrangement.filter(|one| part < one.parts.len()) {
                one.parts.remove(part);
                if one.parts.is_empty() {
                    remove_arrangement(stage, at);
                }
            }
            return;
        }
        Id::Photo => stage.backdrop = None,
        _ => return,
    }
    gone.into_iter().for_each(|gone| forget(stage, &gone));
    // With the last thing that they were on, groups and arrangements are gone too.
    for gone in before.without(&Places::of(stage)) {
        lose(&mut stage.renamed, gone);
    }
}

pub fn remove_arrangement(stage: &mut Laying, at: usize) {
    if at < stage.arrangements.len() {
        let gone = stage.arrangements.remove(at);
        lose(&mut stage.renamed, &gone.name);
    }
}

/// A new one, which is once over all panels.
pub fn add_arrangement(stage: &mut Layout) -> Id {
    stage.arrangements.push(Arrangement {
        name: free("Rozloženie", |name| is_taken(stage, name)),
        parts: vec![Part::default()],
    });
    Id::Part(stage.arrangements.len() - 1, 0)
}

/// The same under another name.
pub fn copy_arrangement(stage: &mut Layout, at: usize) -> Option<Id> {
    let mut new = stage.arrangements.get(at)?.clone();
    new.name = free(&format!("{} kópia", new.name), |name| {
        is_taken(stage, name)
    });
    stage.arrangements.push(new);
    Some(Id::Part(stage.arrangements.len() - 1, 0))
}

/// Once more, on the first panel that no other part is on.
pub fn add_part(stage: &mut Layout, at: usize) -> Option<Id> {
    let parts = &stage.arrangements.get(at)?.parts;
    let is_on = |name: &str| {
        let on = parts.iter().flat_map(|part| &part.on);
        on.flat_map(|on| {
            stage
                .groups
                .get(on)
                .map_or(std::slice::from_ref(on), Vec::as_slice)
        })
        .any(|on| on == name)
    };
    let names = || stage.panels.iter().map(|panel| &panel.name);
    let on = names().find(|name| !is_on(name)).or(names().next());
    let part = Part {
        on: on.cloned().into_iter().collect(),
        ..Part::default()
    };
    let parts = &mut stage.arrangements[at].parts;
    parts.push(part);
    Some(Id::Part(at, parts.len() - 1))
}

/// A part has a place of its own from now on, where it was, or fills again what it is on.
pub fn part_from(stage: &mut Layout, at: usize, number: usize, is_free: bool) {
    let [width, height] = stage.size;
    let whole = Place::from([0.0, 0.0, width, height]);
    let place = place(stage, Id::Part(at, number)).unwrap_or(whole);
    let arrangement = stage.arrangements.get_mut(at);
    if let Some(part) = arrangement.and_then(|one| one.parts.get_mut(number)) {
        part.place = is_free.then_some(place);
    }
}

/// A part is on this too from now on, or not any more. On nothing it is on every panel.
pub fn show_part_on(stage: &mut Layout, at: usize, number: usize, name: &str) {
    let arrangement = stage.arrangements.get_mut(at);
    if let Some(part) = arrangement.and_then(|one| one.parts.get_mut(number)) {
        let before = part.on.len();
        part.on.retain(|on| on != name);
        if part.on.len() == before {
            part.on.push(name.into());
        }
    }
}

pub fn show_part_everywhere(stage: &mut Layout, at: usize, number: usize) {
    let arrangement = stage.arrangements.get_mut(at);
    let part = arrangement.and_then(|one| one.parts.get_mut(number));
    part.into_iter().for_each(|part| part.on.clear());
}

/// A panel is in this group from now on, or not any more.
pub fn join(stage: &mut Layout, group: &str, member: &str) {
    if let Some(members) = stage.groups.get_mut(group) {
        let before = members.len();
        members.retain(|one| one != member);
        if members.len() == before {
            members.push(member.into());
        } else if members.is_empty() {
            stage.groups.remove(group);
            forget(stage, group);
        }
    } else if !group.is_empty() && !is_taken(stage, group) {
        stage.groups.insert(group.into(), vec![member.into()]);
    }
}

/// Where in this output nothing is yet: as far up as there is room, and then as far to the left.
fn room(stage: &Layout, output: &Output, [width, height]: [f32; 2]) -> Option<Place> {
    let all = stage.panels.iter().flat_map(|panel| &panel.to);
    let taken: Vec<Place> = (all.filter(|to| to.output == output.name))
        .map(|to| to.at)
        .collect();
    let after = |end: fn(&Place) -> f32| {
        let mut ends: Vec<f32> = taken.iter().map(end).chain([0.0]).collect();
        ends.sort_by(f32::total_cmp);
        ends
    };
    let lefts = after(|place| place.left + place.width);
    let is_free = |place: &Place| {
        place.left + place.width <= output.size[0] as f32
            && place.top + place.height <= output.size[1] as f32
            && taken.iter().all(|one| {
                one.left >= place.left + place.width
                    || one.left + one.width <= place.left
                    || one.top >= place.top + place.height
                    || one.top + one.height <= place.top
            })
    };
    let tops = after(|place| place.top + place.height);
    let places = tops.iter().flat_map(|top| {
        let at = |left: &f32| Place::from([*left, *top, width, height]);
        lefts.iter().map(at)
    });
    places.into_iter().find(is_free)
}

/// The points of a panel go into this output too, where there is room, and as many as `size` if they fit.
pub fn feed(stage: &mut Layout, panel: usize, output: &str, size: [f32; 2]) {
    let Some(output) = stage.outputs.iter().find(|one| one.name == output) else {
        return;
    };
    let limits = output.size.map(|side| side as f32);
    let size = [0, 1].map(|side| size[side].round().clamp(1.0, limits[side]));
    let free = room(stage, output, size);
    let to = To {
        output: output.name.clone(),
        at: free.unwrap_or_else(|| Place::from([0.0, 0.0, size[0], size[1]])),
        turn: Turn::NONE,
    };
    if let Some(panel) = stage.panels.get_mut(panel) {
        panel.to.push(to);
    }
}

/// A new one in the middle of the stage, with as many points as it is large there.
pub fn add_panel(stage: &mut Layout) -> Id {
    let [width, height] = stage.size;
    let side = (width.min(height) / 2.0).round().max(1.0);
    let middle = [(width - side) / 2.0, (height - side) / 2.0].map(f32::round);
    let place = Place::from([middle[0], middle[1], side, side]);
    stage.panels.push(Panel {
        name: free("Panel", |name| is_taken(stage, name)),
        place,
        map: None,
        to: Vec::new(),
        tone: Tone::USUAL,
        shape: Vec::new(),
    });
    let panel = stage.panels.len() - 1;
    let output = stage.outputs.iter().find(|output| !output.overview);
    if let Some(output) = output.map(|output| output.name.clone()) {
        feed(stage, panel, &output, [side, side]);
    }
    Id::Panel(panel)
}

/// The same panel once more, to the right of this one, with points of its own.
pub fn beside(stage: &mut Layout, panel: usize) -> Option<Id> {
    let mut new = stage.panels.get(panel)?.clone();
    let places = std::mem::take(&mut new.to);
    new.name = free(&new.name, |name| is_taken(stage, name));
    let right = new.place.left + new.place.width;
    let last = (stage.size[0] - new.place.width).max(0.0);
    new.place.left = right.min(last);
    new.map = None;
    stage.panels.push(new);
    let new = stage.panels.len() - 1;
    for to in places {
        feed(stage, new, &to.output, [to.at.width, to.at.height]);
        // It is the same panel, and hangs beside it as this one does.
        if let Some(last) = stage.panels[new].to.last_mut() {
            last.turn = to.turn;
        }
    }
    Some(Id::Panel(new))
}

pub fn add_spot(stage: &mut Layout) -> Id {
    let [width, height] = stage.size.map(|side| (side / 2.0).round());
    let place = Place::from([(width / 2.0).round(), (height / 2.0).round(), width, height]);
    stage.spots.push(Spot {
        name: free("Miesto", |name| is_taken(stage, name)),
        place: Some(place),
        map: None,
    });
    Id::Spot(stage.spots.len() - 1)
}

pub fn add_output(stage: &mut Layout) {
    let is_taken = |name: &str| stage.outputs.iter().any(|output| output.name == name);
    let output = Output {
        name: free("Výstup", is_taken),
        size: [1920, 1080],
        overview: false,
        tone: Tone::USUAL,
    };
    stage.outputs.push(output);
}

/// The panels go with it. False when the name is none, or another output has it.
pub fn rename_output(stage: &mut Layout, output: usize, name: &str) -> bool {
    let mut others = stage.outputs.iter().enumerate();
    if name.is_empty() || others.any(|(number, one)| number != output && one.name == name) {
        return false;
    }
    let Some(output) = stage.outputs.get_mut(output) else {
        return false;
    };
    let was = std::mem::replace(&mut output.name, name.into());
    for to in stage.panels.iter_mut().flat_map(|panel| &mut panel.to) {
        if to.output == was {
            name.clone_into(&mut to.output);
        }
    }
    true
}

pub fn remove_output(stage: &mut Layout, output: usize) {
    if output < stage.outputs.len() {
        let gone = stage.outputs.remove(output).name;
        for panel in &mut stage.panels {
            panel.to.retain(|to| to.output != gone);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wall_core::Backdrop;

    fn four(place: Place) -> [f32; 4] {
        [place.left, place.top, place.width, place.height]
    }

    #[test]
    fn a_new_name_goes_into_the_groups_too() {
        let mut stage = Laying::default();
        join(&mut stage, "krídla", "vľavo");
        join(&mut stage, "krídla", "vpravo");
        assert!(rename(&mut stage, Id::Panel(0), "ľavé krídlo"));
        assert_eq!(stage.groups["krídla"], ["ľavé krídlo", "vpravo"]);
        for (name, is_good) in [
            ("stred", false),
            ("krídla", false),
            ("", false),
            ("ľavé krídlo", true),
        ] {
            assert_eq!(rename(&mut stage, Id::To(0, 0), name), is_good, "{name}");
        }
        assert!(!rename(&mut stage, Id::Panel(9), "nič"));
        assert_eq!(stage.check(), []);
        // What is gone is in no group, and a group of nothing is none.
        remove(&mut stage, Id::Panel(0));
        assert_eq!(stage.groups["krídla"], ["vpravo"]);
        join(&mut stage, "krídla", "vpravo");
        assert!(stage.groups.is_empty());
        join(&mut stage, "stred", "vpravo");
        assert!(stage.groups.is_empty(), "a panel has this name");
    }

    #[test]
    fn what_is_chosen_stays_the_same_panel() {
        let before = Laying::default();
        let mut now = before.clone();
        remove(&mut now, Id::Panel(0));
        for (was, is) in [
            (Id::Panel(0), None),
            (Id::Panel(2), Some(Id::Panel(1))),
            (Id::To(1, 0), Some(Id::To(0, 0))),
            (Id::To(0, 0), None),
        ] {
            assert_eq!(now.still(&was, &before), is, "{was:?}");
        }
        assert_eq!(before.still(&Id::Panel(0), &now), Some(Id::Panel(1)));
        remove(&mut now, Id::To(0, 0));
        assert_eq!(now.still(&Id::To(1, 0), &before), Some(Id::Panel(0)));
        let spot = add_spot(&mut now);
        assert_eq!(now.still(&spot, &before), Some(spot));
        assert_eq!(before.still(&spot, &now), None);
    }

    #[test]
    fn scenes_and_arrangements_know_what_has_another_name() {
        let on = |all: &[&str]| all.iter().map(ToString::to_string).collect::<Vec<_>>();
        let was = Laying::default();
        let mut now = was.clone();
        join(&mut now, "krídla", "vľavo");
        let at = add_arrangement(&mut now);
        assert_eq!((at, name(&now, at)), (Id::Part(0, 0), Some("Rozloženie")));
        assert!(rename(&mut now, at, "dva razy"));
        show_part_on(&mut now, 0, 0, "vľavo");
        show_part_on(&mut now, 0, 0, "krídla");
        assert!(rename(&mut now, Id::Panel(0), "ľavá"));
        assert!(rename(&mut now, Id::Panel(0), "ľavé"));
        assert!(rename(&mut now, Id::Panel(0), "ľavé"));
        assert_eq!(now.arrangements[0].parts[0].on, on(&["ľavé", "krídla"]));
        assert!(!rename(&mut now, Id::Panel(1), "dva razy"));
        assert!(!rename(&mut now, Id::Photo, "fotka"));
        assert_eq!(now.check(), []);
        let asked = |now: &Laying, was| match now.ask(was) {
            Command::Stage { renamed, .. } => renamed,
            other => panic!("{other:?}"),
        };
        let renamed = asked(&now, &was);
        assert_eq!(renamed["ľavé"], "vľavo");
        // No scene can have known it by the name that it had at first.
        assert_eq!(renamed["dva razy"], "Rozloženie");
        assert_eq!(now.saved_name("ľavé").as_deref(), Some("vľavo"));
        assert_eq!(now.saved_name("stred").as_deref(), Some("stred"));
        // One that is called so now is not what scenes have by this name.
        assert!(rename(&mut now, Id::Panel(1), "vľavo"));
        assert_eq!(now.saved_name("vľavo").as_deref(), Some("stred"));

        // What is saved has its new name everywhere, and a step back gives it the old one.
        let mut back = was.clone();
        let sent = now.clone();
        back.go_on(&sent);
        now.go_on(&sent);
        assert!(now.renamed.is_empty());
        assert_eq!(back.renamed["vľavo"], "ľavé");
        assert_eq!(back.renamed["stred"], "vľavo");
    }

    /// The names that the server is asked to change in the scenes.
    fn asked(now: &Laying, was: &Laying) -> Names {
        match now.ask(was) {
            Command::Stage { renamed, .. } => renamed,
            other => panic!("{other:?}"),
        }
    }

    /// Scenes lie in the arrangement "Rozloženie". Somebody takes it away and makes another one, which is
    /// called so too until they give it a name: the scenes of the old one are in this one then.
    #[test]
    fn review_scenes_do_not_go_from_what_was_removed_to_something_new() {
        let mut was = Laying::default();
        add_arrangement(&mut was);
        let mut now = was.clone();
        remove_arrangement(&mut now, 0);
        let new = add_arrangement(&mut now);
        assert!(rename(&mut now, new, "len stred"));
        assert_eq!(asked(&now, &was), Names::new());
    }

    /// A panel gets another name, is removed, and its first name is given to a new one. The scenes know
    /// that name, and it is there.
    #[test]
    fn review_scenes_stay_on_a_name_that_is_there_again() {
        let was = Laying::default();
        let mut now = was.clone();
        assert!(rename(&mut now, Id::Panel(0), "krídlo"));
        remove(&mut now, Id::Panel(0));
        let new = add_panel(&mut now);
        assert!(rename(&mut now, new, "vľavo"));
        let renamed = asked(&now, &was);
        let name = renamed.iter().find(|(_, was)| *was == "vľavo");
        let name = name.map_or("vľavo", |(now, _)| now);
        assert!(now.has(name), "{name} is not there: {renamed:?}");
    }

    #[test]
    fn what_is_gone_is_in_no_arrangement() {
        let mut stage = Laying::default();
        join(&mut stage, "krídla", "vľavo");
        add_arrangement(&mut stage);
        // A new part is where no other one is.
        assert_eq!(add_part(&mut stage, 0), Some(Id::Part(0, 1)));
        show_part_on(&mut stage, 0, 1, "krídla");
        show_part_on(&mut stage, 0, 1, "vľavo");
        assert_eq!(add_part(&mut stage, 0), Some(Id::Part(0, 2)));
        let on = |stage: &Layout| {
            let parts = stage.arrangements.iter().flat_map(|one| &one.parts);
            parts.map(|part| part.on.join(" ")).collect::<Vec<_>>()
        };
        assert_eq!(on(&stage), ["", "krídla", "stred"]);
        assert_eq!(copy_arrangement(&mut stage, 0), Some(Id::Part(1, 0)));
        assert_eq!(copy_arrangement(&mut stage, 7), None);
        assert_eq!(stage.arrangements[1].name, "Rozloženie kópia");
        remove(&mut stage, Id::Part(1, 0));
        remove(&mut stage, Id::Part(1, 8));
        assert_eq!(on(&stage), ["", "krídla", "stred", "krídla", "stred"]);
        // With the panel its group goes, and what was only there.
        remove(&mut stage, Id::Panel(0));
        assert_eq!(on(&stage), ["", "stred", "stred"]);
        assert_eq!(stage.check(), []);
        remove(&mut stage, Id::Part(1, 0));
        assert_eq!(stage.arrangements.len(), 1);
        join(&mut stage, "krídla", "vpravo");
        show_part_on(&mut stage, 0, 1, "krídla");
        join(&mut stage, "krídla", "vpravo");
        assert_eq!(on(&stage), ["", "stred"]);
        remove_arrangement(&mut stage, 1);
        remove_arrangement(&mut stage, 0);
        assert!(stage.arrangements.is_empty());
        assert_eq!(add_part(&mut stage, 0), None);
    }

    #[test]
    fn a_part_lies_over_what_it_is_on_or_where_somebody_puts_it() {
        let mut stage = Laying::default();
        let at = add_arrangement(&mut stage);
        let is = |stage: &Layout| place(stage, at).map(four);
        assert_eq!(is(&stage), Some([0.0, 0.0, 2580.0, 360.0]));
        show_part_on(&mut stage, 0, 0, "stred");
        assert_eq!(is(&stage), Some([860.0, 0.0, 860.0, 360.0]));
        part_from(&mut stage, 0, 0, true);
        put(&mut stage, at, Place::from([900.0, 10.0, 200.0, 100.0]));
        assert_eq!(is(&stage), Some([900.0, 10.0, 200.0, 100.0]));
        part_from(&mut stage, 0, 0, true);
        assert_eq!(is(&stage), Some([900.0, 10.0, 200.0, 100.0]));
        part_from(&mut stage, 0, 0, false);
        assert_eq!(stage.arrangements[0].parts[0].place, None);
        show_part_everywhere(&mut stage, 0, 0);
        show_part_everywhere(&mut stage, 7, 0);
        assert_eq!(is(&stage), Some([0.0, 0.0, 2580.0, 360.0]));
        show_part_on(&mut stage, 0, 0, "stred");
        show_part_on(&mut stage, 0, 0, "stred");
        assert!(stage.arrangements[0].parts[0].on.is_empty());

        // The photo is a box only when it does not fill all of the stage.
        stage.backdrop = Some(Backdrop {
            file: "hala.jpg".into(),
            place: None,
            brightness: 1.0,
        });
        assert_eq!(place(&stage, Id::Photo), None);
        put(&mut stage, Id::Photo, Place::from([1.0, 2.0, 30.0, 40.0]));
        assert_eq!(
            place(&stage, Id::Photo).map(four),
            Some([1.0, 2.0, 30.0, 40.0])
        );
        let with = stage.clone();
        remove(&mut stage, Id::Photo);
        assert_eq!(stage.backdrop, None);
        let without = stage;
        assert_eq!(with.still(&Id::Photo, &with), Some(Id::Photo));
        assert_eq!(without.still(&Id::Photo, &with), None);
        // Of an arrangement with fewer parts the last one is chosen.
        let now = with.still(&Id::Part(0, 3), &with);
        assert_eq!(now, Some(Id::Part(0, 0)));
    }

    #[test]
    fn a_panel_beside_another_gets_points_of_its_own() {
        let mut stage = Laying::from(Layout {
            size: [5000.0, 360.0],
            ..Layout::default()
        });
        stage.outputs[0].size = [2580, 720];
        // It hangs with its left side above.
        hang(&mut stage, 2, 0, -270.0);
        hang(&mut stage, 2, 0, f32::NAN);
        hang(&mut stage, 2, 1, 5.0);
        // The row is full, so it goes below it.
        assert_eq!(beside(&mut stage, 2), Some(Id::Panel(3)));
        assert_eq!(
            [2, 3, 1].map(|one| turn(&stage, one, 0).degrees()),
            [90.0, 90.0, 0.0]
        );
        assert_eq!(turn(&stage, 2, 1), Turn::NONE);
        assert_eq!(stage.panels[3].name, "vpravo 2");
        assert_eq!(four(stage.panels[3].place), [2580.0, 0.0, 860.0, 360.0]);
        assert_eq!(four(stage.panels[3].to[0].at), [0.0, 360.0, 860.0, 360.0]);
        assert_eq!(beside(&mut stage, 2), Some(Id::Panel(4)));
        assert_eq!(stage.panels[4].name, "vpravo 3");
        assert_eq!(four(stage.panels[4].to[0].at), [860.0, 360.0, 860.0, 360.0]);
        assert_eq!(beside(&mut stage, 9), None);
        remove(&mut stage, Id::Panel(3));
        remove(&mut stage, Id::Panel(3));
        assert_eq!(stage.panels.len(), 3);
        remove(&mut stage, Id::To(1, 0));
        remove(&mut stage, Id::To(1, 0));
        // Where the middle one was there is room now.
        feed(&mut stage, 1, "stena", [400.0, 200.0]);
        assert_eq!(four(stage.panels[1].to[0].at), [860.0, 0.0, 400.0, 200.0]);
        feed(&mut stage, 1, "iný", [400.0, 200.0]);
        assert_eq!(stage.panels[1].to.len(), 1);
        assert_eq!(stage.check(), []);
    }

    #[test]
    fn new_things_can_be_saved_as_they_are() {
        let mut stage = Laying::default();
        add_output(&mut stage);
        add_output(&mut stage);
        assert_eq!(
            [&stage.outputs[1].name, &stage.outputs[2].name],
            ["Výstup", "Výstup 2"]
        );
        let panel = add_panel(&mut stage);
        let spot = add_spot(&mut stage);
        assert_eq!(
            (name(&stage, panel), name(&stage, spot)),
            (Some("Panel"), Some("Miesto"))
        );
        assert_eq!(stage.check(), []);
        // The output is full, so it lies over others, where somebody sees it.
        assert_eq!(
            place(&stage, Id::To(3, 0)).map(four),
            Some([0.0, 0.0, 180.0, 180.0])
        );
        feed(&mut stage, 3, "Výstup", [4000.0, 20.4]);
        assert_eq!(
            place(&stage, Id::To(3, 1)).map(four),
            Some([0.0, 0.0, 1920.0, 20.0])
        );

        assert!(rename_output(&mut stage, 1, "LED"));
        assert!(rename_output(&mut stage, 1, "LED"));
        assert!(!rename_output(&mut stage, 1, "stena") && !rename_output(&mut stage, 1, ""));
        assert_eq!(stage.panels[3].to[1].output, "LED");
        remove_output(&mut stage, 1);
        remove_output(&mut stage, 7);
        assert_eq!((stage.outputs.len(), stage.panels[3].to.len()), (2, 1));
        remove(&mut stage, spot);
        assert_eq!(place(&stage, spot), None);
        assert_eq!(stage.check(), []);
    }

    #[test]
    fn what_is_put_somewhere_is_there() {
        let mut stage = Layout::default();
        add_spot(&mut stage);
        stage.spots.push(Spot {
            name: "logo".into(),
            place: None,
            map: Some(Place::from([0.0, 0.0, 5.0, 5.0])),
        });
        let to = Place::from([1.0, 2.0, 3.0, 4.0]);
        for id in [
            Id::Panel(1),
            Id::Spot(0),
            Id::Spot(1),
            Id::To(2, 0),
            Id::To(2, 7),
        ] {
            put(&mut stage, id, to);
            let is_there = id != Id::To(2, 7);
            assert_eq!(place(&stage, id), is_there.then_some(to), "{id:?}");
        }
        assert_eq!((stage.spots[1].place, stage.spots[1].map), (None, Some(to)));
    }
}
