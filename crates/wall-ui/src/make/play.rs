//! How a film plays.

use super::element::One;
use crate::field::{Choose, Number, Tick};
use leptos::prelude::*;
use wall_core::{Element, End, Play, Source, Way};

const WAYS: &[(Way, &str)] = &[
    (Way::Forward, "Od začiatku"),
    (Way::Backward, "Od konca"),
    (Way::ThereAndBack, "Tam a späť"),
];
const ENDS: &[(End, &str)] = &[
    (End::Again, "Začne znova"),
    (End::Stays, "Ostane stáť"),
    (End::Goes, "Zmizne"),
];
/// A percent of something.
const PART: f32 = 100.0;
/// So long is a part that somebody begins with, in seconds.
const LONG: f32 = 5.0;
/// The endings of pictures that do not play.
const PHOTOS: [&str; 3] = [".jpg", ".jpeg", ".png"];

fn is_film(element: &Element) -> bool {
    let Source::File(file) = &element.source else {
        return false;
    };
    let file = file.to_lowercase();
    !PHOTOS.iter().any(|end| file.ends_with(end))
}

/// What is left of a part when somebody writes one of its ends: the other one goes with it.
fn from(play: &mut Play, from: f32) {
    play.from = from.max(0.0);
    play.to = play.to.map(|to| to.max(play.from));
}

fn to(play: &mut Play, to: f32) {
    play.to = Some(to.max(0.0));
    play.from = play.from.min(to.max(0.0));
}

#[component]
pub fn Plays(one: One) -> impl IntoView {
    let is_film = one.of(is_film);
    let play = one.of(|one| one.play);
    // The film of a day has nothing at the seconds of the one of the scene.
    let has_part = one.of(|one| !one.prepared);
    let is_part = Memo::new(move |_| play.with(|play| play.from != 0.0 || play.to.is_some()));
    let set = move |how: &dyn Fn(&mut Play)| one.change(|one| how(&mut one.play));
    let part = move |is_on: bool| {
        set(&|play| {
            (play.from, play.to) = (0.0, is_on.then_some(LONG));
        });
    };
    view! {
        <Show when=move || is_film.get()>
            <h3>"Ako hrá"</h3>
            <div class="numbers">
                <Number
                    name="Rýchlosť (%)"
                    value=Signal::derive(move || play.get().speed * PART)
                    set=move |to| set(&|play| play.speed = (to / PART).clamp(0.0, Play::FASTEST))
                />
            </div>
            <Show when=move || play.get().speed == 0.0>
                <p class="hint">"Stojí na prvom obrázku."</p>
            </Show>
            <Choose
                name="Ktorým smerom hrá"
                all=WAYS
                value=Signal::derive(move || play.get().way)
                set=move |way| set(&|play| play.way = way)
            />
            <Choose
                name="Čo bude na konci"
                all=ENDS
                value=Signal::derive(move || play.get().end)
                set=move |end| set(&|play| play.end = end)
            />
            <Show when=move || has_part.get()>
                <Tick name="Hrá z neho len časť" value=is_part set=part />
                <Show when=move || is_part.get()>
                    <div class="numbers">
                        <Number
                            name="Od (sekundy)"
                            value=Signal::derive(move || play.get().from)
                            set=move |at| set(&|play| from(play, at))
                        />
                        <Number
                            name="Do (sekundy)"
                            value=Signal::derive(move || play.get().to.unwrap_or_default())
                            set=move |at| set(&|play| to(play, at))
                        />
                    </div>
                </Show>
            </Show>
        </Show>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wall_core::Place;

    #[test]
    fn only_a_film_plays() {
        let of = |source| is_film(&Element::new("a", source, Place::from([0.0; 4])));
        let file = |name: &str| of(Source::File(name.into()));
        assert!(file("a.mov") && file("png.MP4"));
        assert!(!file("a.png") && !file("A.JPG") && !file("a.jpeg"));
        assert!(!of(Source::Text("a.mov".into())));
    }

    #[test]
    fn the_ends_of_a_part_never_cross() {
        let mut play = Play::default();
        from(&mut play, 2.0);
        assert_eq!((play.from, play.to), (2.0, None));
        to(&mut play, 3.0);
        assert_eq!((play.from, play.to), (2.0, Some(3.0)));
        from(&mut play, 4.0);
        assert_eq!((play.from, play.to), (4.0, Some(4.0)));
        to(&mut play, 1.0);
        assert_eq!((play.from, play.to), (1.0, Some(1.0)));
        to(&mut play, -1.0);
        assert_eq!((play.from, play.to), (0.0, Some(0.0)));
        from(&mut play, -1.0);
        assert_eq!((play.from, play.to), (0.0, Some(0.0)));
    }
}
