//! The overview of the card's output sockets (#47), after `docs/mockups/outputs-v1.html`. What it
//! says is decided in `wb_core::sockets`; this file asks for it and draws it.

use crate::presets::{read, visible, REFRESH};
use crate::DOWN_TEXT;
use leptos::prelude::*;
use leptos::task::spawn_local;
use wb_core::sockets::{Card, Overview, Picture, Shown};

#[derive(Clone, PartialEq)]
enum State {
    Loading,
    /// The engine does not answer: what it said before is not shown.
    Down,
    Got(Overview),
}

fn picture(p: &Picture) -> Option<AnyView> {
    let Picture::Part {
        sender,
        width,
        height,
        part,
    } = p
    else {
        return None;
    };
    Some(
        view! {
            <svg class="pic" viewBox=format!("0 0 {width} {height}") role="img"
                aria-label=format!("časť obrazu {sender}")>
                <rect x=part.x y=part.y width=part.width height=part.height
                    fill="#0969da" fill-opacity=".8"/>
            </svg>
        }
        .into_any(),
    )
}

fn display(d: &Shown) -> impl IntoView {
    let rows = d.rows().map(|(label, value)| {
        view! { <dt>{label}</dt><dd class:now=label == "Ide teraz">{value}</dd> }
    });
    view! {
        <p class="what">{d.title()}</p>
        {d.picture.as_ref().and_then(picture)}
        <dl>{rows.collect_view()}</dl>
    }
}

fn card(c: &Card) -> impl IntoView {
    let (class, state) = c.state();
    let free = c.display.is_none() && c.missing.is_none() && !c.unknown;
    view! {
        <div class="card socket" class:miss=c.missing.is_some() class:empty=free>
            <div class="top"><strong>{c.title()}</strong><span class=class>{state}</span></div>
            {free.then(|| view! { <p class="what free">"Nič nie je zapojené, alebo je displej vypnutý."</p> })}
            {c.unknown.then(|| view! { <p class="what">"Karta nepovedala, či je tu displej."</p> })}
            {c.missing_text().map(|t| view! {
                <p class="what">{t}</p>
                <p class="hint">"Skontroluj kábel a či je displej zapnutý."</p>
            })}
            {c.display.as_ref().map(display)}
        </div>
    }
}

/// The section with every socket of the card.
#[component]
pub fn Sockets() -> impl IntoView {
    let state = RwSignal::new(State::Loading);
    let reading = RwSignal::new(false);
    let refresh = move || {
        if reading.get_untracked() {
            return;
        }
        reading.set(true);
        spawn_local(async move {
            let now = match read::<Overview>("/api/sockets").await {
                Ok(o) => State::Got(o),
                Err(_) => State::Down,
            };
            reading.set(false);
            if state.with_untracked(|s| *s != now) {
                state.set(now);
            }
        });
    };
    refresh();
    set_interval(
        move || {
            if visible() {
                refresh();
            }
        },
        REFRESH,
    );
    let summary = move || match state.get() {
        State::Loading => ("", String::new()),
        State::Down => ("failed", DOWN_TEXT.to_string()),
        State::Got(o) => o.summary(),
    };
    let cards = move || match state.get() {
        State::Got(o) => o.cards.iter().map(card).collect_view(),
        _ => vec![],
    };
    view! {
        <section id="sockets">
            <h2>"Výstupy karty NVIDIA"</h2>
            <p class="hint">
                "Všetky zásuvky na karte. Prehľad sa mení sám, keď niečo zapojíš alebo vytiahneš. Pripojený znamená, že karta displej vidí, nie že displej svieti."
            </p>
            <p id="sockets-sum" class=move || summary().0>{move || summary().1}</p>
            <div class="grid">{cards}</div>
        </section>
    }
}
