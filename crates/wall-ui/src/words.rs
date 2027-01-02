//! What the page makes of the state: words, and the address of a picture.

use std::hash::{DefaultHasher, Hash, Hasher};
use wall_api::{Arriving, Named, State, Step};
use wall_core::{Day, Element, Scene, Source, behind};

/// Such as `nedeľa 3. 1.`
pub fn day(day: Day) -> String {
    const NAMES: [&str; 7] = [
        "nedeľa", "pondelok", "utorok", "streda", "štvrtok", "piatok", "sobota",
    ];
    let name = NAMES[usize::from(day.of_week())];
    format!("{name} {}. {}.", day.day(), day.month())
}

/// This name, or with a number behind it when there is such a one.
pub fn free(name: &str, is_taken: impl Fn(&str) -> bool) -> String {
    let numbered = (2..).map(|number| format!("{name} {number}"));
    let mut names = std::iter::once(name.to_owned()).chain(numbered);
    names
        .find(|name| !is_taken(name))
        .expect("numbers do not end")
}

/// The name of a file without its end.
pub fn title(file: &str) -> &str {
    file.rsplit_once('.').map_or(file, |(title, _)| title)
}

/// How many notes there are about a show that was made out of a deck of Arena.
pub fn notes(count: usize) -> String {
    let words = match count {
        1 => "vec je iná",
        2..=4 => "veci sú iné",
        _ => "vecí je iných",
    };
    format!("{count} {words}, než to bolo v Arene")
}

/// How far a new film is.
pub fn arriving(one: &Arriving) -> String {
    if let Some(trouble) = &one.trouble {
        return trouble.clone();
    }
    let part = (one.part * 100.0).floor();
    match one.step {
        Step::Coming => format!("nahráva sa, {part} %"),
        Step::Converting if part > 0.0 => format!("prerába sa, {part} %"),
        Step::Converting => "čaká na prerobenie".into(),
    }
}

/// How far the preparation of a scene is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Content {
    /// There is nothing to prepare.
    Fixed,
    /// Something was chosen for this day.
    Done,
    /// Everything is from an earlier day.
    Old,
    /// Nothing was ever chosen.
    Never,
    /// A film that was chosen is not there any more.
    Gone,
}

impl Content {
    pub fn of(state: &State, day: Day, named: &Named) -> Content {
        let mut elements = prepared(named).peekable();
        if elements.peek().is_none() {
            return Content::Fixed;
        }
        let mut last = None;
        for element in elements {
            let Some(chosen) = state.days.chosen(day, &named.key, &element.name) else {
                continue;
            };
            let is_film = matches!(element.source, Source::File(_));
            if is_film && !state.media.iter().any(|film| film == chosen.value) {
                return Content::Gone;
            }
            last = last.max(Some(chosen.from));
        }
        match last {
            Some(from) if from == day => Content::Done,
            Some(_) => Content::Old,
            None => Content::Never,
        }
    }

    pub fn words(self) -> &'static str {
        match self {
            Content::Fixed => "bez prípravy",
            Content::Done => "pripravená",
            Content::Old => "z minula",
            Content::Never => "nepripravená",
            Content::Gone => "chýba film",
        }
    }
}

/// What people choose in a scene.
pub fn prepared(named: &Named) -> impl Iterator<Item = &Element> {
    let can_be = |element: &&Element| {
        element.prepared && matches!(element.source, Source::File(_) | Source::Text(_))
    };
    named.scene.elements.iter().filter(can_be)
}

/// Changes with everything that is seen in the still of a scene, so that the browser can keep it.
pub fn mark(state: &State, day: Day, named: &Named) -> String {
    let scene = state.days.resolve(day, &named.key, &named.scene);
    let all = state.scenes.iter().map(|one| (&*one.key, &one.scene));
    let behind = behind(&scene, &state.made(), &all.collect::<Vec<_>>());
    let behind = behind.into_iter();
    let behind: Vec<_> = behind
        .map(|(key, scene)| state.days.resolve(day, key, scene))
        .collect();
    marked(state, &scene, &behind)
}

/// The same for a scene that is not as the server has it, and what is in the layers that it shows.
pub fn marked(state: &State, scene: &Scene, behind: &[Scene]) -> String {
    let mut mark = DefaultHasher::new();
    let scenes = behind.iter().chain([scene]);
    for element in scenes.flat_map(|scene| &scene.elements) {
        // As it is in JSON: its numbers have no hash of their own.
        serde_json::to_string(element).ok().hash(&mut mark);
        let style = element.style.as_ref();
        let style = style.and_then(|style| state.look.styles.get(style));
        serde_json::to_string(&style).ok().hash(&mut mark);
        let film = match &element.source {
            Source::File(file) => Some(file),
            _ => None,
        };
        let mask = element.mask.as_ref().map(|mask| &mask.file);
        for file in film.into_iter().chain(mask) {
            state.media.contains(file).hash(&mut mark);
        }
    }
    wall(state).hash(&mut mark);
    format!("{:x}", mark.finish())
}

/// Changes with what the wall makes of every film.
pub fn wall(state: &State) -> String {
    let mut mark = DefaultHasher::new();
    state.look.seam.to_bits().hash(&mut mark);
    serde_json::to_string(&state.stage).ok().hash(&mut mark);
    format!("{:x}", mark.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use wall_core::{Colour, Look, Prepared, Style};

    fn at(text: &str) -> Day {
        text.parse().unwrap()
    }

    fn state() -> State {
        let element = |name: &str, source, prepared| Element {
            style: Some("nadpis".into()),
            prepared,
            ..Element::new(name, source, wall_core::Place::from([0.0, 0.0, 10.0, 10.0]))
        };
        let scene = |key: &str, elements: &[Element]| Named {
            key: key.into(),
            scene: Scene {
                name: key.into(),
                layer: String::new(),
                fade: 1.0,
                order: 0,
                elements: elements.to_vec(),
            },
        };
        let text = |is| Source::Text(String::from(is));
        let style = Style {
            font: "a.ttf".into(),
            size: 90.0,
            colour: Colour([255; 3]),
            outline: None,
            shadow: None,
            across: Default::default(),
            down: Default::default(),
            line: 1.2,
            spacing: 0.0,
            capitals: false,
            firm: false,
        };
        let days = [("2027-01-03", "POKOJ"), ("2027-01-10", "RADOSŤ")];
        let days = days.map(|(day, title)| {
            let title = [("nazov".to_owned(), title.to_owned())].into();
            (at(day), Prepared([("kazen".to_owned(), title)].into()))
        });
        State {
            scenes: vec![
                scene("kazen", &[element("nazov", text(""), true)]),
                scene(
                    "nova",
                    &[element("film", Source::File("a.mov".into()), true)],
                ),
                scene("stala", &[element("nazov", text("A"), false)]),
            ],
            days: days.into_iter().collect(),
            look: Look {
                seam: 0.0,
                styles: [("nadpis".into(), style)].into(),
            },
            ..State::default()
        }
    }

    #[test]
    fn a_day_has_its_name() {
        assert_eq!(day(at("2027-01-03")), "nedeľa 3. 1.");
        assert_eq!(day(at("2026-12-26")), "sobota 26. 12.");
        assert_eq!((title("a.b.mov"), title("a")), ("a.b", "a"));
    }

    #[test]
    fn a_name_that_somebody_has_gets_a_number() {
        let of = |name| free(name, |name| ["Panel", "Panel 2"].contains(&name));
        assert_eq!([of("Panel"), of("Pás")], ["Panel 3", "Pás"]);
    }

    #[test]
    fn a_new_film_tells_how_far_it_is() {
        let of = |step, part, trouble: Option<&str>| {
            arriving(&Arriving {
                file: "a.mp4".into(),
                step,
                part,
                trouble: trouble.map(str::to_owned),
            })
        };
        assert_eq!(of(Step::Coming, 0.435, None), "nahráva sa, 43 %");
        assert_eq!(of(Step::Converting, 0.0, None), "čaká na prerobenie");
        assert_eq!(of(Step::Converting, 0.999, None), "prerába sa, 99 %");
        assert_eq!(of(Step::Coming, 0.5, Some("prerušilo sa")), "prerušilo sa");
    }

    #[test]
    fn what_is_from_last_time_is_told() {
        let state = state();
        let of = |day: &str, scene: usize| Content::of(&state, at(day), &state.scenes[scene]);
        assert_eq!(of("2027-01-02", 0), Content::Never);
        assert_eq!(of("2027-01-03", 0), Content::Done);
        assert_eq!(of("2027-01-09", 0), Content::Old);
        assert_eq!(of("2027-01-10", 0), Content::Done);
        assert_eq!(of("2027-01-10", 1), Content::Never);
        assert_eq!(of("2027-01-10", 2), Content::Fixed);
    }

    /// So its still is drawn anew with what it shows of them.
    #[test]
    fn the_still_of_a_scene_changes_with_the_layers_that_it_shows() {
        let mut state = state();
        let layer = |key: &str| wall_api::Playing {
            key: key.into(),
            name: key.into(),
            share: 1.0,
            ..wall_api::Playing::default()
        };
        state.layers = vec![layer(""), layer("hore")];
        let of = |state: &State| mark(state, at("2027-01-03"), &state.scenes[2]);
        let other = |state: &mut State| state.scenes[0].scene.elements[0].paint.hue += 10.0;
        let before = of(&state);
        other(&mut state);
        assert_eq!(of(&state), before);
        let shows = wall_core::OfLayer {
            key: String::new(),
            part: None,
        };
        state.scenes[2].scene.elements[0].source = Source::Layer(shows);
        state.scenes[2].scene.layer = "hore".into();
        let before = of(&state);
        other(&mut state);
        assert_ne!(of(&state), before);
    }

    /// So its still is drawn anew when the mask that was missing is brought.
    #[test]
    fn the_still_of_a_scene_changes_when_its_mask_comes() {
        let mut state = state();
        let mask = wall_core::Mask {
            file: "maska.png".into(),
            fit: Default::default(),
            by: Default::default(),
            inverted: false,
        };
        state.scenes[2].scene.elements[0].mask = Some(mask);
        let of = |state: &State| mark(state, at("2027-01-03"), &state.scenes[2]);
        let before = of(&state);
        assert_eq!(of(&state), before);
        state.media.push("iné.mov".into());
        assert_eq!(of(&state), before);
        state.media.push("maska.png".into());
        assert_ne!(of(&state), before);
    }

    #[test]
    fn a_chosen_film_that_is_taken_away_is_told() {
        let mut state = state();
        let film = [("film".to_owned(), "b.mov".to_owned())].into();
        let prepared = Prepared([("nova".to_owned(), film)].into());
        state.days = [(at("2027-01-03"), prepared)].into_iter().collect();
        let of = |state: &State, day: &str| Content::of(state, at(day), &state.scenes[1]);
        assert_eq!(of(&state, "2027-01-02"), Content::Never);
        assert_eq!(of(&state, "2027-01-03"), Content::Gone);
        assert_eq!(of(&state, "2027-01-10"), Content::Gone);
        state.media = vec!["b.mov".into()];
        assert_eq!(of(&state, "2027-01-03"), Content::Done);
        assert_eq!(of(&state, "2027-01-10"), Content::Old);
    }

    #[test]
    fn the_mark_changes_with_what_is_seen_and_with_nothing_else() {
        let first = state();
        let of =
            |state: &State, day: &str, scene: usize| mark(state, at(day), &state.scenes[scene]);
        let was = of(&first, "2027-01-03", 0);
        assert_eq!(of(&first, "2027-01-05", 0), was);
        assert_ne!(of(&first, "2027-01-10", 0), was);
        let mut other = first.clone();
        other.scenes[0].scene.name = "Iné meno".into();
        other.media = vec!["a.mov".into()];
        assert_eq!(of(&other, "2027-01-03", 0), was);
        // The film is there now.
        assert_ne!(of(&other, "2027-01-03", 1), of(&first, "2027-01-03", 1));
        let mut other = first.clone();
        other.look.styles.get_mut("nadpis").unwrap().size = 80.0;
        assert_ne!(of(&other, "2027-01-03", 0), was);
        let mut other = first.clone();
        other.look.seam = 5.0;
        assert_ne!(of(&other, "2027-01-03", 0), was);
        assert_ne!(wall(&other), wall(&first));
        let mut other = first.clone();
        other.stage.size[0] = 4000.0;
        assert_ne!(of(&other, "2027-01-03", 0), was);
        assert_ne!(wall(&other), wall(&first));
        other = first.clone();
        other.scenes.clear();
        assert_eq!(wall(&other), wall(&first));
    }

    #[test]
    fn notes_are_counted_as_people_say_it() {
        let of = |count| notes(count).replace(", než to bolo v Arene", "");
        assert_eq!(notes(1), "1 vec je iná, než to bolo v Arene");
        assert_eq!([of(2), of(4)], ["2 veci sú iné", "4 veci sú iné"]);
        assert_eq!([of(5), of(12)], ["5 vecí je iných", "12 vecí je iných"]);
    }
}
