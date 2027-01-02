//! What is on the wall: the scenes that can be started in every layer, and the faders of what is there.

use crate::lanes::{Scenes, cards, lanes};
use crate::shows::{Take, at};
use crate::{Page, Troubles, named, today, words};
use leptos::prelude::*;
use std::time::Duration;
use wall_api::{Command, Named, Playing, State};
use wall_core::Layer;
use wstack_look::page::{Fader, Turn};
use wstack_look::{Scale, Setting, Unit};

/// From one picture of the wall to the next.
const PAUSE: Duration = Duration::from_millis(400);
/// After one that did not come.
const LATER: Duration = Duration::from_secs(2);
/// A fader that somebody holds shows what they want for so long after the last move, and only then again
/// what the program says: that lags behind.
const HOLDS: Duration = Duration::from_millis(400);
/// How much of something is seen, in hundredths.
const SEEN: Setting = Setting::new(Scale::even(0.0, 100.0), Unit::Bare).decimals(0);

/// The names of what is on the wall, from back to front. The file of one may be gone.
fn names(state: &State, is_it: impl Fn(&Playing) -> bool) -> String {
    let on = state.layers.iter().filter(|layer| is_it(layer));
    let names = on.filter_map(|layer| {
        let key = &layer.on.as_ref()?.scene;
        Some(named(state, key).map_or(key.as_str(), |named| &named.scene.name))
    });
    names.collect::<Vec<_>>().join(" + ")
}

/// The days that what is on the wall was prepared for.
fn prepared(state: &State) -> String {
    let on = state.layers.iter().filter_map(|layer| layer.on.as_ref());
    let mut days: Vec<_> = on.map(|on| on.day).collect();
    days.sort_unstable();
    days.dedup();
    days.into_iter()
        .map(words::day)
        .collect::<Vec<_>>()
        .join(", ")
}

/// The wall, when this show has it.
#[component]
pub fn Live() -> impl IntoView {
    let page = expect_context::<Page>();
    let has_wall = page.of(|state| Some(state.has_wall()));
    move || match has_wall.get() {
        Some(true) => view! { <OnTheWall /> }.into_any(),
        _ => view! {
            <section class="part" aria-label="Predstavenie nie je na stene">
                <p class="hint">"Scény sa dajú spúšťať, len keď je na stene ich predstavenie."</p>
                <Take />
            </section>
        }
        .into_any(),
    }
}

#[component]
fn OnTheWall() -> impl IntoView {
    let page = expect_context::<Page>();
    let is_test = page.of(|state| Some(state.is_test));
    let name = page.of(|state| Some(names(state, |_| true)));
    let days = page.of(|state| Some(prepared(state)).filter(|days| !days.is_empty()));
    let note = move || match days.get() {
        _ if is_test.get() == Some(true) => "testovací obraz panelov, kým sa nespustí scéna".into(),
        Some(days) => format!("príprava: {days}"),
        None => "zatiaľ nič, scénu spustíš tu alebo na Stream Decku".into(),
    };
    let next = page.of(|state| Some(words::day(state.days.next(today()))));
    let behind = page.of(|state| {
        let is_behind = |layer: &Playing| layer.on.as_ref().is_some_and(|on| on.is_behind);
        Some(names(state, is_behind)).filter(|names| !names.is_empty())
    });
    let is_off = page.of(|state| Some(state.is_off));
    let output = page.of(|state| Some(state.output));
    let output = move || output.get().unwrap_or_default();
    view! {
        <div class="top">
            <p class="caption">
                <b>{move || name.get().filter(|_| is_test.get() != Some(true))}</b>
                <span class="badge live">"Na stene"</span>
                <span>{note}</span>
            </p>
            // There is no picture of a wall that is off.
            <Show when=move || is_off.get() == Some(false) fallback=|| view! { <span class="wall" /> }>
                <Now />
            </Show>
        </div>
        {move || {
            behind.get().map(|names| {
                view! {
                    <section class="part" aria-label="Zmeny v príprave">
                        <p class="hint">
                            {format!("Príprava sa medzitým zmenila, na stene je ešte pôvodná: {names}.")}
                        </p>
                        <button
                            type="button"
                            class="ws-button ws-main"
                            on:click=move |_| page.remote.send(Command::Again {})
                        >
                            "Ukázať zmeny na stene"
                        </button>
                    </section>
                }
            })
        }}
        <Lanes />
        <Troubles />
        <div class="parts">
            <Elements />
            <section class="part" aria-label="Obraz">
                <h2>"Obraz"</h2>
                <dl>
                    <dt>"Scény sa spúšťajú s prípravou"</dt>
                    <dd>{move || next.get()}</dd>
                    <dt>"Obrazov za sekundu"</dt>
                    <dd>{move || format!("{:.1}", f64::from(output().pictures) / 10.0).replace('.', ",")}</dd>
                    <dt>"Vynechaných za 10 sekúnd"</dt>
                    <dd>{move || output().missed}</dd>
                </dl>
            </section>
        </div>
    }
}

/// Something of a layer.
fn of_layer<T>(
    page: Page,
    key: &str,
    what: impl Fn(&Playing) -> Option<T> + Send + Sync + 'static,
) -> Memo<Option<T>>
where
    T: PartialEq + Send + Sync + 'static,
{
    let key = key.to_owned();
    page.of(move |state| what(state.layers.iter().find(|layer| layer.key == key)?))
}

fn hundredths(share: f32) -> f64 {
    f64::from((share * 100.0).round())
}

/// The fader of a whole layer, and what makes it dark.
#[component]
fn LayerFader(layer: Layer) -> impl IntoView {
    let page = expect_context::<Page>();
    let Layer { key, name, .. } = layer;
    let share = of_layer(page, &key, |layer| Some(hundredths(layer.share)));
    let is_empty = of_layer(page, &key, |layer| {
        Some(layer.on.is_none() && layer.coming.is_none())
    });
    let held = RwSignal::new(None::<f64>);
    let holds = StoredValue::new(None::<TimeoutHandle>);
    let hold = move |timer: Option<TimeoutHandle>| {
        if let Some(before) = holds
            .try_update_value(|now| std::mem::replace(now, timer))
            .flatten()
        {
            before.clear();
        }
    };
    on_cleanup(move || hold(None));
    let of = StoredValue::new(key);
    let set = move |to: f64| {
        held.set(Some(to));
        hold(set_timeout_with_handle(move || held.set(None), HOLDS).ok());
        page.remote.send(Command::Fade {
            layer: of.get_value(),
            element: None,
            to: to as f32 / 100.0,
            time: 0.0,
        });
    };
    let clear = move |_| {
        page.remote.send(Command::Clear {
            layer: of.get_value(),
            time: None,
        });
    };
    let value = Signal::derive(move || held.get().or(share.get()).unwrap_or(100.0));
    view! {
        <Turn label=format!("Stmievač vrstvy {name}") setting=SEEN value set />
        <button
            type="button"
            class="ws-button"
            disabled=move || is_empty.get() != Some(false)
            on:click=clear
        >
            "Zhasnúť"
        </button>
    }
}

/// Every layer with its scenes and its fader, the front one first. One without scenes is not there.
#[component]
fn Lanes() -> impl IntoView {
    let page = expect_context::<Page>();
    let cards = cards(page, |state, named| {
        let is_coming = |layer: &Playing| layer.coming.as_ref() == Some(&named.key);
        let words = match state.on(&named.key) {
            _ if state.layers.iter().any(is_coming) => "prichádza",
            Some(_) => "na stene",
            None => "",
        };
        (words, false)
    });
    let is_split = page.of(|state| Some(state.layers.len() > 1));
    let shown = page.of(|state| {
        let made = state.made();
        let has_some = |lane: &Layer| {
            let is_in = |one: &Named| Layer::of(&made, &one.scene) == lane.key;
            let playing = state.layers.iter().find(|layer| layer.key == lane.key);
            state.scenes.iter().any(is_in) || playing.is_some_and(|layer| layer.on.is_some())
        };
        let lanes = lanes(&made).into_iter().filter(has_some);
        Some(lanes.collect::<Vec<_>>())
    });
    let on = page.of(|state| Some(state.on_the_wall().cloned().collect::<Vec<_>>()));
    let is_on = move |key: &str| on.with(|on| on.iter().flatten().any(|on| on == key));
    let press = move |scene| page.remote.send(Command::Start { scene, day: None });
    let lane = move |layer: Layer| {
        let Layer {
            key,
            name,
            aside,
            every,
            ..
        } = layer.clone();
        let label = format!("Vrstva {name}");
        let heading = move || match is_split.get() {
            Some(true) => name.clone(),
            _ => "Scény".into(),
        };
        view! {
            <section class="lane" aria-label=label>
                <div class="lane-head">
                    <h2 class="lane-name">
                        {heading} {aside.then(|| view! { <small>" ukazujú ju len iné vrstvy"</small> })}
                        {every
                            .map(|every| {
                                view! { <small>{format!(" ďalšia scéna príde sama po {every} s")}</small> }
                            })}
                    </h2>
                    <LayerFader layer />
                </div>
                <Scenes cards layer=key press is_current=is_on />
            </section>
        }
    };
    view! {
        <For
            each=move || shown.get().unwrap_or_default()
            key=|one| (one.key.clone(), one.name.clone(), one.aside, one.every)
            children=lane
        />
    }
}

/// A fader for everything that is on the wall. With the next scene they stand as they usually do.
#[component]
fn Elements() -> impl IntoView {
    let page = expect_context::<Page>();
    let on = page.of(|state| {
        let on = state.layers.iter().rev().filter_map(|layer| {
            let of = named(state, &layer.on.as_ref()?.scene)?;
            let elements = of.scene.elements.iter().rev();
            let elements = elements.map(|one| (one.name.clone(), one.waits));
            let elements: Vec<_> = elements.collect();
            (!elements.is_empty()).then(|| (layer.key.clone(), of.scene.name.clone(), elements))
        });
        Some(on.collect::<Vec<_>>())
    });
    move || {
        let on = on.get().unwrap_or_default().into_iter();
        let boxes = on.map(|(layer, scene, elements)| {
            let fader = |(name, waits): (String, bool)| {
                let of = StoredValue::new((layer.clone(), name.clone()));
                let share = of_layer(page, &layer, move |layer| {
                    let share = of.with_value(|(_, name)| layer.faded.get(name).copied());
                    Some(hundredths(share.unwrap_or(if waits { 0.0 } else { 1.0 })))
                });
                let value = Signal::derive(move || share.get().unwrap_or_default());
                let set = move |to: f64| {
                    let (layer, element) = of.get_value();
                    page.remote.send(Command::Fade {
                        layer,
                        element: Some(element),
                        to: to as f32 / 100.0,
                        time: 0.0,
                    });
                };
                view! {
                    <div class="share">
                        <Fader label=format!("{scene}: {name}") setting=SEEN value set />
                        <b>{move || format!("{} %", value.get())}</b>
                        <span>{name}</span>
                    </div>
                }
            };
            let faders = elements.into_iter().map(fader).collect_view();
            view! {
                <section class="part" aria-label=format!("Na stene: {scene}")>
                    <h2>{format!("{scene} ")}<small>"vľavo je to, čo je vpredu"</small></h2>
                    <div class="shares">{faders}</div>
                </section>
            }
        });
        boxes.collect_view()
    }
}

/// The wall itself, a picture after another.
#[component]
fn Now() -> impl IntoView {
    let round = RwSignal::new(0_u32);
    let timer = StoredValue::new(None::<TimeoutHandle>);
    let next = move |after| {
        let handle = set_timeout_with_handle(move || round.update(|round| *round += 1), after);
        timer.set_value(handle.ok());
    };
    on_cleanup(move || {
        if let Some(timer) = timer.try_update_value(Option::take).flatten() {
            timer.clear();
        }
    });
    view! {
        <span class="wall">
            <img
                src=move || at(&format!("/api/v1/wall.jpg?n={}", round.get()))
                alt="Stena"
                on:load=move |_| next(PAUSE)
                on:error=move |_| next(LATER)
            />
        </span>
    }
}
