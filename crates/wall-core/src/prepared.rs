//! What people choose for a day: the films and the texts of its scenes.

use crate::{Day, Scene, Source};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Of one day: by the key of the scene and the name of the element, a film or a text. It holds only
/// what was chosen for this day.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(transparent)]
pub struct Prepared(pub BTreeMap<String, BTreeMap<String, String>>);

/// All days that something was prepared for.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(transparent)]
pub struct Days(pub BTreeMap<Day, Prepared>);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Chosen<'a> {
    pub value: &'a str,
    /// An earlier day than the one that was asked for: nobody has looked at it since.
    pub from: Day,
}

impl FromIterator<(Day, Prepared)> for Days {
    fn from_iter<T: IntoIterator<Item = (Day, Prepared)>>(days: T) -> Days {
        Days(days.into_iter().collect())
    }
}

impl Days {
    /// The day that a scene is started for when nobody says which: today when there is a service, or
    /// else the nearest to Sunday that something is prepared for. So a rehearsal on Saturday has what
    /// was prepared for Sunday, and nothing comes before its time.
    pub fn next(&self, today: Day) -> Day {
        if today.has_service() {
            return today;
        }
        let mut days = self.0.range(today..=today.sunday());
        days.next().map_or(today, |(day, _)| *day)
    }

    /// What was chosen for this day, or else for the last one before it.
    pub fn chosen(&self, day: Day, scene: &str, element: &str) -> Option<Chosen<'_>> {
        self.0.range(..=day).rev().find_map(|(from, prepared)| {
            let value = prepared.0.get(scene)?.get(element)?;
            Some(Chosen { value, from: *from })
        })
    }

    /// The scene with what was chosen for this day in the place of what it has by itself.
    pub fn usual(&self, day: Day, key: &str, scene: &Scene) -> Scene {
        let mut scene = scene.clone();
        for element in scene.elements.iter_mut().filter(|e| e.prepared) {
            let (Source::File(is) | Source::Text(is)) = &mut element.source else {
                continue;
            };
            if let Some(chosen) = self.chosen(day, key, &element.name)
                && chosen.value != is
            {
                *is = chosen.value.into();
                element.play = element.play.of_another();
            }
        }
        scene
    }

    /// The scene as it is on this day.
    pub fn resolve(&self, day: Day, key: &str, scene: &Scene) -> Scene {
        let mut scene = self.usual(day, key, scene);
        for index in 0..scene.elements.len() {
            if let Source::FilmOf(name) = &scene.elements[index].source
                && let Some(film) = scene.film(name)
            {
                let (source, play) = (film.source.clone(), film.play);
                (scene.elements[index].source, scene.elements[index].play) = (source, play);
            }
        }
        scene
    }
}
