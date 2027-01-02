//! The shows: each has scenes, a stage and days of its own, and one of them has the wall.

use crate::draw::Order;
use crate::folder::Folder;
use crate::store::{SaveError, Store};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tokio::sync::watch;
use tracing::{info, warn};
use wall_api::{Code, Show};
use wall_core::{Layout, is_key};
use wstack_state::Failed;

/// The show that is there when nobody has made one. Its folder is the common one.
pub const HALL: &str = "sala";
const ITS_NAME: &str = "Sála";
const FILE: &str = "shows.toml";
const FOLDER: &str = "shows";
/// A show is made here, and gets its name when all of it is there.
const MADE: &str = "shows/.new";

/// As it is in the file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct All {
    /// The key of the one that has the wall.
    pub wall: String,
    /// That of the hall first.
    #[serde(rename = "show")]
    pub shows: Vec<Show>,
}

impl Default for All {
    fn default() -> All {
        All {
            wall: HALL.into(),
            shows: Vec::new(),
        }
    }
}

impl All {
    pub fn get(&self, key: &str) -> Option<&Show> {
        self.shows.iter().find(|one| one.key == key)
    }
}

/// The way to the drawing.
struct Drawing {
    /// None when the program ends.
    orders: Option<Sender<Order>>,
    /// The stage that is drawn, when it is on.
    stage: Option<Arc<Layout>>,
}

impl Drawing {
    fn order(&mut self, order: Order) -> Result<(), Failed<Code>> {
        let stage = match &order {
            Order::On(stage) | Order::Stand(stage, _) => Some(Some(stage.clone())),
            Order::Off => Some(None),
            _ => None,
        };
        let given = self.orders.as_ref().map(|orders| orders.send(order));
        if !given.is_some_and(|given| given.is_ok()) {
            return Err(Failed::new(Code::Unavailable, "nobody draws the wall"));
        }
        if let Some(stage) = stage {
            self.stage = stage;
        }
        Ok(())
    }
}

/// The one owner of which shows there are, and of which one the wall is.
pub struct Shows {
    folder: Folder,
    /// One at a time reads the list or writes it.
    at_work: Mutex<()>,
    all: watch::Sender<Arc<All>>,
    drawing: Mutex<Drawing>,
}

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

fn unfit(what: impl Into<String>) -> SaveError {
    SaveError::Unfit(what.into())
}

impl Shows {
    /// Those in the folder that all have together.
    pub fn open(dir: impl Into<PathBuf>, orders: Sender<Order>) -> io::Result<Shows> {
        let shows = Shows {
            folder: Folder::open(dir, &[FOLDER])?,
            at_work: Mutex::default(),
            all: watch::Sender::new(Arc::default()),
            drawing: Mutex::new(Drawing {
                orders: Some(orders),
                stage: None,
            }),
        };
        let mut all = shows.read(None);
        if all.wall != HALL && !shows.path(&all.wall).is_dir() {
            warn!(
                show = all.wall,
                "the show on the wall is not there any more"
            );
            all.wall = HALL.into();
            all.shows.retain(|one| shows.path(&one.key).is_dir());
        }
        info!(wall = all.wall, shows = ?all.shows, "the shows");
        shows.all.send_replace(Arc::new(all));
        Ok(shows)
    }

    pub fn now(&self) -> Arc<All> {
        self.all.borrow().clone()
    }

    pub fn watch(&self) -> watch::Receiver<Arc<All>> {
        self.all.subscribe()
    }

    /// What all shows have together is here too.
    pub fn store(&self, key: &str) -> io::Result<Store> {
        Store::of(&self.path(HALL), &self.path(key))
    }

    /// The folder of a show.
    fn path(&self, key: &str) -> PathBuf {
        match key {
            HALL => self.folder.path(""),
            key => self.folder.path(FOLDER).join(key),
        }
    }

    /// What is in the file and in the folder. One that somebody has put there by hand is called like its
    /// folder.
    fn read(&self, last: Option<&All>) -> All {
        let mut trouble = |file: &str, what: String| warn!(file, what, "the list of the shows");
        let all = self.folder.part(FILE, last, &mut trouble);
        let All { wall, shows } = all.unwrap_or_default();
        let wall = last.map_or(wall, |last| last.wall.clone());
        let hall = shows.iter().find(|one| one.key == HALL);
        let hall = hall.map_or(ITS_NAME, |hall| &hall.name);
        let mut all = All {
            wall,
            shows: vec![Show {
                key: HALL.into(),
                name: hall.into(),
                away: false,
            }],
        };
        for show in shows {
            let is_there = self.path(&show.key).is_dir() || show.key == all.wall;
            if is_key(&show.key) && is_there && all.get(&show.key).is_none() {
                all.shows.push(show);
            }
        }
        let found = fs::read_dir(self.folder.path(FOLDER));
        let found = found.inspect_err(|why| warn!(%why, "the folder of the shows"));
        let found = found.into_iter().flatten().filter_map(Result::ok);
        let found = found.filter(|one| one.path().is_dir());
        let mut keys: Vec<_> = found
            .filter_map(|one| one.file_name().into_string().ok())
            .filter(|key| is_key(key) && all.get(key).is_none())
            .collect();
        keys.sort();
        all.shows.extend(keys.into_iter().map(|key| Show {
            name: key.clone(),
            key,
            away: false,
        }));
        all
    }

    /// Takes over what somebody has changed by hand. The wall stays with the show that has it.
    pub fn look_again(&self) {
        let _at_work = lock(&self.at_work);
        let last = self.now();
        let all = self.read(Some(&last));
        if all != *last {
            info!(shows = ?all.shows, "other shows");
            self.all.send_replace(Arc::new(all));
        }
    }

    fn write(&self, all: All) -> Result<(), SaveError> {
        let text = toml::to_string(&all).map_err(io::Error::other);
        text.and_then(|text| self.folder.write_over(FILE, &text))
            .map_err(|why| SaveError::File(FILE.into(), why))?;
        self.all.send_replace(Arc::new(all));
        Ok(())
    }

    /// Gives an order to the drawing, when this show has the wall.
    pub fn order(&self, key: &str, order: Order) -> Result<(), Failed<Code>> {
        let mut drawing = lock(&self.drawing);
        if self.all.borrow().wall != key {
            return Err(Failed::new(Code::NoWall, "another show has the wall"));
        }
        drawing.order(order)
    }

    /// Gives the wall to this show, which stands on this stage. Says whether that is the stage which is
    /// drawn: then the drawing goes on, and otherwise it has ended.
    pub fn take(&self, key: &str, stage: &Layout) -> Result<bool, SaveError> {
        let _at_work = lock(&self.at_work);
        // From here on nobody else gives orders.
        let mut drawing = lock(&self.drawing);
        let last = self.now();
        let mut all = All::clone(&last);
        all.wall = key.into();
        for show in all.shows.iter_mut().filter(|one| one.key == key) {
            show.away = false;
        }
        self.write(all)?;
        let goes_on = drawing.stage.as_deref() == Some(stage);
        info!(show = key, before = last.wall, goes_on, "has the wall");
        if !goes_on && let Err(why) = drawing.order(Order::Off) {
            warn!(?why, "the show before is not off");
        }
        Ok(goes_on)
    }

    /// Makes another show. `give` puts into its folder what it begins with.
    pub fn make(
        &self,
        key: &str,
        name: &str,
        give: impl FnOnce(&Path) -> io::Result<()>,
    ) -> Result<(), SaveError> {
        let _at_work = lock(&self.at_work);
        let mut all = All::clone(&self.now());
        if !is_key(key) {
            return Err(unfit(format!("predstavenie nemôže mať kľúč „{key}“")));
        }
        let (name, path) = (fitting(&all, key, name)?, self.path(key));
        if all.get(key).is_some() || path.exists() {
            return Err(unfit(format!("predstavenie s kľúčom „{key}“ už je")));
        }
        let made = self.folder.path(MADE);
        let make = || {
            // When the program ended while it made one, this is left of it.
            if made.exists() {
                fs::remove_dir_all(&made)?;
            }
            fs::create_dir(&made)?;
            give(&made)?;
            fs::rename(&made, &path)
        };
        make().map_err(|why| SaveError::File(format!("{FOLDER}/{key}"), why))?;
        info!(key, name, "a new show");
        all.shows.push(Show {
            key: key.into(),
            name,
            away: false,
        });
        self.write(all)
    }

    /// Changes what the list says of a show.
    fn change(
        &self,
        key: &str,
        by: impl FnOnce(&All, &mut Show) -> Result<(), SaveError>,
    ) -> Result<(), SaveError> {
        let _at_work = lock(&self.at_work);
        let last = self.now();
        let mut all = All::clone(&last);
        let show = all.shows.iter_mut().find(|one| one.key == key);
        let show = show.ok_or_else(|| SaveError::Nothing(format!("there is no show {key:?}")))?;
        by(&last, show)?;
        if all == *last {
            return Ok(());
        }
        info!(show = ?all.get(key), "changed by people");
        self.write(all)
    }

    pub fn name(&self, key: &str, name: &str) -> Result<(), SaveError> {
        self.change(key, |all, show| {
            show.name = fitting(all, key, name)?;
            Ok(())
        })
    }

    pub fn put_away(&self, key: &str, away: bool) -> Result<(), SaveError> {
        self.change(key, |all, show| {
            if away && key == all.wall {
                let what = format!("predstavenie „{}“ je na stene", show.name);
                return Err(unfit(format!("{what}, tak sa nedá odložiť")));
            }
            if away && key == HALL {
                return Err(unfit("predstavenie sály sa odložiť nedá"));
            }
            show.away = away;
            Ok(())
        })
    }

    /// Nobody orders anything any more, and with that the drawing ends.
    pub fn end(&self) {
        lock(&self.drawing).orders = None;
    }
}

/// The name as the show gets it: people have to know one from the other.
fn fitting(all: &All, key: &str, name: &str) -> Result<String, SaveError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(unfit("predstavenie nemá meno"));
    }
    let mut others = all.shows.iter().filter(|one| one.key != key);
    match others.find(|one| one.name.to_lowercase() == name.to_lowercase()) {
        Some(other) => Err(unfit(format!("predstavenie „{}“ už je", other.name))),
        None => Ok(name.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_show_without_its_folder_is_none_unless_it_has_the_wall() {
        let dir = tempfile::tempdir().unwrap();
        let text = |wall: &str| {
            let show = |key| format!("[[show]]\nkey = \"{key}\"\nname = \"{key}\"\n");
            let shows = ["tu", "prec", "stena"].map(show).concat();
            format!("wall = \"{wall}\"\n{shows}")
        };
        for folder in ["tu", "rukou"] {
            fs::create_dir_all(dir.path().join(FOLDER).join(folder)).unwrap();
        }
        fs::create_dir_all(dir.path().join(FOLDER).join("stena")).unwrap();
        fs::write(dir.path().join(FILE), text("stena")).unwrap();
        let shows = Shows::open(dir.path(), std::sync::mpsc::channel().0).unwrap();
        let keys = |all: &All| {
            all.shows
                .iter()
                .map(|one| one.key.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(keys(&shows.now()), [HALL, "tu", "stena", "rukou"]);
        // While it is on the wall nobody loses it.
        fs::remove_dir(dir.path().join(FOLDER).join("stena")).unwrap();
        shows.look_again();
        assert_eq!(keys(&shows.now()), [HALL, "tu", "stena", "rukou"]);
    }

    /// The drawing goes on only when it stands on the stage of the show that gets the wall.
    #[test]
    fn the_stage_that_is_drawn_is_known_by_what_was_ordered() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join(FOLDER).join("tu")).unwrap();
        let (orders, ordered) = std::sync::mpsc::channel();
        let shows = Shows::open(dir.path(), orders).unwrap();
        let hall = Layout::default();
        let small = Layout::plain([100.0, 50.0]);
        let take = |key: &str, stage: &Layout| {
            let goes_on = shows.take(key, stage).unwrap();
            (goes_on, ordered.try_iter().count())
        };
        // Nothing is drawn yet.
        assert_eq!(take("tu", &hall), (false, 1));
        let order = |order: Order| {
            shows.order("tu", order).unwrap();
            ordered.try_iter().for_each(drop);
        };
        order(Order::On(Arc::new(hall.clone())));
        assert_eq!(take("tu", &hall), (true, 0));
        assert_eq!(take("tu", &small), (false, 1));
        order(Order::Stand(Arc::new(small.clone()), Default::default()));
        // What is no stage changes nothing about it.
        order(Order::Layers(Vec::new()));
        assert_eq!(take("tu", &small), (true, 0));
        order(Order::Off);
        assert_eq!(take("tu", &small), (false, 1));
    }
}
