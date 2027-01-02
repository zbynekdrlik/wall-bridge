//! What of an element changes by itself, and a look at how it does.

use super::Here;
use super::element::One;
use crate::field::{Choose, Number, Select, Tick};
use gloo_timers::future::TimeoutFuture;
use js_sys::Date;
use leptos::prelude::*;
use leptos::task::spawn_local;
use wall_core::{Element, How, Move, Of, Source};

/// A percent of something.
const PART: f32 = 100.0;
/// So often a moment is looked at, in milliseconds. The program draws as many of them as it can.
const TICK: u32 = 60;
/// So long somebody looks at it, in seconds. Then the program has other things to do.
const LONG: f64 = 60.0;

fn name(of: Of) -> &'static str {
    match of {
        Of::Share => "Ako ho vidno",
        Of::Size => "Veľkosť",
        Of::Right => "Doprava a doľava",
        Of::Down => "Dolu a hore",
        Of::Turn => "Otáčanie",
        Of::Hue => "Odtieň",
        Of::Brightness => "Jas",
        Of::Contrast => "Kontrast",
        Of::Saturation => "Farebnosť",
        Of::Blur => "Rozmazanie",
        Of::TintHue => "Odtieň farby, ktorou je zafarbený",
        Of::GradientTurn => "Smer prechodu farieb",
        Of::ShadowTurn => "Smer tieňa",
        Of::ShadowHue => "Odtieň tieňa",
    }
}

/// What its numbers say.
fn means(of: Of) -> &'static str {
    match of {
        Of::Right => "O koľko bodov je vpravo od svojho miesta. Záporné číslo je vľavo.",
        Of::Down => "O koľko bodov je pod svojím miestom. Záporné číslo je nad ním.",
        Of::Blur => "O koľko bodov viac, než má nastavené.",
        _ if of.is_times() => "V percentách toho, čo má nastavené.",
        _ => "O koľko stupňov ďalej, než má nastavené. Celý kruh má 360.",
    }
}

/// How one begins that somebody has just added.
fn usual(of: Of) -> Move {
    let (from, to, how) = match of {
        Of::Share => (0.3, 1.0, How::Back),
        Of::Size => (1.0, 1.1, How::Back),
        Of::Right => (-100.0, 100.0, How::Back),
        Of::Down => (-20.0, 20.0, How::Back),
        Of::Brightness | Of::Contrast | Of::Saturation => (0.5, 1.0, How::Back),
        Of::Blur => (0.0, 20.0, How::Back),
        Of::Turn | Of::Hue | Of::TintHue | Of::GradientTurn | Of::ShadowTurn | Of::ShadowHue => {
            (0.0, 360.0, How::Again)
        }
    };
    Move {
        of,
        from,
        to,
        time: 10.0,
        how,
        smooth: how == How::Back,
    }
}

/// Whether anybody would see it.
fn can(element: &Element, of: Of) -> bool {
    // Letters can have the shadow of their style.
    let has_letters = matches!(element.source, Source::Text(_) | Source::Words(_));
    match of {
        Of::TintHue => element.paint.tint.is_some(),
        Of::GradientTurn => matches!(element.source, Source::Gradient(_)),
        Of::ShadowTurn | Of::ShadowHue => element.paint.shadow.is_some() || has_letters,
        _ => true,
    }
}

#[component]
pub fn Moves(one: One) -> impl IntoView {
    let count = one.of(|one| one.moves.len());
    let add = move |_| {
        one.change(|one| {
            // The next thing that does not move yet.
            let is_free = |of: &Of| !one.moves.iter().any(|is| is.of == *of);
            let free = Of::ALL.into_iter().find(is_free);
            one.moves.push(usual(free.unwrap_or(Of::Share)));
        });
    };
    view! {
        <For each=move || 0..count.get() key=|at| *at let:at>
            <OneMove one at />
        </For>
        <div class="keys">
            <button type="button" class="ws-button" on:click=add>"+ Pohyb"</button>
            <Show when=move || count.get() != 0>
                <Look />
            </Show>
        </div>
    }
}

/// Shows in the picture above how all of the scene moves.
#[component]
fn Look() -> impl IntoView {
    let moment = expect_context::<Here>().moment;
    let is_on = Memo::new(move |_| moment.get().is_some());
    let press = move |_| match is_on.get_untracked() {
        true => moment.set(None),
        false => look(moment),
    };
    view! {
        <button
            type="button"
            class="ws-button"
            aria-pressed=move || is_on.get().to_string()
            on:click=press
        >
            {move || if is_on.get() { "Zastaviť" } else { "Ukázať pohyb" }}
        </button>
    }
}

/// From the beginning, until somebody has seen enough.
fn look(moment: RwSignal<Option<f32>>) {
    let began = Date::now();
    moment.set(Some(0.0));
    spawn_local(async move {
        loop {
            TimeoutFuture::new(TICK).await;
            let gone = (Date::now() - began) / 1000.0;
            // Somebody has stopped it, or is not here any more.
            if moment.try_get_untracked().flatten().is_none() {
                return;
            }
            let next = (gone < LONG).then_some(gone as f32);
            moment.try_set(next);
        }
    });
}

#[component]
fn OneMove(one: One, at: usize) -> impl IntoView {
    const HOWS: &[(How, &str)] = &[
        (How::Again, "Dokola"),
        (How::Back, "Tam a späť"),
        (How::Once, "Raz"),
    ];
    let now = one.of(move |one| one.moves.get(at).copied());
    let now = Memo::new(move |_| now.get().unwrap_or_else(|| usual(Of::Share)));
    let change = move |how: &dyn Fn(&mut Move)| {
        one.change(|one| one.moves.get_mut(at).into_iter().for_each(how));
    };
    let all = one.of(|one| {
        let all = Of::ALL.into_iter().filter(|of| can(one, *of));
        all.map(|of| (name(of).to_owned(), name(of).to_owned()))
            .collect::<Vec<_>>()
    });
    let of = Memo::new(move |_| now.get().of);
    let set_of = move |to: String| {
        let to = Of::ALL.into_iter().find(|of| name(*of) == to);
        let to = to.filter(|to| *to != of.get_untracked());
        to.into_iter()
            .for_each(|of| change(&|one| *one = usual(of)));
    };
    // People read percents.
    let by = move || if of.get().is_times() { PART } else { 1.0 };
    let title = move || format!("{}. pohyb", at + 1);
    view! {
        <div class="field move" role="group" aria-label=title>
            <Select
                name="Čo sa hýbe"
                all
                value=Signal::derive(move || name(of.get()).to_owned())
                set=set_of
            />
            <p class="hint">{move || means(of.get())}</p>
            <div class="numbers">
                <Number
                    name="Od"
                    value=Signal::derive(move || now.get().from * by())
                    set=move |to| change(&|one| one.from = to / by())
                />
                <Number
                    name="Do"
                    value=Signal::derive(move || now.get().to * by())
                    set=move |to| change(&|one| one.to = to / by())
                />
                <Number
                    name="Za (sekundy)"
                    value=Signal::derive(move || now.get().time)
                    set=move |to| change(&|one| one.time = to)
                />
            </div>
            <Choose
                name="Čo potom"
                all=HOWS
                value=Signal::derive(move || now.get().how)
                set=move |how| change(&|one| one.how = how)
            />
            <Tick
                name="Pomaly sa rozbehne aj zastaví"
                value=Signal::derive(move || now.get().smooth)
                set=move |on| change(&|one| one.smooth = on)
            />
            <button
                type="button"
                class="ws-button"
                on:click=move |_| {
                    one.change(|one| {
                        one.moves.remove(at);
                    });
                }
            >
                "Odstrániť pohyb"
            </button>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wall_core::{Colour, Gradient, Look, Place, Scene};

    #[test]
    fn only_what_can_be_seen_is_offered() {
        let place = Place::from([0.0, 0.0, 9.0, 9.0]);
        let offered = |element: &Element| {
            let all = Of::ALL.into_iter().filter(|of| can(element, *of));
            all.skip(10).collect::<Vec<_>>()
        };
        let mut one = Element::new("a", Source::Colour(Colour([0; 3])), place);
        assert!(offered(&one).is_empty());
        one.paint.tint = Some(Colour([0; 3]));
        assert_eq!(offered(&one), [Of::TintHue]);
        one.paint.tint = None;
        one.source = Source::Gradient(Gradient {
            from: Colour([0; 3]),
            to: Colour([0; 3]),
            turn: 0.0,
            round: false,
        });
        assert_eq!(offered(&one), [Of::GradientTurn]);
        one.source = Source::Text("a".into());
        assert_eq!(offered(&one), [Of::ShadowTurn, Of::ShadowHue]);
    }

    #[test]
    fn every_move_has_a_name_of_its_own_and_begins_as_one_that_can_be_saved() {
        let names: std::collections::BTreeSet<_> = Of::ALL.map(name).into();
        assert_eq!(names.len(), Of::ALL.len());
        let place = Place::from([0.0, 0.0, 9.0, 9.0]);
        let mut element = Element::new("a", Source::Colour(Colour([0; 3])), place);
        element.moves = Of::ALL.map(usual).into();
        let scene = Scene {
            name: "A".into(),
            fade: 1.0,
            order: 0,
            layer: String::new(),
            elements: vec![element],
        };
        assert_eq!(scene.check(&Look::default(), &Default::default()), []);
    }
}
