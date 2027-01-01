//! What is on the wall at a moment: how scenes come, go and turn into each other.

use crate::{Element, Look, Scene, Source, Style};
use std::sync::Arc;

/// The wall. All times are in seconds of one clock, which only the caller has.
#[derive(Debug, Clone, Default)]
pub struct Stage {
    /// From back to front. Those of one name lie beside each other: they turn into one another.
    ones: Vec<One>,
    /// A verse is there.
    covered: bool,
}

/// An element that is seen now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shown<'a> {
    pub element: &'a Element,
    /// As it was when the element came. A change of it waits for the next scene, like every other.
    pub look: &'a Look,
    /// How much of it is seen: more than 0, at most 1.
    pub share: f32,
    /// It turns into the one before it, or that one into it. Such a group is put together by adding, and
    /// then laid over what is under it, so nothing under it is seen through a change.
    pub adds: bool,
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

    fn is_leaving(&self) -> bool {
        self.share.to == 0.0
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
        old.retain(|one| !one.is_leaving() || one.share.at(at) > 0.0);
        let names: Vec<String> = old.iter().map(|one| one.element.name.clone()).collect();
        let veil = if self.covered { 0.0 } else { 1.0 };
        for element in scene.elements {
            let time = element.fade.unwrap_or(scene.fade);
            let is_namesake = |one: &mut One| one.element.name == element.name;
            let mut is_there = false;
            for mut one in old.extract_if(.., is_namesake) {
                if !is_there && is_alike(&one.element, &one.look, &element, look) {
                    is_there = true;
                    if one.is_leaving() {
                        one.share.turn(1.0, at, time);
                    }
                    (one.element, one.time) = (element.clone(), time);
                    one.look = look.clone();
                } else {
                    one.share.turn(0.0, at, time);
                }
                self.ones.push(one);
            }
            if !is_there {
                self.ones.push(One {
                    element,
                    look: look.clone(),
                    since: at,
                    time,
                    share: Ramp {
                        from: 0.0,
                        to: 1.0,
                        began: at,
                        time,
                    },
                    veil: Ramp {
                        from: veil,
                        to: veil,
                        began: at,
                        time: 0.0,
                    },
                });
            }
        }
        // What the new scene does not have goes where it was: above the one that it lay on.
        for mut one in old {
            if !one.is_leaving() {
                one.share.turn(0.0, at, scene.fade);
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

    /// What of this scene is not on the wall yet. Its films have to be open before the scene can come.
    pub fn lacks<'a>(&self, scene: &'a Scene, look: &Look) -> Vec<&'a Element> {
        let is_there = |element: &&Element| {
            let mut ones = self.ones.iter();
            ones.any(|one| {
                one.element.name == element.name && is_alike(&one.element, &one.look, element, look)
            })
        };
        (scene.elements.iter())
            .filter(|element| !is_there(element))
            .collect()
    }

    /// A verse came, or went: some elements give way to it.
    pub fn cover(&mut self, is_covered: bool, at: f64) {
        if self.covered == is_covered {
            return;
        }
        self.covered = is_covered;
        let to = if is_covered { 0.0 } else { 1.0 };
        for one in &mut self.ones {
            // Turned round in the middle it goes back as fast as it came.
            let time = one.time * (one.veil.at(at) - to).abs();
            one.veil.turn(to, at, time);
        }
    }

    /// All that is seen at this moment, from back to front.
    pub fn at(&self, at: f64) -> Vec<Shown<'_>> {
        let mut shown: Vec<Shown<'_>> = Vec::with_capacity(self.ones.len());
        for one in &self.ones {
            let share = one.share(at);
            if share > 0.0 {
                let before = shown.last();
                shown.push(Shown {
                    element: &one.element,
                    look: &one.look,
                    share,
                    adds: before.is_some_and(|other| other.element.name == one.element.name),
                    since: one.since,
                });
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
