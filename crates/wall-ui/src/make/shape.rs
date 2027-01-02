//! What a shape is, what is in it and how its edge looks.

use super::element::One;
use crate::field::{Choose, Number, Pick, Tick, within};
use leptos::prelude::*;
use wall_core::{Colour, Form, Outline, Shape, Source};

const FORMS: &[(Form, &str)] = &[
    (Form::Box, "Obdĺžnik"),
    (Form::Ellipse, "Kruh alebo elipsa"),
    (Form::Hexagon, "Šesťuholník"),
];
const WHITE: Colour = Colour([255; 3]);
const USUAL: Outline = Outline {
    width: 10.0,
    colour: WHITE,
};

/// With something in it, or only with its outline: one of the two is always there.
fn filled(shape: &mut Shape, is_full: bool) {
    shape.colour = is_full.then(|| shape.outline.map_or(WHITE, |one| one.colour));
    if !is_full {
        shape.outline.get_or_insert(USUAL);
    }
}

fn outlined(shape: &mut Shape, has_outline: bool) {
    shape.outline = has_outline.then_some(USUAL);
    if !has_outline {
        shape.colour.get_or_insert(WHITE);
    }
}

#[component]
pub fn ShapeOf(one: One) -> impl IntoView {
    let shape = one.of(|one| match one.source {
        Source::Shape(shape) => Some(shape),
        _ => None,
    });
    let of =
        move |what: fn(Shape) -> f32| Signal::derive(move || what(shape.get().unwrap_or_default()));
    let form = Memo::new(move |_| shape.get().unwrap_or_default().form);
    let colour = Memo::new(move |_| shape.get().and_then(|one| one.colour));
    let outline = Memo::new(move |_| shape.get().and_then(|one| one.outline));
    let is_full = Memo::new(move |_| colour.get().is_some());
    let has_outline = Memo::new(move |_| outline.get().is_some());
    let border = Signal::derive(move || outline.get().unwrap_or(USUAL));
    let touch = move |how: &dyn Fn(&mut Shape)| {
        one.touch(|one| {
            if let Source::Shape(shape) = &mut one.source {
                how(shape);
            }
        });
    };
    let change = move |how: &dyn Fn(&mut Shape)| {
        touch(how);
        one.end();
    };
    view! {
        <Choose
            name="Aký tvar"
            all=FORMS
            value=form
            set=move |form| change(&|shape| shape.form = form)
        />
        <Tick
            name="Vyplnený farbou"
            value=is_full
            set=move |on| change(&|shape| filled(shape, on))
        />
        <Show when=move || is_full.get()>
            <Pick
                name="Farba"
                value=Signal::derive(move || colour.get().unwrap_or(WHITE))
                set=move |colour| touch(&|shape| shape.colour = Some(colour))
                end=move || one.end()
            />
        </Show>
        <Tick
            name="Obrys tvaru"
            value=has_outline
            set=move |on| change(&|shape| outlined(shape, on))
        />
        <Show when=move || has_outline.get()>
            <div class="numbers">
                <Number
                    name="Hrúbka obrysu"
                    value=Signal::derive(move || border.get().width)
                    set=move |to| {
                        // So thin that nobody sees it, it would be no outline.
                        let width = within(to, 1.0);
                        let border = Outline { width, ..border.get_untracked() };
                        change(&|shape| shape.outline = Some(border));
                    }
                />
            </div>
            <Pick
                name="Farba obrysu"
                value=Signal::derive(move || border.get().colour)
                set=move |colour| {
                    let border = Outline { colour, ..border.get_untracked() };
                    touch(&|shape| shape.outline = Some(border));
                }
                end=move || one.end()
            />
        </Show>
        <div class="numbers">
            <Show when=move || form.get() == Form::Box>
                <Number
                    name="Zaoblenie rohov"
                    value=of(|shape| shape.round)
                    set=move |to| change(&|shape| shape.round = within(to, 0.0))
                />
            </Show>
            <Number
                name="Rozstrapkaný okraj"
                value=of(|shape| shape.rough)
                set=move |to| change(&|shape| shape.rough = within(to, 0.0))
            />
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn something_of_it_is_always_seen() {
        let red = Some(Colour([255, 0, 0]));
        let mut shape = Shape {
            colour: red,
            ..Shape::default()
        };
        filled(&mut shape, false);
        assert_eq!((shape.colour, shape.outline), (None, Some(USUAL)));
        shape.outline = Some(Outline {
            width: 3.0,
            colour: Colour([255, 0, 0]),
        });
        // What is there stays, and it is filled with the colour that people see.
        filled(&mut shape, false);
        assert_eq!(shape.outline.map(|one| one.width), Some(3.0));
        filled(&mut shape, true);
        assert_eq!(shape.colour, red);
        outlined(&mut shape, false);
        assert_eq!((shape.colour, shape.outline), (red, None));
        shape.colour = None;
        outlined(&mut shape, false);
        assert_eq!(shape.colour, Some(WHITE));
        outlined(&mut shape, true);
        assert_eq!((shape.colour, shape.outline), (Some(WHITE), Some(USUAL)));
    }
}
