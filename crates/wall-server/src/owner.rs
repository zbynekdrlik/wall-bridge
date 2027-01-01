//! The one owner of the state. Everything that changes it comes here, one after the other, and every
//! change is told to whoever watches.

use crate::draw::{News, Order, Started};
use crate::films::One;
use crate::lines::Program;
use crate::store::{Book, Kept, SaveError, Store};
use serde_json::{Map, Value};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use tokio::sync::{broadcast, mpsc, watch};
use tokio::task::block_in_place;
use tracing::{info, warn};
use wall_api::{Code, Command, Named, On, State, Trouble, Wall};
use wall_core::{Day, is_alike};
use wstack_state::{Change, Done, Failed, Outcome, Request, Watch};

/// So many changes may wait for somebody who reads slowly. After that they get the whole state.
const WAITING: usize = 256;

pub struct Owner {
    store: Arc<Store>,
    orders: Sender<Order>,
    films: watch::Receiver<Vec<One>>,
    /// The programs that cannot be heard.
    silent: watch::Receiver<BTreeSet<Program>>,
    today: fn() -> Day,
    state: State,
    /// As everybody knows it.
    told: Map<String, Value>,
    changes: broadcast::Sender<Change>,
    on: Option<Arc<Started>>,
    /// What the drawing has found wrong.
    found: Vec<Trouble>,
}

impl Owner {
    pub fn new(
        store: Arc<Store>,
        orders: Sender<Order>,
        films: watch::Receiver<Vec<One>>,
        silent: watch::Receiver<BTreeSet<Program>>,
        today: fn() -> Day,
    ) -> Owner {
        let state = State {
            rev: 1,
            version: env!("CARGO_PKG_VERSION").into(),
            ..State::default()
        };
        let mut owner = Owner {
            told: fields(&state),
            state,
            store,
            orders,
            films,
            silent,
            today,
            changes: broadcast::Sender::new(WAITING),
            on: None,
            found: Vec::new(),
        };
        owner.look_up();
        if let Some(Kept { scene, day }) = owner.store.kept() {
            info!(scene, %day, "on the wall again");
            if owner.start(&scene, day, true).is_err() {
                warn!(
                    scene,
                    "the scene that was on the wall is not there any more"
                );
            }
        }
        owner.tell();
        owner
    }

    pub async fn run(
        mut self,
        mut requests: mpsc::Receiver<Request<Wall>>,
        mut heard: mpsc::UnboundedReceiver<News>,
    ) {
        let mut changed = self.store.changes();
        loop {
            tokio::select! {
                Some(request) = requests.recv() => self.answer(request),
                Ok(()) = changed.changed() => self.look_up(),
                Ok(()) = self.films.changed() => self.look_up(),
                Ok(()) = self.silent.changed() => self.look_up(),
                Some(news) = heard.recv() => self.hear(news),
                else => return,
            }
            self.tell();
        }
    }

    fn answer(&mut self, request: Request<Wall>) {
        if request.is_abandoned() {
            return;
        }
        match request {
            Request::Command { command, reply, .. } => {
                // A save waits for the disk.
                let done = block_in_place(|| self.obey(command));
                self.look_up();
                // What the command changed is told before its answer.
                self.tell();
                let _ = reply.send(match done {
                    Ok(()) => Outcome::Done(Done::at(self.state.rev)),
                    Err(failed) => failed.into(),
                });
            }
            Request::Watch { reply } => {
                let _ = reply.send(Watch {
                    state: self.state.clone(),
                    changes: self.changes.subscribe(),
                });
            }
            Request::Told { told, .. } => match told {},
            Request::Ask { ask, .. } => match ask {},
        }
    }

    fn obey(&mut self, command: Command) -> Result<(), Failed<Code>> {
        match command {
            Command::Start { scene, day } => {
                let day = day.unwrap_or_else(|| self.store.now().days.next((self.today)()));
                self.start(&scene, day, false)
            }
            Command::Again {} => match self.on.clone() {
                Some(on) => self.start(&on.key, on.day, false),
                None => Err(Failed::new(Code::NotFound, "no scene is on the wall")),
            },
            Command::Choose {
                day,
                scene,
                element,
                value,
                was,
            } => (self.store)
                .choose(day, &scene, &element, &value, was.as_deref())
                .map_err(failed),
            Command::Style { style, to, was } => {
                self.store.style(&style, *to, &was).map_err(failed)
            }
        }
    }

    fn start(&mut self, key: &str, day: Day, at_once: bool) -> Result<(), Failed<Code>> {
        let started = prepared(&self.store.now(), key, day)
            .ok_or_else(|| Failed::new(Code::NotFound, format!("there is no scene {key:?}")))?;
        let order = Order::Scene(Arc::new(started), at_once);
        let given = self.orders.send(order);
        given.map_err(|_| Failed::new(Code::Unavailable, "nobody draws the wall"))?;
        self.state.coming = Some(key.into());
        Ok(())
    }

    fn hear(&mut self, news: News) {
        match news {
            News::On(started) => {
                let kept = Kept {
                    scene: started.key.clone(),
                    day: started.day,
                };
                if self.state.coming.as_ref() == Some(&started.key) {
                    self.state.coming = None;
                }
                self.on = Some(started);
                if let Err(why) = block_in_place(|| self.store.keep(&kept)) {
                    warn!(%why, "after a restart the wall will not have this scene");
                }
            }
            News::Troubles(found) => {
                let found = found.into_iter().map(|trouble| Trouble {
                    place: trouble.element,
                    what: trouble.what,
                });
                self.found = found.collect();
            }
            News::Output(output) => self.state.output = output,
        }
        self.look_up();
    }

    /// Takes over what is in the files now, and what it means for the scene that is on.
    fn look_up(&mut self) {
        let book = self.store.now();
        let scenes = book.in_order().map(|(key, scene)| Named {
            key: key.into(),
            scene: scene.clone(),
        });
        self.state.scenes = scenes.collect();
        self.state.days = book.days.clone();
        self.state.look = book.look.clone();
        self.state.media.clone_from(&book.media);
        self.state.fonts.clone_from(&book.fonts);
        let arriving = self.films.borrow_and_update();
        self.state.arriving = arriving.iter().map(|one| one.told.clone()).collect();
        drop(arriving);
        let files = book.troubles.iter().map(|trouble| Trouble {
            place: trouble.file.clone(),
            what: trouble.what.clone(),
        });
        let silent = self.silent.borrow_and_update();
        let lines = silent.iter().map(|program| Trouble {
            place: program.name().into(),
            what: "neodpovedá, na stene ostáva, čo povedal naposledy".into(),
        });
        let found = self.found.iter().cloned();
        self.state.troubles = files.chain(lines).chain(found).collect();
        drop(silent);
        self.state.on = self.on.as_ref().map(|on| On {
            scene: on.key.clone(),
            day: on.day,
            // A scene that was taken away stays on the wall as it is.
            is_behind: prepared(&book, &on.key, on.day).is_some_and(|now| !is_same(on, &now)),
        });
    }

    /// Tells what is different from what everybody knows.
    fn tell(&mut self) {
        let mut now = fields(&self.state);
        now.retain(|field, value| self.told.get(field) != Some(value));
        if now.is_empty() {
            return;
        }
        self.state.rev += 1;
        self.told.extend(now.clone());
        // Nobody may be there to hear it.
        let _ = self.changes.send(Change {
            rev: self.state.rev,
            at_ms: None,
            set: now,
        });
    }
}

/// A scene with what was prepared for the day.
pub fn prepared(book: &Book, key: &str, day: Day) -> Option<Started> {
    let scene = book.scenes.get(key)?;
    Some(Started {
        key: key.into(),
        day,
        scene: book.days.resolve(day, key, scene),
        look: Arc::new(book.look.clone()),
    })
}

/// Nobody would see a difference on the wall.
fn is_same(on: &Started, now: &Started) -> bool {
    let (ones, others) = (&on.scene.elements, &now.scene.elements);
    let mut both = ones.iter().zip(others);
    ones.len() == others.len()
        && both
            .all(|(one, other)| one.name == other.name && is_alike(one, &on.look, other, &now.look))
}

/// The state without its number.
fn fields(state: &State) -> Map<String, Value> {
    let Ok(Value::Object(mut fields)) = serde_json::to_value(state) else {
        unreachable!("the state is an object");
    };
    fields.remove("rev");
    fields
}

fn failed(why: SaveError) -> Failed<Code> {
    let code = match why {
        SaveError::Changed(_) => Code::Changed,
        SaveError::Nothing(_) => Code::NotFound,
        SaveError::File(..) => Code::NotSaved,
    };
    Failed::new(code, why.to_string())
}
