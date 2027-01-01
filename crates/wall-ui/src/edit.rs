//! Something while somebody changes it, with steps back. The server has it only when they save it.

use leptos::prelude::*;
use leptos::task::spawn_local;
use wall_api::{Code, Command, State, Wall};
use wstack_look::page::{How, Said};
use wstack_state::Outcome;
use wstack_state::page::Remote;

/// So many steps can be taken back.
const STEPS: usize = 100;

/// What is changed here as a whole. It may have parts, which others change meanwhile.
pub trait Work: Clone + PartialEq + Default + Send + Sync + 'static {
    /// Something in it that somebody can take.
    type Id: Copy + PartialEq + Send + Sync + 'static;
    /// What they are told when somebody else was faster.
    const CHANGED: &'static str;

    /// What the server has.
    fn told(state: &State) -> Self;

    /// Asks for this in the place of `was`.
    fn ask(&self, was: &Self) -> Command;

    /// Why it cannot be saved. In Slovak, for people.
    fn wrong(&self, was: &Self, state: &State) -> Vec<String>;

    /// Every change goes to the server as soon as it is made.
    fn is_at_once(state: &State) -> bool;

    /// Takes over the parts of `from` in which `one` and `other` are the same.
    fn take(&mut self, from: &Self, one: &Self, other: &Self);

    /// This was saved, and what is done from now on is done to that.
    fn go_on(&mut self, saved: &Self);
}

#[derive(Debug, Clone, PartialEq, Default)]
struct Ours<T> {
    now: T,
    /// What was there when somebody began, or what was saved since.
    was: T,
    past: Vec<T>,
}

impl<T: Work> Ours<T> {
    /// What nobody has changed here is as the server has it now, also after steps back.
    fn follow(&mut self, told: &T) {
        for one in self.past.iter_mut().chain([&mut self.now]) {
            let is = one.clone();
            one.take(told, &is, &self.was);
        }
        // What is changed here and there keeps what was seen: so the server can tell it.
        self.was.take(told, &self.now, told);
    }

    fn saved(&mut self, sent: &T) {
        self.was = sent.clone();
        let all = self.past.iter_mut().chain([&mut self.now, &mut self.was]);
        all.for_each(|one| one.go_on(sent));
    }

    fn step(&mut self, was: T) {
        self.past.push(was);
        let many = self.past.len().saturating_sub(STEPS);
        self.past.drain(..many);
    }
}

/// It outlives what shows it, so nothing is lost when somebody goes elsewhere on the page.
pub struct Edit<T: Work> {
    remote: Remote<Wall>,
    said: RwSignal<Option<Said>>,
    ours: RwSignal<Ours<T>>,
    /// Somebody is at it: something goes with the mouse, and that is one step.
    is_open: StoredValue<bool>,
    is_saving: StoredValue<bool>,
    /// Somebody wants every change to be saved as soon as it is made.
    pub at_once: RwSignal<bool>,
    /// What of a file from Arena is not as it was there.
    pub notes: RwSignal<Vec<String>>,
    pub chosen: RwSignal<Option<T::Id>>,
}

impl<T: Work> Copy for Edit<T> {}

impl<T: Work> Clone for Edit<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: Work> Edit<T> {
    pub fn new(remote: Remote<Wall>, said: RwSignal<Option<Said>>) -> Edit<T> {
        let edit = Edit {
            remote,
            said,
            ours: RwSignal::new(Ours::default()),
            is_open: StoredValue::new(false),
            is_saving: StoredValue::new(false),
            at_once: RwSignal::new(false),
            notes: RwSignal::new(Vec::new()),
            chosen: RwSignal::new(None),
        };
        let state = remote.state;
        let told = Memo::new(move |_| state.with(|state| state.as_deref().map(T::told)));
        Effect::new(move || {
            // Only one that is read knows when it changes.
            told.with(|_| ());
            edit.follow();
        });
        edit
    }

    /// Something of it as it is here.
    pub fn with<V>(self, what: impl FnOnce(&T) -> V) -> V {
        self.ours.with(|ours| what(&ours.now))
    }

    pub fn of<V>(self, what: impl Fn(&T) -> V + Send + Sync + 'static) -> Memo<V>
    where
        V: PartialEq + Send + Sync + 'static,
    {
        Memo::new(move |_| self.with(&what))
    }

    /// The same with what the server has beside it.
    pub fn of_both<V>(self, what: impl Fn(&T, &T) -> V + Send + Sync + 'static) -> Memo<V>
    where
        V: PartialEq + Send + Sync + 'static,
    {
        Memo::new(move |_| self.ours.with(|ours| what(&ours.now, &ours.was)))
    }

    pub fn now(self) -> T {
        self.ours.with_untracked(|ours| ours.now.clone())
    }

    /// Whether the server does not have all of it yet.
    pub fn is_ours(self) -> bool {
        self.ours.with(|ours| ours.now != ours.was)
    }

    pub fn can_go_back(self) -> bool {
        self.ours.with(|ours| !ours.past.is_empty())
    }

    pub fn wrong(self) -> Vec<String> {
        self.remote.state.with(|state| {
            let wrong = |state| (self.ours).with(|ours| ours.now.wrong(&ours.was, state));
            state.as_deref().map(wrong).unwrap_or_default()
        })
    }

    fn follow(self) {
        // What is being saved is told here before its answer, and is nothing that others have done.
        if self.is_saving.get_value() {
            return;
        }
        let told = (self.remote.state).with_untracked(|state| state.as_deref().map(T::told));
        if let Some(told) = told.filter(|told| self.ours.with_untracked(|ours| ours.was != *told)) {
            self.ours.update(|ours| ours.follow(&told));
        }
    }

    fn is_at_once(self) -> bool {
        let state = self.remote.state;
        self.at_once.get_untracked()
            || state.with_untracked(|state| state.as_deref().is_some_and(T::is_at_once))
    }

    /// One step until `end`, however many of these it is made of.
    pub fn touch(self, how: impl FnOnce(&mut T)) {
        let was = self.now();
        let mut now = was.clone();
        how(&mut now);
        if now == was {
            return;
        }
        let is_new = !self.is_open.get_value();
        self.is_open.set_value(true);
        self.ours.update(|ours| {
            if is_new {
                ours.step(was);
            }
            ours.now = now;
        });
    }

    pub fn end(self) {
        self.is_open.set_value(false);
        if self.is_at_once() {
            self.save();
        }
    }

    pub fn change(self, how: impl FnOnce(&mut T)) {
        self.touch(how);
        self.end();
    }

    pub fn back(self) {
        self.ours.update(|ours| {
            if let Some(was) = ours.past.pop() {
                ours.now = was;
            }
        });
        self.end();
    }

    pub fn drop(self) {
        self.ours.update(|ours| {
            ours.now = ours.was.clone();
            ours.past.clear();
        });
        self.follow();
        self.notes.update(Vec::clear);
    }

    /// The server gets it, one after another.
    pub fn save(self) {
        let Ours { now, was, .. } = self.ours.get_untracked();
        if now == was || self.is_saving.get_value() || !untrack(|| self.wrong()).is_empty() {
            return;
        }
        self.is_saving.set_value(true);
        let answer = self.remote.ask(now.ask(&was));
        spawn_local(async move {
            let answer = answer.await;
            self.is_saving.set_value(false);
            match answer {
                Outcome::Done(_) => self.saved(&now),
                Outcome::Failed(why) if why.error.code == Code::Changed => self.tell_changed(),
                // The page has said why.
                _ => self.follow(),
            }
        });
    }

    fn saved(self, sent: &T) {
        self.ours.update(|ours| ours.saved(sent));
        self.follow();
        if !self.ours.with_untracked(|ours| ours.now != ours.was) {
            self.notes.update(Vec::clear);
        } else if self.is_at_once() && !self.is_open.get_value() {
            self.save();
        }
    }

    /// Somebody else was faster. What they made is seen now, and what was made here is a key away.
    fn tell_changed(self) {
        self.follow();
        let ours = self.now();
        // What was seen is not there any more, so there is nothing else to go back to.
        let told = (self.remote.state).with_untracked(|state| state.as_deref().map(T::told));
        if let Some(told) = told {
            self.ours.set(Ours {
                now: told.clone(),
                was: told,
                past: vec![ours.clone()],
            });
        }
        let again = move || {
            self.touch(|now| *now = ours.clone());
            self.is_open.set_value(false);
            self.save();
        };
        let said = Said::new(How::Bad, T::CHANGED).with_key("Nechať moje", again);
        self.said.set(Some(said.staying()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::make::Making;

    /// Two parts, which have nothing to do with each other.
    type Two = [u8; 2];

    impl Work for Two {
        type Id = ();
        const CHANGED: &'static str = "";

        fn told(_: &State) -> Two {
            [0, 0]
        }

        fn ask(&self, _: &Two) -> Command {
            Command::Again {}
        }

        fn wrong(&self, _: &Two, _: &State) -> Vec<String> {
            Vec::new()
        }

        fn is_at_once(_: &State) -> bool {
            false
        }

        fn take(&mut self, from: &Two, one: &Two, other: &Two) {
            for part in (0..2).filter(|part| one[*part] == other[*part]) {
                self[part] = from[part];
            }
        }

        fn go_on(&mut self, _: &Two) {}
    }

    fn ours(past: &[Two], now: Two, was: Two) -> Ours<Two> {
        Ours {
            now,
            was,
            past: past.to_vec(),
        }
    }

    #[test]
    fn what_others_change_is_seen_and_no_step_back_undoes_it() {
        let mut one = ours(&[[1, 1], [2, 1]], [3, 1], [1, 1]);
        one.follow(&[1, 9]);
        assert_eq!(one, ours(&[[1, 9], [2, 9]], [3, 9], [1, 9]));
        // It is changed here too: then the server is asked with what was seen, and refuses it.
        one.follow(&[7, 9]);
        assert_eq!(one, ours(&[[7, 9], [2, 9]], [3, 9], [1, 9]));
        // They have made the same of it.
        one.follow(&[3, 9]);
        assert_eq!((one.now, one.was), ([3, 9], [3, 9]));
    }

    #[test]
    fn a_step_back_over_a_save_is_a_change_again() {
        let mut one = ours(&[[1, 1]], [2, 1], [1, 1]);
        one.saved(&[2, 1]);
        one.follow(&[2, 5]);
        assert_eq!(one, ours(&[[1, 5]], [2, 5], [2, 5]));
    }

    /// The server has done it, and nobody heard that it has.
    #[test]
    fn what_was_saved_without_an_answer_is_saved() {
        let mut state = State::default();
        let of = |name: &str| {
            let place = wall_core::Place::from([0.0, 0.0, 9.0, 9.0]);
            let source = wall_core::Source::File("a.mov".into());
            wall_api::Named {
                key: "a".into(),
                scene: wall_core::Scene {
                    name: "A".into(),
                    fade: 1.0,
                    order: 1,
                    elements: vec![wall_core::Element::new(name, source, place)],
                },
            }
        };
        state.scenes = vec![of("film")];
        let was = Making::told(&state);
        let mut one = Ours {
            now: was.clone(),
            was: was.clone(),
            past: vec![was],
        };
        one.now.rename("a", 0, "pozadie");
        state.scenes = vec![of("pozadie")];
        one.follow(&Making::told(&state));
        let asked = |now: &Making, was: &Making| match now.ask(was) {
            Command::Change(change) => change,
            other => panic!("{other:?}"),
        };
        assert_eq!(one.now, one.was);
        assert!(asked(&one.now, &one.was).renamed.is_empty());
        // And a step back is a change again, which knows whose choice it is.
        let back = asked(&one.past[0], &one.was);
        assert_eq!(back.renamed["a"]["film"], "pozadie");
        assert!(back.scenes.contains_key("a"));
    }

    #[test]
    fn a_hundred_steps_are_kept() {
        let mut one = ours(&[], [0, 0], [0, 0]);
        (0..120).for_each(|step| one.step([step, 0]));
        assert_eq!((one.past.len(), one.past[0]), (STEPS, [20, 0]));
    }
}
