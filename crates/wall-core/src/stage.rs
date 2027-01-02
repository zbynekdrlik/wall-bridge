//! What is on the wall at a moment: how scenes come, go and turn into each other.

use crate::ramp::Ramp;
use crate::{Element, Laid, Layout, Lies, Look, Moved, Said, Scene, Source, Style, Words};
use std::collections::BTreeMap;
use std::sync::Arc;

/// How much larger than it is meant an element is that swells, when nothing of it is seen any more.
const SWOLLEN: f32 = 0.2;
/// Of the time of a change by turns: until then the old one has gone, in the first one what swells. From the
/// second one on the new one comes.
const SWOLLEN_GONE: f32 = 0.4;
const HALF: f32 = 0.5;
/// So many seconds a verse needs to go when no other one comes. Who gave way to it is not seen through it.
const VERSE_GOES: f64 = 0.5;

/// The wall. All times are in seconds of one clock, which only the caller has.
#[derive(Debug, Clone, Default)]
pub struct Stage {
    /// From back to front. Those of one name lie beside each other: they turn into one another.
    ones: Vec<One>,
    said: Said,
    layout: Arc<Layout>,
    lies: Lies,
    /// The scene that came last, and its look.
    last: Option<(Scene, Arc<Look>)>,
    /// How much is to be seen of its elements, by their names, when somebody has moved a fader.
    faded: BTreeMap<String, f32>,
}

/// An element that is there now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shown<'a> {
    pub laid: &'a Laid,
    /// The key of the layer that it is in, empty when its scene is in none. What stands over all layers
    /// has none of these.
    pub layer: Option<&'a str>,
    /// As it was when the element came. A change of it waits for the next scene, like every other.
    pub look: &'a Look,
    /// What it says, when it is one of words.
    pub text: &'a str,
    /// How much of it is seen, at most 1. It is 0 while it waits to come, and while a verse hides it:
    /// who draws has to keep its film and its letters for then.
    pub share: f32,
    /// It turns into the one before it, or that one into it. Such a group is put together by adding, and
    /// then laid over what is under it, so nothing under it is seen through a change.
    pub adds: bool,
    /// How large it is, around the middle of its place: 1 as it is meant.
    pub size: f32,
    /// What its moves have made of the rest of it. How much they let see of it and how large they make it is
    /// in the two above already.
    pub moved: Moved,
    /// When it came. A film runs since then.
    pub since: f64,
}

#[derive(Debug, Clone)]
struct One {
    laid: Laid,
    look: Arc<Look>,
    since: f64,
    /// How long a change of it takes.
    time: f32,
    share: Ramp,
    /// Where its fader is.
    level: Ramp,
    /// Goes to 0 while a verse is there. Only some elements ask for it.
    veil: Ramp,
    /// When it is one of words: the texts that turn into each other.
    says: Vec<Say>,
}

#[derive(Debug, Clone)]
struct Say {
    text: String,
    share: Ramp,
}

impl One {
    fn share(&self, at: f64) -> f32 {
        let veil = match self.laid.element.gives_way {
            true => self.veil.at(at),
            false => 1.0,
        };
        self.share.at(at) * self.level.at(at) * veil
    }

    fn size(&self, at: f64) -> f32 {
        let hidden = 1.0 - self.share.at(at);
        // Slower the nearer it is to the size that is meant.
        let more = if self.laid.element.swells {
            SWOLLEN
        } else {
            0.0
        };
        1.0 + more * hidden * hidden
    }

    /// It goes, in a change that takes this long, or in the first part of it.
    fn leave(&mut self, at: f64, time: f32, first: Option<f32>) {
        self.share.turn(0.0, at, time * first.unwrap_or(1.0));
    }

    /// It comes, or comes back. With `is_second` it waits until the other one has gone.
    fn come(&mut self, at: f64, is_second: bool) {
        let (wait, time) = match is_second {
            true => (self.time * HALF, self.time * HALF),
            false => (0.0, self.time),
        };
        // Who is still seen has nobody to wait for.
        let wait = if self.share.at(at) == 0.0 { wait } else { 0.0 };
        self.share.turn(1.0, at + f64::from(wait), time);
    }

    fn is_leaving(&self) -> bool {
        self.share.to == 0.0
    }

    /// How long it takes until other words are there, or it has made room for a verse.
    fn change(&self) -> f32 {
        self.laid.element.says_in().unwrap_or(self.time)
    }

    /// Its text turns into this one.
    fn say(&mut self, text: &str, at: f64) {
        let is_by_turns = self.laid.element.by_turns && !text.is_empty();
        let (wait, time) = match is_by_turns {
            true => (self.change() * HALF, self.change() * HALF),
            false => (0.0, self.change()),
        };
        let mut is_there = false;
        for say in &mut self.says {
            let to = if say.text == text { 1.0 } else { 0.0 };
            is_there |= say.text == text;
            if say.share.to != to {
                say.share.turn(to, at, time);
            }
        }
        if !is_there && !text.is_empty() {
            let mut share = Ramp::stays(0.0);
            share.turn(1.0, at + f64::from(wait), time);
            self.says.push(Say {
                text: text.into(),
                share,
            });
        }
        self.says.retain(|say| !say.share.is_gone(at));
    }
}

/// Nobody can read it through another one, so they come one after the other. Until this part of a change the
/// old one has gone.
fn goes_first(element: &Element) -> Option<f32> {
    match element {
        Element { swells: true, .. } => Some(SWOLLEN_GONE),
        Element { by_turns: true, .. } => Some(HALF),
        _ => None,
    }
}

/// Nobody can see a difference between the two, each in its look.
pub fn is_alike(one: &Element, its: &Look, other: &Element, look: &Look) -> bool {
    let place = |one: &Element| (one.place, one.mapped, one.each, one.fit);
    ((&one.source, one.play) == (&other.source, other.play) && place(one) == place(other))
        && (&one.on, &one.arranged) == (&other.on, &other.arranged)
        && (one.flip, one.blend, &one.mask) == (other.flip, other.blend, &other.mask)
        && (&one.paint, &one.moves) == (&other.paint, &other.moves)
        && letters(one, its) == letters(other, look)
}

/// Both show this film for one element, and the second one comes after the first, or beside it.
fn runs_on(one: &Laid, other: &Laid) -> bool {
    let [its, plays] = [one, other].map(|one| (&one.element.source, one.element.play));
    matches!(its.0, Source::File(_)) && its == plays && one.of == other.of
}

/// How the letters of an element are written, when it has some.
fn letters<'a>(element: &Element, look: &'a Look) -> Option<(f32, Option<&'a Style>)> {
    let style = element.style.as_ref()?;
    let has_letters = matches!(element.source, Source::Text(_) | Source::Words(_));
    has_letters.then(|| (look.seam, look.styles.get(style)))
}

impl Stage {
    pub fn lie(&mut self, lies: Lies) {
        self.lies = lies;
        for one in &mut self.ones {
            one.laid.lies = lies;
        }
    }

    fn put(&self, element: &Element) -> impl Iterator<Item = Laid> + use<> {
        let lies = self.lies;
        let laid = self.layout.put(element).into_iter();
        laid.map(move |laid| Laid { lies, ..laid })
    }

    fn lay(&self, scene: &Scene) -> Vec<Laid> {
        let elements = scene.elements.iter();
        elements.flat_map(|element| self.put(element)).collect()
    }

    /// The stage is another one from now on. What is there goes on at its new place; what came onto other
    /// panels by that comes as in a change of the scene.
    pub fn stand(&mut self, layout: &Arc<Layout>, at: f64) {
        self.layout = layout.clone();
        let Some((scene, look)) = self.last.clone() else {
            return;
        };
        let laid = self.lay(&scene);
        // What leaves does it where it was.
        self.ones.retain_mut(|one| {
            let name = &one.laid.element.name;
            let new = laid.iter().find(|new| new.element.name == *name);
            match new {
                _ if one.is_leaving() => true,
                Some(new) => {
                    one.laid = new.clone();
                    true
                }
                None => false,
            }
        });
        self.bring(scene, &look, at);
    }

    /// What is on the next stage has these new names there. So it has for the scene, and for all that is
    /// seen, what leaves too.
    pub fn rename_places(&mut self, names: &BTreeMap<String, String>) {
        for one in &mut self.ones {
            one.laid.rename_places(names);
        }
        if let Some((scene, _)) = &mut self.last {
            scene.rename_places(names);
        }
    }

    /// This scene comes now, written in this look. All faders of its elements are as it is meant.
    pub fn go(&mut self, scene: Scene, look: &Arc<Look>, at: f64) {
        self.faded.clear();
        self.bring(scene, look, at);
    }

    /// All that is there goes, in the time of its scene when nothing else is said.
    pub fn clear(&mut self, time: Option<f32>, at: f64) {
        let Some((scene, look)) = self.last.take() else {
            return;
        };
        let nothing = Scene {
            fade: time.unwrap_or(scene.fade),
            elements: Vec::new(),
            ..scene
        };
        self.go(nothing, &look, at);
        self.last = None;
    }

    /// The fader of an element goes to `to`, from 0 to 1, until a scene comes.
    pub fn fade(&mut self, element: &str, to: f32, time: f32, at: f64) {
        let Some((scene, _)) = &self.last else {
            return;
        };
        let Some(element) = scene.elements.iter().find(|one| one.name == element) else {
            return;
        };
        let laid: Vec<Laid> = self.put(element).collect();
        for one in &mut self.ones {
            let name = &one.laid.element.name;
            if laid.iter().any(|laid| laid.element.name == *name) {
                one.level.turn(to, at, time);
            }
        }
        self.faded.insert(element.name.clone(), to);
    }

    /// How much is to be seen of an element now.
    fn level(&self, element: &Element) -> f32 {
        let usual = if element.waits { 0.0 } else { 1.0 };
        *self.faded.get(&element.name).unwrap_or(&usual)
    }

    fn bring(&mut self, scene: Scene, look: &Arc<Look>, at: f64) {
        let mut old = std::mem::take(&mut self.ones);
        old.retain(|one| !one.share.is_gone(at));
        let names: Vec<String> = old
            .iter()
            .map(|one| one.laid.element.name.clone())
            .collect();
        let films: Vec<(Laid, f64)> = old
            .iter()
            .map(|one| (one.laid.clone(), one.since))
            .collect();
        let veil = if self.is_covered() { 0.0 } else { 1.0 };
        let laid = scene.elements.iter().flat_map(|element| {
            let level = self.level(element);
            self.put(element).map(move |laid| (laid, level))
        });
        for (laid, level) in laid.collect::<Vec<_>>() {
            let element = &laid.element;
            let time = element.fade.unwrap_or(scene.fade);
            let is_namesake = |one: &mut One| one.laid.element.name == element.name;
            let mut others: Vec<One> = old.extract_if(.., is_namesake).collect();
            let first = others
                .iter()
                .filter_map(|one| goes_first(&one.laid.element));
            let first = first.chain(goes_first(element)).reduce(f32::min);
            let is_it = |one: &One| is_alike(&one.laid.element, &one.look, element, look);
            let same = others.iter().position(is_it);
            // It comes already, and the others make room for it since then.
            let goes_on = same.is_some_and(|index| !others[index].is_leaving());
            for (index, one) in others.iter_mut().enumerate() {
                if Some(index) == same {
                    (one.laid, one.time) = (laid.clone(), time);
                    one.look = look.clone();
                    if one.level.to != level {
                        one.level.turn(level, at, time);
                    }
                }
                match Some(index) == same {
                    true if goes_on => {}
                    true => one.come(at, first.is_some()),
                    false if goes_on && one.is_leaving() => {}
                    false => one.leave(at, time, first),
                }
            }
            // The same film in another place or of another look goes on and does not jump, and in one more
            // place it is where it is in the others.
            let film = films.iter().rfind(|(one, _)| runs_on(one, &laid));
            let since = film.map_or(at, |(_, since)| *since);
            self.ones.append(&mut others);
            if same.is_none() {
                let text = match element.source {
                    Source::Words(which) => self.said.get(which),
                    _ => "",
                };
                let says = (!text.is_empty()).then(|| Say {
                    text: text.into(),
                    share: Ramp::stays(1.0),
                });
                let mut one = One {
                    laid,
                    look: look.clone(),
                    since,
                    time,
                    share: Ramp::stays(0.0),
                    level: Ramp::stays(level),
                    veil: Ramp::stays(veil),
                    says: says.into_iter().collect(),
                };
                one.come(at, first.is_some());
                self.ones.push(one);
            }
        }
        // What the new scene does not have goes where it was: above the one that it lay on.
        for mut one in old {
            if !one.is_leaving() {
                let first = goes_first(&one.laid.element);
                let time = match first {
                    Some(_) => one.time,
                    None => one.laid.element.fade.unwrap_or(scene.fade),
                };
                one.leave(at, time, first);
            }
            let name = &one.laid.element.name;
            let under = names.iter().take_while(|other| *other != name).last();
            let place = under.and_then(|under| {
                let is_under = |other: &One| other.laid.element.name == *under;
                self.ones.iter().rposition(is_under)
            });
            let own = self
                .ones
                .iter()
                .rposition(|other| other.laid.element.name == *name);
            let index = own.or(place).map_or(0, |index| index + 1);
            self.ones.insert(index, one);
        }
        self.last = Some((scene, look.clone()));
    }

    /// What of this scene is not on the wall now. Its films have to be open before the scene can come: one
    /// that goes on is so already.
    pub fn lacks(&self, scene: &Scene, look: &Look, at: f64) -> Vec<Laid> {
        let is_there = |laid: &Laid| {
            let element = &laid.element;
            let mut ones = self.ones.iter().filter(|one| !one.share.is_gone(at));
            ones.any(|one| {
                let its = &one.laid.element;
                let is_it = its.name == element.name && is_alike(its, &one.look, element, look);
                is_it || runs_on(&one.laid, laid)
            })
        };
        let laid = self.lay(scene).into_iter();
        laid.filter(|laid| !is_there(laid)).collect()
    }

    /// The other programs say this now.
    pub fn hear(&mut self, said: &Said, at: f64) {
        let was_covered = self.is_covered();
        self.said.clone_from(said);
        let is_covered = self.is_covered();
        let to = if is_covered { 0.0 } else { 1.0 };
        for one in &mut self.ones {
            if let Source::Words(which) = one.laid.element.source {
                one.say(said.get(which), at);
            }
            if was_covered != is_covered {
                let now = one.veil.at(at);
                // Turned round in the middle it goes back as fast as it came.
                let time = one.change() * (now - to).abs();
                let wait = if now == 0.0 { VERSE_GOES } else { 0.0 };
                one.veil.turn(to, at + wait, time);
            }
        }
    }

    /// A verse is there: some elements give way to it.
    fn is_covered(&self) -> bool {
        !self.said.get(Words::Verse).is_empty()
    }

    /// What of it says words of other programs, and in which look.
    pub fn listeners(&self) -> impl Iterator<Item = (&Laid, &Look)> {
        let ones = self.ones.iter().filter(|one| !one.is_leaving());
        let ones = ones.filter(|one| matches!(one.laid.element.source, Source::Words(_)));
        ones.map(|one| (&one.laid, &*one.look))
    }

    /// All that is there at this moment, from back to front.
    pub fn at(&self, at: f64) -> Vec<Shown<'_>> {
        let mut shown: Vec<Shown<'_>> = Vec::with_capacity(self.ones.len());
        for one in self.ones.iter().filter(|one| !one.share.is_gone(at)) {
            let moved = Moved::at(&one.laid.element.moves, at - one.since);
            let (share, size) = (one.share(at) * moved.share(), one.size(at) * moved.size());
            let mut show = |text, share| {
                let before = shown.last();
                shown.push(Shown {
                    laid: &one.laid,
                    layer: None,
                    look: &one.look,
                    text,
                    share,
                    adds: before
                        .is_some_and(|other| other.laid.element.name == one.laid.element.name),
                    size,
                    moved,
                    since: one.since,
                });
            };
            match one.laid.element.source {
                Source::Words(_) => {
                    for say in one.says.iter().filter(|say| !say.share.is_gone(at)) {
                        show(&say.text, share * say.share.at(at));
                    }
                }
                _ => show("", share),
            }
        }
        shown
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Colour, Place};

    /// Hours of scenes must not fill the memory.
    #[test]
    fn what_is_gone_is_forgotten() {
        let mut stage = Stage::default();
        for round in 0..100 {
            let black = Source::Colour(Colour([0; 3]));
            let place = Place::from([0.0, 0.0, 1.0, 1.0]);
            let element = Element::new(round.to_string(), black, place);
            let scene = Scene {
                name: String::new(),
                fade: 1.0,
                order: 0,
                layer: String::new(),
                elements: vec![element],
            };
            stage.go(scene, &Arc::default(), f64::from(round) * 10.0);
        }
        // The last one, and the one before it that is still going.
        assert_eq!(stage.ones.len(), 2);
    }
}
