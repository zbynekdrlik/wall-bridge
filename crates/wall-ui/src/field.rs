//! Fields that somebody writes into.

use crate::Page;
use crate::draft::Spot;
use leptos::ev::KeyboardEvent;
use leptos::prelude::*;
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

/// Left, top, width and height. Nothing is smaller than a point.
#[component]
pub fn Four(
    names: [&'static str; 4],
    #[prop(into)] value: Signal<[f32; 4]>,
    set: impl Fn([f32; 4]) + Copy + 'static,
) -> impl IntoView {
    let one = move |which: usize| {
        let set = move |to: f32| {
            let mut all = value.get_untracked();
            all[which] = if which < 2 { to } else { to.max(1.0) };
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
