//! A text of a scene. It is saved while somebody writes.

use crate::Page;
use crate::draft::Spot;
use leptos::prelude::*;

/// `usual` is what the scene has when nothing was ever chosen.
#[component]
pub fn TextField(spot: Spot, usual: String) -> impl IntoView {
    let choices = expect_context::<Page>().choices;
    let name = spot.element.clone();
    let shown = choices.shown(spot.clone());
    let is_refused = choices.is_refused(spot.clone());
    let spot = StoredValue::new(spot);
    view! {
        <label class="ws-named">
            <span>{name} <Show when=move || is_refused.get()>" · neuložené"</Show></span>
            <textarea
                class="ws-field"
                rows="3"
                prop:value=move || shown.get().unwrap_or_else(|| usual.clone())
                on:input=move |event| choices.write(spot.get_value(), event_target_value(&event))
                on:change=move |_| choices.save(spot.get_value())
            ></textarea>
        </label>
    }
}
