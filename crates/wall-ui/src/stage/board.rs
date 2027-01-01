//! A picture of the stage, or of an output: boxes that go with the mouse, a finger or the arrow keys.

use super::change::{self, Id};
use super::edit::Edit;
use leptos::ev::{KeyboardEvent, PointerEvent};
use leptos::prelude::*;
use leptos::svg::Svg;
use leptos::wasm_bindgen::JsCast;
use wall_core::{Colour, Place, Turn};
use web_sys::HtmlElement;

/// In points of the screen: who presses so near to a panel means it, and its corner for its size.
const REACH: f32 = 12.0;
/// It holds on to others within so many.
const HOLD: f32 = 7.0;
/// Before it has gone so far it was only a press.
const PRESS: f32 = 4.0;

/// What is seen of one of them.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub id: Id,
    pub name: String,
    pub place: Place,
    /// How the panel hangs, so that what is on it lies turned back here.
    pub turn: Turn,
    /// A spot has none.
    pub colour: Option<Colour>,
    pub shape: Vec<Vec<[f32; 2]>>,
}

#[derive(Clone, Copy)]
struct Drag {
    id: Id,
    from: [f32; 2],
    was: Place,
    is_corner: bool,
    /// More than a press.
    is_moving: bool,
}

/// Its outline, or the whole of it.
fn outline(part: &Part) -> String {
    let Place {
        left,
        top,
        width,
        height,
        ..
    } = part.place;
    let whole = vec![vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]];
    let shape = if part.shape.is_empty() {
        &whole
    } else {
        &part.shape
    };
    let line = |line: &Vec<[f32; 2]>| {
        let points = line.iter().map(|&[x, y]| {
            let [x, y] = match part.turn.quarters() {
                0 => [x, y],
                1 => [y, 1.0 - x],
                2 => [1.0 - x, 1.0 - y],
                _ => [1.0 - y, x],
            };
            let (x, y) = (left + x * width, top + y * height);
            format!("{x:.2} {y:.2}")
        });
        format!("M{}Z", points.collect::<Vec<_>>().join("L"))
    };
    shape.iter().map(line).collect()
}

/// How large its name is written, and how it is turned. None when nobody could read it.
fn letters(part: &Part, size: [f32; 2]) -> Option<(f32, f32)> {
    let Place { width, height, .. } = part.place;
    let turn = match part.turn.quarters() {
        0 if height > 1.5 * width => -90.0,
        quarters => -90.0 * quarters as f32,
    };
    let (long, short) = if turn % 180.0 != 0.0 {
        (height, width)
    } else {
        (width, height)
    };
    let count = part.name.chars().count().max(1) as f32;
    // A letter is about 0.6 of its height wide.
    let large = (short * 0.5)
        .min(long * 0.9 / (count * 0.6))
        .min(size[1] * 0.1);
    (large > size[0] / 170.0).then_some((large, turn))
}

/// `is_chosen` may be more than the one thing that somebody pressed: a panel is chosen in the outputs too.
#[component]
pub fn Board(
    #[prop(into)] name: Signal<String>,
    #[prop(into)] size: Signal<[f32; 2]>,
    #[prop(into)] parts: Signal<Vec<Part>>,
) -> impl IntoView {
    let edit = expect_context::<Edit>();
    let board = NodeRef::<Svg>::new();
    let drag = StoredValue::new(None::<Drag>);
    let is_chosen = move |id: Id| {
        edit.chosen.with(|chosen| match (chosen, id) {
            (Some(chosen), Id::Panel(panel)) => chosen.panel() == Some(panel),
            (Some(Id::Panel(chosen)), Id::To(panel, _)) => *chosen == panel,
            (chosen, id) => *chosen == Some(id),
        })
    };
    // Where on it the event is, and how many of its points one of the screen is.
    let seen = move |event: &PointerEvent| {
        let on = board.get_untracked()?.get_bounding_client_rect();
        let [width, height] = size.get_untracked();
        let grain = (width / on.width() as f32).max(height / on.height() as f32);
        let at = [
            (event.client_x() as f32 - on.x() as f32 - on.width() as f32 / 2.0) * grain
                + width / 2.0,
            (event.client_y() as f32 - on.y() as f32 - on.height() as f32 / 2.0) * grain
                + height / 2.0,
        ];
        grain.is_finite().then_some((at, grain))
    };
    let down = move |event: PointerEvent| {
        let Some((at, grain)) = seen(&event).filter(|_| event.button() == 0) else {
            return;
        };
        // What is written in a field counts for what was chosen until now.
        let field = document().active_element();
        if let Some(field) = field.and_then(|field| field.dyn_into::<HtmlElement>().ok()) {
            let _ = field.blur();
        }
        let parts = parts.get_untracked();
        let reach = REACH * grain;
        let is_at_corner = |part: &&Part| {
            let place = part.place;
            let corner = [place.left + place.width, place.top + place.height];
            untrack(|| is_chosen(part.id))
                && (0..2).all(|side| (corner[side] - at[side]).abs() < reach)
        };
        let corner = parts.iter().find(is_at_corner).map(|part| part.id);
        let places: Vec<_> = parts.iter().map(|part| (part.id, part.place)).collect();
        let chosen = places.iter().find(|(id, _)| untrack(|| is_chosen(*id)));
        let hit = change::hit(&places, chosen.map(|(id, _)| *id), at, reach);
        let Some(id) = corner.or(hit) else {
            edit.chosen.set(None);
            return;
        };
        edit.chosen.set(Some(id));
        let was = parts.iter().find(|part| part.id == id);
        drag.set_value(was.map(|part| Drag {
            id,
            from: at,
            was: part.place,
            is_corner: corner.is_some(),
            is_moving: false,
        }));
        if let Some(board) = board.get_untracked() {
            // Without it a mouse that leaves the picture would leave the panel behind.
            let _ = board.set_pointer_capture(event.pointer_id());
        }
    };
    let go = move |event: PointerEvent| {
        let (Some(mut now), Some((at, grain))) = (drag.get_value(), seen(&event)) else {
            return;
        };
        let by = [0, 1].map(|side| at[side] - now.from[side]);
        let is_far = by.iter().any(|by| by.abs() > PRESS * grain);
        if !now.is_moving && !is_far {
            return;
        }
        now.is_moving = true;
        drag.set_value(Some(now));
        let others: Vec<_> = parts.with_untracked(|parts| {
            let others = parts.iter().filter(|part| part.id != now.id);
            others.map(|part| part.place).collect()
        });
        let how = if now.is_corner {
            change::sized
        } else {
            change::moved
        };
        let to = how(now.was, by, &others, size.get_untracked(), HOLD * grain);
        edit.touch(|stage| change::put(stage, now.id, to));
    };
    let up = move |_| {
        let last = drag.try_update_value(Option::take).flatten();
        if last.is_some_and(|last| last.is_moving) {
            edit.end();
        }
    };
    let part = move |id: Id| {
        let part = Memo::new(move |_| {
            parts.with(|parts| parts.iter().find(|part| part.id == id).cloned())
        });
        let of = move |what: fn(&Part) -> String| {
            move || part.with(|part| part.as_ref().map(what).unwrap_or_default())
        };
        let key = move |event: KeyboardEvent| {
            let step = if event.shift_key() { 10.0 } else { 1.0 };
            let by = match event.key().as_str() {
                "ArrowLeft" => [-step, 0.0],
                "ArrowRight" => [step, 0.0],
                "ArrowUp" => [0.0, -step],
                "ArrowDown" => [0.0, step],
                "Enter" | " " => [0.0, 0.0],
                _ => return,
            };
            event.prevent_default();
            edit.chosen.set(Some(id));
            if let Some(part) = part.get_untracked() {
                let to = change::moved(part.place, by, &[], size.get_untracked(), 0.0);
                edit.change(|stage| change::put(stage, id, to));
            }
        };
        let words = move || {
            // Spots lie over the panels and over each other: their names would cover everything.
            let is_written = !matches!(id, Id::Spot(_)) || is_chosen(id);
            let part = part.get().filter(|_| is_written)?;
            let (large, turn) = letters(&part, size.get())?;
            let Place {
                left,
                top,
                width,
                height,
                ..
            } = part.place;
            let (x, y) = (left + width / 2.0, top + height / 2.0);
            Some(view! {
                <text x=x y=y font-size=large transform=format!("rotate({turn} {x} {y})")>
                    {part.name}
                </text>
            })
        };
        let corner = move || {
            let place = part.get()?.place;
            let (x, y) = (place.left + place.width, place.top + place.height);
            // A line of no length is as large as its ends, however large the picture is.
            is_chosen(id).then(|| view! { <path class="corner" d=format!("M{x} {y}h0.001") /> })
        };
        let fill = move || {
            let colour = part.with(|part| part.as_ref()?.colour);
            colour.map_or("none".into(), String::from)
        };
        view! {
            <g
                class:chosen=move || is_chosen(id)
                class:spot=matches!(id, Id::Spot(_))
                tabindex="0"
                role="button"
                aria-label=of(|part| part.name.clone())
                aria-pressed=move || is_chosen(id).to_string()
                on:keydown=key
            >
                <title>{of(|part| part.name.clone())}</title>
                <path d=of(outline) fill=fill fill-rule="evenodd" />
                {words}
                {corner}
            </g>
        }
    };
    let ids = Memo::new(move |_| {
        let mut ids: Vec<_> = parts.with(|parts| parts.iter().map(|part| part.id).collect());
        // What is chosen lies on top, so that its corner can be seen.
        ids.sort_by_key(|id| is_chosen(*id));
        ids
    });
    view! {
        <svg
            node_ref=board
            class="board"
            role="group"
            aria-label=name
            viewBox=move || {
                let [width, height] = size.get();
                format!("0 0 {width} {height}")
            }
            on:pointerdown=down
            on:pointermove=go
            on:pointerup=up
            on:pointercancel=up
        >
            <rect class="ground" width=move || size.get()[0] height=move || size.get()[1] />
            <For each=move || ids.get() key=|id| *id children=part />
        </svg>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(name: &str, place: [f32; 4]) -> Part {
        Part {
            id: Id::Panel(0),
            name: name.into(),
            place: Place::from(place),
            turn: Turn::NONE,
            colour: None,
            shape: Vec::new(),
        }
    }

    #[test]
    fn a_panel_is_drawn_as_it_is_cut() {
        let mut part = part("a", [10.0, 20.0, 100.0, 50.0]);
        let whole = "M10.00 20.00L110.00 20.00L110.00 70.00L10.00 70.00Z";
        assert_eq!(outline(&part), whole);
        let cut = vec![[0.0, 0.0], [1.0, 0.5], [0.0, 1.0]];
        part.shape = vec![cut.clone(), cut];
        let cut = "M10.00 20.00L110.00 45.00L10.00 70.00Z";
        assert_eq!(outline(&part), format!("{cut}{cut}"));
        // It hangs with its left side above, and its points are where they always were.
        part.shape.truncate(1);
        let of = |degrees| {
            let turn = Turn::new(degrees).unwrap();
            outline(&Part {
                turn,
                ..part.clone()
            })
        };
        assert_eq!(of(90.0), "M10.00 70.00L60.00 20.00L110.00 70.00Z");
        assert_eq!(of(180.0), "M110.00 70.00L10.00 45.00L110.00 20.00Z");
        assert_eq!(of(-90.0), "M110.00 20.00L60.00 70.00L10.00 20.00Z");
    }

    #[test]
    fn a_name_is_as_large_as_it_fits_and_reads_up_on_a_tall_panel() {
        let size = [2000.0, 500.0];
        let of = |name: &str, place| letters(&part(name, place), size);
        assert_eq!(of("Stred", [0.0, 0.0, 600.0, 300.0]), Some((50.0, 0.0)));
        assert_eq!(of("Pás 1", [0.0, 0.0, 50.0, 300.0]), Some((25.0, -90.0)));
        let (long, _) = of("Veľmi dlhé meno panela", [0.0, 0.0, 400.0, 100.0]).unwrap();
        assert!((27.0..28.0).contains(&long), "{long}");
        assert_eq!(of("Stred", [0.0, 0.0, 20.0, 20.0]), None);
        let mut hangs = part("Stred", [0.0, 0.0, 300.0, 600.0]);
        for (degrees, turn) in [(90.0, -90.0), (181.0, -180.0), (270.0, -270.0)] {
            hangs.turn = Turn::new(degrees).unwrap();
            assert_eq!(letters(&hangs, size).unwrap().1, turn);
        }
    }
}
