//! A stage while somebody changes it. Nothing of it is on the wall before they save it, but while the
//! panels show their test picture every change goes there at once: people look at them then.

use super::change::{self, Id};
use leptos::prelude::*;
use leptos::task::spawn_local;
use wall_api::{Code, Command, Wall};
use wall_core::{Layout, Place, Unfit};
use wstack_look::page::{How, Said};
use wstack_state::Outcome;
use wstack_state::page::Remote;

/// So many steps can be taken back.
const STEPS: usize = 100;

#[derive(Debug, Clone, PartialEq)]
struct Ours {
    now: Layout,
    /// What was there when somebody began, or what was saved since.
    was: Layout,
}

/// It outlives what shows it, so nothing is lost when somebody goes elsewhere on the page.
#[derive(Clone, Copy)]
pub struct Edit {
    remote: Remote<Wall>,
    said: RwSignal<Option<Said>>,
    told: Memo<Option<Layout>>,
    is_test: Memo<bool>,
    ours: RwSignal<Option<Ours>>,
    past: RwSignal<Vec<Layout>>,
    /// Somebody is at it: a panel goes with the mouse, and that is one step.
    is_open: StoredValue<bool>,
    is_saving: StoredValue<bool>,
    /// What of a file from Arena is not as it was there.
    pub notes: RwSignal<Vec<String>>,
    pub chosen: RwSignal<Option<Id>>,
}

impl Edit {
    pub fn new(remote: Remote<Wall>, said: RwSignal<Option<Said>>) -> Edit {
        let state = remote.state;
        let told = Memo::new(move |_| state.with(|state| Some(state.as_deref()?.stage.clone())));
        let is_test = Memo::new(move |_| {
            state.with(|state| state.as_deref().is_some_and(|state| state.is_test))
        });
        Edit {
            remote,
            said,
            told,
            is_test,
            ours: RwSignal::new(None),
            past: RwSignal::new(Vec::new()),
            is_open: StoredValue::new(false),
            is_saving: StoredValue::new(false),
            notes: RwSignal::new(Vec::new()),
            chosen: RwSignal::new(None),
        }
    }

    /// Something of the stage as it is here.
    pub fn with<T>(self, what: impl Fn(&Layout) -> T) -> T {
        self.ours.with(|ours| match ours {
            Some(ours) => what(&ours.now),
            None => (self.told).with(|told| what(told.as_ref().unwrap_or(&Layout::default()))),
        })
    }

    pub fn of<T>(self, what: impl Fn(&Layout) -> T + Send + Sync + 'static) -> Memo<T>
    where
        T: PartialEq + Send + Sync + 'static,
    {
        Memo::new(move |_| self.with(&what))
    }

    pub fn now(self) -> Layout {
        untrack(|| self.with(Layout::clone))
    }

    /// Whether the server does not have all of it yet.
    pub fn is_ours(self) -> bool {
        (self.ours).with(|ours| ours.as_ref().is_some_and(|ours| ours.now != ours.was))
    }

    /// With other outputs the wall is dark for a moment.
    pub fn has_other_outputs(self) -> bool {
        (self.ours).with(|ours| {
            let ours = ours.as_ref();
            ours.is_some_and(|ours| ours.now.outputs != ours.was.outputs)
        })
    }

    pub fn can_go_back(self) -> bool {
        self.past.with(|past| !past.is_empty())
    }

    pub fn wrong(self) -> Vec<Unfit> {
        self.with(Layout::check)
    }

    fn set(self, now: Layout) {
        let told = self.told.get_untracked().unwrap_or_default();
        self.ours.update(|ours| match ours {
            Some(ours) => ours.now = now,
            None => *ours = Some(Ours { now, was: told }),
        });
    }

    /// One step until `end`, however many of these it is made of.
    pub fn touch(self, how: impl FnOnce(&mut Layout)) {
        let was = self.now();
        let mut now = was.clone();
        how(&mut now);
        if now == was {
            return;
        }
        if !self.is_open.get_value() {
            self.is_open.set_value(true);
            self.past.update(|past| {
                past.push(was);
                let many = past.len().saturating_sub(STEPS);
                past.drain(..many);
            });
        }
        self.set(now);
    }

    pub fn end(self) {
        self.is_open.set_value(false);
        if self.is_test.get_untracked() {
            self.save();
        }
    }

    pub fn change(self, how: impl FnOnce(&mut Layout)) {
        self.touch(how);
        self.end();
    }

    pub fn place(self, id: Id) -> Memo<Option<Place>> {
        self.of(move |stage| change::place(stage, id))
    }

    pub fn back(self) {
        let mut was = None;
        self.past.update(|past| was = past.pop());
        if let Some(was) = was {
            self.set(was);
            self.end();
        }
    }

    pub fn drop(self) {
        self.ours.set(None);
        self.past.update(Vec::clear);
        self.notes.update(Vec::clear);
    }

    /// The server gets it, one after another.
    pub fn save(self) {
        let Some(Ours { now, was }) = self.ours.get_untracked() else {
            return;
        };
        if now == was {
            self.ours.set(None);
            return;
        }
        if self.is_saving.get_value() || !now.check().is_empty() {
            return;
        }
        self.is_saving.set_value(true);
        let command = Command::Stage {
            to: Box::new(now.clone()),
            was: Box::new(was),
        };
        let answer = self.remote.ask(command);
        spawn_local(async move {
            let answer = answer.await;
            self.is_saving.set_value(false);
            match answer {
                Outcome::Done(_) => self.saved(now),
                Outcome::Failed(why) if why.error.code == Code::Changed => self.tell_changed(),
                // The page has said why.
                _ => {}
            }
        });
    }

    fn saved(self, sent: Layout) {
        let mut is_all = false;
        self.ours.update(|ours| {
            if let Some(ours) = ours {
                is_all = ours.now == sent;
                ours.was = sent;
            }
        });
        if is_all {
            self.ours.set(None);
            self.notes.update(Vec::clear);
        } else if self.is_test.get_untracked() && !self.is_open.get_value() {
            self.save();
        }
    }

    /// Somebody else was faster. What they made is seen now, and what was made here is a key away.
    fn tell_changed(self) {
        let ours = self.now();
        self.drop();
        let again = move || {
            self.touch(|stage| ours.clone_into(stage));
            self.is_open.set_value(false);
            self.save();
        };
        let words = "Pódium medzitým zmenil niekto iný";
        let said = Said::new(How::Bad, words).with_key("Nechať moje", again);
        self.said.set(Some(said.staying()));
    }
}
