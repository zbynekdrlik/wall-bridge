//! Shows that are made out of the decks which Resolume Arena has on this computer. Nothing of Arena is
//! changed by it: its files are only read, and its films are taken over as they are.

use crate::config;
use crate::films::Films;
use crate::shows::Shows;
use crate::store::{Came, SaveError, Store};
use crate::typefaces::{self, Typeface};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tracing::{info, warn};
use wall_api::{ArenaDeck, ArenaHas, FromArena};
use wall_arena::{ArenaError, Deck, Letters, Slices};
use wall_core::{Element, LARGEST, Layout, Output, Source, Style, Tone};

const COMPOSITIONS: (&str, &str) = ("Compositions", "avc");
const PRESETS: (&str, &str) = ("Presets/Advanced Output", "xml");
/// So many are named in a note.
const NAMED: usize = 6;

/// What a file of it is called, and why it cannot be used. For people.
fn unfit(file: &str, why: ArenaError) -> SaveError {
    SaveError::Unfit(format!("{file}: {why}"))
}

/// A stage of one panel that goes out as large as it is, or as large as an output can be.
fn one_screen(size: [f32; 2]) -> Layout {
    let scale = (LARGEST as f32 / size[0].max(size[1])).min(1.0);
    // A stream has an even number of points.
    let half = size.map(|side| (side * scale / 2.0).round() as u32);
    let mut stage = Layout::plain(size);
    stage.panels[0].name = "plocha".into();
    stage.outputs = vec![Output {
        name: "stena".into(),
        size: half.map(|half| 2 * half.max(1)),
        overview: true,
        tone: Tone::USUAL,
    }];
    stage
}

/// What the composition does with all of its picture is done by the outputs.
fn as_light(mut stage: Layout, [times, more]: [f32; 2]) -> Layout {
    for output in &mut stage.outputs {
        output.tone = output.tone.after(times, more);
    }
    stage
}

#[derive(Clone)]
pub struct Arena {
    /// None when nobody knows where it has its files.
    folder: Option<PathBuf>,
    /// Where its films lie when they are not where a composition says: below one of these, as they were on
    /// their disk.
    elsewhere: Vec<PathBuf>,
    shows: Arc<Shows>,
    films: Arc<Films>,
}

impl Arena {
    pub fn new(config: config::Arena, shows: Arc<Shows>, films: Arc<Films>) -> Arena {
        let usual = || {
            let home = PathBuf::from(std::env::var_os("USERPROFILE")?);
            Some(home.join("Documents/Resolume Arena"))
        };
        Arena {
            folder: config.folder.or_else(usual),
            elsewhere: config.films,
            shows,
            films,
        }
    }

    /// The names of files of a kind, in the order of the alphabet.
    fn names(&self, (kind, end): (&str, &str)) -> Result<Vec<String>, SaveError> {
        let Some(folder) = &self.folder else {
            return Ok(Vec::new());
        };
        let files = match fs::read_dir(folder.join(kind)) {
            Err(why) if why.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            files => files.map_err(|why| SaveError::File(kind.into(), why))?,
        };
        let name = |file: io::Result<fs::DirEntry>| {
            let path = file.ok()?.path();
            let is_it = path.extension()?.eq_ignore_ascii_case(end);
            let name = path.file_stem()?.to_str()?;
            is_it.then(|| name.to_owned())
        };
        let mut names: Vec<String> = files.filter_map(name).collect();
        names.sort_by_key(|name| name.to_lowercase());
        Ok(names)
    }

    /// The text of a file. Only one that is in the list: nobody gets to another folder by its name.
    fn text(&self, of: (&str, &str), name: &str) -> Result<String, SaveError> {
        let file = format!("{name}.{}", of.1);
        let names = self.names(of)?;
        let folder = self
            .folder
            .as_ref()
            .filter(|_| names.iter().any(|one| one == name));
        let folder =
            folder.ok_or_else(|| SaveError::Nothing(format!("there is no file {file:?}")))?;
        let text = fs::read_to_string(folder.join(of.0).join(&file));
        text.map_err(|why| SaveError::File(file, why))
    }

    pub fn has(&self) -> Result<ArenaHas, SaveError> {
        Ok(ArenaHas {
            compositions: self.names(COMPOSITIONS)?,
            presets: self.names(PRESETS)?,
        })
    }

    /// The decks of a composition, each with the preset that has most of the slices which it uses.
    pub fn decks(&self, composition: &str) -> Result<Vec<ArenaDeck>, SaveError> {
        let text = self.text(COMPOSITIONS, composition)?;
        let decks = wall_arena::decks(&text).map_err(|why| unfit(composition, why))?;
        let mut presets = Vec::new();
        for name in self.names(PRESETS)? {
            match Slices::read(&self.text(PRESETS, &name)?) {
                Ok(slices) => presets.push((name, slices)),
                Err(why) => info!(name, %why, "no preset"),
            }
        }
        let preset = |uses: &BTreeSet<String>| {
            let has = |slices: &Slices| uses.iter().filter(|id| slices.find(id).is_some()).count();
            let counted = presets.iter().map(|(name, slices)| (has(slices), name));
            // Of those that have as many the first one.
            let best = counted.rev().max_by_key(|(count, _)| *count);
            best.filter(|(count, _)| *count > 0)
                .map(|(_, name)| name.clone())
        };
        let deck = |deck: wall_arena::Listed| ArenaDeck {
            preset: preset(&deck.slices),
            name: deck.name,
        };
        Ok(decks.into_iter().map(deck).collect())
    }

    /// Makes a show out of a deck. Its films come after that, see [`Arena::bring`]. Without a preset it
    /// stands on the stage of the show `like` when that has as many points as the composition, and else
    /// on one screen.
    pub fn make(
        &self,
        from: &FromArena,
        like: &Store,
    ) -> Result<Vec<(String, PathBuf)>, SaveError> {
        let text = self.text(COMPOSITIONS, &from.composition)?;
        let mut notes = Vec::new();
        let (slices, stage) = match &from.preset {
            Some(preset) => {
                let text = self.text(PRESETS, preset)?;
                let stage = wall_arena::stage(&text).map_err(|why| unfit(preset, why))?;
                notes.extend(stage.notes);
                let slices = Slices::read(&text).map_err(|why| unfit(preset, why))?;
                (slices, Some(stage.layout))
            }
            None => (Slices::default(), None),
        };
        let read = |stage: Option<&Layout>| {
            let deck = wall_arena::deck(&text, from.deck, &slices, stage);
            deck.map_err(|why| unfit(&from.composition, why))
        };
        // Such a stage has been made as light as it has to be.
        let same = Layout::clone(&like.now().stage);
        let is_same =
            |deck: &Deck| same.size == deck.size && same.panels.iter().all(|one| one.map.is_none());
        let (mut deck, stage) = match stage {
            Some(stage) => {
                let deck = read(Some(&stage))?;
                let stage = as_light(stage, deck.light);
                (deck, stage)
            }
            None => match read(None)? {
                deck if is_same(&deck) => (deck, same),
                deck => {
                    let stage = as_light(one_screen(deck.size), deck.light);
                    (deck, stage)
                }
            },
        };
        let (names, films) = self.films(&deck.films, &mut notes);
        let faces = self.letters(&mut deck, like, &mut notes);
        for scene in deck.show.scenes.values_mut() {
            for element in &mut scene.elements {
                rename(element, &names);
                if let Some((letters, face)) =
                    element.style.as_ref().and_then(|name| faces.get(name))
                {
                    stand(element, letters, face);
                }
            }
        }
        let pictures = like.now().sources.pictures.clone();
        let known = |sender: &String| {
            pictures
                .iter()
                .find(|(_, of)| *of == sender)
                .map(|(name, _)| name)
        };
        let all = deck
            .show
            .scenes
            .values_mut()
            .flat_map(|scene| &mut scene.elements);
        for element in all {
            if let Source::Live(sender) = &mut element.source
                && let Some(name) = known(sender)
            {
                sender.clone_from(name);
            }
        }
        notes.append(&mut deck.notes);
        for (key, scene) in &deck.show.scenes {
            let wrong = deck.show.check(scene, &stage);
            let wrong: Vec<String> = wrong.iter().map(ToString::to_string).collect();
            if !wrong.is_empty() {
                warn!(key, ?wrong, "a scene of a deck");
                notes.push(format!("scéna „{}“: {}", scene.name, wrong.join("; ")));
            }
        }
        let scenes = deck.show.scenes.len();
        info!(
            ?from,
            scenes,
            films = films.len(),
            ?notes,
            "a deck of Arena"
        );
        let came = Came {
            stage,
            styles: deck.show.look.styles,
            layers: deck.show.layers,
            scenes: deck.show.scenes,
            notes,
        };
        let give = |to: &Path| {
            like.give(to, false)?;
            came.write(to)
        };
        self.shows.make(&from.key, &from.name, give)?;
        Ok(films)
    }

    /// Brings the films of a new show, one after the other. This takes its time.
    pub fn bring(&self, show: &str, films: &[(String, PathBuf)]) {
        match self.shows.store(show) {
            Ok(store) => self.films.adopt(films, &store),
            Err(why) => warn!(show, %why, "its films do not come"),
        }
    }

    /// Where a file of a composition is now.
    fn find(&self, path: &str) -> Option<PathBuf> {
        let rest = path.split_once(':').map_or(path, |(_, rest)| rest);
        let rest: PathBuf = rest
            .split(['\\', '/'])
            .filter(|part| !part.is_empty())
            .collect();
        let others = self.elsewhere.iter().map(|folder| folder.join(&rest));
        let mut all = std::iter::once(PathBuf::from(path)).chain(others);
        all.find(|path| path.is_file())
    }

    /// The names that the films get here, by those that they have in the deck, and where each is now.
    fn films(
        &self,
        films: &BTreeMap<String, String>,
        notes: &mut Vec<String>,
    ) -> (BTreeMap<String, String>, Vec<(String, PathBuf)>) {
        let mut names = BTreeMap::new();
        let mut found: Vec<(String, PathBuf)> = Vec::new();
        let mut missing = Vec::new();
        for (name, path) in films {
            let Some(from) = self.find(path) else {
                missing.push(path.as_str());
                continue;
            };
            let is_taken = |name: &str| {
                found
                    .iter()
                    .any(|(other, _)| other.eq_ignore_ascii_case(name))
            };
            if let Some(own) = self.films.name_for(&from, is_taken) {
                names.insert(name.clone(), own.clone());
                found.push((own, from));
            } else {
                missing.push(path.as_str());
            }
        }
        if !missing.is_empty() {
            notes.push(format!("na disku nie je: {}", some(&missing)));
        }
        (names, found)
    }

    /// Makes styles out of the letters of the deck, with the fonts that this computer has.
    fn letters(
        &self,
        deck: &mut wall_arena::Deck,
        like: &Store,
        notes: &mut Vec<String>,
    ) -> BTreeMap<String, (Letters, Typeface)> {
        let wanted: BTreeSet<(&str, &str)> = { deck.letters.values() }
            .map(|one| (one.font.as_str(), one.face.as_str()))
            .collect();
        let wanted: Vec<_> = wanted.into_iter().collect();
        let mut folders = typefaces::folders(|name| std::env::var_os(name));
        let moved = |folder: &PathBuf| [folder.join("Windows/Fonts"), folder.join("Fonts")];
        folders.extend(
            self.elsewhere
                .iter()
                .flat_map(moved)
                .filter(|one| one.is_dir()),
        );
        let found = typefaces::bring(&wanted, &folders, &like.folder("fonts"));
        let mut missing = Vec::new();
        let mut faces = BTreeMap::new();
        for (name, letters) in &deck.letters {
            let at = wanted
                .iter()
                .position(|one| *one == (&*letters.font, &*letters.face));
            let face = at.and_then(|at| found[at].clone());
            deck.show
                .look
                .styles
                .insert(name.clone(), style(letters, face.as_ref()));
            match face {
                Some(face) => drop(faces.insert(name.clone(), (letters.clone(), face))),
                None => missing.push(format!("{} {}", letters.font, letters.face)),
            }
        }
        missing.sort();
        missing.dedup();
        if !missing.is_empty() {
            let names: Vec<&str> = missing.iter().map(String::as_str).collect();
            notes.push(format!("tieto písma v počítači nie sú: {}", some(&names)));
        }
        faces
    }
}

/// The first of them, and how many more there are.
fn some(all: &[&str]) -> String {
    let first = all[..all.len().min(NAMED)].join(", ");
    match all.len().saturating_sub(NAMED) {
        0 => first,
        more => format!("{first} a ešte {more}"),
    }
}

fn rename(element: &mut Element, names: &BTreeMap<String, String>) {
    let mask = element.mask.as_mut().map(|mask| &mut mask.file);
    let film = match &mut element.source {
        Source::File(file) => Some(file),
        _ => None,
    };
    for file in film.into_iter().chain(mask) {
        if let Some(name) = names.get(file) {
            file.clone_from(name);
        }
    }
}

fn style(letters: &Letters, face: Option<&Typeface>) -> Style {
    let usual = Typeface::usual(&letters.font, &letters.face);
    let face = face.unwrap_or(&usual);
    Style {
        font: face.file.clone(),
        size: letters.size,
        colour: letters.colour,
        outline: letters.outline,
        shadow: None,
        across: letters.across,
        down: letters.down,
        line: face.line() * (1.0 + letters.gap),
        spacing: letters.spacing,
        capitals: letters.capitals,
        firm: true,
    }
}

/// The lines lie as Arena lays them.
fn stand(element: &mut Element, letters: &Letters, face: &Typeface) {
    let own = style(letters, Some(face));
    let Some(place) = &mut element.place else {
        return;
    };
    let lower = face.lower(letters.down) * own.size;
    let (sin, cos) = place.turn.to_radians().sin_cos();
    place.left -= lower * sin;
    place.top += lower * cos;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_screen_goes_out_whole_and_even() {
        for (size, goes) in [
            ([1920.0, 1080.0], [1920, 1080]),
            ([1001.0, 3.0], [1002, 4]),
            ([0.4, 10.0], [2, 10]),
            ([16384.0, 1000.0], [8192, 500]),
            ([1000.0, 16384.0], [500, 8192]),
        ] {
            let stage = one_screen(size);
            assert_eq!((stage.size, stage.outputs[0].size), (size, goes));
            assert_eq!(stage.check(), []);
        }
    }
    use wall_core::{Across, Colour, Down, Fit, Mask, MaskBy, Place};

    fn letters(down: Down) -> Letters {
        Letters {
            font: "Nexa".into(),
            face: "Heavy".into(),
            size: 96.0,
            gap: 0.2,
            spacing: -0.05,
            colour: Colour([1, 2, 3]),
            outline: None,
            across: Across::Right,
            down,
            capitals: false,
        }
    }

    fn face() -> Typeface {
        let mut face = Typeface::usual("", "");
        (face.file, face.above, face.below) = ("a.ttf".into(), 1.2, 0.3);
        face
    }

    #[test]
    fn a_style_has_lines_as_high_as_those_of_arena() {
        let usual = style(&letters(Down::Top), None);
        assert_eq!(usual.font, "Nexa Heavy.ttf");
        assert!((usual.line - 1.17 * 1.2).abs() < 1e-5, "{usual:?}");
        let mut face = face();
        face.between = 0.1;
        let own = style(&letters(Down::Top), Some(&face));
        assert_eq!(
            (own.font.as_str(), own.colour),
            ("a.ttf", Colour([1, 2, 3]))
        );
        assert_eq!((own.across, own.down), (Across::Right, Down::Top));
        assert_eq!((own.size, own.spacing), (96.0, -0.05));
        // The gap of the font grows with its lines.
        assert!((own.line - 1.6 * 1.2).abs() < 1e-5, "{own:?}");
        assert!(own.firm && !own.capitals);
        let large = Letters {
            capitals: true,
            ..letters(Down::Top)
        };
        assert!(style(&large, None).capitals);
    }

    /// At the top they stand 0.27 of their size lower, in the direction in which their own down is.
    #[test]
    fn letters_go_down_where_their_own_down_is() {
        let face = face();
        let at = |turn: f32| {
            let place = Place {
                turn,
                ..Place::from([100.0, 50.0, 300.0, 200.0])
            };
            let mut element = Element::new("a", Source::Text("a".into()), place);
            stand(&mut element, &letters(Down::Top), &face);
            let place = element.place.unwrap();
            assert_eq!((place.width, place.height), (300.0, 200.0));
            [place.left, place.top].map(|one| (one * 100.0).round() / 100.0)
        };
        assert_eq!(at(0.0), [100.0, 75.92]);
        assert_eq!(at(90.0), [74.08, 50.0]);
        assert_eq!(at(180.0), [100.0, 24.08]);
        let mut without = Element::new("a", Source::Text("a".into()), Place::from([0.0; 4]));
        without.place = None;
        stand(&mut without, &letters(Down::Top), &face);
        assert_eq!(without.place, None);
    }

    #[test]
    fn a_film_gets_its_new_name_wherever_it_is_named() {
        let names = BTreeMap::from([("a.mp4".to_owned(), "a.mov".to_owned())]);
        let of = |file: &str, mask: &str| {
            let place = Place::from([0.0; 4]);
            let mut element = Element::new("a", Source::File(file.into()), place);
            element.mask = Some(Mask {
                file: mask.into(),
                fit: Fit::default(),
                by: MaskBy::default(),
                inverted: false,
            });
            rename(&mut element, &names);
            (element.source, element.mask.unwrap().file)
        };
        assert_eq!(
            of("a.mp4", "b.png"),
            (Source::File("a.mov".into()), "b.png".into())
        );
        assert_eq!(
            of("b.png", "a.mp4"),
            (Source::File("b.png".into()), "a.mov".into())
        );
    }

    #[test]
    fn of_many_only_the_first_are_named() {
        let all = ["a", "b", "c", "d", "e", "f", "g", "h"];
        assert_eq!(some(&all[..1]), "a");
        assert_eq!(some(&all[..6]), "a, b, c, d, e, f");
        assert_eq!(some(&all), "a, b, c, d, e, f a ešte 2");
    }
}
