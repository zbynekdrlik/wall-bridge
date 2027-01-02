//! The layers that the scenes come in.

use super::{Here, chance};
use crate::field::{Number, Tick, text};
use leptos::prelude::*;
use wall_core::Layer;
use wstack_look::page::Careful;

/// All of them by their names, the front one first.
#[component]
pub fn Layers() -> impl IntoView {
    let here = expect_context::<Here>();
    let edit = here.edit;
    let keys = edit.of(|now| {
        let layers = now.show.layers.iter().rev();
        layers.map(|one| one.key.clone()).collect::<Vec<_>>()
    });
    let many = Memo::new(move |_| keys.with(Vec::len));
    let row = move |key: String| {
        let of = StoredValue::new(key);
        let layer = move |what: fn(&Layer) -> String| {
            edit.of(move |now| {
                let layers = &now.show.layers;
                let layer = of.with_value(|key| layers.iter().find(|one| one.key == *key));
                layer.map(what).unwrap_or_default()
            })
        };
        let name = layer(|one| one.name.clone());
        let at = Memo::new(move |_| {
            keys.with(|keys| of.with_value(|key| keys.iter().position(|one| one == key)))
        });
        let set_name = move |to: String| {
            if !to.is_empty() {
                edit.change(|now| now.name_layer(&of.get_value(), to));
            }
        };
        let is_used = here.page.of(move |state| {
            let layer = of.with_value(|key| state.layers.iter().find(|one| one.key == *key));
            layer.map(|layer| layer.on.is_some() || layer.coming.is_some())
        });
        let remove = move || edit.change(|now| now.remove_layer(&of.get_value()));
        let away = move || match is_used.get() {
            Some(true) => {
                let why = "Je z nej scéna na stene. Odstrániť sa dá, keď ju v režime Naživo zhasneš. Vtedy sa dá aj zvoliť, či ju vidno na paneloch.";
                view! { <p class="hint">{why}</p> }.into_any()
            }
            _ => view! { <Careful label="Odstrániť" sure="Naozaj odstrániť" press=remove /> }
                .into_any(),
        };
        let is = move |what: fn(&Layer) -> bool| {
            edit.of(move |now| {
                let layers = &now.show.layers;
                of.with_value(|key| layers.iter().any(|one| one.key == *key && what(one)))
            })
        };
        let set = move |to: &dyn Fn(&mut Layer)| {
            edit.change(|now| now.set_layer(&of.get_value(), |layer| to(layer)));
        };
        let is_aside = is(|one| one.aside);
        let put_aside = move |aside| set(&|one| one.aside = aside);
        let aside = move || {
            (is_used.get() != Some(true)).then(|| {
                let name = "Na paneloch ju nevidno, ukazujú ju len iné vrstvy";
                view! { <Tick name value=is_aside set=put_aside /> }
            })
        };
        let is_apart = is(|one| one.apart);
        let put_apart = move |apart| set(&|one| one.apart = apart);
        let begins = is(|one| one.begins);
        let begin = move |begins| set(&|one| one.begins = begins);
        let every = edit.of(move |now| {
            let layers = &now.show.layers;
            let layer = of.with_value(|key| layers.iter().find(|one| one.key == *key));
            f32::from(layer.and_then(|one| one.every).unwrap_or(0))
        });
        // Nothing is the same as never.
        let go_on = move |seconds: f32| {
            let seconds = seconds.round().clamp(0.0, f32::from(u16::MAX)) as u16;
            set(&|one| one.every = Some(seconds).filter(|seconds| *seconds > 0));
        };
        let go = move |is_up| edit.change(|now| now.raise_layer(&of.get_value(), is_up));
        view! {
            <div class="layer">
                <label class="ws-named">
                    <span>"Meno vrstvy"</span>
                    {text(name, set_name)}
                </label>
                {aside}
                <Tick name="Mieša sa len sama v sebe, nie s vrstvami pod ňou" value=is_apart set=put_apart />
                <Tick name="Jej prvá scéna príde sama, keď sa stena zapne" value=begins set=begin />
                <Number name="Ďalšia scéna príde sama po sekundách, 0 je nikdy" value=every set=go_on />
                <div class="keys" role="group" aria-label=move || format!("Vrstva {}", name.get())>
                    <button
                        type="button"
                        class="ws-button"
                        disabled=move || at.get() == Some(0)
                        on:click=move |_| go(true)
                    >
                        "Dopredu"
                    </button>
                    <button
                        type="button"
                        class="ws-button"
                        disabled=move || at.get().is_none_or(|at| at + 1 == many.get())
                        on:click=move |_| go(false)
                    >
                        "Dozadu"
                    </button>
                    {away}
                </div>
            </div>
        }
    };
    view! {
        <section class="part" aria-label="Vrstvy">
            <h2>"Vrstvy "<small>"hore je to, čo je vpredu"</small></h2>
            <p class="hint">
                "Na stene je z každej vrstvy jedna scéna naraz. Nová scéna vymení len tú, ktorá je v tej istej vrstve. Scény bez vrstvy ležia pod všetkými."
            </p>
            <For each=move || keys.get() key=String::clone children=row />
            <div class="keys">
                <button
                    type="button"
                    class="ws-button"
                    on:click=move |_| edit.change(|now| now.add_layer(chance))
                >
                    "+ Nová vrstva"
                </button>
            </div>
        </section>
    }
}
