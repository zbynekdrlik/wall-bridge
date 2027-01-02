//! A photo or a drawing of the stage, on which its panels are put where they really hang.

use super::{Edit, Where, change::Id};
use crate::Page;
use crate::board::Photo;
use crate::bring::Bring;
use crate::field::{Select, Slide, Tick};
use crate::shows::at;
use gloo_timers::callback::Timeout;
use leptos::prelude::*;
use wall_core::{Backdrop, Layout, Place};

/// After the photo got another shape somebody may still be pulling at it, in milliseconds.
const CALM: u32 = 200;
/// The longer side of the picture that the program makes of it.
const LONG: f32 = 1280.0;

/// Where the photo is: all of the stage, if nobody has said it.
fn place(stage: &Layout) -> Place {
    let [width, height] = stage.size;
    let photo = stage.backdrop.as_ref().and_then(|photo| photo.place);
    photo.unwrap_or(Place::from([0.0, 0.0, width, height]))
}

/// The photo as it fills its place.
fn address(file: &str, place: Place) -> String {
    let scale = LONG / place.width.max(place.height).max(1.0);
    let side = |side: f32| (side * scale).round().max(1.0);
    let (width, height) = (side(place.width), side(place.height));
    let file = js_sys::encode_uri_component(file);
    at(&format!("/api/v1/fitted/{width}/{height}/{file}"))
}

/// Whether the computer has a file of this name.
fn is_there(page: Page, file: Memo<Option<String>>) -> Memo<bool> {
    let media = page.of(|state| Some(state.media.clone()));
    Memo::new(move |_| {
        let file = file.get();
        media.with(|media| file.is_some_and(|file| media.iter().flatten().any(|one| *one == file)))
    })
}

fn file(edit: Edit) -> Memo<Option<String>> {
    edit.of(|stage| stage.backdrop.as_ref().map(|photo| photo.file.clone()))
}

/// For the picture of the stage.
pub fn photo(edit: Edit) -> Photo {
    let page = expect_context::<Page>();
    let (file, place) = (file(edit), edit.of(|stage| place(stage)));
    let is_there = is_there(page, file);
    let wanted = Memo::new(move |_| {
        let file = file.get().filter(|_| is_there.get());
        file.map(|file| address(&file, place.get()))
            .unwrap_or_default()
    });
    let shown = RwSignal::new(String::new());
    let waits = StoredValue::new_local(None::<Timeout>);
    Effect::new(move || {
        let wanted = wanted.get();
        let show = move || {
            shown.try_set(wanted);
        };
        waits.set_value(Some(Timeout::new(CALM, show)));
    });
    let brightness = edit.of(|stage| stage.backdrop.as_ref().map_or(1.0, |one| one.brightness));
    Photo {
        address: shown.into(),
        place: place.into(),
        brightness: brightness.into(),
    }
}

#[component]
pub fn OnePhoto() -> impl IntoView {
    let page = expect_context::<Page>();
    let edit = expect_context::<Edit>();
    let file = file(edit);
    let has = Memo::new(move |_| file.get().is_some());
    let media = page.of(|state| Some(state.media.clone()));
    let all = Signal::derive(move || {
        let files = media.get().unwrap_or_default().into_iter();
        let files = files.map(|file| (file.clone(), crate::words::title(&file).to_owned()));
        [(String::new(), "Žiadna".to_owned())]
            .into_iter()
            .chain(files)
            .collect::<Vec<_>>()
    });
    let choose = move |file: String| {
        edit.change(|stage| {
            let new = Backdrop {
                file,
                place: None,
                brightness: 1.0,
            };
            stage.backdrop = match stage.backdrop.take() {
                _ if new.file.is_empty() => None,
                Some(was) => Some(Backdrop {
                    file: new.file,
                    ..was
                }),
                None => Some(new),
            };
        });
    };
    let change = move |how: &dyn Fn(&mut Backdrop)| {
        edit.touch(|stage| stage.backdrop.iter_mut().for_each(how));
    };
    let brightness = edit.of(|stage| {
        let brightness = stage.backdrop.as_ref().map_or(1.0, |one| one.brightness);
        (brightness * 100.0).round()
    });
    let is_whole = edit.of(|stage| {
        stage
            .backdrop
            .as_ref()
            .is_none_or(|one| one.place.is_none())
    });
    let set_whole = move |is_whole: bool| {
        let whole = place(&edit.now());
        change(&|photo| photo.place = (!is_whole).then_some(whole));
        edit.end();
        edit.chosen.set((!is_whole).then_some(Id::Photo));
    };
    let is_missing = {
        let is_there = is_there(page, file);
        move || has.get() && !is_there.get()
    };
    view! {
        <section class="part" aria-label="Fotka pódia">
            <h2>"Fotka pódia"</h2>
            <p class="hint">
                "Fotka alebo nákres, na ktorý sa dajú panely uložiť. Vidno ju tu a vo výstupe celého pódia na pohľad, na paneloch nikdy."
            </p>
            <Select
                name="Fotka alebo nákres"
                all
                value=Signal::derive(move || file.get().unwrap_or_default())
                set=choose
            />
            <Show when=is_missing>
                <p class="hint">"Tento súbor na počítači so stenou nie je."</p>
            </Show>
            <Show when=move || has.get()>
                <Slide
                    name="Jas"
                    value=brightness
                    most=100.0
                    unit="%"
                    set=move |to| change(&|photo| photo.brightness = to / 100.0)
                    end=move || edit.end()
                />
                <Tick name="Cez celé pódium" value=is_whole set=set_whole />
                <Show when=move || !is_whole.get()>
                    <Where id=Id::Photo />
                </Show>
            </Show>
            <Bring
                name="Pridať fotku pódia"
                words="Presuň sem fotku alebo nákres, alebo klikni a vyber ho"
            />
        </section>
    }
}
