//! Ways to lie on the stage, by name: how often a film is there, and each time over which panels.

use super::change::{self, Id, Laying};
use super::{Edit, Name, Where, Wide};
use crate::board::{self, Board, Hands, Part, Under};
use crate::field::{Choose, Number, Select};
use crate::make::{Drawn, FlipOf, Wanted};
use crate::{Page, words};
use leptos::prelude::*;
use wall_api::Draft;
use wall_core::{Colour, Element, Place, Scene, Source, Turn};
use wstack_look::page::Careful;

/// The film with which arrangements are seen. It outlives what shows it.
#[derive(Clone, Copy)]
pub struct Sample {
    /// Without one it is the first that is there.
    file: RwSignal<Option<String>>,
    drawn: Drawn,
}

impl Sample {
    pub fn new() -> Sample {
        Sample {
            file: RwSignal::new(None),
            drawn: Drawn::new(),
        }
    }

    fn file(self, page: Page) -> Memo<Option<String>> {
        let media = page.of(|state| Some(state.media.clone()));
        Memo::new(move |_| {
            let media = media.get()?;
            let chosen = self.file.get().filter(|file| media.contains(file));
            chosen.or_else(|| media.into_iter().next())
        })
    }
}

/// How a film lies in the arrangement of this name, on the stage as it is here.
fn wanted(page: Page, name: Memo<String>) -> Memo<Option<Wanted>> {
    let edit = page.stage;
    let file = page.sample.file(page);
    let look = page.of(|state| Some(state.look.clone()));
    let stage = edit.of(|stage| {
        // What cannot be is not asked for.
        let is_right = stage.check().is_empty();
        is_right.then(|| (**stage).clone())
    });
    Memo::new(move |_| {
        let (stage, name) = (stage.get()?, name.get());
        // It may have got another name just now.
        stage.arrangements.iter().find(|one| one.name == name)?;
        let source = match file.get() {
            Some(file) => Source::File(file),
            None => Source::Colour(Colour([255; 3])),
        };
        let mut film = Element::new("film", source, Place::from([0.0, 0.0, 1.0, 1.0]));
        (film.place, film.arranged) = (None, Some(name));
        let scene = Scene {
            name: String::new(),
            layer: String::new(),
            fade: 0.0,
            order: 0,
            elements: vec![film],
        };
        let draft = Draft {
            scene,
            behind: None,
            look: look.get()?,
            stage: Some(Box::new(stage)),
            at: None,
        };
        Some(Wanted {
            scene: String::new(),
            draft,
            mark: String::new(),
        })
    })
}

/// What a part is on, for people.
fn on(stage: &Laying, at: usize, number: usize) -> String {
    let part = stage
        .arrangements
        .get(at)
        .and_then(|one| one.parts.get(number));
    match part.map_or(&[][..], |part| &part.on) {
        [] => "všade".into(),
        on => on.join(", "),
    }
}

/// The picture of the stage with a box around each part.
#[component]
pub fn Arranged(at: usize) -> impl IntoView {
    let page = expect_context::<Page>();
    let edit = expect_context::<Edit>();
    let name = edit.of(move |stage| {
        change::name(stage, Id::Part(at, 0))
            .unwrap_or_default()
            .to_owned()
    });
    page.sample.drawn.follow(wanted(page, name));
    let is_wide = RwSignal::new(false);
    let size = edit.of(|stage| stage.size);
    let parts = edit.of(move |stage| {
        let many = stage.arrangements.get(at).map_or(0, |one| one.parts.len());
        let parts = (0..many).filter_map(|number| {
            let id = Id::Part(at, number);
            let is_held = stage.arrangements[at].parts[number].place.is_none();
            Some(Part {
                id,
                name: format!("{}. {}", number + 1, on(stage, at, number)),
                place: change::place(stage, id)?,
                turn: Turn::NONE,
                colour: None,
                shape: Vec::new(),
                is_held,
                is_open: true,
            })
        });
        parts.collect::<Vec<_>>()
    });
    let under = Under {
        picture: Signal::derive(move || page.sample.drawn.address("").unwrap_or_default()),
        panels: edit
            .of(|stage| stage.panels.iter().map(|one| one.place).collect::<Vec<_>>())
            .into(),
    };
    let hands = Hands {
        is_chosen: move |id| edit.chosen.get() == Some(id),
        // Who presses beside all of them stays at the arrangement.
        choose: move |id: Option<Id>| {
            if id.is_some() {
                edit.chosen.set(id);
            }
        },
        put: move |id, to| edit.touch(|stage| change::put(stage, id, to)),
        end: move || edit.end(),
    };
    let view = board::view(move || size.get(), move || parts.get(), is_wide);
    view! {
        <Board name="Rozloženie na pódiu".to_owned() size parts hands under view=Some(view) />
        <p class="below">
            <button
                type="button"
                class="ws-button"
                on:click=move |_| edit.chosen.set(None)
            >
                "Späť na panely"
            </button>
            <Wide is_wide />
        </p>
    }
}

/// The scenes in which something lies so.
fn used(page: Page, at: usize) -> Memo<Vec<String>> {
    let name = page.stage.of(move |stage| {
        let name = change::name(stage, Id::Part(at, 0))?;
        stage.saved_name(name)
    });
    let scenes = page.of(|state| Some(state.scenes.clone()));
    Memo::new(move |_| {
        let Some(name) = name.get() else {
            return Vec::new();
        };
        let scenes = scenes.get().unwrap_or_default().into_iter();
        let is_in = |scene: &Scene| {
            let mut all = scene.elements.iter();
            all.any(|one| one.arranged.as_ref() == Some(&name))
        };
        let scenes = scenes.map(|one| one.scene);
        scenes.filter(is_in).map(|one| one.name).collect()
    })
}

#[component]
pub fn OneArrangement(at: usize, number: usize) -> impl IntoView {
    const HOW: &[(bool, &str)] = &[(false, "Cez všetko vybrané"), (true, "Voľne")];
    let page = expect_context::<Page>();
    let edit = expect_context::<Edit>();
    let id = Id::Part(at, number);
    let of = move |stage: &Laying| {
        let arrangement = stage.arrangements.get(at);
        arrangement.and_then(|one| one.parts.get(number).cloned())
    };
    let is_there = edit.of(move |stage| of(stage).is_some());
    let parts = edit.of(move |stage| {
        let many = stage.arrangements.get(at).map_or(0, |one| one.parts.len());
        (0..many)
            .map(|number| on(stage, at, number))
            .collect::<Vec<_>>()
    });
    let key = move |(one, on): (usize, String)| {
        view! {
            <button
                type="button"
                class="ws-button"
                aria-pressed=(one == number).to_string()
                on:click=move |_| edit.chosen.set(Some(Id::Part(at, one)))
            >
                {format!("{}. {on}", one + 1)}
            </button>
        }
    };
    let is_free = edit.of(move |stage| of(stage).is_some_and(|part| part.place.is_some()));
    let turn = edit.of(move |stage| {
        let place = of(stage).and_then(|part| part.place);
        place.map_or(0.0, |place| place.turn)
    });
    let set_turn = move |degrees: f32| {
        edit.change(|stage| {
            if let Some(place) = change::place(stage, id) {
                let turn = degrees % 360.0;
                change::put(stage, id, Place { turn, ..place });
            }
        });
    };
    let flip = edit.of(move |stage| of(stage).map(|part| part.flip).unwrap_or_default());
    let set_flip = move |flip| {
        edit.change(|stage| {
            let arrangement = stage.arrangements.get_mut(at);
            if let Some(part) = arrangement.and_then(|one| one.parts.get_mut(number)) {
                part.flip = flip;
            }
        });
    };
    let is_on = edit.of(move |stage| of(stage).map(|part| part.on).unwrap_or_default());
    let names = edit.of(|stage| stage.names());
    let name = move |name: String| {
        let (of, its) = (name.clone(), name.clone());
        view! {
            <button
                type="button"
                class="ws-button"
                aria-pressed=move || is_on.with(|on| on.contains(&its)).to_string()
                on:click=move |_| edit.change(|stage| change::show_part_on(stage, at, number, &of))
            >
                {name}
            </button>
        }
    };
    let add = move |how: &dyn Fn(&mut Laying) -> Option<Id>| {
        edit.change(|stage| {
            if let Some(new) = how(stage) {
                edit.chosen.set(Some(new));
            }
        });
    };
    let film = page.sample.file(page);
    let films = page.of(|state| {
        let files = state.media.iter();
        let files = files.map(|file| (file.clone(), words::title(file).to_owned()));
        Some(files.collect::<Vec<_>>())
    });
    let has_films = Memo::new(move |_| film.get().is_some());
    let used = used(page, at);
    view! {
        <Show when=move || is_there.get()>
            <section class="part" aria-label="Rozloženie">
                <h2>"Rozloženie"</h2>
                <p class="hint">
                    "Film alebo text je na pódiu toľkokrát, koľko častí tu je. V „Scénach“ sa vyberá podľa mena."
                </p>
                <Name id />
                <h3>"Časti"</h3>
                <div class="keys" role="group" aria-label="Časti">
                    {move || parts.get().into_iter().enumerate().map(key).collect_view()}
                    <button
                        type="button"
                        class="ws-button"
                        on:click=move |_| add(&|stage| change::add_part(stage, at))
                    >
                        "+ Časť"
                    </button>
                </div>
                <h3>"Na čom je táto časť"</h3>
                <div class="keys" role="group" aria-label="Na čom je táto časť">
                    <button
                        type="button"
                        class="ws-button"
                        aria-pressed=move || is_on.with(Vec::is_empty).to_string()
                        on:click=move |_| edit.change(|stage| change::show_part_everywhere(stage, at, number))
                    >
                        "všade"
                    </button>
                    {move || names.get().into_iter().map(name).collect_view()}
                </div>
                <Choose
                    name="Ako leží táto časť"
                    all=HOW
                    value=is_free
                    set=move |is_free| edit.change(|stage| change::part_from(stage, at, number, is_free))
                />
                <Show when=move || is_free.get()>
                    <Where id />
                    <div class="numbers turn">
                        <Number name="Otočená (stupne)" value=turn set=set_turn />
                    </div>
                </Show>
                <FlipOf value=flip set=set_flip />
                <Show when=move || has_films.get()>
                    <h3>"Ukážka"</h3>
                    <Select
                        name="Film na ukážku"
                        all=Signal::derive(move || films.get().unwrap_or_default())
                        value=Signal::derive(move || film.get().unwrap_or_default())
                        set=move |file| page.sample.file.set(Some(file))
                    />
                </Show>
                <Show when=move || !used.with(Vec::is_empty)>
                    <p class="hint used">
                        {move || format!("Používajú ho scény: {}.", used.get().join(", "))}
                    </p>
                </Show>
                <div class="ws-foot">
                    <Careful
                        label="Odstrániť"
                        sure="Naozaj odstrániť"
                        press=move || {
                            edit.change(|stage| change::remove_arrangement(stage, at));
                            edit.chosen.set(None);
                        }
                    />
                    <Show when=move || { parts.with(Vec::len) > 1 }>
                        <button
                            type="button"
                            class="ws-button"
                            on:click=move |_| edit.change(|stage| change::remove(stage, id))
                        >
                            "Odobrať časť"
                        </button>
                    </Show>
                    <button
                        type="button"
                        class="ws-button"
                        on:click=move |_| add(&|stage| change::copy_arrangement(stage, at))
                    >
                        "Kópia"
                    </button>
                </div>
            </section>
        </Show>
    }
}
