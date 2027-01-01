//! What is on the wall at a moment: how scenes come, go and turn into each other.

use crate::{Element, Look, Said, Scene, Source, Style, Words};
use std::sync::Arc;

/// How much larger than it is meant an element is that swells, when nothing of it is seen any more.
const SWOLLEN: f32 = 0.2;
/// Of the time of a change: until then what swells has gone, and from then on it comes.
const GONE: f32 = 0.4;
const COMES: f32 = 0.5;

/// The wall. All times are in seconds of one clock, which only the caller has.
#[derive(Debug, Clone, Default)]
pub struct Stage {
    /// From back to front. Those of one name lie beside each other: they turn into one another.
    ones: Vec<One>,
    said: Said,
}

/// An element that is there now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shown<'a> {
    pub element: &'a Element,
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
    /// When it came. A film runs since then.
    pub since: f64,
}

#[derive(Debug, Clone)]
struct One {
    element: Element,
    look: Arc<Look>,
    since: f64,
    /// How long a change of it takes.
    time: f32,
    share: Ramp,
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

/// Goes evenly from one share to another.
#[derive(Debug, Clone, Copy)]
struct Ramp {
    from: f32,
    to: f32,
    began: f64,
    time: f32,
}

impl Ramp {
    fn stays(share: f32) -> Ramp {
        Ramp {
            from: share,
            to: share,
            began: 0.0,
            time: 0.0,
        }
    }

    /// It is at 0 and stays there.
    fn is_gone(&self, at: f64) -> bool {
        self.to == 0.0 && self.at(at) == 0.0
    }

    fn at(&self, at: f64) -> f32 {
        let gone = (at - self.began) as f32;
        if gone >= self.time {
            return self.to;
        }
        self.from + (self.to - self.from) * (gone / self.time).max(0.0)
    }

    /// From where it is now to `to`.
    fn turn(&mut self, to: f32, at: f64, time: f32) {
        *self = Ramp {
            from: self.at(at),
            to,
            began: at,
            time,
        };
    }
}

impl One {
    fn share(&self, at: f64) -> f32 {
        let veil = match self.element.gives_way {
            true => self.veil.at(at),
            false => 1.0,
        };
        self.share.at(at) * veil
    }

    fn size(&self, at: f64) -> f32 {
        let hidden = 1.0 - self.share.at(at);
        // Slower the nearer it is to the size that is meant.
        let more = if self.element.swells { SWOLLEN } else { 0.0 };
        1.0 + more * hidden * hidden
    }

    /// It goes, in a change that takes this long. With `is_first` it has gone before the other one comes.
    fn leave(&mut self, at: f64, time: f32, is_first: bool) {
        let time = if is_first { time * GONE } else { time };
        self.share.turn(0.0, at, time);
    }

    /// It comes, or comes back. With `is_second` it waits until the other one has gone.
    fn come(&mut self, at: f64, is_second: bool) {
        let (wait, time) = match is_second {
            true => (self.time * COMES, self.time * (1.0 - COMES)),
            false => (0.0, self.time),
        };
        // Who is still seen has nobody to wait for.
        let wait = if self.share.at(at) == 0.0 { wait } else { 0.0 };
        self.share.turn(1.0, at + f64::from(wait), time);
    }

    fn is_leaving(&self) -> bool {
        self.share.to == 0.0
    }

    /// Its text turns into this one.
    fn say(&mut self, text: &str, at: f64) {
        // The digits of a clock do not turn into each other.
        let is_clock = self.element.source == Source::Words(Words::Countdown);
        let time = if is_clock { 0.0 } else { self.time };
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
            share.turn(1.0, at, time);
            self.says.push(Say {
                text: text.into(),
                share,
            });
        }
        self.says.retain(|say| !say.share.is_gone(at));
    }
}

/// Nobody can see a difference between the two, each in its look.
pub fn is_alike(one: &Element, its: &Look, other: &Element, look: &Look) -> bool {
    (one.source == other.source && one.place == other.place && one.fit == other.fit)
        && one.paint == other.paint
        && letters(one, its) == letters(other, look)
}

/// How the letters of an element are written, when it has some.
fn letters<'a>(element: &Element, look: &'a Look) -> Option<(f32, Option<&'a Style>)> {
    let style = element.style.as_ref()?;
    let has_letters = matches!(element.source, Source::Text(_) | Source::Words(_));
    has_letters.then(|| (look.seam, look.styles.get(style)))
}

impl Stage {
    /// This scene comes now, written in this look.
    pub fn go(&mut self, scene: Scene, look: &Arc<Look>, at: f64) {
        let mut old = std::mem::take(&mut self.ones);
        old.retain(|one| !one.share.is_gone(at));
        let names: Vec<String> = old.iter().map(|one| one.element.name.clone()).collect();
        let veil = if self.is_covered() { 0.0 } else { 1.0 };
        for element in scene.elements {
            let time = element.fade.unwrap_or(scene.fade);
            let is_namesake = |one: &mut One| one.element.name == element.name;
            let mut others: Vec<One> = old.extract_if(.., is_namesake).collect();
            // Nobody can read one that swells through another one, so they come one after the other.
            let is_apart = element.swells || others.iter().any(|one| one.element.swells);
            let is_it = |one: &One| is_alike(&one.element, &one.look, &element, look);
            let same = others.iter().position(is_it);
            // It comes already, and the others make room for it since then.
            let goes_on = same.is_some_and(|index| !others[index].is_leaving());
            for (index, one) in others.iter_mut().enumerate() {
                if Some(index) == same {
                    (one.element, one.time) = (element.clone(), time);
                    one.look = look.clone();
                }
                match Some(index) == same {
                    true if goes_on => {}
                    true => one.come(at, is_apart),
                    false if goes_on && one.is_leaving() => {}
                    false => one.leave(at, time, is_apart),
                }
            }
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
                    element,
                    look: look.clone(),
                    since: at,
                    time,
                    share: Ramp::stays(0.0),
                    veil: Ramp::stays(veil),
                    says: says.into_iter().collect(),
                };
                one.come(at, is_apart);
                self.ones.push(one);
            }
        }
        // What the new scene does not have goes where it was: above the one that it lay on.
        for mut one in old {
            if !one.is_leaving() {
                let time = if one.element.swells {
                    one.time
                } else {
                    scene.fade
                };
                one.leave(at, time, one.element.swells);
            }
            let name = &one.element.name;
            let under = names.iter().take_while(|other| *other != name).last();
            let place = under.and_then(|under| {
                let is_under = |other: &One| other.element.name == *under;
                self.ones.iter().rposition(is_under)
            });
            let own = self
                .ones
                .iter()
                .rposition(|other| other.element.name == *name);
            let index = own.or(place).map_or(0, |index| index + 1);
            self.ones.insert(index, one);
        }
    }

    /// What of this scene is not on the wall now. Its films have to be open before the scene can come.
    pub fn lacks<'a>(&self, scene: &'a Scene, look: &Look, at: f64) -> Vec<&'a Element> {
        let is_there = |element: &&Element| {
            let mut ones = self.ones.iter().filter(|one| !one.share.is_gone(at));
            ones.any(|one| {
                one.element.name == element.name && is_alike(&one.element, &one.look, element, look)
            })
        };
        (scene.elements.iter())
            .filter(|element| !is_there(element))
            .collect()
    }

    /// The other programs say this now.
    pub fn hear(&mut self, said: &Said, at: f64) {
        let was_covered = self.is_covered();
        self.said.clone_from(said);
        let is_covered = self.is_covered();
        let to = if is_covered { 0.0 } else { 1.0 };
        for one in &mut self.ones {
            if let Source::Words(which) = one.element.source {
                one.say(said.get(which), at);
            }
            if was_covered != is_covered {
                // Turned round in the middle it goes back as fast as it came.
                let time = one.time * (one.veil.at(at) - to).abs();
                one.veil.turn(to, at, time);
            }
        }
    }

    /// A verse is there: some elements give way to it.
    fn is_covered(&self) -> bool {
        !self.said.get(Words::Verse).is_empty()
    }

    /// What of it says words of other programs, and in which look.
    pub fn listeners(&self) -> impl Iterator<Item = (&Element, &Look)> {
        let ones = self.ones.iter().filter(|one| !one.is_leaving());
        let ones = ones.filter(|one| matches!(one.element.source, Source::Words(_)));
        ones.map(|one| (&one.element, &*one.look))
    }

    /// All that is there at this moment, from back to front.
    pub fn at(&self, at: f64) -> Vec<Shown<'_>> {
        let mut shown: Vec<Shown<'_>> = Vec::with_capacity(self.ones.len());
        for one in self.ones.iter().filter(|one| !one.share.is_gone(at)) {
            let (share, size) = (one.share(at), one.size(at));
            let mut show = |text, share| {
                let before = shown.last();
                shown.push(Shown {
                    element: &one.element,
                    look: &one.look,
                    text,
                    share,
                    adds: before.is_some_and(|other| other.element.name == one.element.name),
                    size,
                    since: one.since,
                });
            };
            match one.element.source {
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
            let element = Element {
                name: round.to_string(),
                source: Source::Colour(Colour([0; 3])),
                place: Place {
                    left: 0.0,
                    top: 0.0,
                    width: 1.0,
                    height: 1.0,
                    turn: 0.0,
                },
                fit: Default::default(),
                style: None,
                paint: Default::default(),
                prepared: false,
                gives_way: false,
                fade: None,
                swells: false,
            };
            let scene = Scene {
                name: String::new(),
                fade: 1.0,
                order: 0,
                elements: vec![element],
            };
            stage.go(scene, &Arc::default(), f64::from(round) * 10.0);
        }
        // The last one, and the one before it that is still going.
        assert_eq!(stage.ones.len(), 2);
    }
}
