//! What somebody changed here and the server does not have yet. It is seen at once, one change goes
//! after another, and nobody overwrites anybody else unseen.

use leptos::prelude::*;
use leptos::task::spawn_local;
use std::collections::HashMap;
use std::hash::Hash;
use std::time::Duration;
use wall_api::{Code, Command, State, Wall};
use wall_core::{Day, Style};
use wstack_look::page::{How, Said};
use wstack_state::Outcome;
use wstack_state::page::Remote;

/// A text is saved when nothing was written for so long.
const PAUSE: Duration = Duration::from_millis(600);

/// What can be changed.
pub trait Place: Clone + Eq + Hash + Send + Sync + 'static {
    type Value: Clone + PartialEq + Send + Sync + 'static;

    /// What the server has. None when there is nothing yet.
    fn told(&self, state: &State) -> Option<Self::Value>;

    /// Asks for `to` in the place of `was`.
    fn ask(&self, to: Self::Value, was: Option<Self::Value>) -> Command;

    fn name(&self) -> &str;
}

/// A film or a text of a scene.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Spot {
    pub day: Day,
    pub scene: String,
    pub element: String,
}

impl Place for Spot {
    type Value = String;

    /// It says nothing of what the scene has by itself.
    fn told(&self, state: &State) -> Option<String> {
        let chosen = (state.days).chosen(self.day, &self.scene, &self.element)?;
        Some(chosen.value.to_owned())
    }

    fn ask(&self, to: String, was: Option<String>) -> Command {
        Command::Choose {
            day: self.day,
            scene: self.scene.clone(),
            element: self.element.clone(),
            value: to,
            was,
        }
    }

    fn name(&self) -> &str {
        &self.element
    }
}

/// A style of letters, by its name.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Letters(pub String);

impl Place for Letters {
    type Value = Style;

    fn told(&self, state: &State) -> Option<Style> {
        state.look.styles.get(&self.0).cloned()
    }

    fn ask(&self, to: Style, was: Option<Style>) -> Command {
        Command::Style {
            style: self.0.clone(),
            // The server says it when there is no such style any more.
            was: Box::new(was.unwrap_or_else(|| to.clone())),
            to: Box::new(to),
        }
    }

    fn name(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Draft<V> {
    value: V,
    /// What was there when somebody began, or what was saved since.
    was: Option<V>,
    /// Grows with every change.
    round: u32,
    is_saving: bool,
    is_refused: bool,
}

impl<V: Clone + PartialEq> Draft<V> {
    /// What to ask for now, if anything.
    fn take(&mut self) -> Option<(V, Option<V>)> {
        // What came meanwhile goes after that.
        let has_some = !self.is_saving && self.was.as_ref() != Some(&self.value);
        self.is_saving |= has_some;
        has_some.then(|| (self.value.clone(), self.was.clone()))
    }

    fn saved(&mut self, value: V) {
        (self.is_saving, self.is_refused) = (false, false);
        self.was = Some(value);
    }

    fn refused(&mut self) {
        (self.is_saving, self.is_refused) = (false, true);
    }

    fn is_over(&self) -> bool {
        !self.is_saving && self.was.as_ref() == Some(&self.value)
    }
}

/// All of them. They outlive what shows them, so nothing is lost when somebody goes elsewhere.
pub struct Drafts<P: Place> {
    remote: Remote<Wall>,
    said: RwSignal<Option<Said>>,
    all: RwSignal<HashMap<P, Draft<P::Value>>>,
}

impl<P: Place> Copy for Drafts<P> {}

impl<P: Place> Clone for Drafts<P> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<P: Place> Drafts<P> {
    pub fn new(remote: Remote<Wall>, said: RwSignal<Option<Said>>) -> Self {
        let all = RwSignal::new(HashMap::new());
        let drafts = Drafts { remote, said, all };
        // What could not be saved goes as soon as the server is there again.
        Effect::new(move || {
            if !remote.is_away.get() {
                let places: Vec<P> = all.with_untracked(|all| all.keys().cloned().collect());
                places.into_iter().for_each(|place| drafts.save(place));
            }
        });
        drafts
    }

    fn told(self, place: &P) -> Option<P::Value> {
        let state = self.remote.state;
        state.with_untracked(|state| place.told(state.as_deref()?))
    }

    /// What is seen: what was changed here, or else what the server has.
    pub fn shown(self, place: P) -> Memo<Option<P::Value>> {
        let of = place.clone();
        let here = Memo::new(move |_| self.all.with(|all| Some(all.get(&of)?.value.clone())));
        let state = self.remote.state;
        let told = Memo::new(move |_| state.with(|state| place.told(state.as_deref()?)));
        Memo::new(move |_| here.get().or_else(|| told.get()))
    }

    /// Whether it is only here because the server did not take it.
    pub fn is_refused(self, place: P) -> Memo<bool> {
        Memo::new(move |_| {
            self.all
                .with(|all| all.get(&place).is_some_and(|draft| draft.is_refused))
        })
    }

    /// Takes a change, and gives its round.
    fn note(self, place: &P, value: P::Value) -> u32 {
        let told = self.told(place);
        let mut round = 0;
        self.all.update(|all| {
            let draft = all.entry(place.clone()).or_insert_with(|| Draft {
                value: value.clone(),
                was: told,
                round: 0,
                is_saving: false,
                is_refused: false,
            });
            draft.value = value;
            draft.round += 1;
            round = draft.round;
        });
        round
    }

    pub fn set(self, place: P, value: P::Value) {
        self.note(&place, value);
        self.save(place);
    }

    /// Saves it when nothing else was written for a while.
    pub fn write(self, place: P, value: P::Value) {
        let round = self.note(&place, value);
        let later = move || {
            let now = self.all.with_untracked(|all| Some(all.get(&place)?.round));
            if now == Some(round) {
                self.save(place);
            }
        };
        set_timeout(later, PAUSE);
    }

    pub fn save(self, place: P) {
        let mut asked = None;
        self.all.update(|all| {
            asked = all.get_mut(&place).and_then(Draft::take);
            all.retain(|_, draft| !draft.is_over());
        });
        let Some((value, was)) = asked else {
            return;
        };
        let answer = self.remote.ask(place.ask(value.clone(), was));
        spawn_local(async move {
            let answer = answer.await;
            let is_changed =
                matches!(&answer, Outcome::Failed(why) if why.error.code == Code::Changed);
            if is_changed {
                let mut ours = None;
                self.all.update(|all| ours = all.remove(&place));
                if let Some(ours) = ours {
                    self.tell_changed(place, ours.value);
                }
                return;
            }
            let is_done = matches!(answer, Outcome::Done(_));
            self.all.update(|all| {
                if let Some(draft) = all.get_mut(&place) {
                    if is_done {
                        draft.saved(value);
                    } else {
                        // The page has said why.
                        draft.refused();
                    }
                }
            });
            if is_done {
                self.save(place);
            }
        });
    }

    /// Somebody else was faster. What they chose is seen now, and what was chosen here is a key away.
    fn tell_changed(self, place: P, ours: P::Value) {
        let words = format!("„{}“ medzitým zmenil niekto iný", place.name());
        let again = move || self.set(place.clone(), ours.clone());
        let said = Said::new(How::Bad, words).with_key("Nechať moje", again);
        self.said.set(Some(said.staying()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(value: &str, was: Option<&str>) -> Draft<String> {
        Draft {
            value: value.into(),
            was: was.map(Into::into),
            round: 0,
            is_saving: false,
            is_refused: false,
        }
    }

    fn asked(value: &str, was: Option<&str>) -> Option<(String, Option<String>)> {
        Some((value.into(), was.map(Into::into)))
    }

    #[test]
    fn one_change_goes_after_another() {
        let mut text = draft("A", None);
        assert!(!text.is_over());
        assert_eq!(text.take(), asked("A", None));
        text.value = "AM".into();
        assert_eq!(text.take(), None);
        text.saved("A".into());
        assert!(!text.is_over());
        assert_eq!(text.take(), asked("AM", Some("A")));
        text.saved("AM".into());
        assert!(text.is_over());
        assert_eq!(text.take(), None);
    }

    #[test]
    fn what_was_refused_is_asked_for_again() {
        let mut text = draft("A", Some("B"));
        assert_eq!(text.take(), asked("A", Some("B")));
        text.refused();
        assert!(text.is_refused && !text.is_over());
        assert_eq!(text.take(), asked("A", Some("B")));
        text.saved("A".into());
        assert!(!text.is_refused && text.is_over());
    }

    #[test]
    fn back_to_what_it_was_is_no_change() {
        let mut text = draft("A", Some("A"));
        assert_eq!(text.take(), None);
        assert!(text.is_over());
    }
}
