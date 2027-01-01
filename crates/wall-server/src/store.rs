//! The files of the wall: its look, its scenes, and what is prepared for each day.
//!
//! People may change them by hand as well. A file that cannot be read never takes anything off the
//! wall: the last good one counts until it is right again. Every save keeps the file before it.

use crate::sources::Sources;
use rig_service::{PowerState, state_from_json, state_json};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::watch;
use tracing::{info, warn};
use wall_core::{
    Change, Day, Days, Layer, Layout, Look, Prepared, Scene, Show, Source, Style, in_order, is_key,
};

/// So many old versions of each file are kept.
const KEPT: usize = 30;
/// So many names are tried for an old version.
const TRIES: usize = 1000;
/// The look as it came with the program, and beside it the styles that people changed on the page: so a
/// new version can bring another look, and theirs stays.
const LOOK: &str = "look.toml";
const STYLES: &str = "styles.toml";
/// What is in the file of a scene that somebody has taken away. Without a file the next version of the
/// program would bring the scene again.
const AWAY: &str = "# Túto scénu niekto zmazal. Jej posledná podoba je v priečinku old.\n";
const STAGE: &str = "stage.toml";
const SHOW: &str = "show.toml";
const NOW: &str = "now.toml";
const SOURCES: &str = "sources.toml";
const POWER: &str = "power.json";
const FOLDERS: [&str; 6] = ["scenes", "days", "media", "fonts", "old", "new"];
const MEDIA: [&str; 4] = ["mov", "png", "jpg", "jpeg"];
const FONTS: [&str; 2] = ["ttf", "otf"];

/// All that lies in the folder.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Book {
    /// What is played on. The wall of the hall when there is no file.
    pub stage: Arc<Layout>,
    /// As it counts: with the styles that people changed.
    pub look: Look,
    pub came: Look,
    pub changed: BTreeMap<String, Left>,
    /// From back to front.
    pub layers: Vec<Layer>,
    /// By the name of their file, without its end.
    pub scenes: BTreeMap<String, Scene>,
    pub days: Days,
    /// The films and stills that can be shown.
    pub media: Vec<String>,
    /// The files of letters.
    pub fonts: Vec<String>,
    /// Where the other programs are.
    pub sources: Sources,
    /// What is wrong with the files now.
    pub troubles: Vec<Trouble>,
}

/// What a show has beside its scenes.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
struct About {
    #[serde(rename = "layer")]
    layers: Vec<Layer>,
}

/// What people left of a style: another one, or nothing, which is an empty table.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "toml::Table")]
pub struct Left(#[serde(serialize_with = "or_empty")] Option<Style>);

impl TryFrom<toml::Table> for Left {
    type Error = toml::de::Error;

    fn try_from(table: toml::Table) -> Result<Left, toml::de::Error> {
        let has_some = !table.is_empty();
        Ok(Left(has_some.then(|| table.try_into()).transpose()?))
    }
}

fn or_empty<S: serde::Serializer>(style: &Option<Style>, to: S) -> Result<S::Ok, S::Error> {
    match style {
        Some(style) => style.serialize(to),
        None => toml::Table::new().serialize(to),
    }
}

/// A stage that can be drawn. One in which something cannot be is no better than a broken file.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "Layout")]
struct Fitting(Layout);

impl TryFrom<Layout> for Fitting {
    type Error = SaveError;

    fn try_from(layout: Layout) -> Result<Fitting, SaveError> {
        let wrong = layout.check();
        if wrong.is_empty() {
            return Ok(Fitting(layout));
        }
        let wrong: Vec<String> = wrong.iter().map(ToString::to_string).collect();
        Err(SaveError::Unfit(wrong.join("; ")))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trouble {
    /// Beginning at the folder of the wall.
    pub file: String,
    pub what: String,
}

impl Book {
    /// Whether people can prepare this element of a scene, and with this value.
    pub fn allows(&self, scene: &str, element: &str, value: &str) -> Result<(), SaveError> {
        let nothing = |what| Err(SaveError::Nothing(what));
        let Some(of) = self.scenes.get(scene) else {
            return nothing(format!("there is no scene {scene:?}"));
        };
        let mut elements = of.elements.iter().filter(|one| one.prepared);
        let Some(is) = elements.find(|one| one.name == element) else {
            let what = format!("nothing of {scene:?} that is called {element:?} can be chosen");
            return nothing(what);
        };
        if matches!(is.source, Source::File(_)) && !self.media.iter().any(|file| file == value) {
            return nothing(format!("there is no film {value:?}"));
        }
        Ok(())
    }

    fn show(&self) -> Show {
        Show {
            scenes: self.scenes.clone(),
            look: self.look.clone(),
            layers: self.layers.clone(),
        }
    }

    /// What is wrong now and was not before.
    pub fn news(&self, last: &Book) -> impl Iterator<Item = &Trouble> {
        let is_new = |one: &&Trouble| !last.troubles.contains(one);
        self.troubles.iter().filter(is_new)
    }

    /// The scenes as they come in a service.
    pub fn in_order(&self) -> impl Iterator<Item = (&str, &Scene)> {
        in_order(&self.scenes).into_iter()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    /// Something else is there than what the writer saw.
    #[error("somebody has changed it meanwhile to {0:?}")]
    Changed(String),
    /// The same of a scene or a style, which is called so.
    #[error("somebody has changed it meanwhile: {0:?}")]
    Behind(String),
    #[error("{0}")]
    Nothing(String),
    /// In Slovak, for people.
    #[error("{0}")]
    Unfit(String),
    #[error("the file {0} could not be saved: {1}")]
    File(String, io::Error),
}

/// What was on the wall last. After a restart it is there again.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Kept {
    /// Of the scenes that are in no layer.
    #[serde(flatten)]
    pub first: Last,
    #[serde(default, rename = "layer", skip_serializing_if = "BTreeMap::is_empty")]
    pub layers: BTreeMap<String, Last>,
}

/// What was in a layer last.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Last {
    /// None when somebody took it off the wall.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scene: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub day: Option<Day>,
    /// Where the fader of the layer was.
    pub share: f32,
}

impl Default for Last {
    fn default() -> Last {
        Last {
            scene: None,
            day: None,
            share: 1.0,
        }
    }
}

impl Kept {
    /// Of the layer with this key.
    pub fn of(&mut self, layer: &str) -> &mut Last {
        match layer {
            "" => &mut self.first,
            key => self.layers.entry(key.into()).or_default(),
        }
    }
}

pub struct Store {
    dir: PathBuf,
    /// One at a time reads the folder or writes into it.
    at_work: Mutex<()>,
    book: watch::Sender<Arc<Book>>,
}

impl Store {
    /// Where a kind of files lies, such as `media`.
    pub fn folder(&self, kind: &str) -> PathBuf {
        self.dir.join(kind)
    }

    /// Reads the folder. What is missing in it is made.
    pub fn open(dir: impl Into<PathBuf>) -> io::Result<Store> {
        let dir = dir.into();
        for folder in FOLDERS {
            fs::create_dir_all(dir.join(folder))?;
        }
        let store = Store {
            dir,
            at_work: Mutex::new(()),
            book: watch::Sender::new(Arc::default()),
        };
        store.look_again();
        Ok(store)
    }

    pub fn now(&self) -> Arc<Book> {
        self.book.borrow().clone()
    }

    /// Tells of every change, from here or by hand.
    pub fn changes(&self) -> watch::Receiver<Arc<Book>> {
        self.book.subscribe()
    }

    /// Reads the folder again. It is small, so this can be done every two seconds.
    pub fn look_again(&self) {
        let _at_work = self.at_work.lock().unwrap_or_else(PoisonError::into_inner);
        self.read();
    }

    /// Chooses a film or a text for a day. `was` is what the writer saw there before: of that day, or of
    /// the last one before it.
    pub fn choose(
        &self,
        day: Day,
        scene: &str,
        element: &str,
        value: &str,
        was: Option<&str>,
    ) -> Result<(), SaveError> {
        let _at_work = self.at_work.lock().unwrap_or_else(PoisonError::into_inner);
        let book = self.now();
        book.allows(scene, element, value)?;
        let mut prepared = book.days.0.get(&day).cloned().unwrap_or_default();
        let of_scene = prepared.0.entry(scene.into()).or_default();
        if of_scene.get(element).is_some_and(|now| now == value) {
            return Ok(());
        }
        let now = book.days.chosen(day, scene, element).map(|now| now.value);
        if now != was {
            return Err(SaveError::Changed(now.unwrap_or_default().into()));
        }
        of_scene.insert(element.into(), value.into());
        info!(%day, scene, element, value, "chosen");
        self.write(&format!("days/{day}.toml"), &prepared)
    }

    /// Changes scenes and styles: all that is asked for, or nothing of it.
    pub fn change(&self, by: &Change) -> Result<(), SaveError> {
        let _at_work = self.at_work.lock().unwrap_or_else(PoisonError::into_inner);
        let book = self.now();
        let now = book.show();
        let show = now.with(by).map_err(SaveError::Behind)?;
        let strange = |key: &&String| !now.scenes.contains_key(*key) && !is_key(key);
        if let Some(key) = show.scenes.keys().find(strange) {
            let what = format!("scéna nemôže mať kľúč „{key}“");
            return Err(SaveError::Unfit(what));
        }
        if show.look.styles.keys().any(|name| name.trim().is_empty()) {
            return Err(SaveError::Unfit("štýl písma nemá meno".into()));
        }
        if let Some(wrong) = Layer::wrong(&show.layers) {
            return Err(SaveError::Unfit(wrong));
        }
        let wrong = show.worse(&now, &book.stage);
        if !wrong.is_empty() {
            let wrong = wrong.iter().map(|(key, wrong)| {
                let name = &show.scenes[*key].name;
                format!("scéna „{name}“: {wrong}")
            });
            return Err(SaveError::Unfit(wrong.collect::<Vec<_>>().join("; ")));
        }
        let made = self.made(&book, &show, by);
        let files = made.map_err(|why| SaveError::File("toml".into(), io::Error::other(why)))?;
        for (file, text) in &files {
            info!(file, text, "changed by people");
        }
        self.write_all(&files)?;
        self.read();
        Ok(())
    }

    /// The files of a book that are others with this show, and what is in them then.
    fn made(
        &self,
        book: &Book,
        show: &Show,
        by: &Change,
    ) -> Result<Vec<(String, String)>, toml::ser::Error> {
        let mut files = Vec::new();
        if show.layers != book.layers {
            let about = About {
                layers: show.layers.clone(),
            };
            files.push((SHOW.into(), toml::to_string(&about)?));
        }
        let mut changed = book.changed.clone();
        for name in by.styles.keys() {
            let style = show.look.styles.get(name);
            if book.came.styles.get(name) == style {
                changed.remove(name);
            } else {
                changed.insert(name.clone(), Left(style.cloned()));
            }
        }
        if changed != book.changed {
            files.push((STYLES.into(), toml::to_string(&changed)?));
        }
        let mut days = book.days.clone();
        // When the scene is so already, this was done before: once more would take the choices away.
        let is_new = |key: &str| show.scenes.get(key) != book.scenes.get(key);
        let renamed = by.renamed.iter().filter(|(key, _)| is_new(key));
        let renamed: BTreeSet<Day> = renamed
            .flat_map(|(key, names)| days.rename(key, names))
            .collect();
        // Before the scenes: when the program ends between them, the next try finds the choices all the same.
        for day in renamed {
            files.push((format!("days/{day}.toml"), toml::to_string(&days.0[&day])?));
        }
        for key in by.scenes.keys() {
            let text = match (show.scenes.get(key), book.scenes.get(key)) {
                (scene, was) if scene == was => continue,
                (Some(scene), _) => toml::to_string(scene)?,
                (None, _) => AWAY.into(),
            };
            files.push((format!("scenes/{key}.toml"), text));
        }
        Ok(files)
    }

    /// Another stage. `was` is how the writer saw it. What is called otherwise there is so in all scenes:
    /// `renamed` has the new names, each with the one before.
    pub fn stand(
        &self,
        stage: Layout,
        was: &Layout,
        renamed: &BTreeMap<String, String>,
    ) -> Result<(), SaveError> {
        let _at_work = self.at_work.lock().unwrap_or_else(PoisonError::into_inner);
        let book = self.now();
        let now = &book.stage;
        if **now == stage {
            return Ok(());
        }
        if **now != *was {
            return Err(SaveError::Changed(format!("{now:?}")));
        }
        let fitting = Fitting::try_from(stage)?;
        info!(stage = ?fitting.0, ?renamed, "another stage");
        let write = |file: String, text: Result<String, toml::ser::Error>| match text {
            Ok(text) => Ok((file, text)),
            Err(why) => Err(SaveError::File(file, io::Error::other(why))),
        };
        let mut files = Vec::new();
        for (key, scene) in &book.scenes {
            let mut new = scene.clone();
            new.rename_places(renamed);
            if new != *scene {
                files.push(write(format!("scenes/{key}.toml"), toml::to_string(&new))?);
            }
        }
        // The last one: as long as it is as before, this can be done once more.
        files.push(write(STAGE.into(), toml::to_string(&fitting))?);
        self.write_all(&files)?;
        self.read();
        Ok(())
    }

    pub fn kept(&self) -> Kept {
        let Ok(text) = fs::read_to_string(self.dir.join(NOW)) else {
            return Kept::default();
        };
        let kept = toml::from_str(&text);
        kept.inspect_err(|why| warn!(%why, "what was on the wall last cannot be read"))
            .unwrap_or_default()
    }

    pub fn keep(&self, kept: &Kept) -> Result<(), SaveError> {
        let _at_work = self.at_work.lock().unwrap_or_else(PoisonError::into_inner);
        let text = toml::to_string(kept).map_err(io::Error::other);
        text.and_then(|text| self.write_new(NOW, &text))
            .map_err(|why| SaveError::File(NOW.into(), why))
    }

    /// Whether the wall is to work. On, when nobody has turned it off.
    pub fn power(&self) -> PowerState {
        let Ok(text) = fs::read_to_string(self.dir.join(POWER)) else {
            return PowerState::On;
        };
        let state = state_from_json(&text);
        let state = state.inspect_err(|why| warn!(why, "whether the wall is off cannot be read"));
        state.unwrap_or_default()
    }

    pub fn turn(&self, to: PowerState) -> Result<(), SaveError> {
        let _at_work = self.at_work.lock().unwrap_or_else(PoisonError::into_inner);
        let written = self.write_new(POWER, &state_json(to));
        written.map_err(|why| SaveError::File(POWER.into(), why))
    }

    fn write(&self, file: &str, what: &impl serde::Serialize) -> Result<(), SaveError> {
        let text = toml::to_string(what).map_err(io::Error::other);
        text.and_then(|text| self.write_over(file, &text))
            .map_err(|why| SaveError::File(file.into(), why))?;
        self.read();
        Ok(())
    }

    /// When one of them cannot be written, those before it are as they were.
    fn write_all(&self, files: &[(String, String)]) -> Result<(), SaveError> {
        let mut done: Vec<(&String, Option<String>)> = Vec::new();
        for (file, text) in files {
            let was = fs::read_to_string(self.dir.join(file)).ok();
            if let Err(why) = self.write_over(file, text) {
                for (file, was) in done.into_iter().rev() {
                    let back = match was {
                        Some(was) => self.write_new(file, &was),
                        None => fs::remove_file(self.dir.join(file)),
                    };
                    if let Err(why) = back {
                        warn!(file, %why, "it stays changed, and what belongs to it is not");
                    }
                }
                self.read();
                return Err(SaveError::File(file.clone(), why));
            }
            done.push((file, was));
        }
        Ok(())
    }

    /// At no moment there is half a file.
    fn write_new(&self, file: &str, text: &str) -> io::Result<()> {
        let path = self.dir.join(file);
        let new = path.with_extension("new");
        let mut written = fs::File::create(&new)?;
        written.write_all(text.as_bytes())?;
        written.sync_all()?;
        drop(written);
        fs::rename(new, path)
    }

    /// What was there goes to the old ones.
    fn write_over(&self, file: &str, text: &str) -> io::Result<()> {
        let path = self.dir.join(file);
        if path.exists() {
            self.put_by(file, &fs::read(&path)?)?;
        }
        self.write_new(file, text)
    }

    /// Puts a version of a file to the old ones.
    fn put_by(&self, file: &str, version: &[u8]) -> io::Result<()> {
        let name = old_name(file);
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let now = now.map_or(0, |since| since.as_millis());
        // Two may be saved at the same moment.
        let names = (now..).map(|at| self.dir.join(format!("old/{name}{at:013}.toml")));
        let free = names.take(TRIES).find(|kept| !kept.exists());
        fs::write(free.ok_or(io::ErrorKind::AlreadyExists)?, version)?;
        let old = self.old(file)?;
        for too_old in &old[..old.len().saturating_sub(KEPT)] {
            fs::remove_file(too_old)?;
        }
        Ok(())
    }

    /// Somebody has broken a file by hand: after a restart only the old ones know how it was. This is
    /// asked as long as it is broken, and the version is put by once.
    fn rescue(&self, file: &str, good: &impl serde::Serialize) -> io::Result<()> {
        let good = toml::to_string(good).map_err(io::Error::other)?;
        let old = self.old(file)?;
        let is_there = old
            .last()
            .is_some_and(|last| fs::read_to_string(last).is_ok_and(|last| last == good));
        if is_there {
            return Ok(());
        }
        info!(file, "it is broken, and its last good version is put by");
        self.put_by(file, good.as_bytes())
    }

    /// The old versions of a file, the oldest first.
    fn old(&self, file: &str) -> io::Result<Vec<PathBuf>> {
        let begin = old_name(file);
        let mut old: Vec<_> = names(&self.dir.join("old"))?
            .into_iter()
            .filter(|name| name.starts_with(&begin))
            .collect();
        old.sort();
        Ok((old.iter().map(|name| self.dir.join("old").join(name))).collect())
    }

    /// Takes over what is in the folder, and tells of it when it is something else than before.
    fn read(&self) {
        let last = self.now();
        let mut troubles = Vec::new();
        let mut trouble = |file: &str, what: String| {
            troubles.push(Trouble {
                file: file.into(),
                what,
            });
        };
        // At the start there was none before.
        let came = (last.came != Look::default()).then_some(&last.came);
        let changed = (!last.changed.is_empty()).then_some(&last.changed);
        let sources = (last.sources != Sources::default()).then_some(&last.sources);
        let stage = Fitting(Layout::clone(&last.stage));
        let stage = (*last.stage != Layout::default()).then_some(&stage);
        let stage = self.part(STAGE, stage, &mut trouble);
        let mut book = Book {
            stage: stage.map_or_else(Arc::default, |Fitting(stage)| stage.into()),
            came: self.part(LOOK, came, &mut trouble).unwrap_or_default(),
            changed: (self.part(STYLES, changed, &mut trouble)).unwrap_or_default(),
            sources: (self.part(SOURCES, sources, &mut trouble)).unwrap_or_default(),
            ..Default::default()
        };
        book.look = book.came.clone();
        for (name, Left(style)) in &book.changed {
            match style {
                Some(style) => drop(book.look.styles.insert(name.clone(), style.clone())),
                None => drop(book.look.styles.remove(name)),
            }
        }
        let about = About {
            layers: last.layers.clone(),
        };
        let about = (about != About::default()).then_some(about);
        let is: About = (self.part(SHOW, about.as_ref(), &mut trouble)).unwrap_or_default();
        book.layers = match Layer::wrong(&is.layers) {
            None => is.layers,
            Some(wrong) => {
                trouble(SHOW, wrong);
                last.layers.clone()
            }
        };
        let show = Show {
            look: book.look.clone(),
            layers: book.layers.clone(),
            ..Show::default()
        };
        for (file, key) in self.files("scenes", &mut trouble) {
            if self.is_away(&file) {
                continue;
            }
            if let Some(scene) = self.part::<Scene>(&file, last.scenes.get(&key), &mut trouble) {
                for wrong in show.check(&scene, &book.stage) {
                    trouble(&file, wrong.to_string());
                }
                book.scenes.insert(key, scene);
            }
        }
        for (file, key) in self.files("days", &mut trouble) {
            let day: Day = match key.parse() {
                Ok(day) => day,
                Err(why) => {
                    trouble(&file, format!("{why}"));
                    continue;
                }
            };
            let prepared = self.part::<Prepared>(&file, last.days.0.get(&day), &mut trouble);
            book.days.0.extend(prepared.map(|prepared| (day, prepared)));
        }
        book.media = self.with_end("media", &MEDIA, &mut trouble);
        book.fonts = self.with_end("fonts", &FONTS, &mut trouble);
        book.troubles = troubles;
        if book == *last {
            return;
        }
        for new in book.news(&last) {
            warn!(file = new.file, what = new.what, "a file is wrong");
        }
        self.book.send_replace(Arc::new(book));
    }

    /// The files of a folder that end with one of these, in order.
    fn with_end(
        &self,
        folder: &str,
        ends: &[&str],
        trouble: &mut impl FnMut(&str, String),
    ) -> Vec<String> {
        let found = names(&self.dir.join(folder));
        let mut names = found.unwrap_or_else(|why| {
            trouble(folder, why.to_string());
            Vec::new()
        });
        names.retain(|name| {
            let end = Path::new(name).extension().unwrap_or_default();
            !name.starts_with('.') && ends.iter().any(|one| end.eq_ignore_ascii_case(one))
        });
        names.sort();
        names
    }

    /// The files of a folder, each with its name without the end.
    fn files(&self, folder: &str, trouble: &mut impl FnMut(&str, String)) -> Vec<(String, String)> {
        let names = self.with_end(folder, &["toml"], trouble);
        let keys = names.iter().filter_map(|name| name.strip_suffix(".toml"));
        keys.map(|key| (format!("{folder}/{key}.toml"), key.into()))
            .collect()
    }

    fn is_away(&self, file: &str) -> bool {
        let text = fs::read_to_string(self.dir.join(file));
        text.is_ok_and(|text| text == AWAY)
    }

    /// One file; when it is broken the last good one, and at the start the newest good one of the old.
    fn part<T: serde::de::DeserializeOwned + serde::Serialize + Clone>(
        &self,
        file: &str,
        last: Option<&T>,
        trouble: &mut impl FnMut(&str, String),
    ) -> Option<T> {
        let why = match fs::read_to_string(self.dir.join(file)) {
            Ok(text) => match toml::from_str(&text) {
                Ok(part) => return Some(part),
                Err(why) => why.to_string(),
            },
            Err(why) if why.kind() == io::ErrorKind::NotFound => return None,
            Err(why) => why.to_string(),
        };
        trouble(file, why);
        if let Some(Err(why)) = last.map(|last| self.rescue(file, last)) {
            warn!(file, %why, "its last good version is only in memory");
        }
        last.cloned().or_else(|| {
            let old = self.old(file).unwrap_or_default();
            let read = |path: &PathBuf| toml::from_str(&fs::read_to_string(path).ok()?).ok();
            old.iter().rev().find_map(read)
        })
    }
}

/// How the names of the old versions of a file begin.
fn old_name(file: &str) -> String {
    let name = file.strip_suffix("toml").unwrap_or(file);
    name.replace('/', "-")
}

fn names(folder: &Path) -> io::Result<Vec<String>> {
    fs::read_dir(folder)?
        .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
        .collect()
}
