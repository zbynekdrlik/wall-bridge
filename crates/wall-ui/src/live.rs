//! What is on the wall, and the scenes that can be started.

use crate::{Page, Scenes, Troubles, cards, named, today, words};
use leptos::prelude::*;
use std::time::Duration;
use wall_api::Command;

/// From one picture of the wall to the next.
const PAUSE: Duration = Duration::from_millis(400);
/// After one that did not come.
const LATER: Duration = Duration::from_secs(2);

#[component]
pub fn Live() -> impl IntoView {
    let page = expect_context::<Page>();
    let on = page.of(|state| state.on.clone());
    let name = page.of(|state| {
        let on = state.on.as_ref()?;
        // Its file may be gone.
        let name = named(state, &on.scene).map_or(&on.scene, |named| &named.scene.name);
        Some(name.clone())
    });
    let is_test = page.of(|state| Some(state.is_test));
    let note = move || match on.get() {
        _ if is_test.get() == Some(true) => "testovací obraz panelov, kým sa nespustí scéna".into(),
        Some(on) => format!("príprava: {}", words::day(on.day)),
        None => "zatiaľ nič, scénu spustíš tu alebo na Stream Decku".into(),
    };
    let next = page.of(|state| Some(words::day(state.days.next(today()))));
    let is_behind = Memo::new(move |_| on.get().is_some_and(|on| on.is_behind));
    let is_off = page.of(|state| Some(state.is_off));
    let output = page.of(|state| Some(state.output));
    let output = move || output.get().unwrap_or_default();
    let press = move |scene| page.remote.send(Command::Start { scene, day: None });
    let cards = cards(page, |state, named| {
        let is_coming = state.coming.as_ref() == Some(&named.key);
        let is_on = state.on.as_ref().is_some_and(|on| on.scene == named.key);
        let words = match (is_coming, is_on) {
            (true, _) => "prichádza",
            (_, true) => "na stene",
            _ => "",
        };
        (words, false)
    });
    let is_on = move |key: &str| on.with(|on| on.as_ref().is_some_and(|on| on.scene == key));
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
        <Show when=move || is_behind.get()>
            <section class="part" aria-label="Zmeny v príprave">
                <p class="hint">"Príprava tejto scény sa medzitým zmenila, na stene je ešte pôvodná."</p>
                <button
                    type="button"
                    class="ws-button ws-main"
                    on:click=move |_| page.remote.send(Command::Again {})
                >
                    "Ukázať zmeny na stene"
                </button>
            </section>
        </Show>
        <Scenes cards press is_current=is_on />
        <Troubles />
        <div class="parts">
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
                src=move || format!("/api/v1/wall.jpg?n={}", round.get())
                alt="Stena"
                on:load=move |_| next(PAUSE)
                on:error=move |_| next(LATER)
            />
        </span>
    }
}
