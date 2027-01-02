//! A show that is made out of a deck of Resolume Arena, and what of it is not as it was there.

use crate::field::Select;
use crate::shows::at;
use crate::{Page, words};
use gloo_net::http::{Request, Response};
use leptos::prelude::*;
use leptos::task::spawn_local;
use wall_api::{ArenaDeck, ArenaHas, Code, Command, FromArena};
use wstack_state::Failed;

const AWAY: &str = "Program steny neodpovedá, skús to znova";

/// The answer to something that the page has asked, or why there is none.
async fn sent(request: Request) -> Result<Response, String> {
    let answer = request.send().await.map_err(|_| AWAY)?;
    if answer.ok() {
        return Ok(answer);
    }
    let refused = answer.json::<Failed<Code>>().await.map_err(|_| AWAY)?;
    Err(refused.error.message)
}

async fn has() -> Result<ArenaHas, String> {
    let request = Request::get(&at("/api/v1/arena")).build();
    let answer = sent(request.map_err(|_| AWAY)?).await?;
    answer.json().await.map_err(|_| AWAY.into())
}

async fn decks_of(composition: &str) -> Result<Vec<ArenaDeck>, String> {
    let composition = js_sys::encode_uri_component(composition);
    let request = Request::get(&at(&format!("/api/v1/arena/{composition}"))).build();
    let answer = sent(request.map_err(|_| AWAY)?).await?;
    answer.json().await.map_err(|_| AWAY.into())
}

async fn make(from: &FromArena) -> Result<(), String> {
    let request = Request::post(&at("/api/v1/arena")).json(from);
    sent(request.map_err(|_| AWAY)?).await.map(drop)
}

/// Which deck becomes a show, and the stage that it gets. Nothing is seen of it where there is no Arena.
/// `new` is the key and the name of the show, when it can have that name.
#[component]
pub fn OfArena(
    new: impl Fn() -> Option<(String, String)> + Copy + Send + Sync + 'static,
    is_busy: RwSignal<bool>,
    done: impl Fn() + Copy + Send + Sync + 'static,
) -> impl IntoView {
    let all = RwSignal::new(ArenaHas::default());
    let composition = RwSignal::new(String::new());
    let decks = RwSignal::new(Vec::<ArenaDeck>::new());
    let deck = RwSignal::new(String::new());
    let preset = RwSignal::new(String::new());
    let trouble = RwSignal::new(None::<String>);
    spawn_local(async move {
        if let Ok(has) = has().await {
            all.try_set(has);
        }
    });
    let set_deck = move |to: String| {
        let of = |decks: &Vec<ArenaDeck>| decks.get(to.parse::<usize>().ok()?)?.preset.clone();
        preset.set(decks.with_untracked(of).unwrap_or_default());
        deck.set(to);
    };
    let set_composition = move |to: String| {
        decks.set(Vec::new());
        set_deck(String::new());
        trouble.set(None);
        composition.set(to.clone());
        spawn_local(async move {
            let all = decks_of(&to).await;
            // Somebody may have chosen another one since.
            if composition.try_get_untracked() != Some(to) {
                return;
            }
            match all {
                Ok(all) => drop(decks.try_set(all)),
                Err(why) => drop(trouble.try_set(Some(why))),
            }
        });
    };
    let can = move || !is_busy.get() && new().is_some() && !deck.with(String::is_empty);
    let press = move |_| {
        let Some(((key, name), deck)) = untrack(new).zip(deck.get_untracked().parse().ok()) else {
            return;
        };
        let from = FromArena {
            key,
            name,
            composition: composition.get_untracked(),
            deck,
            preset: Some(preset.get_untracked()).filter(|preset| !preset.is_empty()),
        };
        is_busy.set(true);
        trouble.set(None);
        spawn_local(async move {
            match make(&from).await {
                Ok(()) => done(),
                Err(why) => drop(trouble.try_set(Some(why))),
            }
            is_busy.try_set(false);
        });
    };
    let first = |words: &str| vec![(String::new(), words.to_owned())];
    let same = |names: &[String]| names.iter().map(|one| (one.clone(), one.clone())).collect();
    let compositions = move || {
        let all: Vec<_> = all.with(|has| same(&has.compositions));
        [first("Vyber kompozíciu"), all].concat()
    };
    let named = move || {
        let named = |(at, deck): (usize, &ArenaDeck)| {
            (at.to_string(), format!("{}. {}", at + 1, deck.name))
        };
        let all: Vec<_> = decks.with(|all| all.iter().enumerate().map(named).collect());
        [first("Vyber deck"), all].concat()
    };
    let presets = move || {
        let all: Vec<_> = all.with(|has| same(&has.presets));
        [first("Pódium ako má toto predstavenie"), all].concat()
    };
    view! {
        <Show when=move || all.with(|has| !has.compositions.is_empty())>
            <div class="field" role="group" aria-label="Z Resolume Areny">
                <h3>"Alebo z Resolume Areny"</h3>
                <Select
                    name="Kompozícia"
                    all=Signal::derive(compositions)
                    value=composition
                    set=set_composition
                />
                <Show when=move || decks.with(|decks| !decks.is_empty())>
                    <Select name="Deck" all=Signal::derive(named) value=deck set=set_deck />
                    <Select
                        name="Preset výstupov"
                        all=Signal::derive(presets)
                        value=preset
                        set=move |to| preset.set(to)
                    />
                </Show>
                <div class="keys">
                    <button type="button" class="ws-button" disabled=move || !can() on:click=press>
                        "Vytvoriť z decku"
                    </button>
                </div>
                <p class="arriving" role="status">
                    {move || trouble.get().map(|why| view! { <span class="bad">{why}</span> })}
                </p>
                <p class="hint after">
                    "Každá skupina vrstiev bude vrstva a každý stĺpec scéna. Filmy, obrázky a písma prídu s ním. V Arene sa nič nezmení."
                </p>
            </div>
        </Show>
    }
}

/// What is not as it was in Arena, until somebody says that they have read it.
#[component]
pub fn Notes() -> impl IntoView {
    let page = expect_context::<Page>();
    let notes = page.of(|state| Some(state.notes.clone()));
    let notes = Memo::new(move |_| notes.get().unwrap_or_default());
    let line = |note: String| view! { <li>{note}</li> };
    view! {
        <Show when=move || notes.with(|notes| !notes.is_empty())>
            <details class="elsewhere notes">
                <summary>{move || words::notes(notes.with(Vec::len))}</summary>
                <ul>{move || notes.get().into_iter().map(line).collect_view()}</ul>
                <div class="keys">
                    <button
                        type="button"
                        class="ws-button"
                        on:click=move |_| page.remote.send(Command::NotesRead {})
                    >
                        "Prečítané, už to neukazovať"
                    </button>
                </div>
            </details>
        </Show>
    }
}
