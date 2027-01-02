//! The files of a show: its look, its scenes, and what is prepared for each day.

use crate::folder::Folder;
use crate::sources::Sources;
use rig_service::{PowerState, state_from_json, state_json};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use tokio::sync::watch;
use tracing::{info, warn};
use wall_core::{
    Change, Day, Days, Layer, Layout, Look, Prepared, Scene, Show, Source, Style, in_order, is_key,
};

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
/// Every show has these of its own, and the others all shows have together.
const OWN: [&str; 2] = ["scenes", "days"];
const COMMON: [&str; 3] = ["media", "fonts", "new"];
const MEDIA: [&str; 4] = ["mov", "png", "jpg", "jpeg"];
const FONTS: [&str; 2] = ["ttf", "otf"];

/// All that a show has.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Book {
    /// What is played on. The wall of the hall when there is no file.
    pub stage: Arc<Layout>,
    /// As it counts: with the styles that people changed.
    pub look: Look,
    pub came: Look,
    pub changed: BTreeMap<String, Left>,
    /// What of it is not as it was in another program, until somebody has read it.
    pub notes: Vec<String>,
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
    #[serde(skip_serializing_if = "Vec::is_empty")]
    notes: Vec<String>,
    #[serde(rename = "layer")]
    layers: Vec<Layer>,
}

/// A show that comes from another program.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Came {
    pub stage: Layout,
    /// They come to those that there are.
    pub styles: BTreeMap<String, Style>,
    pub layers: Vec<Layer>,
    pub scenes: BTreeMap<String, Scene>,
    /// What is not as it was there. In Slovak, for people.
    pub notes: Vec<String>,
}

impl Came {
    /// Writes it into the folder of a show that nobody has opened yet.
    pub fn write(self, to: &Path) -> io::Result<()> {
        fn write(file: PathBuf, what: &impl Serialize) -> io::Result<()> {
            fs::write(file, toml::to_string(what).map_err(io::Error::other)?)
        }
        let mut styles: BTreeMap<String, Left> = match fs::read_to_string(to.join(STYLES)) {
            Err(why) if why.kind() == io::ErrorKind::NotFound => BTreeMap::new(),
            text => toml::from_str(&text?).map_err(io::Error::other)?,
        };
        let new = self.styles.into_iter();
        styles.extend(new.map(|(name, style)| (name, Left(Some(style)))));
        write(to.join(STYLES), &styles)?;
        let fitting = Fitting::try_from(self.stage).map_err(io::Error::other)?;
        write(to.join(STAGE), &fitting)?;
        let about = About {
            notes: self.notes,
            layers: self.layers,
        };
        write(to.join(SHOW), &about)?;
        fs::create_dir_all(to.join("scenes"))?;
        for (key, scene) in &self.scenes {
            write(to.join(format!("scenes/{key}.toml")), scene)?;
        }
        Ok(())
    }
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
    own: Folder,
    /// Also the own one of the show of the hall.
    common: Folder,
    /// One at a time reads the folder or writes into it.
    at_work: Mutex<()>,
    book: watch::Sender<Arc<Book>>,
}

impl Store {
    /// Where a kind of files lies that all shows have together, such as `media`.
    pub fn folder(&self, kind: &str) -> PathBuf {
        self.common.path(kind)
    }

    /// Reads the show of the hall, in whose folder is also what all shows have together. What is missing
    /// there is made.
    pub fn open(dir: impl AsRef<Path>) -> io::Result<Store> {
        Store::of(dir.as_ref(), dir.as_ref())
    }

    /// Reads the show in the folder `own`.
    pub fn of(common: &Path, own: &Path) -> io::Result<Store> {
        let store = Store {
            own: Folder::open(own, &OWN)?,
            common: Folder::open(common, &COMMON)?,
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
        self.write_all(&files)
    }

    /// Takes the notes away: somebody has read them.
    pub fn notes_read(&self) -> Result<(), SaveError> {
        let _at_work = self.at_work.lock().unwrap_or_else(PoisonError::into_inner);
        let book = self.now();
        if book.notes.is_empty() {
            return Ok(());
        }
        info!(notes = ?book.notes, "read by people");
        let about = About {
            notes: Vec::new(),
            layers: book.layers.clone(),
        };
        self.write(SHOW, &about)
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
                notes: book.notes.clone(),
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
        self.write_all(&files)
    }

    /// Puts into another folder what a new show begins with: the look and the styles, and when it is to be a
    /// copy all but what was prepared for days and what was on the wall.
    pub fn give(&self, to: &Path, is_copy: bool) -> io::Result<()> {
        let _at_work = self.at_work.lock().unwrap_or_else(PoisonError::into_inner);
        let mut files = vec![LOOK.to_owned(), STYLES.into()];
        if is_copy {
            files.extend([STAGE.into(), SHOW.into()]);
            let scenes = self.own.files("scenes", &mut |_, _| {});
            files.extend(scenes.into_iter().map(|(file, _)| file));
            fs::create_dir_all(to.join("scenes"))?;
        }
        for file in files {
            let from = self.own.path(&file);
            if from.exists() && !self.is_away(&file) {
                fs::copy(from, to.join(file))?;
            }
        }
        Ok(())
    }

    pub fn kept(&self) -> Kept {
        let Ok(text) = fs::read_to_string(self.own.path(NOW)) else {
            return Kept::default();
        };
        let kept = toml::from_str(&text);
        kept.inspect_err(|why| warn!(%why, "what was on the wall last cannot be read"))
            .unwrap_or_default()
    }

    pub fn keep(&self, kept: &Kept) -> Result<(), SaveError> {
        let _at_work = self.at_work.lock().unwrap_or_else(PoisonError::into_inner);
        let text = toml::to_string(kept).map_err(io::Error::other);
        text.and_then(|text| self.own.write_new(NOW, &text))
            .map_err(|why| SaveError::File(NOW.into(), why))
    }

    /// Whether the wall is to work. On, when nobody has turned it off.
    pub fn power(&self) -> PowerState {
        let Ok(text) = fs::read_to_string(self.common.path(POWER)) else {
            return PowerState::On;
        };
        let state = state_from_json(&text);
        let state = state.inspect_err(|why| warn!(why, "whether the wall is off cannot be read"));
        state.unwrap_or_default()
    }

    pub fn turn(&self, to: PowerState) -> Result<(), SaveError> {
        let _at_work = self.at_work.lock().unwrap_or_else(PoisonError::into_inner);
        let written = self.common.write_new(POWER, &state_json(to));
        written.map_err(|why| SaveError::File(POWER.into(), why))
    }

    fn write(&self, file: &str, what: &impl serde::Serialize) -> Result<(), SaveError> {
        let text = toml::to_string(what).map_err(io::Error::other);
        text.and_then(|text| self.own.write_over(file, &text))
            .map_err(|why| SaveError::File(file.into(), why))?;
        self.read();
        Ok(())
    }

    fn write_all(&self, files: &[(String, String)]) -> Result<(), SaveError> {
        let written = self.own.write_all(files);
        self.read();
        written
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
        let stage = self.own.part(STAGE, stage, &mut trouble);
        let mut book = Book {
            stage: stage.map_or_else(Arc::default, |Fitting(stage)| stage.into()),
            came: self.own.part(LOOK, came, &mut trouble).unwrap_or_default(),
            changed: (self.own.part(STYLES, changed, &mut trouble)).unwrap_or_default(),
            sources: (self.common.part(SOURCES, sources, &mut trouble)).unwrap_or_default(),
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
            notes: last.notes.clone(),
            layers: last.layers.clone(),
        };
        let about = (about != About::default()).then_some(about);
        let is: About = (self.own.part(SHOW, about.as_ref(), &mut trouble)).unwrap_or_default();
        book.notes = is.notes;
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
        for (file, key) in self.own.files("scenes", &mut trouble) {
            if self.is_away(&file) {
                continue;
            }
            if let Some(scene) = self
                .own
                .part::<Scene>(&file, last.scenes.get(&key), &mut trouble)
            {
                for wrong in show.check(&scene, &book.stage) {
                    trouble(&file, wrong.to_string());
                }
                book.scenes.insert(key, scene);
            }
        }
        for (file, key) in self.own.files("days", &mut trouble) {
            let day: Day = match key.parse() {
                Ok(day) => day,
                Err(why) => {
                    trouble(&file, format!("{why}"));
                    continue;
                }
            };
            let prepared = self
                .own
                .part::<Prepared>(&file, last.days.0.get(&day), &mut trouble);
            book.days.0.extend(prepared.map(|prepared| (day, prepared)));
        }
        book.media = self.common.with_end("media", &MEDIA, &mut trouble);
        book.fonts = self.common.with_end("fonts", &FONTS, &mut trouble);
        book.troubles = troubles;
        if book == *last {
            return;
        }
        for new in book.news(&last) {
            warn!(file = new.file, what = new.what, "a file is wrong");
        }
        self.book.send_replace(Arc::new(book));
    }

    fn is_away(&self, file: &str) -> bool {
        let text = fs::read_to_string(self.own.path(file));
        text.is_ok_and(|text| text == AWAY)
    }
}
