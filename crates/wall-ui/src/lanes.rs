//! The scenes as buttons, in the layers that they come in.

use crate::{Card, Page, Picture, still};
use leptos::prelude::*;
use wall_api::{Named, State};
use wall_core::Layer;

/// The scenes of no layer, which lie under all others.
pub const GROUND: &str = "Základ";

/// The layers as people see them: the front one first, and last what lies under them.
pub fn lanes(layers: &[Layer]) -> Vec<Layer> {
    let ground = Layer {
        key: String::new(),
        name: GROUND.into(),
        ..Layer::default()
    };
    layers.iter().rev().cloned().chain([ground]).collect()
}

/// The scenes that the server has. `beside` says what stands beside the name, and whether it warns.
pub fn cards(
    page: Page,
    beside: impl Fn(&State, &Named) -> (&'static str, bool) + Copy + Send + Sync + 'static,
) -> Memo<Vec<Card>> {
    let cards = page.of(move |state| {
        let made = state.made();
        let card = |named: &Named| {
            let (beside, warns) = beside(state, named);
            Card {
                key: named.key.clone(),
                name: named.scene.name.clone(),
                layer: Layer::of(&made, &named.scene).into(),
                address: still(page, state, named),
                beside,
                warns,
            }
        };
        Some(state.scenes.iter().map(card).collect())
    });
    Memo::new(move |_| cards.get().unwrap_or_default())
}

/// The scenes of one layer.
#[component]
pub fn Scenes(
    #[prop(into)] cards: Signal<Vec<Card>>,
    #[prop(into)] layer: String,
    press: impl Fn(String) + Copy + Send + Sync + 'static,
    is_current: impl Fn(&str) -> bool + Copy + Send + Sync + 'static,
) -> impl IntoView {
    let page = expect_context::<Page>();
    let keys = Memo::new(move |_| {
        cards.with(|cards| {
            let cards = cards.iter().filter(|one| one.layer == layer);
            cards.map(|one| one.key.clone()).collect::<Vec<_>>()
        })
    });
    let card = move |key: String| {
        let of = StoredValue::new(key.clone());
        let card = Memo::new(move |_| {
            let card = cards.with(|cards| cards.iter().find(|one| one.key == key).cloned());
            card.unwrap_or_default()
        });
        let is_on = page.of(move |state| Some(of.with_value(|key| state.on(key).is_some())));
        view! {
            <button
                type="button"
                class="scene"
                class:live=move || page.is_live() && is_on.get() == Some(true)
                aria-current=move || of.with_value(|key| is_current(key)).to_string()
                on:click=move |_| press(of.get_value())
            >
                // The name stands under it.
                <Picture
                    name=Signal::stored(String::new())
                    address=Signal::derive(move || card.get().address)
                />
                <span>
                    <span>{move || card.get().name}</span>
                    <i class:old=move || card.get().warns>{move || card.get().beside}</i>
                </span>
            </button>
        }
    };
    view! {
        <div class="scenes">
            <For each=move || keys.get() key=String::clone children=card />
        </div>
    }
}

/// All scenes, those of each layer together when there are any layers.
#[component]
pub fn InLayers(
    #[prop(into)] cards: Signal<Vec<Card>>,
    #[prop(into)] layers: Signal<Vec<Layer>>,
    press: impl Fn(String) + Copy + Send + Sync + 'static,
    is_current: impl Fn(&str) -> bool + Copy + Send + Sync + 'static,
) -> impl IntoView {
    let is_split = Memo::new(move |_| layers.with(|layers| !layers.is_empty()));
    let shown = Memo::new(move |_| {
        let has_some = |key: &str| cards.with(|cards| cards.iter().any(|one| one.layer == key));
        let lanes = layers.with(|layers| lanes(layers)).into_iter();
        lanes.filter(|one| has_some(&one.key)).collect::<Vec<_>>()
    });
    let lane = move |Layer { key, name, .. }: Layer| {
        view! {
            <Show when=move || is_split.get()>
                <h2 class="lane-name">{name.clone()}</h2>
            </Show>
            <Scenes cards layer=key press is_current />
        }
    };
    view! {
        <For
            each=move || shown.get()
            key=|one| (one.key.clone(), one.name.clone())
            children=lane
        />
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_front_layer_is_first_and_what_lies_under_all_is_last() {
        let layer = |key: &str, name: &str| Layer {
            key: key.into(),
            name: name.into(),
            ..Layer::default()
        };
        let of = |made: &[Layer]| lanes(made).into_iter().map(|one| (one.key, one.name));
        let ground = (String::new(), GROUND.to_owned());
        assert!(of(&[]).eq([ground.clone()]));
        let made = [layer("mena", "Mená"), layer("loga", "Logá")];
        let [names, logos] = ["mena Mená", "loga Logá"].map(|one| {
            let (key, name) = one.split_once(' ').unwrap();
            (key.to_owned(), name.to_owned())
        });
        assert!(of(&made).eq([logos, names, ground]));
    }
}
