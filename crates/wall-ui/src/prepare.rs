//! What is prepared for a day: films, texts, and the look of all scenes.

use crate::draft::{self, Place, Spot};
use crate::field::{Select, TextField};
use crate::lanes::{InLayers, cards};
use crate::shows::at;
use crate::words::{self, Content};
use crate::{Page, Picture, named};
use leptos::prelude::*;
use wall_core::{Colour, Element, Source, Style};
use wstack_look::page::Stepper;
use wstack_look::{Scale, Setting, Unit};

const SIZE: Setting = Setting::new(Scale::even(10.0, 360.0), Unit::Bare).decimals(0);

/// The scene that is prepared: the one somebody chose, or else the first with something to prepare.
fn current(page: Page) -> Memo<Option<String>> {
    page.of(move |state| {
        let chosen = page.chosen.get().filter(|key| named(state, key).is_some());
        chosen.or_else(|| {
            let has_some = |one: &&wall_api::Named| words::prepared(one).next().is_some();
            let first = state.scenes.iter().find(has_some);
            first.or(state.scenes.first()).map(|one| one.key.clone())
        })
    })
}

#[component]
pub fn Prepare() -> impl IntoView {
    let page = expect_context::<Page>();
    let current = current(page);
    let name = page.of(move |state| Some(named(state, &current.get()?)?.scene.name.clone()));
    let choose = move |event| {
        // A browser gives nothing while the day is only half written.
        if let Ok(day) = event_target_value(&event).parse() {
            page.day.set(day);
        }
    };
    let cards = cards(page, move |state, named| {
        let content = Content::of(state, page.day.get(), named);
        let warns = matches!(content, Content::Old | Content::Never | Content::Gone);
        (content.words(), warns)
    });
    let address = Memo::new(move |_| {
        let current = current.get()?;
        cards.with(|cards| Some(cards.iter().find(|one| one.key == current)?.address.clone()))
    });
    let top = move || {
        let address = Signal::derive(move || address.get().unwrap_or_default());
        let has_some = current.with(Option::is_some);
        has_some.then(|| view! { <Picture name="Náhľad steny".to_owned() address /> })
    };
    let layers = page.of(|state| Some(state.made()));
    let layers = Signal::derive(move || layers.get().unwrap_or_default());
    let press = move |key| page.chosen.set(Some(key));
    let is_current = move |key: &str| current.with(|now| now.as_deref() == Some(key));
    view! {
        <div class="top">
            <p class="caption">
                <b>{move || name.get()}</b>
                <span class="badge">"Náhľad, stena sa nemení"</span>
                <label class="day">
                    <span>{move || words::day(page.day.get())}</span>
                    <input
                        type="date"
                        class="ws-field"
                        aria-label="Deň"
                        prop:value=move || page.day.get().to_string()
                        on:change=choose
                    />
                </label>
            </p>
            {top}
        </div>
        <InLayers cards layers press is_current />
        <crate::Troubles />
        <div class="parts">
            {move || current.get().map(|scene| view! { <Parts scene /> })}
            <crate::bring::NewFilm />
            <Look />
        </div>
    }
}

/// What can be chosen in this scene.
#[component]
fn Parts(scene: String) -> impl IntoView {
    let page = expect_context::<Page>();
    let scene = StoredValue::new(scene);
    let shown = page.of(move |state| scene.with_value(|scene| named(state, scene).cloned()));
    let spot = move |element: &Element| Spot {
        day: page.day.get(),
        scene: scene.get_value(),
        element: element.name.clone(),
    };
    let elements = Memo::new(move |_| {
        let named = shown.get();
        let elements = named.iter().flat_map(words::prepared);
        elements
            .map(|one| (spot(one), one.source.clone()))
            .collect::<Vec<_>>()
    });
    let content = page.of(move |state| {
        let named = scene.with_value(|scene| named(state, scene))?;
        Some(Content::of(state, page.day.get(), named))
    });
    // All of it is chosen again as it is, and so it is of this day.
    let keep = move |_| {
        let state = page.remote.state.get_untracked();
        for (spot, _) in elements.get_untracked() {
            if let Some(value) = state.as_deref().and_then(|state| spot.told(state)) {
                page.remote.send(spot.ask(value.clone(), Some(value)));
            }
        }
    };
    let part = move |(spot, source): (Spot, Source)| match source {
        Source::File(usual) => view! { <Films spot usual /> }.into_any(),
        Source::Text(usual) => view! {
            <section class="part">
                <TextField spot usual />
            </section>
        }
        .into_any(),
        _ => ().into_any(),
    };
    view! {
        <Show when=move || content.get() == Some(Content::Fixed)>
            <section class="part">
                <h2>"Obsah scény"</h2>
                <p class="hint">"Táto scéna sa nepripravuje, je stále rovnaká alebo do nej obsah príde sám."</p>
            </section>
        </Show>
        <Show when=move || content.get() == Some(Content::Old)>
            <section class="part">
                <h2>"Obsah je z minula"</h2>
                <p class="hint">"Zmeň, čo treba, alebo povedz, že platí aj na tento deň."</p>
                <button type="button" class="ws-button" on:click=keep>"Nechať ako minule"</button>
            </section>
        </Show>
        <Show when=move || content.get() == Some(Content::Gone)>
            <section class="part">
                <h2>"Chýba film"</h2>
                <p class="hint">"Vybraný film už v počítači nie je. Vyber iný, alebo ho znova nahraj."</p>
            </section>
        </Show>
        <For each=move || elements.get() key=|(spot, source)| (spot.clone(), format!("{source:?}")) children=part />
    }
}

#[component]
fn Films(spot: Spot, usual: String) -> impl IntoView {
    let name = spot.element.clone();
    view! {
        <section class="part" aria-label=name.clone()>
            <h2>{name.clone()}</h2>
            <FilmFor spot usual />
        </section>
    }
}

/// The film of an element for a day. `usual` is what the scene has when nothing was ever chosen.
#[component]
pub fn FilmFor(spot: Spot, usual: String) -> impl IntoView {
    let choices = expect_context::<Page>().choices;
    let chosen = choices.shown(spot.clone());
    let spot = StoredValue::new(spot);
    let now = Signal::derive(move || chosen.get().unwrap_or_else(|| usual.clone()));
    view! { <AllFilms now set=move |file| choices.set(spot.get_value(), file) /> }
}

/// Every film and photo that is there, to choose one.
#[component]
pub fn AllFilms(
    now: Signal<String>,
    set: impl Fn(String) + Copy + Send + Sync + 'static,
) -> impl IntoView {
    let page = expect_context::<Page>();
    let media = page.of(|state| Some(state.media.clone()));
    let wall = page.of(|state| Some(words::wall(state)));
    let film = move |file: String| {
        let of = StoredValue::new(file.clone());
        let name = String::from(js_sys::encode_uri_component(&file));
        let address = move || {
            at(&format!(
                "/api/v1/media/{name}?v={}",
                wall.get().unwrap_or_default()
            ))
        };
        view! {
            <button
                type="button"
                aria-pressed=move || of.with_value(|file| now.with(|now| now == file)).to_string()
                on:click=move |_| set(of.get_value())
            >
                <span class="wall"><img src=address alt="" loading="lazy" /></span>
                {words::title(&file).to_owned()}
            </button>
        }
    };
    view! {
        <div class="films">
            <For each=move || media.get().unwrap_or_default() key=String::clone children=film />
        </div>
    }
}

/// The files of letters, each with what people read.
pub fn fonts(page: Page) -> Signal<Vec<(String, String)>> {
    let fonts = page.of(|state| {
        let fonts = state.fonts.iter();
        let fonts = fonts.map(|file| (file.clone(), words::title(file).to_owned()));
        Some(fonts.collect::<Vec<_>>())
    });
    Signal::derive(move || fonts.get().unwrap_or_default())
}

/// The styles of letters, which all scenes share.
#[component]
fn Look() -> impl IntoView {
    let page = expect_context::<Page>();
    let names = page.of(|state| Some(state.look.styles.keys().cloned().collect::<Vec<_>>()));
    view! {
        <section class="part" aria-label="Vzhľad">
            <h2>"Vzhľad "<small>"platí naraz pre všetky scény"</small></h2>
            <For
                each=move || names.get().unwrap_or_default()
                key=String::clone
                children=|name| view! { <Letters name /> }
            />
        </section>
    }
}

#[component]
fn Letters(name: String) -> impl IntoView {
    let page = expect_context::<Page>();
    let of = StoredValue::new(draft::Letters(name.clone()));
    let style = page.styles.shown(of.get_value());
    let change = move |how: &dyn Fn(&mut Style)| {
        if let Some(mut style) = style.get_untracked() {
            how(&mut style);
            page.styles.set(of.get_value(), style);
        }
    };
    let size = Signal::derive(move || style.get().map_or(10.0, |style| f64::from(style.size)));
    let colour = move || style.get().map(|style| String::from(style.colour));
    let font = Signal::derive(move || style.get().map(|style| style.font).unwrap_or_default());
    view! {
        <div class="style" role="group" aria-label=name.clone()>
            <b>{name.clone()}</b>
            <Stepper
                label="Veľkosť"
                setting=SIZE
                value=size
                set=move |size| change(&|style| style.size = size as f32)
                by=5.0
                less="menšie"
                more="väčšie"
            />
            <input
                type="color"
                aria-label="Farba"
                prop:value=colour
                on:change=move |event| {
                    if let Ok(colour) = Colour::try_from(event_target_value(&event)) {
                        change(&|style| style.colour = colour);
                    }
                }
            />
            <Select
                name="Písmo"
                all=fonts(page)
                value=font
                set=move |font| change(&|style| style.font.clone_from(&font))
            />
        </div>
    }
}
