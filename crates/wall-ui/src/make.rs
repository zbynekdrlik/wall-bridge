//! Scenes and styles of letters as somebody makes them: seen at once, and saved only when they say so.

mod change;
mod drawn;
mod effect;
mod element;
mod layers;
mod letters;
mod live;
mod moves;
mod paint;
mod play;
mod shape;

use crate::board::{self, Board, Hands, Part, Under, Wide};
use crate::edit::Edit;
use crate::field::{Number, Select, text};
use crate::keys::{Keys, Wrong};
use crate::lanes::{GROUND, InLayers};
use crate::{Card, Page, named, still, words};
use change::{At, Kind};
pub use change::{Making, same_place, seen};
pub use drawn::{Drawn, Wanted};
pub use effect::FlipOf;
use element::OneElement;
use layers::Layers;
use leptos::prelude::*;
use letters::Styles;
use wall_api::{Command, Draft, State};
use wall_core::{Element, Layer, Layout, Scene, Source, Turn, in_order};
use wstack_look::page::Careful;

/// The scene that is made, and what is needed for it.
#[derive(Clone, Copy)]
pub struct Here {
    pub page: Page,
    pub edit: Edit<Making>,
    /// The one that somebody chose, or else the first.
    pub scene: Memo<Option<String>>,
    /// Which of its elements somebody has chosen.
    pub at: Memo<Option<usize>>,
    pub stage: Memo<Layout>,
    /// Somebody looks how the scene moves, and it is so many seconds after it came.
    pub moment: RwSignal<Option<f32>>,
}

impl Here {
    fn new() -> Here {
        let page = expect_context::<Page>();
        let edit = page.making;
        let scene = Memo::new(move |_| {
            let keys = edit.with(Making::keys);
            let chosen = page.chosen.get().filter(|key| keys.contains(key));
            chosen.or_else(|| keys.into_iter().next())
        });
        let at = Memo::new(move |_| {
            let chosen = edit.chosen.get()?;
            (scene.get()? == chosen.scene).then_some(chosen.index)
        });
        let stage = page.of(|state| Some(state.stage.clone()));
        Here {
            page,
            edit,
            scene,
            at,
            stage: Memo::new(move |_| stage.get().unwrap_or_default()),
            moment: RwSignal::new(None),
        }
    }

    /// Something of the scene.
    fn of<V>(self, what: impl Fn(&Scene) -> V + Send + Sync + 'static) -> Memo<V>
    where
        V: Default + PartialEq + Send + Sync + 'static,
    {
        Memo::new(move |_| {
            self.scene.with(|key| {
                let of = |now: &Making| Some(what(now.scene(key.as_deref()?)?));
                self.edit.with(of).unwrap_or_default()
            })
        })
    }

    /// Does something with the scene, which is one step.
    fn change<V>(self, how: impl FnOnce(&mut Making, &str) -> V) -> Option<V> {
        let key = self.scene.try_get_untracked().flatten()?;
        let mut done = None;
        self.edit.change(|now| done = Some(how(now, &key)));
        done
    }

    fn change_scene(self, how: impl FnOnce(&mut Scene)) {
        self.change(|now, key| now.show.scenes.get_mut(key).map(how));
    }

    fn choose(self, index: Option<usize>) {
        let scene = self.scene.get_untracked();
        let at = index.and_then(|index| {
            Some(At {
                scene: scene?,
                index,
            })
        });
        self.edit.chosen.set(at);
    }

    /// Another scene, with nothing of it chosen.
    fn take(self, key: String) {
        self.page.chosen.set(Some(key));
        self.edit.chosen.set(None);
    }

    /// Something of what the server has.
    fn told<V>(self, what: impl FnOnce(&State) -> V) -> Option<V> {
        let state = self.page.remote.state;
        state.with_untracked(|state| state.as_deref().map(what))
    }

    /// A scene that is there no more may be on the wall still, or have left what was chosen for it.
    fn is_taken(self, key: &str) -> bool {
        let is_taken = self.told(|state| {
            let mut days = state.days.0.values();
            named(state, key).is_some()
                || state.on(key).is_some()
                || days.any(|day| day.0.contains_key(key))
        });
        is_taken == Some(true)
    }

    /// The picture of it: with what is chosen for the day, and with something in the place of what other
    /// programs give.
    fn wanted(self) -> Memo<Option<Wanted>> {
        let days = self.page.of(|state| Some(state.days.clone()));
        let what = Memo::new(move |_| {
            let (key, day) = (self.scene.get()?, self.page.day.get());
            let chosen = self.at.get();
            days.with(|days| {
                let days = days.as_ref()?;
                self.edit.with(|now| {
                    let scene = now.scene(&key)?;
                    let days = now.days(days);
                    let scene = days.resolve(day, &key, scene);
                    let behind = now.behind(&scene).into_iter();
                    let behind = behind.map(|(key, scene)| days.resolve(day, key, scene));
                    let chosen = chosen.and_then(|at| Some(&*scene.elements.get(at)?.name));
                    let draft = Draft {
                        scene: scene.sample(chosen),
                        behind: Some(behind.collect()),
                        look: now.show.look.clone(),
                        stage: None,
                        at: None,
                    };
                    Some((key.clone(), draft))
                })
            })
        });
        let mark = self.page.of(move |state| {
            let (_, draft) = what.get()?;
            let behind = draft.behind.unwrap_or_default();
            Some(words::marked(state, &draft.scene, &behind))
        });
        Memo::new(move |_| {
            let (scene, mut draft) = what.get()?;
            draft.at = self.moment.get();
            let mark = mark.get()?;
            Some(Wanted { scene, draft, mark })
        })
    }
}

/// Nobody else has the same.
fn chance() -> String {
    let chance = js_sys::Math::random() * f64::from(1_u32 << 20);
    format!("{:05x}", chance as u32)
}

/// What an element is, in a word.
fn kind(source: &Source) -> &'static str {
    match source {
        Source::File(_) => "film",
        Source::FilmOf(_) => "ten istý film",
        Source::Text(_) => "text",
        Source::Colour(_) => "farba",
        Source::Gradient(_) => "prechod farieb",
        Source::Shape(_) => "tvar",
        Source::Layer(_) => "obraz vrstvy",
        Source::Live(_) | Source::Ndi(_) => "živý obraz",
        Source::Words(_) => "živé slová",
    }
}

#[component]
pub fn Make() -> impl IntoView {
    let here = Here::new();
    provide_context(here);
    let Here {
        page, edit, scene, ..
    } = here;
    edit.chosen.set(None);
    page.drawn.follow(here.wanted());
    let layers = edit.of(|now| now.show.layers.clone());
    let press = move |key| here.take(key);
    let is_current = move |key: &str| scene.with(|now| now.as_deref() == Some(key));
    let chosen = Memo::new(move |_| {
        let (scene, at) = (scene.get()?, here.at.get()?);
        let is_there = edit.with(|now| now.element(&scene, at).is_some());
        is_there.then_some((scene, at))
    });
    let add = move |_| {
        let mut key = String::new();
        edit.change(|now| {
            // Beside the one that somebody is at.
            let beside = scene.get_untracked();
            let beside = beside.and_then(|key| Some(now.scene(&key)?.layer.clone()));
            let layer = beside.unwrap_or_default();
            key = now.add_scene(&layer, chance, |key| here.is_taken(key));
        });
        here.take(key);
    };
    view! {
        <div class="top">
            <Top />
            <Picture />
        </div>
        <Wrong edit />
        <InLayers cards=cards(here) layers press is_current />
        <div class="keys new">
            <button type="button" class="ws-button" on:click=add>"+ Nová scéna"</button>
        </div>
        <crate::Troubles />
        <div class="parts">
            <Elements />
            {move || chosen.get().map(|(scene, at)| view! { <OneElement scene at /> })}
            <OneScene />
            <Layers />
            <Styles />
            <crate::bring::NewFilm />
        </div>
    }
}

/// All scenes as they are here. One that is not saved has the last picture that was drawn of it.
fn cards(here: Here) -> Memo<Vec<Card>> {
    let Here { page, edit, .. } = here;
    let card = move |state: &State, now: &Making, key: &str, scene: &Scene| {
        let saved = named(state, key);
        let is_same = saved.is_some_and(|saved| {
            let styles = scene.elements.iter().filter_map(|one| one.style.as_ref());
            let of = |style| now.show.look.styles.get(style) == state.look.styles.get(style);
            saved.scene == *scene && { styles }.all(of)
        });
        let still = || saved.map(|saved| still(page, state, saved));
        let address = match is_same {
            true => still(),
            false => page.drawn.address(key).or_else(still),
        };
        let is_on = state.on(key).is_some();
        let (beside, warns) = match saved {
            None => ("nová", true),
            Some(_) if !is_same => ("neuložená", true),
            Some(_) if is_on => ("na stene", false),
            Some(_) => ("", false),
        };
        Card {
            key: key.into(),
            name: scene.name.clone(),
            layer: Layer::of(&now.show.layers, scene).into(),
            address: address.unwrap_or_default(),
            beside,
            warns,
        }
    };
    Memo::new(move |_| {
        page.remote.state.with(|state| {
            let Some(state) = state.as_deref() else {
                return Vec::new();
            };
            edit.with(|now| {
                let scenes = in_order(&now.show.scenes).into_iter();
                let cards = scenes.map(|(key, scene)| card(state, now, key, scene));
                cards.collect()
            })
        })
    })
}

/// What is done with all of it, and how it comes onto the wall.
#[component]
fn Top() -> impl IntoView {
    let here = expect_context::<Here>();
    let Here {
        page, edit, scene, ..
    } = here;
    let name = here.of(|scene| scene.name.clone());
    let is_ours = Memo::new(move |_| edit.is_ours());
    let is_shown = page.is_shown();
    // Whether the wall shows this scene, and whether it was changed since.
    let on = page.of(move |state| Some(state.on(&scene.get()?)?.is_behind));
    let can_show = move || !is_ours.get() && is_shown.get() && on.get() != Some(false);
    let show = move |_| {
        let Some(scene) = scene.get_untracked() else {
            return;
        };
        page.remote.send(match on.get_untracked() {
            Some(_) => Command::Again {},
            // What is seen here, also when it is not the next day.
            None => Command::Start {
                scene,
                day: Some(page.day.get_untracked()),
            },
        });
    };
    let at_once = move |_| {
        edit.at_once.update(|is| *is = !*is);
        if edit.at_once.get_untracked() && on.get_untracked() == Some(true) {
            page.remote.send(Command::Again {});
        }
        edit.save_at_once();
    };
    Effect::new(move || {
        if edit.at_once.get() && on.get().is_none() {
            edit.at_once.set(false);
        }
    });
    // What others change waits for somebody, so the wall is asked only after what is saved here. It is asked
    // each time: it may still be busy with what came before.
    Effect::new(move |before: Option<u32>| {
        let saves = edit.saves.get();
        let is_new = before.is_some_and(|before| before != saves);
        if is_new && edit.at_once.get_untracked() {
            page.remote.send(Command::Again {});
        }
        saves
    });
    on_cleanup(move || edit.at_once.set(false));
    view! {
        <Keys edit name>
            <button
                type="button"
                class="ws-button"
                aria-pressed=move || edit.at_once.get().to_string()
                disabled=move || on.get().is_none() || !is_shown.get()
                on:click=at_once
            >
                "Meniť naživo"
            </button>
            <button type="button" class="ws-button" disabled=move || !can_show() on:click=show>
                {move || if on.get().is_some() { "Ukázať zmeny na stene" } else { "Dať na stenu" }}
            </button>
        </Keys>
        <Show when=move || edit.at_once.get()>
            <p class="hint">
                "Táto scéna je na stene. Každá zmena toho, čo je na stene, sa uloží a ukáže na nej hneď, zmeny v iných scénach počkajú na Uložiť."
            </p>
        </Show>
    }
}

/// The scene with a box around each element.
#[component]
fn Picture() -> impl IntoView {
    let here = expect_context::<Here>();
    let Here {
        page,
        edit,
        scene,
        at,
        stage,
        ..
    } = here;
    let is_wide = RwSignal::new(false);
    let size = Memo::new(move |_| stage.with(|stage| stage.size));
    let elements = here.of(|scene| scene.elements.clone());
    let parts = Memo::new(move |_| {
        let (elements, stage) = (elements.read(), stage.read());
        // Of two that are as large as each other the one in front is taken first.
        let elements = elements.iter().enumerate().rev();
        let parts = elements.filter_map(|(at, one)| {
            Some(Part {
                id: at,
                name: one.name.clone(),
                place: seen(one, &stage)?,
                turn: Turn::NONE,
                colour: None,
                shape: Vec::new(),
                is_held: one.place.is_none(),
                is_open: true,
            })
        });
        parts.collect::<Vec<_>>()
    });
    let view = board::view(move || size.get(), move || parts.get(), is_wide);
    let under = Under {
        picture: Signal::derive(move || {
            let drawn = scene.get().and_then(|scene| page.drawn.address(&scene));
            drawn.unwrap_or_default()
        }),
        panels: Signal::derive(move || {
            stage.with(|stage| stage.panels.iter().map(|one| one.place).collect())
        }),
    };
    let hands = Hands {
        is_chosen: move |one| at.get() == Some(one),
        choose: move |one| here.choose(one),
        put: move |_, to| {
            // It is the one that is chosen. Somebody else may have put another one in its place meanwhile.
            let (Some(key), Some(at)) = (scene.get_untracked(), at.get_untracked()) else {
                return;
            };
            edit.touch(|now| {
                if let Some(element) = now.element_mut(&key, at) {
                    element.place = Some(to);
                }
            });
        },
        end: move || edit.end(),
    };
    view! {
        <Board name="Scéna".to_owned() size parts hands under view=Some(view) />
        <p class="below">
            <span>{move || format!("Náhľad s obsahom na deň: {}", words::day(page.day.get()))}</span>
            <Wide is_wide />
        </p>
    }
}

/// Everything in the scene by its name, the front first.
#[component]
fn Elements() -> impl IntoView {
    let here = expect_context::<Here>();
    let rows = here.of(|scene| {
        let rows = scene.elements.iter().enumerate().rev();
        let rows =
            rows.map(|(at, one): (usize, &Element)| (at, one.name.clone(), kind(&one.source)));
        rows.collect::<Vec<_>>()
    });
    let row = move |(at, name, kind): (usize, String, &'static str)| {
        view! {
            <button
                type="button"
                class="ws-row"
                aria-current=move || (here.at.get() == Some(at)).to_string()
                on:click=move |_| here.choose(Some(at))
            >
                <span>{name}</span>
                <i>{kind}</i>
            </button>
        }
    };
    let add = move |words: &'static str, kind: Kind| {
        let press = move |_| {
            let Some(state) = here.told(State::clone) else {
                return;
            };
            here.choose(here.change(|now, key| now.add(key, kind, &state)));
        };
        view! { <button type="button" class="ws-button" on:click=press>{words}</button> }
    };
    let has_beside = Memo::new(move |_| {
        let scene = here.scene.get();
        scene.is_some_and(|key| here.edit.with(|now| !now.layers_beside(&key).is_empty()))
    });
    let many = Memo::new(move |_| rows.with(Vec::len));
    let go = move |is_up: bool| {
        if let Some(at) = here.at.get_untracked() {
            here.choose(here.change(|now, key| now.raise(key, at, is_up)));
        }
    };
    let copy = move |_| {
        if let Some(at) = here.at.get_untracked() {
            here.choose(here.change(|now, key| now.copy(key, at)).flatten());
        }
    };
    let remove = move |_| {
        if let Some(at) = here.at.get_untracked() {
            here.change(|now, key| now.remove(key, at));
            here.choose(None);
        }
    };
    let is_none = move || here.at.get().is_none();
    let is_first = move || here.at.get().is_none_or(|at| at + 1 >= many.get());
    let is_last = move || here.at.get().is_none_or(|at| at == 0);
    view! {
        <section class="part" aria-label="Prvky">
            <h2>"Prvky "<small>"hore je to, čo je vpredu"</small></h2>
            <div class="rows">{move || rows.get().into_iter().map(row).collect_view()}</div>
            <Show when=move || many.get() == 0>
                <p class="hint">"Scéna je prázdna, stena by bola čierna. Pridaj do nej film, text alebo farbu."</p>
            </Show>
            <div class="keys" role="group" aria-label="Vybraný prvok">
                <button type="button" class="ws-button" disabled=is_first on:click=move |_| go(true)>
                    "Dopredu"
                </button>
                <button type="button" class="ws-button" disabled=is_last on:click=move |_| go(false)>
                    "Dozadu"
                </button>
                <button type="button" class="ws-button" disabled=is_none on:click=copy>"Kópia"</button>
                <button type="button" class="ws-button" disabled=is_none on:click=remove>"Odstrániť"</button>
            </div>
            <h3>"Pridať"</h3>
            <div class="keys" role="group" aria-label="Pridať">
                {add("+ Film", Kind::Film)}
                {add("+ Text", Kind::Text)}
                {add("+ Farba", Kind::Colour)}
                {add("+ Tvar", Kind::Shape)}
                {add("+ Živý obraz", Kind::Live)}
                {add("+ Živé slová", Kind::Words)}
                <Show when=move || has_beside.get()>{add("+ Obraz vrstvy", Kind::Layer)}</Show>
            </div>
        </section>
    }
}

#[component]
fn OneScene() -> impl IntoView {
    let here = expect_context::<Here>();
    let name = here.of(|scene| scene.name.clone());
    let fade = here.of(|scene| scene.fade);
    let keys = Memo::new(move |_| here.edit.with(Making::keys));
    let at = Memo::new(move |_| {
        let scene = here.scene.get()?;
        keys.with(|keys| keys.iter().position(|key| *key == scene))
    });
    let layer = here.of(|scene| scene.layer.clone());
    // Each by its key, with its name.
    let layers = here.edit.of(|now| {
        let layers = crate::lanes::lanes(&now.show.layers).into_iter();
        let layers = layers.map(|one| match one.key.is_empty() {
            true => (one.key, format!("{GROUND} (pod všetkými)")),
            false => (one.key, one.name),
        });
        layers.collect::<Vec<_>>()
    });
    let has_layers = Memo::new(move |_| layers.with(|all| all.len() > 1));
    let set_name = move |to: String| {
        if !to.is_empty() {
            here.change_scene(|scene| scene.name = to);
        }
    };
    let copy = move |_| {
        let (day, days) = (
            here.page.day.get_untracked(),
            here.told(|state| state.days.clone()),
        );
        let days = days.unwrap_or_default();
        let new = here.change(|now, key| {
            // It is what people see, and nobody has chosen anything for the new one.
            let days = now.days(&days);
            let usual = |scene: &Scene| days.usual(day, key, scene);
            now.copy_scene(key, usual, chance, |key| here.is_taken(key))
        });
        new.flatten().into_iter().for_each(|key| here.take(key));
    };
    let remove = move || {
        here.change(|now, key| now.remove_scene(key));
        here.edit.chosen.set(None);
    };
    let is_last = move || at.get().is_none_or(|at| at + 1 == keys.with(Vec::len));
    let is_on = here
        .page
        .of(move |state| Some(state.on(&here.scene.get()?).is_some()));
    let away = move || match is_on.get() {
        Some(true) => {
            let why = "Scéna je na stene. Odstrániť sa dá, keď je na nej iná.";
            view! { <p class="hint">{why}</p> }.into_any()
        }
        _ => view! { <Careful label="Odstrániť scénu" sure="Naozaj odstrániť" press=remove /> }
            .into_any(),
    };
    view! {
        <Show when=move || at.get().is_some()>
            <section class="part" aria-label="Scéna">
                <h2>"Scéna"</h2>
                <label class="ws-named">
                    <span>"Meno scény"</span>
                    {text(name, set_name)}
                </label>
                <Show when=move || has_layers.get()>
                    <h3>"Vrstva"</h3>
                    <Select
                        name="Vrstva"
                        all=layers
                        value=layer
                        set=move |to| here.change_scene(|scene| scene.layer = to)
                    />
                </Show>
                <div class="numbers">
                    <Number
                        name="Prechod (sekundy)"
                        value=fade
                        set=move |to| here.change_scene(|scene| scene.fade = to)
                    />
                </div>
                <div class="keys" role="group" aria-label="Poradie">
                    <button
                        type="button"
                        class="ws-button"
                        disabled=move || at.get() == Some(0)
                        on:click=move |_| { here.change(|now, key| now.go(key, false)); }
                    >
                        "Skôr"
                    </button>
                    <button
                        type="button"
                        class="ws-button"
                        disabled=is_last
                        on:click=move |_| { here.change(|now, key| now.go(key, true)); }
                    >
                        "Neskôr"
                    </button>
                </div>
                <div class="ws-foot">
                    {away}
                    <button type="button" class="ws-button" on:click=copy>"Kópia scény"</button>
                </div>
            </section>
        </Show>
    }
}
