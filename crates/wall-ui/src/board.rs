//! A picture with boxes that go with the mouse, a finger or the arrow keys: panels on the stage or in an
//! output, and the elements of a scene.

pub mod place;

use leptos::ev::{KeyboardEvent, PointerEvent};
use leptos::prelude::*;
use leptos::svg::Svg;
use leptos::wasm_bindgen::JsCast;
use place::Ground;
use std::hash::Hash;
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
pub struct Part<I> {
    pub id: I,
    pub name: String,
    pub place: Place,
    /// How the panel hangs, so that what is on it lies turned back here.
    pub turn: Turn,
    /// One without it is only a place, which may lie over others: its name is seen while it is chosen.
    pub colour: Option<Colour>,
    pub shape: Vec<Vec<[f32; 2]>>,
    /// Something else says where it is, so it does not go with the mouse.
    pub is_held: bool,
    /// It may lie partly beside the picture.
    pub is_open: bool,
}

#[derive(Clone, Copy)]
struct Drag<I> {
    id: I,
    /// The finger, or the mouse. Another one that comes meanwhile does nothing.
    pointer: i32,
    from: [f32; 2],
    was: Place,
    is_corner: bool,
    /// Chosen when it was nothing more than a press.
    press: I,
    is_held: bool,
    is_open: bool,
    /// More than a press.
    is_moving: bool,
}

/// Its outline, or the whole of it.
fn outline<I>(part: &Part<I>) -> String {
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
fn letters<I>(part: &Part<I>, size: [f32; 2]) -> Option<(f32, f32)> {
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

/// What is done with the boxes, and where that goes.
#[derive(Clone, Copy)]
pub struct Hands<Is, Choose, Put, End> {
    /// It may be more than the one thing that somebody pressed: a panel is chosen in the outputs too.
    pub is_chosen: Is,
    pub choose: Choose,
    /// A box is somewhere else now. It goes on until `end`.
    pub put: Put,
    pub end: End,
}

/// What lies under the boxes: a picture that is as large as all of it. Where no panel is it is darker,
/// because nobody sees it there.
#[derive(Clone, Copy)]
pub struct Under {
    pub picture: Signal<String>,
    pub panels: Signal<Vec<Place>>,
}

/// A photo behind the boxes, which are seen through.
#[derive(Clone, Copy)]
pub struct Photo {
    /// Nothing while there is none.
    pub address: Signal<String>,
    pub place: Signal<Place>,
    /// 1 as it is, 0 nothing of it.
    pub brightness: Signal<f32>,
}

/// When more than the picture is looked at, there is so much of it around everything.
const AROUND: f32 = 0.04;

/// How much is looked at: the picture, or also what of the boxes lies beside it.
pub fn view<I: Send + Sync + 'static>(
    size: impl Fn() -> [f32; 2] + Send + Sync + 'static,
    parts: impl Fn() -> Vec<Part<I>> + Send + Sync + 'static,
    is_wide: RwSignal<bool>,
) -> Signal<Place> {
    Signal::derive(move || {
        let [width, height] = size();
        let whole = Place::from([0.0, 0.0, width, height]);
        if !is_wide.get() {
            return whole;
        }
        let places = parts().into_iter().map(|one| one.place);
        let all = places.fold(whole, |all, one| all.around(&one));
        let rim = all.width.max(all.height) * AROUND;
        let sides = [
            all.left - rim,
            all.top - rim,
            all.width + 2.0 * rim,
            all.height + 2.0 * rim,
        ];
        Place::from(sides)
    })
}

/// The key for it.
#[component]
pub fn Wide(is_wide: RwSignal<bool>) -> impl IntoView {
    view! {
        <button
            type="button"
            class="ws-button ws-quiet"
            aria-pressed=move || is_wide.get().to_string()
            on:click=move |_| is_wide.update(|is| *is = !*is)
        >
            "Vidieť aj mimo steny"
        </button>
    }
}

#[component]
pub fn Board<I, Is, Choose, Put, End>(
    #[prop(into)] name: Signal<String>,
    #[prop(into)] size: Signal<[f32; 2]>,
    #[prop(into)] parts: Signal<Vec<Part<I>>>,
    hands: Hands<Is, Choose, Put, End>,
    #[prop(optional)] under: Option<Under>,
    #[prop(optional_no_strip)] photo: Option<Photo>,
    /// Without it that is the picture.
    #[prop(optional_no_strip)]
    view: Option<Signal<Place>>,
) -> impl IntoView
where
    I: Copy + Eq + Hash + Send + Sync + 'static,
    Is: Fn(I) -> bool + Copy + Send + Sync + 'static,
    Choose: Fn(Option<I>) + Copy + Send + Sync + 'static,
    Put: Fn(I, Place) + Copy + Send + Sync + 'static,
    End: Fn() + Copy + Send + Sync + 'static,
{
    let Hands {
        is_chosen,
        choose,
        put,
        end,
    } = hands;
    let board = NodeRef::<Svg>::new();
    let drag = StoredValue::new(None::<Drag<I>>);
    let view = view.unwrap_or_else(|| {
        Signal::derive(move || {
            let [width, height] = size.get();
            Place::from([0.0, 0.0, width, height])
        })
    });
    // While something goes with the mouse the ground stays under it.
    let held = RwSignal::new(None::<Place>);
    let view = Signal::derive(move || held.get().unwrap_or_else(|| view.get()));
    let ground = move |is_open| Ground {
        size: size.get_untracked(),
        is_open,
    };
    // What a box can hold on to beside the others.
    let lines = move || under.map_or_else(Vec::new, |under| under.panels.get_untracked());
    // Where on it the event is, and how many of its points one of the screen is.
    let seen = move |event: &PointerEvent| {
        let on = board.get_untracked()?.get_bounding_client_rect();
        let view = view.get_untracked();
        let grain = (view.width / on.width() as f32).max(view.height / on.height() as f32);
        let at = [
            (event.client_x() as f32 - on.x() as f32 - on.width() as f32 / 2.0) * grain
                + view.left
                + view.width / 2.0,
            (event.client_y() as f32 - on.y() as f32 - on.height() as f32 / 2.0) * grain
                + view.top
                + view.height / 2.0,
        ];
        grain.is_finite().then_some((at, grain))
    };
    let down = move |event: PointerEvent| {
        let is_first = drag.with_value(Option::is_none) && event.button() == 0;
        let Some((at, grain)) = seen(&event).filter(|_| is_first) else {
            return;
        };
        // What is written in a field counts for what was chosen until now.
        let field = document().active_element();
        if let Some(field) = field.and_then(|field| field.dyn_into::<HtmlElement>().ok()) {
            let _ = field.blur();
        }
        let parts = parts.get_untracked();
        let reach = REACH * grain;
        let is_at_corner = |part: &&Part<I>| {
            let place = part.place;
            let corner = [place.left + place.width, place.top + place.height];
            let at = place::upright(&place, at);
            !part.is_held
                && untrack(|| is_chosen(part.id))
                && (0..2).all(|side| (corner[side] - at[side]).abs() < reach)
        };
        let corner = parts.iter().find(is_at_corner).map(|part| part.id);
        let places: Vec<_> = parts.iter().map(|part| (part.id, part.place)).collect();
        let chosen = places.iter().find(|(id, _)| untrack(|| is_chosen(*id)));
        let hit = place::hit(&places, chosen.map(|(id, _)| *id), at, reach);
        let Some(id) = corner.or(hit) else {
            choose(None);
            return;
        };
        choose(Some(id));
        let was = parts.iter().find(|part| part.id == id);
        drag.set_value(was.map(|part| {
            Drag {
                id,
                pointer: event.pointer_id(),
                from: at,
                was: part.place,
                is_corner: corner.is_some(),
                // The chosen one goes with the mouse also from under a smaller one, which only a press takes.
                press: corner
                    .or(place::hit(&places, None, at, reach))
                    .unwrap_or(id),
                is_held: part.is_held,
                is_open: part.is_open,
                is_moving: false,
            }
        }));
        if let Some(board) = board.get_untracked() {
            // Without it a mouse that leaves the picture would leave the panel behind.
            let _ = board.set_pointer_capture(event.pointer_id());
        }
    };
    let go = move |event: PointerEvent| {
        let its = drag
            .get_value()
            .filter(|now| now.pointer == event.pointer_id());
        let (Some(mut now), Some((at, grain))) = (its, seen(&event)) else {
            return;
        };
        let by = [0, 1].map(|side| at[side] - now.from[side]);
        let is_far = by.iter().any(|by| by.abs() > PRESS * grain);
        if now.is_held || !now.is_moving && !is_far {
            return;
        }
        if !now.is_moving {
            held.set(Some(view.get_untracked()));
        }
        now.is_moving = true;
        drag.set_value(Some(now));
        let others: Vec<_> = parts.with_untracked(|parts| {
            let others = parts.iter().filter(|part| part.id != now.id);
            others.map(|part| part.place).chain(lines()).collect()
        });
        let how = if now.is_corner {
            place::sized
        } else {
            place::moved
        };
        let to = how(now.was, by, &others, ground(now.is_open), HOLD * grain);
        let to = match now.is_corner && event.shift_key() {
            true => place::in_shape(now.was, to),
            false => to,
        };
        put(now.id, to);
    };
    let up = move |event: PointerEvent| {
        let its = |now: &mut Drag<I>| now.pointer == event.pointer_id();
        let last = drag.try_update_value(|now| now.take_if(its));
        match last.flatten() {
            Some(last) if last.is_moving => {
                held.set(None);
                end();
            }
            Some(last) => choose(Some(last.press)),
            None => {}
        }
    };
    let part = move |id: I| {
        let part = Memo::new(move |_| {
            parts.with(|parts| parts.iter().find(|part| part.id == id).cloned())
        });
        let of = move |what: fn(&Part<I>) -> String| {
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
            choose(Some(id));
            let part = part.get_untracked().filter(|part| !part.is_held);
            if let Some(part) = part.filter(|_| by != [0.0; 2]) {
                let ground = ground(part.is_open);
                put(id, place::moved(part.place, by, &[], ground, 0.0));
                end();
            }
        };
        let is_spot = Memo::new(move |_| {
            part.with(|part| part.as_ref().is_some_and(|part| part.colour.is_none()))
        });
        let words = move || {
            // Spots lie over the panels and over each other: their names would cover everything.
            let is_named = |part: &Part<I>| !is_spot.get() || is_chosen(id) && !part.is_open;
            let part = part.get().filter(is_named)?;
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
            let place = part.get().filter(|part| !part.is_held)?.place;
            let (x, y) = (place.left + place.width, place.top + place.height);
            // A line of no length is as large as its ends, however large the picture is.
            is_chosen(id).then(|| view! { <path class="corner" d=format!("M{x} {y}h0.001") /> })
        };
        let fill = move || {
            let colour = part.with(|part| part.as_ref()?.colour);
            colour.map_or("none".into(), String::from)
        };
        let lies = of(|part| {
            let Place {
                left,
                top,
                width,
                height,
                turn,
            } = part.place;
            let (x, y) = (left + width / 2.0, top + height / 2.0);
            format!("rotate({turn} {x} {y})")
        });
        view! {
            <g
                class:chosen=move || is_chosen(id)
                class:spot=is_spot
                tabindex="0"
                role="button"
                aria-label=of(|part| part.name.clone())
                aria-pressed=move || is_chosen(id).to_string()
                transform=lies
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
    let behind = photo.map(|photo| {
        let Photo {
            address,
            place,
            brightness,
        } = photo;
        view! {
            <Show when=move || !address.with(String::is_empty)>
                <image
                    href=address
                    x=move || place.get().left
                    y=move || place.get().top
                    width=move || place.get().width
                    height=move || place.get().height
                    opacity=brightness
                    preserveAspectRatio="none"
                />
            </Show>
        }
    });
    let has_photo = move || photo.is_some_and(|photo| !photo.address.with(String::is_empty));
    let below = under.map(|Under { picture, panels }| {
        let beside = move || {
            let [width, height] = size.get();
            let whole = Place::from([0.0, 0.0, width, height]);
            let all = panels.get().into_iter().chain([whole]);
            let all = all.map(|one| {
                let Place {
                    left,
                    top,
                    width,
                    height,
                    ..
                } = one;
                format!("M{left} {top}h{width}v{height}h-{width}z")
            });
            all.collect::<String>()
        };
        view! {
            <Show when=move || !picture.with(String::is_empty)>
                <image
                    href=picture
                    width=move || size.get()[0]
                    height=move || size.get()[1]
                    preserveAspectRatio="none"
                />
            </Show>
            <path class="beside" d=beside fill-rule="evenodd" />
        }
    });
    view! {
        <svg
            node_ref=board
            class="board"
            class:over=under.is_some()
            class:photo=has_photo
            role="group"
            aria-label=name
            viewBox=move || {
                let Place { left, top, width, height, .. } = view.get();
                format!("{left} {top} {width} {height}")
            }
            on:pointerdown=down
            on:pointermove=go
            on:pointerup=up
            on:pointercancel=up
        >
            <rect class="ground" width=move || size.get()[0] height=move || size.get()[1] />
            {behind}
            {below}
            <For each=move || ids.get() key=|id| *id children=part />
        </svg>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(name: &str, place: [f32; 4]) -> Part<()> {
        Part {
            id: (),
            name: name.into(),
            place: Place::from(place),
            turn: Turn::NONE,
            colour: None,
            shape: Vec::new(),
            is_held: false,
            is_open: false,
        }
    }

    #[test]
    fn more_than_the_picture_is_seen_when_somebody_wants_it() {
        let owner = Owner::new();
        owner.with(|| {
            let parts = || vec![part("a", [-100.0, 50.0, 400.0, 300.0])];
            let is_wide = RwSignal::new(false);
            let view = view(|| [1000.0, 200.0], parts, is_wide);
            assert_eq!(view.get_untracked(), Place::from([0.0, 0.0, 1000.0, 200.0]));
            is_wide.set(true);
            assert_eq!(
                view.get_untracked(),
                Place::from([-144.0, -44.0, 1188.0, 438.0])
            );
        });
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
