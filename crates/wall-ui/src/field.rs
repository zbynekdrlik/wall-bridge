//! Fields that somebody writes into.

use crate::Page;
use crate::draft::Spot;
use leptos::ev::KeyboardEvent;
use leptos::prelude::*;
use wall_core::Colour;
use web_sys::{Event, HtmlInputElement};

/// A text of a scene. It is saved while somebody writes. `usual` is what the scene has when nothing was ever chosen.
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
                on:input=move |event| {
                    if let Some(spot) = spot.try_get_value() {
                        choices.write(spot, event_target_value(&event));
                    }
                }
                on:change=move |_| {
                    spot.try_get_value().into_iter().for_each(|spot| choices.save(spot));
                }
            ></textarea>
        </label>
    }
}

/// Something short, which is taken when somebody is done with it. What is not taken goes away again.
pub fn text(value: Memo<String>, set: impl Fn(String) + Copy + 'static) -> impl IntoView {
    let done = move |event: Event| {
        let input: HtmlInputElement = event_target(&event);
        // A browser tells it also of a field that is just taken away.
        if value.try_get_untracked().is_some() {
            set(input.value().trim().to_owned());
        }
        if let Some(now) = value.try_get_untracked() {
            input.set_value(&now);
        }
    };
    view! { <input class="ws-field" prop:value=move || value.get() on:change=done /> }
}

/// As people write it: no more than two places behind the point.
fn written(number: f32) -> String {
    let number = (f64::from(number) * 100.0).round() / 100.0;
    // Nothing is never written with a minus.
    (number + 0.0).to_string().replace('.', ",")
}

fn read(text: &str) -> Option<f32> {
    let number: f32 = text.trim().replace(',', ".").parse().ok()?;
    number.is_finite().then_some(number)
}

/// A number. The arrow keys make it larger and smaller, with Shift by ten.
#[component]
pub fn Number(
    name: &'static str,
    #[prop(into)] value: Signal<f32>,
    set: impl Fn(f32) + Copy + 'static,
) -> impl IntoView {
    // What it is written as stays when it is no other number: the value may have more places.
    let take = move |input: &HtmlInputElement| {
        let (text, was) = (input.value(), value.try_get_untracked());
        let to = read(&text).filter(|_| was.is_some_and(|was| text != written(was)));
        to.into_iter().for_each(set);
    };
    let show = move |input: &HtmlInputElement| {
        if let Some(now) = value.try_get_untracked() {
            input.set_value(&written(now));
        }
    };
    let done = move |event: Event| {
        let input = event_target(&event);
        take(&input);
        show(&input);
    };
    let key = move |event: KeyboardEvent| {
        let by = match event.key().as_str() {
            "ArrowUp" => 1.0,
            "ArrowDown" => -1.0,
            _ => return,
        };
        event.prevent_default();
        let input = event_target(&event);
        take(&input);
        if let Some(now) = value.try_get_untracked() {
            set(now + if event.shift_key() { 10.0 * by } else { by });
        }
        show(&input);
    };
    view! {
        <label class="ws-named">
            <span>{name}</span>
            <input
                class="ws-field"
                inputmode="decimal"
                prop:value=move || written(value.get())
                on:change=done
                on:keydown=key
            />
        </label>
    }
}

/// A number from `least` to `most`, which goes with the finger until it is let go.
#[component]
pub fn Slide(
    name: &'static str,
    #[prop(into)] value: Signal<f32>,
    /// Nothing, when it is not said.
    #[prop(optional)]
    least: f32,
    most: f32,
    /// Stands behind the number.
    unit: &'static str,
    set: impl Fn(f32) + Copy + 'static,
    end: impl Fn() + Copy + 'static,
) -> impl IntoView {
    view! {
        <label class="slide">
            <span>{name}</span>
            <input
                type="range"
                min=least
                max=most
                prop:value=move || value.get().to_string()
                on:input=move |event| {
                    event_target_value(&event).parse().into_iter().for_each(set);
                }
                on:change=move |_| end()
            />
            <output>{move || format!("{} {unit}", written(value.get()))}</output>
        </label>
    }
}

/// Something that is so, or not.
#[component]
pub fn Tick(
    name: &'static str,
    #[prop(into)] value: Signal<bool>,
    set: impl Fn(bool) + Copy + 'static,
) -> impl IntoView {
    view! {
        <label class="ws-tick">
            <input
                type="checkbox"
                prop:checked=move || value.get()
                on:change=move |event| set(event_target_checked(&event))
            />
            <span>{name}</span>
        </label>
    }
}

/// One of a few, all of which are seen.
#[component]
pub fn Choose<V>(
    name: &'static str,
    all: &'static [(V, &'static str)],
    #[prop(into)] value: Signal<V>,
    set: impl Fn(V) + Copy + 'static,
) -> impl IntoView
where
    V: Copy + PartialEq + Send + Sync + 'static,
{
    let key = move |(one, words): (V, &'static str)| {
        view! {
            <button
                type="button"
                aria-pressed=move || (value.get() == one).to_string()
                on:click=move |_| set(one)
            >
                {words}
            </button>
        }
    };
    view! {
        <div class="ws-modes choose" class:pairs=all.len() == 4 role="group" aria-label=name>
            {all.iter().copied().map(key).collect_view()}
        </div>
    }
}

/// One of many, each with what people read. One that is chosen and not among them is there all the same.
#[component]
pub fn Select(
    name: &'static str,
    #[prop(into)] all: Signal<Vec<(String, String)>>,
    #[prop(into)] value: Signal<String>,
    set: impl Fn(String) + Copy + 'static,
) -> impl IntoView {
    let choices = move || {
        let (mut all, now) = (all.get(), value.get());
        if !all.iter().any(|(one, _)| *one == now) {
            all.push((now.clone(), now.clone()));
        }
        let choice = move |(one, words): (String, String)| {
            let is_it = one == now;
            view! { <option value=one selected=is_it>{words}</option> }
        };
        all.into_iter().map(choice).collect_view()
    };
    view! {
        <div class="ws-select">
            <select
                class="ws-field"
                aria-label=name
                on:change=move |event| set(event_target_value(&event))
            >
                {choices}
            </select>
        </div>
    }
}

/// A colour, which is seen while somebody looks for it. `end` is when they have it.
#[component]
pub fn Pick(
    name: &'static str,
    #[prop(into)] value: Signal<Colour>,
    set: impl Fn(Colour) + Copy + 'static,
    end: impl Fn() + Copy + 'static,
) -> impl IntoView {
    view! {
        <label class="ws-tick">
            <input
                type="color"
                prop:value=move || String::from(value.get())
                on:input=move |event| {
                    Colour::try_from(event_target_value(&event)).into_iter().for_each(set);
                }
                on:change=move |_| end()
            />
            <span>{name}</span>
        </label>
    }
}

/// The server takes no number that is farther from nothing.
const MOST: f32 = 10_000.0;

/// As near to this number as it can be taken.
pub fn within(to: f32, least: f32) -> f32 {
    to.clamp(least.max(-MOST), MOST)
}

/// Left, top, width and height, or something else of four sides.
#[component]
pub fn Four(
    names: [&'static str; 4],
    #[prop(into)] value: Signal<[f32; 4]>,
    /// The last two are never smaller.
    #[prop(default = 1.0)]
    least: f32,
    set: impl Fn([f32; 4]) + Copy + 'static,
) -> impl IntoView {
    let one = move |which: usize| {
        let set = move |to: f32| {
            let mut all = value.get_untracked();
            all[which] = if which < 2 { to } else { to.max(least) };
            set(all);
        };
        let value = Signal::derive(move || value.get()[which]);
        view! { <Number name=names[which] value set /> }
    };
    view! { <div class="numbers four">{[0, 1, 2, 3].map(one).collect_view()}</div> }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_written_as_people_write_them() {
        assert_eq!([46.0, 0.1, -12.345].map(written), ["46", "0,1", "-12,35"]);
        assert_eq!([0.0, -0.0, -0.004].map(written), ["0"; 3]);
        assert_eq!(
            [read(" 46 "), read("0,5"), read("0.5")],
            [Some(46.0), Some(0.5), Some(0.5)]
        );
        assert_eq!([read(""), read("12 x"), read("inf")], [None; 3]);
    }
}
