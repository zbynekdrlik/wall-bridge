//! An element that has the picture of another program, or of a camera in the network.

use super::element::One;
use crate::field::{Choose, Select, text};
use crate::shows::at;
use gloo_net::http::Request;
use gloo_timers::future::TimeoutFuture;
use leptos::prelude::*;
use leptos::task::spawn_local;
use wall_core::Source;

/// From one look into the network to the next, in milliseconds.
const AGAIN: u32 = 3000;

#[component]
pub fn Live(one: One) -> impl IntoView {
    const FROM: &[(bool, &str)] = &[(false, "Program na tomto počítači"), (true, "Sieť (NDI)")];
    let is_ndi = one.of(|one| matches!(one.source, Source::Ndi(_)));
    let pictures = one.pictures();
    let from = move |ndi: bool| {
        let first = pictures.with_untracked(|all| all.iter().flatten().next().cloned());
        one.change(|one| {
            one.source = match ndi {
                true => Source::Ndi(String::new()),
                false => Source::Live(first.unwrap_or_default()),
            };
        });
    };
    let which = move || match is_ndi.get() {
        true => view! { <OfNetwork one /> }.into_any(),
        false => view! { <OfProgram one /> }.into_any(),
    };
    view! {
        <div class="field">
            <Choose name="Odkiaľ je" all=FROM value=is_ndi set=from />
        </div>
        <div class="field">{which}</div>
        <p class="hint">"Na stene je, len keď ho ten program alebo kamera práve dáva. Tu je namiesto neho sivá plocha."</p>
    }
}

#[component]
fn OfProgram(one: One) -> impl IntoView {
    let pictures = one.pictures();
    let all = Signal::derive(move || {
        let names = pictures.get().unwrap_or_default().into_iter();
        names.map(|name| (name.clone(), name)).collect::<Vec<_>>()
    });
    let now = one.of(|one| match &one.source {
        Source::Live(name) => name.clone(),
        _ => String::new(),
    });
    let set = move |name| one.change(|one| one.source = Source::Live(name));
    view! { <Select name="Obraz programu" all value=now set /> }
}

/// The names of those that send now, and a field for one that is not there yet.
#[component]
fn OfNetwork(one: One) -> impl IntoView {
    let now = one.of(|one| match &one.source {
        Source::Ndi(name) => name.clone(),
        _ => String::new(),
    });
    let set = move |name| one.change(|one| one.source = Source::Ndi(name));
    let senders = senders();
    let is_there = move |names: &Vec<String>| now.with(|now| names.contains(now));
    let hint = move || match senders.get() {
        None => "Hľadám, kto v sieti vysiela…",
        Some(None) => "Tento počítač teraz nevidí, kto v sieti vysiela. Meno sa dá napísať.",
        Some(Some(names)) if names.is_empty() => {
            "V sieti teraz nikto nevysiela. Meno sa dá napísať."
        }
        Some(Some(names)) if !is_there(&names) && !now.with(String::is_empty) => {
            "Zdroj s týmto menom teraz v sieti nevysiela."
        }
        Some(Some(_)) => "Vyber, kto v sieti vysiela, alebo napíš celé meno.",
    };
    let key = move |name: String| {
        let of = StoredValue::new(name.clone());
        view! {
            <button
                type="button"
                aria-pressed=move || of.with_value(|name| now.with(|now| now == name)).to_string()
                on:click=move |_| set(of.get_value())
            >
                {name}
            </button>
        }
    };
    let names = move || senders.get().flatten().unwrap_or_default();
    view! {
        <p class="hint" role="status">{hint}</p>
        <div class="ws-modes choose senders" role="group" aria-label="Kto v sieti vysiela">
            <For each=names key=String::clone children=key />
        </div>
        <label class="ws-named">
            <span>"Meno zdroja v sieti"</span>
            {text(now, set)}
        </label>
    }
}

/// Who sends in the network, asked again as long as somebody sees it. First nobody knows; the inner None
/// is when the computer does not see it.
fn senders() -> RwSignal<Option<Option<Vec<String>>>> {
    let found = RwSignal::new(None);
    spawn_local(async move {
        // It is given back when what shows it is gone.
        while found.try_set(Some(ask().await)).is_none() {
            TimeoutFuture::new(AGAIN).await;
        }
    });
    found
}

async fn ask() -> Option<Vec<String>> {
    let answer = Request::get(&at("/api/v1/senders")).send().await.ok()?;
    answer.json().await.ok().filter(|_| answer.ok())
}
