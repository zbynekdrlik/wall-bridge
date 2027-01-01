//! The one owner of the state. Everything that changes it comes here, one after the other, and every
//! change is told to whoever watches.

use crate::draw::{News, Order, Started};
use crate::films::One;
use crate::lines::Program;
use crate::store::{Book, Kept, SaveError, Store};
use rig_service::PowerState;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::mpsc::Sender;
use tokio::sync::{broadcast, mpsc, watch};
use tokio::task::block_in_place;
use tracing::{info, warn};
use wall_api::{Code, Command, Named, On, Output, State, Trouble, Wall};
use wall_core::{Day, Layout, is_alike};
use wstack_state::{Change, Done, Failed, Outcome, Request, Watch};

/// The key of the picture that shows which panel is which. No file of a scene can have it.
const PATTERN: &str = "";

/// So many changes may wait for somebody who reads slowly. After that they get the whole state.
const WAITING: usize = 256;

pub struct Owner {
    store: Arc<Store>,
    orders: Sender<Order>,
    films: watch::Receiver<Vec<One>>,
    /// The programs that cannot be heard.
    silent: watch::Receiver<BTreeSet<Program>>,
    /// As it is to be, and whether it is so already.
    power: PowerState,
    is_on: watch::Receiver<bool>,
    today: fn() -> Day,
    state: State,
    /// As everybody knows it.
    told: Map<String, Value>,
    changes: broadcast::Sender<Change>,
    on: Option<Arc<Started>>,
    /// The stage that is drawn.
    stage: Arc<Layout>,
    /// What the drawing has found wrong.
    found: Vec<Trouble>,
}

impl Owner {
    pub fn new(
        store: Arc<Store>,
        orders: Sender<Order>,
        films: watch::Receiver<Vec<One>>,
        silent: watch::Receiver<BTreeSet<Program>>,
        is_on: watch::Receiver<bool>,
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
            power: store.power(),
            stage: store.now().stage.clone(),
            store,
            orders,
            films,
            silent,
            is_on,
            today,
            changes: broadcast::Sender::new(WAITING),
            on: None,
            found: Vec::new(),
        };
        match owner.power {
            // When nobody draws, that is told elsewhere.
            PowerState::On => drop(owner.begin()),
            PowerState::Off => info!("the wall stays off"),
        }
        owner.look_up();
        owner.tell();
        owner
    }

    /// Turns the drawing on, with the scene that was on the wall last.
    fn begin(&mut self) -> Result<(), Failed<Code>> {
        self.order(Order::On(self.stage.clone()))?;
        if let Some(Kept { scene, day }) = self.store.kept() {
            info!(scene, %day, "on the wall again");
            if self.start(&scene, day, true).is_err() {
                warn!(
                    scene,
                    "the scene that was on the wall is not there any more"
                );
            }
        }
        Ok(())
    }

    /// Another stage counts at once. With other outputs all is opened anew. What is `renamed` there the
    /// scene that is on knows by its new name.
    fn stand(&mut self, stage: &Arc<Layout>, renamed: BTreeMap<String, String>) {
        let last = std::mem::replace(&mut self.stage, stage.clone());
        if let Some(on) = &mut self.on {
            Arc::make_mut(on).scene.rename_places(&renamed);
        }
        if self.power == PowerState::Off {
            return;
        }
        let told = if last.outputs == stage.outputs {
            self.order(Order::Stand(stage.clone(), renamed))
        } else {
            self.order(Order::Off).and_then(|()| self.begin())
        };
        let told = told.and_then(|()| match self.state.is_test {
            true => self.test(true),
            false => Ok(()),
        });
        if let Err(why) = told {
            warn!(?why, "the stage is not another one");
        }
    }

    fn order(&self, order: Order) -> Result<(), Failed<Code>> {
        let given = self.orders.send(order);
        given.map_err(|_| Failed::new(Code::Unavailable, "nobody draws the wall"))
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
                Ok(()) = self.is_on.changed() => self.look_up(),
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
                // Who asks may have heard of a change that has not been told here yet.
                self.look_up();
                self.tell();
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
        let was = self.power;
        match command {
            Command::Turn { on } => {
                let to = if on { PowerState::On } else { PowerState::Off };
                self.store.turn(to).map_err(failed)?;
                info!(to = to.name(), was = was.name(), "turned");
                self.power = to;
                match (was, to) {
                    (PowerState::Off, PowerState::On) => self.begin(),
                    (PowerState::On, PowerState::Off) => self.order(Order::Off),
                    _ => Ok(()),
                }
            }
            Command::Start { .. } | Command::Again {} | Command::Test { .. }
                if was == PowerState::Off =>
            {
                Err(Failed::new(Code::Off, "the wall is off"))
            }
            Command::Test { on } => self.test(on),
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
            Command::Change(by) => {
                self.leaves_the_wall(&by)?;
                self.store.change(&by).map_err(failed)
            }
            Command::Stage { to, was, renamed } => {
                let stood = self.store.stand(*to, &was, &renamed);
                stood.map_err(failed)?;
                let stage = self.store.now().stage.clone();
                if stage != self.stage {
                    self.stand(&stage, renamed);
                }
                Ok(())
            }
        }
    }

    /// Without the scene that is on the wall, or comes, it would be dark after the next start.
    fn leaves_the_wall(&self, by: &wall_core::Change) -> Result<(), Failed<Code>> {
        let book = self.store.now();
        let is_there = |key: &&String| {
            let on = self.on.as_ref().map(|on| &on.key);
            on == Some(*key) || self.state.coming.as_ref() == Some(*key)
        };
        // One that was seen otherwise is no longer what somebody wants to take away.
        let goes = by.scenes.iter().filter_map(|(key, swap)| {
            let scene = book.scenes.get(key).filter(|_| swap.to.is_none())?;
            (swap.was.as_ref() == Some(scene)).then_some((key, scene))
        });
        match { goes }.find(|(key, _)| is_there(key)) {
            Some((_, scene)) => Err(Failed::new(
                Code::Unfit,
                format!("scéna „{}“ je na stene, tak sa nedá odstrániť", scene.name),
            )),
            None => Ok(()),
        }
    }

    /// Shows which panel is which, or again the scene that was there.
    fn test(&mut self, on: bool) -> Result<(), Failed<Code>> {
        if !on && let Some(before) = self.on.clone() {
            return self.order(Order::Scene(before, true));
        }
        let book = self.store.now();
        let (mut scene, look) = (self.stage).pattern(book.fonts.first().map_or("", String::as_str));
        if !on {
            // Nothing was there.
            scene.elements.clear();
        }
        let pattern = Started {
            key: PATTERN.into(),
            day: (self.today)(),
            scene,
            look: Arc::new(look),
        };
        self.order(Order::Scene(Arc::new(pattern), true))?;
        // A scene that was asked for just before does not come any more.
        self.state.coming = None;
        Ok(())
    }

    fn start(&mut self, key: &str, day: Day, at_once: bool) -> Result<(), Failed<Code>> {
        let started = prepared(&self.store.now(), key, day)
            .ok_or_else(|| Failed::new(Code::NotFound, format!("there is no scene {key:?}")))?;
        self.order(Order::Scene(Arc::new(started), at_once))?;
        self.state.coming = Some(key.into());
        Ok(())
    }

    fn hear(&mut self, news: News) {
        match news {
            News::On(started) if started.key == PATTERN => {
                self.state.is_test = !started.scene.elements.is_empty();
            }
            News::On(started) => {
                self.state.is_test = false;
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
        if book.stage != self.stage {
            self.stand(&book.stage, BTreeMap::new());
        }
        // At the start and while it is turned on it is not on yet, but it is not off either.
        self.state.is_off = self.power == PowerState::Off && !*self.is_on.borrow_and_update();
        if self.state.is_off {
            (self.on, self.state.coming) = (None, None);
            self.state.is_test = false;
            self.found.clear();
            self.state.output = Output::default();
        }
        let scenes = book.in_order().map(|(key, scene)| Named {
            key: key.into(),
            scene: scene.clone(),
        });
        self.state.scenes = scenes.collect();
        self.state.days = book.days.clone();
        self.state.stage = Layout::clone(&book.stage);
        self.state.look = book.look.clone();
        self.state.media.clone_from(&book.media);
        self.state.fonts.clone_from(&book.fonts);
        self.state.pictures = book.sources.pictures.keys().cloned().collect();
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
        SaveError::Changed(_) | SaveError::Behind(_) => Code::Changed,
        SaveError::Nothing(_) => Code::NotFound,
        SaveError::Unfit(_) => Code::Unfit,
        SaveError::File(..) => Code::NotSaved,
    };
    Failed::new(code, why.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::mpsc::channel;

    /// The scene comes on while somebody saves the stage with a panel that has another name: the drawing has
    /// told of the scene before it heard of the name, and that is heard here after the save.
    #[tokio::test(flavor = "multi_thread")]
    async fn review_a_scene_that_comes_on_during_a_save_knows_the_new_name_of_its_panel() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["scenes", "days", "media"] {
            fs::create_dir(dir.path().join(name)).unwrap();
        }
        let scene = "name = \"Logo\"\n[[element]]\nname = \"logo\"\ncolour = \"#ff0000\"\non = [\"vľavo\"]\n";
        fs::write(dir.path().join("scenes/logo.toml"), scene).unwrap();
        fs::write(dir.path().join("look.toml"), "").unwrap();
        let store = Arc::new(Store::open(dir.path()).unwrap());
        let (orders, ordered) = channel();
        let (_films, films) = watch::channel(Vec::new());
        let (_silent, silent) = watch::channel(BTreeSet::new());
        let (_is_on, is_on) = watch::channel(true);
        let today = || "2027-01-03".parse().unwrap();
        let mut owner = Owner::new(store, orders, films, silent, is_on, today);
        owner.start("logo", today(), false).unwrap();
        let drawn = ordered.try_iter().find_map(|order| match order {
            Order::Scene(scene, _) => Some(scene),
            _ => None,
        });

        let hall = Layout::default();
        let mut stage = hall.clone();
        stage.panels[0].name = "krídlo".into();
        let command = Command::Stage {
            to: Box::new(stage),
            was: Box::new(hall),
            renamed: [("krídlo".into(), "vľavo".into())].into(),
        };
        owner.obey(command).unwrap();
        owner.hear(News::On(drawn.unwrap()));
        let on = owner.state.on.clone().unwrap();
        // Else the page says that the wall has an older scene, and it comes back without the logo after
        // somebody has looked at the test picture.
        let scene = &owner.on.as_ref().unwrap().scene;
        let on = (on.is_behind, scene.elements[0].on.clone());
        assert_eq!(on, (false, vec!["krídlo".to_owned()]));
    }
}
