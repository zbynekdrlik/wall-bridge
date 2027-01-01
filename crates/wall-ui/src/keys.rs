//! What is above everything that somebody changes here: its name, steps back, and the key that saves it.

use crate::edit::{Edit, Work};
use leptos::prelude::*;

/// `children` are keys of its own, between those for the steps and the one that saves.
#[component]
pub fn Keys<T: Work>(
    edit: Edit<T>,
    #[prop(into)] name: Signal<String>,
    children: Children,
) -> impl IntoView {
    let is_ours = Memo::new(move |_| edit.is_ours());
    let is_wrong = Memo::new(move |_| !edit.wrong().is_empty());
    view! {
        <p class="caption">
            <b>{name}</b>
            <Show when=move || is_ours.get()>
                <span class="badge new">"Neuložené zmeny"</span>
            </Show>
            <span class="keys">
                <button
                    type="button"
                    class="ws-button"
                    disabled=move || !edit.can_go_back()
                    on:click=move |_| edit.back()
                >
                    "Späť"
                </button>
                <button
                    type="button"
                    class="ws-button"
                    disabled=move || !is_ours.get()
                    on:click=move |_| edit.drop()
                >
                    "Zahodiť zmeny"
                </button>
                {children()}
                <button
                    type="button"
                    class="ws-button ws-main"
                    disabled=move || !is_ours.get() || is_wrong.get()
                    on:click=move |_| edit.save()
                >
                    "Uložiť"
                </button>
            </span>
        </p>
    }
}

/// Lines that need a look. Nothing when there are none.
pub fn trouble(name: &'static str, lines: Vec<String>) -> impl IntoView {
    (!lines.is_empty()).then(|| {
        let lines = lines.into_iter().map(|line| view! { <li>{line}</li> });
        view! {
            <section class="part trouble" aria-label=name>
                <h2>{name}</h2>
                <ul>{lines.collect_view()}</ul>
            </section>
        }
    })
}

/// Why it cannot be saved.
#[component]
pub fn Wrong<T: Work>(edit: Edit<T>) -> impl IntoView {
    let wrong = Memo::new(move |_| edit.wrong());
    move || trouble("Takto sa to nedá uložiť", wrong.get())
}
