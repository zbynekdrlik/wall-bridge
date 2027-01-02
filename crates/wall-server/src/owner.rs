//! The one owner of the state of a show. Everything that changes it comes here, one after the other, and
//! every change is told to whoever watches. Only the one whose show has the wall orders the drawing.

use crate::draw::{Fade, News, Order, Started};
use crate::films::One;
use crate::lines::Program;
use crate::shows::{All, Shows};
use crate::store::{Book, Kept, SaveError, Store};
use rig_service::PowerState;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{broadcast, mpsc, watch};
use tokio::task::block_in_place;
use tokio::time::{Instant, sleep_until};
use tracing::{info, warn};
use wall_api::{Code, Command, Named, On, Output, Playing, State, Trouble, Wall};
use wall_core::{Day, Layer, Layout, is_alike};
use wstack_state::{Change, Done, Failed, Outcome, Request, Watch};

/// A fader that somebody pulls goes to the disk so much later at most: it moves many times a second.
const PULLING: Duration = Duration::from_secs(1);
/// The longest time in which a fader goes to its place or a layer gets empty.
const LONGEST: f32 = 60.0;

/// So many changes may wait for somebody who reads slowly. After that they get the whole state.
const WAITING: usize = 256;

/// A layer and what is in it.
struct Lane {
    key: String,
    on: Option<Arc<Started>>,
    /// Since when it is the scene that is on, or nothing came in its place.
    since: Instant,
    /// The key of a scene.
    coming: Option<String>,
    share: f32,
    faded: BTreeMap<String, f32>,
}

impl Lane {
    fn new(key: String) -> Lane {
        Lane {
            key,
            on: None,
            since: Instant::now(),
            coming: None,
            share: 1.0,
            faded: BTreeMap::new(),
        }
    }

    /// This scene is in it, or comes.
    fn has(&self, scene: &str) -> bool {
        let on = self.on.as_ref().map(|on| on.key.as_str());
        on == Some(scene) || self.coming.as_deref() == Some(scene)
    }
}

/// Why the scenes come that were on the wall last.
#[derive(Clone, Copy, PartialEq)]
enum Begin {
    /// The program or its outputs began again, and nobody should see that.
    Again,
    /// Somebody turned the wall on.
    On,
    /// The show gets the wall from another one, so its scenes come instead of those.
    Over,
}

/// What the owners of all shows have together.
#[derive(Clone)]
pub struct Common {
    pub shows: Arc<Shows>,
    pub films: watch::Receiver<Vec<One>>,
    /// The programs that cannot be heard.
    pub silent: watch::Receiver<BTreeSet<Program>>,
    /// Whether the wall is drawn.
    pub is_on: watch::Receiver<bool>,
    pub today: fn() -> Day,
}

pub struct Owner {
    /// Of the show.
    key: String,
    store: Arc<Store>,
    common: Common,
    all: watch::Receiver<Arc<All>>,
    /// Whether the show has the wall, as far as this has been looked at.
    has_wall: bool,
    /// What the drawing tells. Nothing comes when another show has the wall.
    heard: mpsc::UnboundedReceiver<News>,
    /// As the wall is to be.
    power: PowerState,
    state: State,
    /// As everybody knows it.
    told: Map<String, Value>,
    changes: broadcast::Sender<Change>,
    /// From back to front. The first one has the scenes that are in no layer, and its key is empty.
    lanes: Vec<Lane>,
    /// The layers as the drawing knows them, in the same order.
    layers: Vec<Layer>,
    /// As it goes to the disk, and when that is due.
    kept: Kept,
    keep_at: Option<Instant>,
    /// The stage that is drawn.
    stage: Arc<Layout>,
    /// What the drawing has found wrong.
    found: Vec<Trouble>,
    /// The new names of each stage that is ordered and not drawn yet: what the drawing tells until then has
    /// the ones before.
    renamed: VecDeque<BTreeMap<String, String>>,
}

impl Owner {
    pub fn new(key: String, store: Arc<Store>, common: Common) -> Owner {
        let state = State {
            rev: 1,
            version: env!("CARGO_PKG_VERSION").into(),
            show: key.clone(),
            ..State::default()
        };
        let mut owner = Owner {
            told: fields(&state),
            state,
            power: store.power(),
            stage: store.now().stage.clone(),
            lanes: vec![Lane::new(String::new())],
            layers: Vec::new(),
            kept: store.kept(),
            keep_at: None,
            all: common.shows.watch(),
            has_wall: common.shows.now().wall == key,
            heard: nothing(),
            key,
            store,
            common,
            changes: broadcast::Sender::new(WAITING),
            found: Vec::new(),
            renamed: VecDeque::new(),
        };
        owner.arrange();
        match owner.power {
            // When nobody draws, that is told elsewhere.
            _ if !owner.has_wall => {}
            PowerState::On => drop(owner.begin(Begin::Again)),
            PowerState::Off => info!("the wall stays off"),
        }
        owner.look_up();
        owner.tell();
        owner
    }

    /// Turns the drawing on, with the scenes that were on the wall last.
    fn begin(&mut self, why: Begin) -> Result<(), Failed<Code>> {
        let goes_on = why == Begin::Over;
        let (news, heard) = mpsc::unbounded_channel();
        self.order(Order::Hear(news))?;
        self.heard = heard;
        self.renamed.clear();
        self.order(match goes_on {
            true => Order::NoPanels,
            false => Order::On(self.stage.clone()),
        })?;
        self.order(Order::Layers(self.layers.clone()))?;
        for at in 0..self.lanes.len() {
            let layer = self.lanes[at].key.clone();
            let is_new = !self.kept.layers.contains_key(&layer);
            let last = self.kept.of(&layer).clone();
            if goes_on || last.share != 1.0 {
                self.order(Order::Fade(Fade {
                    layer: layer.clone(),
                    element: None,
                    to: last.share,
                    time: 0.0,
                }))?;
            }
            self.lanes[at].coming = None;
            let is_there = last.scene.zip(last.day).is_some_and(|(scene, day)| {
                info!(scene, layer, %day, "on the wall again");
                let started = self.start(&scene, day, !goes_on);
                if started.is_err() {
                    warn!(
                        scene,
                        "the scene that was on the wall is not there any more"
                    );
                }
                started.is_ok()
            });
            if is_there {
                continue;
            }
            // One that somebody has emptied stays so when the program begins again.
            let begins = |one: &Layer| one.begins && one.key == layer;
            let begins = (why != Begin::Again || is_new) && self.layers.iter().any(begins);
            if let Some(scene) = self.next(&layer, None).filter(|_| begins) {
                info!(scene, layer, "it begins by itself");
                let day = self.store.now().days.next((self.common.today)());
                self.start(&scene, day, !goes_on)?;
            } else if goes_on {
                self.order(Order::Clear(layer, None))?;
            }
        }
        Ok(())
    }

    /// The scene of a layer that comes after this one, and after the last one the first.
    fn next(&self, layer: &str, scene: Option<&str>) -> Option<String> {
        let book = self.store.now();
        let scenes = book.in_order();
        let scenes = scenes.filter(|(_, scene)| Layer::of(&book.layers, scene) == layer);
        let mut keys: VecDeque<&str> = scenes.map(|(key, _)| key).collect();
        let at = scene.and_then(|scene| keys.iter().position(|key| *key == scene));
        keys.rotate_left(at.map_or(0, |at| at + 1) % keys.len().max(1));
        keys.front().map(|key| (*key).into())
    }

    /// When the next scene of a layer comes by itself, and of which one that is the soonest.
    fn due(&self) -> Option<(Instant, String)> {
        let lanes = self.lanes.iter().skip(1).zip(&self.layers);
        let due = lanes.filter_map(|(lane, layer)| {
            let every = Duration::from_secs(layer.every?.into());
            let is_still = lane.on.is_some() && lane.coming.is_none();
            is_still.then(|| (lane.since + every, lane.key.clone()))
        });
        due.min()
    }

    fn go_on(&mut self, layer: &str) {
        let Some(lane) = self.lane(layer) else {
            return;
        };
        lane.since = Instant::now();
        let Some(on) = lane.on.clone() else {
            return;
        };
        let next = self.next(layer, Some(&on.key));
        if let Some(next) = next.filter(|next| *next != on.key)
            && let Err(why) = self.start(&next, on.day, false)
        {
            warn!(next, ?why, "the next scene does not come");
        }
    }

    /// The wall is this show's from now on.
    fn take(&mut self) -> Result<(), Failed<Code>> {
        if self.has_wall {
            return Ok(());
        }
        let goes_on = self.common.shows.take(&self.key, &self.stage);
        let goes_on = goes_on.map_err(failed)?;
        self.has_wall = true;
        self.power = self.store.power();
        match self.power {
            PowerState::On if goes_on => self.begin(Begin::Over),
            PowerState::On => self.begin(Begin::On),
            PowerState::Off => Ok(()),
        }
    }

    /// Looks who has the wall. With another show on it all connections end: those that only asked for the
    /// wall come again at that one.
    fn look_at_wall(&mut self) {
        let has_wall = self.all.borrow_and_update().wall == self.key;
        if has_wall || !self.has_wall {
            return;
        }
        info!(show = self.key, "the wall is not its any more");
        if self.keep_at.is_some() {
            self.keep();
        }
        self.has_wall = false;
        self.heard = nothing();
        self.renamed.clear();
        self.changes = broadcast::Sender::new(WAITING);
    }

    /// Whether what is done here is seen on the wall.
    fn draws(&self) -> bool {
        self.has_wall && self.power == PowerState::On
    }

    /// Takes over the layers that there are in the files. What is in one that goes, goes too.
    fn arrange(&mut self) {
        let book = self.store.now();
        if self.layers == book.layers {
            return;
        }
        self.layers.clone_from(&book.layers);
        let mut old = self.lanes.split_off(1);
        for Layer { key, .. } in &self.layers {
            let was = old.iter().position(|lane| lane.key == *key);
            let was = was.map(|at| old.swap_remove(at));
            self.lanes
                .push(was.unwrap_or_else(|| Lane::new(key.clone())));
        }
        let kept = &mut self.kept.layers;
        kept.retain(|key, _| book.layers.iter().any(|layer| layer.key == *key));
        if self.draws()
            && let Err(why) = self.order(Order::Layers(self.layers.clone()))
        {
            warn!(?why, "the layers are as they were");
        }
    }

    fn lane(&mut self, key: &str) -> Option<&mut Lane> {
        self.lanes.iter_mut().find(|lane| lane.key == key)
    }

    /// The layer that somebody named.
    fn named(&mut self, key: &str) -> Result<&mut Lane, Failed<Code>> {
        let what = || Failed::new(Code::NotFound, format!("there is no layer {key:?}"));
        self.lane(key).ok_or_else(what)
    }

    /// Writes down what has to be on the wall after a restart.
    fn keep(&mut self) {
        self.keep_at = None;
        if let Err(why) = block_in_place(|| self.store.keep(&self.kept)) {
            warn!(%why, "after a restart the wall will not be as it is now");
        }
    }

    /// Another stage counts at once. With other outputs all is opened anew. What is `renamed` there the
    /// scene that is on knows by its new name.
    fn stand(&mut self, stage: &Arc<Layout>, renamed: BTreeMap<String, String>) {
        let last = std::mem::replace(&mut self.stage, stage.clone());
        for on in self.lanes.iter_mut().filter_map(|lane| lane.on.as_mut()) {
            Arc::make_mut(on).scene.rename_places(&renamed);
        }
        if !self.draws() {
            return;
        }
        let told = if last.goes_on_as(stage) {
            self.renamed.push_back(renamed.clone());
            self.order(Order::Stand(stage.clone(), renamed))
        } else {
            self.order(Order::Off)
                .and_then(|()| self.begin(Begin::Again))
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
        self.common.shows.order(&self.key, order)
    }

    pub async fn run(mut self, mut requests: mpsc::Receiver<Request<Wall>>) {
        let mut changed = self.store.changes();
        loop {
            let keep = until(self.keep_at);
            let due = self.due();
            let (at, layer) = due.unzip();
            tokio::select! {
                Some(request) = requests.recv() => self.answer(request),
                Ok(()) = changed.changed() => self.look_up(),
                Ok(()) = self.all.changed() => self.look_up(),
                Ok(()) = self.common.films.changed() => self.look_up(),
                Ok(()) = self.common.silent.changed() => self.look_up(),
                Ok(()) = self.common.is_on.changed() => self.look_up(),
                Some(news) = self.heard.recv() => self.hear(news),
                () = keep => self.keep(),
                () = until(at) => self.go_on(&layer.unwrap_or_default()),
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
        self.look_at_wall();
        let was = self.power;
        match command {
            Command::Start { .. }
            | Command::Again {}
            | Command::Test { .. }
            | Command::Clear { .. }
            | Command::Fade { .. }
            | Command::Turn { .. }
                if !self.has_wall =>
            {
                Err(Failed::new(Code::NoWall, "another show has the wall"))
            }
            Command::Take {} => self.take(),
            Command::NewShow { key, name, copy } => {
                let give = |to: &Path| self.store.give(to, copy);
                let made = self.common.shows.make(&key, &name, give);
                made.map_err(failed)
            }
            Command::NameShow { key, name } => self.common.shows.name(&key, &name).map_err(failed),
            Command::PutAway { key, away } => {
                self.common.shows.put_away(&key, away).map_err(failed)
            }
            Command::NotesRead {} => self.store.notes_read().map_err(failed),
            Command::Turn { on } => {
                let to = if on { PowerState::On } else { PowerState::Off };
                self.store.turn(to).map_err(failed)?;
                info!(to = to.name(), was = was.name(), "turned");
                self.power = to;
                match (was, to) {
                    (PowerState::Off, PowerState::On) => self.begin(Begin::On),
                    (PowerState::On, PowerState::Off) => self.order(Order::Off),
                    _ => Ok(()),
                }
            }
            Command::Start { .. }
            | Command::Again {}
            | Command::Test { .. }
            | Command::Clear { .. }
            | Command::Fade { .. }
                if was == PowerState::Off =>
            {
                Err(Failed::new(Code::Off, "the wall is off"))
            }
            Command::Test { on } => self.test(on),
            Command::Start { scene, day } => {
                let day = day.unwrap_or_else(|| self.store.now().days.next((self.common.today)()));
                self.start(&scene, day, false)
            }
            Command::Again {} => self.again(),
            Command::Clear { layer, time } => {
                let time = time.map(in_time).transpose()?;
                self.named(&layer)?.coming = None;
                self.order(Order::Clear(layer, time))
            }
            Command::Fade {
                layer,
                element,
                to,
                time,
            } => {
                let time = in_time(time)?;
                if !(0.0..=1.0).contains(&to) {
                    return Err(Failed::new(Code::BadRequest, "a fader goes from 0 to 1"));
                }
                let lane = self.named(&layer)?;
                if let Some(name) = &element {
                    let on = lane.on.as_ref();
                    let mut elements = on.into_iter().flat_map(|on| &on.scene.elements);
                    if !elements.any(|one| one.name == *name) {
                        let what = format!("nothing on the wall is called {name:?}");
                        return Err(Failed::new(Code::NotFound, what));
                    }
                }
                self.order(Order::Fade(Fade {
                    layer,
                    element,
                    to,
                    time,
                }))
            }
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

    /// Puts on the wall what is other now than when it came, and all of it when nothing is: a film that was
    /// missing may be there now.
    fn again(&mut self) -> Result<(), Failed<Code>> {
        let book = self.store.now();
        let on = self.lanes.iter().filter_map(|lane| lane.on.clone());
        let on: Vec<Arc<Started>> = on.collect();
        let behind = on.iter().filter(|on| is_behind(&book, on)).count();
        for on in &on {
            if behind == 0 || is_behind(&book, on) {
                self.start(&on.key, on.day, false)?;
            }
        }
        match on.is_empty() {
            true => Err(Failed::new(Code::NotFound, "no scene is on the wall")),
            false => Ok(()),
        }
    }

    /// Without the scene that is on the wall, or comes, it would be dark after the next start.
    fn leaves_the_wall(&self, by: &wall_core::Change) -> Result<(), Failed<Code>> {
        let book = self.store.now();
        let is_there = |key: &&String| self.lanes.iter().any(|lane| lane.has(key));
        if let Some(layers) = &by.layers {
            let stay = layers.to.as_deref().unwrap_or_default();
            let goes = |lane: &&Lane| {
                let is_used = lane.on.is_some() || lane.coming.is_some();
                is_used && !lane.key.is_empty() && !stay.iter().any(|one| one.key == lane.key)
            };
            if let Some(lane) = self.lanes.iter().find(goes) {
                let name = book.layers.iter().find(|one| one.key == lane.key);
                let name = name.map_or(&lane.key, |one| &one.name);
                return Err(Failed::new(
                    Code::Unfit,
                    format!("vo vrstve „{name}“ je na stene scéna, tak sa nedá odstrániť"),
                ));
            }
            // It would be gone from the panels at once, or be there.
            let turns = |lane: &&Lane| {
                let is_used = lane.on.is_some() || lane.coming.is_some();
                let of = |all: &[Layer]| {
                    let it = all.iter().find(|one| one.key == lane.key);
                    it.map(|one| one.aside)
                };
                is_used && of(&book.layers) != of(stay)
            };
            if let Some(lane) = self.lanes.iter().find(turns) {
                let name = stay.iter().find(|one| one.key == lane.key);
                let name = name.map_or(&lane.key, |one| &one.name);
                let what = "je na stene scéna, tak sa nedá zmeniť, či ju vidno na paneloch";
                return Err(Failed::new(
                    Code::Unfit,
                    format!("vo vrstve „{name}“ {what}"),
                ));
            }
        }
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

    /// Shows over everything which panel is which, or no more.
    fn test(&mut self, on: bool) -> Result<(), Failed<Code>> {
        if !on {
            return self.order(Order::NoPanels);
        }
        let book = self.store.now();
        let (scene, look) = (self.stage).pattern(book.fonts.first().map_or("", String::as_str));
        self.order(Order::Panels(Box::new((scene, Arc::new(look)))))
    }

    fn start(&mut self, key: &str, day: Day, at_once: bool) -> Result<(), Failed<Code>> {
        let started = prepared(&self.store.now(), key, day)
            .ok_or_else(|| Failed::new(Code::NotFound, format!("there is no scene {key:?}")))?;
        // It is in one layer only, also when that was changed since it came.
        let others = self.lanes.iter_mut();
        let others = others.filter(|lane| lane.key != started.layer && lane.has(key));
        let others = others.map(|lane| {
            lane.coming = None;
            lane.key.clone()
        });
        for layer in others.collect::<Vec<_>>() {
            self.order(Order::Clear(layer, None))?;
        }
        if let Some(lane) = self.lane(&started.layer) {
            lane.coming = Some(key.into());
        }
        self.order(Order::Scene(Arc::new(started), at_once))
    }

    fn hear(&mut self, news: News) {
        match news {
            News::Panels(is_test) => self.state.is_test = is_test,
            News::Stood => drop(self.renamed.pop_front()),
            News::On(mut started) => {
                for names in &self.renamed {
                    Arc::make_mut(&mut started).scene.rename_places(names);
                }
                // The layer may have gone meanwhile.
                let Some(lane) = self.lane(&started.layer) else {
                    return;
                };
                lane.coming.take_if(|key| *key == started.key);
                lane.faded.clear();
                if lane.on.as_ref().is_none_or(|on| on.key != started.key) {
                    lane.since = Instant::now();
                }
                lane.on = Some(started.clone());
                let last = self.kept.of(&started.layer);
                (last.scene, last.day) = (Some(started.key.clone()), Some(started.day));
                self.keep();
            }
            News::Cleared(layer) => {
                let Some(lane) = self.lane(&layer) else {
                    return;
                };
                lane.on = None;
                lane.faded.clear();
                let last = self.kept.of(&layer);
                (last.scene, last.day) = (None, None);
                self.keep();
            }
            News::Faded(Fade {
                layer, element, to, ..
            }) => {
                let Some(lane) = self.lane(&layer) else {
                    return;
                };
                match element {
                    Some(element) => drop(lane.faded.insert(element, to)),
                    None => {
                        lane.share = to;
                        self.kept.of(&layer).share = to;
                        self.keep_at.get_or_insert(Instant::now() + PULLING);
                    }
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
        self.look_at_wall();
        let all = self.common.shows.now();
        self.state.wall.clone_from(&all.wall);
        self.state.shows.clone_from(&all.shows);
        let book = self.store.now();
        if book.stage != self.stage {
            self.stand(&book.stage, BTreeMap::new());
        }
        self.arrange();
        // At the start and while it is turned on it is not on yet, but it is not off either.
        let is_on = *self.common.is_on.borrow_and_update();
        self.state.is_off = self.has_wall && self.power == PowerState::Off && !is_on;
        if self.state.is_off || !self.has_wall {
            for lane in &mut self.lanes {
                (lane.on, lane.coming) = (None, None);
                lane.faded.clear();
            }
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
        self.state.notes.clone_from(&book.notes);
        self.state.fonts.clone_from(&book.fonts);
        self.state.pictures = book.sources.pictures.keys().cloned().collect();
        let arriving = self.common.films.borrow_and_update();
        self.state.arriving = arriving.iter().map(|one| one.told.clone()).collect();
        drop(arriving);
        let files = book.troubles.iter().map(|trouble| Trouble {
            place: trouble.file.clone(),
            what: trouble.what.clone(),
        });
        let silent = self.common.silent.borrow_and_update();
        let silent_here = silent.iter().filter(|_| self.has_wall);
        let lines = silent_here.map(|program| Trouble {
            place: program.name().into(),
            what: "neodpovedá, na stene ostáva, čo povedal naposledy".into(),
        });
        let found = self.found.iter().cloned();
        self.state.troubles = files.chain(lines).chain(found).collect();
        drop(silent);
        let made = [Layer::default()];
        let made = made.iter().chain(&book.layers);
        let layers = self.lanes.iter().zip(made).map(|(lane, layer)| Playing {
            key: lane.key.clone(),
            name: layer.name.clone(),
            aside: layer.aside,
            apart: layer.apart,
            begins: layer.begins,
            every: layer.every,
            on: lane.on.as_ref().map(|on| On {
                scene: on.key.clone(),
                day: on.day,
                is_behind: is_behind(&book, on),
            }),
            coming: lane.coming.clone(),
            share: lane.share,
            faded: lane.faded.clone(),
        });
        self.state.layers = layers.collect();
        let first = &self.state.layers[0];
        (self.state.on, self.state.coming) = (first.on.clone(), first.coming.clone());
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

async fn until(at: Option<Instant>) {
    match at {
        Some(at) => sleep_until(at).await,
        None => std::future::pending().await,
    }
}

/// Of a drawing that is somebody else's.
fn nothing() -> mpsc::UnboundedReceiver<News> {
    mpsc::unbounded_channel().1
}

/// A scene with what was prepared for the day.
pub fn prepared(book: &Book, key: &str, day: Day) -> Option<Started> {
    let scene = book.scenes.get(key)?;
    Some(Started {
        key: key.into(),
        layer: Layer::of(&book.layers, scene).into(),
        day,
        scene: book.days.resolve(day, key, scene),
        look: Arc::new(book.look.clone()),
    })
}

/// A scene would be another one now. One that was taken away stays on the wall as it is.
fn is_behind(book: &Book, on: &Started) -> bool {
    prepared(book, &on.key, on.day).is_some_and(|now| !is_same(on, &now))
}

/// Nobody would see a difference on the wall.
fn is_same(on: &Started, now: &Started) -> bool {
    let (ones, others) = (&on.scene.elements, &now.scene.elements);
    let mut both = ones.iter().zip(others);
    (on.layer == now.layer && ones.len() == others.len())
        && both
            .all(|(one, other)| one.name == other.name && is_alike(one, &on.look, other, &now.look))
}

/// A time in which something can go, in seconds.
fn in_time(time: f32) -> Result<f32, Failed<Code>> {
    match (0.0..=LONGEST).contains(&time) {
        true => Ok(time),
        false => Err(Failed::new(
            Code::BadRequest,
            format!("it takes 0 to {LONGEST} seconds"),
        )),
    }
}

/// The state without its number.
fn fields(state: &State) -> Map<String, Value> {
    let Ok(Value::Object(mut fields)) = serde_json::to_value(state) else {
        unreachable!("the state is an object");
    };
    fields.remove("rev");
    fields
}

pub fn failed(why: SaveError) -> Failed<Code> {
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
    use crate::shows::HALL;
    use std::fs;
    use std::sync::mpsc::channel;

    fn today() -> Day {
        "2027-01-03".parse().unwrap()
    }

    /// What has to be there as long as an owner is: its folder, and who tells it things.
    type Rest = (
        tempfile::TempDir,
        watch::Sender<Vec<crate::films::One>>,
        watch::Sender<BTreeSet<crate::lines::Program>>,
        watch::Sender<bool>,
    );

    /// The owner of a show with one scene, and what it orders of the drawing.
    fn owner() -> (Owner, std::sync::mpsc::Receiver<Order>, Rest) {
        let dir = tempfile::tempdir().unwrap();
        for name in ["scenes", "days", "media"] {
            fs::create_dir(dir.path().join(name)).unwrap();
        }
        let scene = "name = \"Logo\"\n[[element]]\nname = \"logo\"\ncolour = \"#ff0000\"\non = [\"vľavo\"]\n";
        fs::write(dir.path().join("scenes/logo.toml"), scene).unwrap();
        fs::write(dir.path().join("look.toml"), "").unwrap();
        let store = Arc::new(Store::open(dir.path()).unwrap());
        let (orders, ordered) = channel();
        let (told, films) = watch::channel(Vec::new());
        let (silence, silent) = watch::channel(BTreeSet::new());
        let (on, is_on) = watch::channel(true);
        let common = Common {
            shows: Arc::new(Shows::open(dir.path(), orders).unwrap()),
            films,
            silent,
            is_on,
            today,
        };
        let owner = Owner::new(HALL.into(), store, common);
        (owner, ordered, (dir, told, silence, on))
    }

    /// The scene comes on while somebody saves the stage with a panel that has another name: the drawing has
    /// told of the scene before it heard of the name, and that is heard here after the save.
    #[tokio::test(flavor = "multi_thread")]
    async fn review_a_scene_that_comes_on_during_a_save_knows_the_new_name_of_its_panel() {
        let (mut owner, ordered, _rest) = owner();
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
        let scene = &owner.lanes[0].on.as_ref().unwrap().scene;
        let on = (on.is_behind, scene.elements[0].on.clone());
        assert_eq!(on, (false, vec!["krídlo".to_owned()]));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_layer_goes_on_by_itself_from_what_is_on_and_not_while_something_comes() {
        let (mut owner, ordered, rest) = owner();
        let about = "[[layer]]\nkey = \"loga\"\nname = \"Logá\"\nevery = 5\n";
        fs::write(
            owner.store.folder("media").with_file_name("show.toml"),
            about,
        )
        .unwrap();
        let scene = "name = \"A\"\nlayer = \"loga\"\n[[element]]\nname = \"a\"\ncolour = \"#ff0000\"\non = [\"vľavo\"]\n";
        fs::write(rest.0.path().join("scenes/a.toml"), scene).unwrap();
        owner.store.look_again();
        owner.arrange();
        assert_eq!(owner.due(), None);
        owner.start("a", today(), false).unwrap();
        assert_eq!(owner.due(), None);
        let drawn = ordered.try_iter().find_map(|order| match order {
            Order::Scene(scene, _) => Some(scene),
            _ => None,
        });
        owner.hear(News::On(drawn.unwrap()));
        let since = owner.lanes[1].since;
        let next = (since + Duration::from_secs(5), "loga".to_owned());
        assert_eq!(owner.due(), Some(next));
        owner.start("a", today(), false).unwrap();
        assert_eq!(owner.due(), None);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_wall_that_is_off_hears_nothing_of_what_is_changed() {
        let (mut owner, ordered, _rest) = owner();
        let change = |owner: &mut Owner, layer: &str, panel: &str| {
            let about = format!("[[layer]]\nkey = \"{layer}\"\nname = \"{layer}\"\n");
            fs::write(
                owner.store.folder("media").with_file_name("show.toml"),
                about,
            )
            .unwrap();
            owner.store.look_again();
            ordered.try_iter().for_each(drop);
            owner.arrange();
            let mut stage = Layout::default();
            stage.panels[0].name = panel.into();
            owner.stand(&Arc::new(stage), BTreeMap::new());
            ordered.try_iter().count()
        };
        assert_eq!(change(&mut owner, "a", "a"), 2);
        owner.obey(Command::Turn { on: false }).unwrap();
        assert_eq!(change(&mut owner, "b", "b"), 0);
    }
}
