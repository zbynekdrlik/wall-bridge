//! The stage: where its panels hang, where their points are in the outputs, and which of them belong
//! together.

mod board;
mod change;
mod edit;

use crate::Page;
use crate::field::{Four, Number, text};
use board::{Board, Part};
use change::Id;
pub use edit::Edit;
use gloo_net::http::Request;
use leptos::prelude::*;
use leptos::task::spawn_local;
use wall_api::{Code, Command, Preset};
use wall_core::{Layout, Output, Panel, Place, Turn, shade};
use web_sys::{Event, File, HtmlInputElement};
use wstack_look::page::Careful;
use wstack_state::Failed;

/// The numbers of a place.
const STAGE: [&str; 4] = ["Zľava", "Zhora", "Šírka", "Výška"];

fn as_four(place: Place) -> [f32; 4] {
    [place.left, place.top, place.width, place.height]
}

#[component]
pub fn Stage() -> impl IntoView {
    let edit = expect_context::<Page>().stage;
    provide_context(edit);
    let size = edit.of(|stage| stage.size);
    let parts = edit.of(|stage| {
        let panels = stage.panels.iter().enumerate();
        let panels = panels.map(|(number, panel)| Part {
            id: Id::Panel(number),
            name: panel.name.clone(),
            place: panel.place,
            turn: Turn::NONE,
            colour: Some(shade(number)),
            shape: panel.shape.clone(),
        });
        let spots = stage.spots.iter().enumerate();
        let spots = spots.filter_map(|(number, spot)| {
            Some(Part {
                id: Id::Spot(number),
                name: spot.name.clone(),
                // One in the map of films is not on the stage.
                place: spot.place?,
                turn: Turn::NONE,
                colour: None,
                shape: Vec::new(),
            })
        });
        panels.chain(spots).collect::<Vec<_>>()
    });
    // The fields stay while somebody takes the same panel again.
    let chosen = Memo::new(move |_| {
        let chosen = edit.chosen.get();
        chosen.map(|id| id.panel().map_or(id, Id::Panel))
    });
    let chosen = move || {
        chosen.get().map(|id| match id {
            Id::Spot(spot) => view! { <OneSpot spot /> }.into_any(),
            Id::Panel(panel) | Id::To(panel, _) => view! { <OnePanel panel /> }.into_any(),
        })
    };
    view! {
        <div class="top">
            <Keys />
            <Board name="Pódium".to_owned() size parts />
        </div>
        <Wrong />
        <crate::Troubles />
        <div class="parts">
            {chosen}
            <All />
            <FromArena />
            <Outputs />
        </div>
    }
}

/// What is done with all of it.
#[component]
fn Keys() -> impl IntoView {
    let page = expect_context::<Page>();
    let edit = page.stage;
    let is_ours = Memo::new(move |_| edit.is_ours());
    let is_test = page.of(|state| Some(state.is_test));
    let is_test = move || is_test.get() == Some(true);
    let is_off = page.of(|state| Some(state.is_off));
    let is_dark = move || is_ours.get() && is_off.get() == Some(false) && edit.has_other_outputs();
    view! {
        <p class="caption">
            <b>"Pódium"</b>
            <Show when=move || is_ours.get()>
                <span class="badge new">"Neuložené zmeny"</span>
            </Show>
            <span class="keys">
                <button
                    type="button"
                    class="ws-button"
                    disabled=move || !edit.can_go_back()
                    on:click=move |_| edit.back()
                >
                    "Späť"
                </button>
                <button
                    type="button"
                    class="ws-button"
                    disabled=move || !is_ours.get()
                    on:click=move |_| edit.drop()
                >
                    "Zahodiť zmeny"
                </button>
                <button
                    type="button"
                    class="ws-button"
                    aria-pressed=move || is_test().to_string()
                    disabled=move || is_off.get() != Some(false)
                    on:click=move |_| page.remote.send(Command::Test { on: !is_test() })
                >
                    "Testovací obraz"
                </button>
                <button
                    type="button"
                    class="ws-button ws-main"
                    disabled=move || !is_ours.get() || !edit.wrong().is_empty()
                    on:click=move |_| edit.save()
                >
                    "Uložiť"
                </button>
            </span>
        </p>
        <Show when=is_test>
            <p class="hint">
                "Na každom paneli svieti jeho meno a počet bodov. Kým to tak je, každá zmena ide hneď na stenu."
            </p>
        </Show>
        <Show when=is_dark>
            <p class="hint">"Zmenili sa výstupy, pri uložení stena na chvíľu zhasne."</p>
        </Show>
    }
}

/// Why it cannot be saved, and what of a file from Arena needs a look.
#[component]
fn Wrong() -> impl IntoView {
    let edit = expect_context::<Edit>();
    let wrong = Memo::new(move |_| {
        let wrong = edit.wrong().into_iter().map(|one| one.to_string());
        wrong.collect::<Vec<_>>()
    });
    let part = |name: &'static str, lines: Vec<String>| {
        (!lines.is_empty()).then(|| {
            let lines = lines.into_iter().map(|line| view! { <li>{line}</li> });
            view! {
                <section class="part trouble" aria-label=name>
                    <h2>{name}</h2>
                    <ul>{lines.collect_view()}</ul>
                </section>
            }
        })
    };
    view! {
        {move || part("Takto sa to nedá uložiť", wrong.get())}
        {move || part("Z Areny treba skontrolovať", edit.notes.get())}
    }
}

/// The name of something, which others may have already.
#[component]
fn Name(id: Id) -> impl IntoView {
    let edit = expect_context::<Edit>();
    let name = edit.of(move |stage| change::name(stage, id).unwrap_or_default().to_owned());
    let set = move |to: String| {
        edit.change(|stage| {
            change::rename(stage, id, &to);
        });
    };
    view! {
        <label class="ws-named">
            <span>"Meno"</span>
            {text(name, set)}
        </label>
    }
}

/// What a panel is part of, and what it can be part of.
#[component]
fn Groups(id: Id) -> impl IntoView {
    let edit = expect_context::<Edit>();
    let groups = edit.of(move |stage| {
        let name = change::name(stage, id).unwrap_or_default();
        let groups = stage.groups.iter();
        let groups = groups.map(|(group, members)| {
            let is_in = members.iter().any(|member| member == name);
            (group.clone(), is_in)
        });
        groups.collect::<Vec<_>>()
    });
    let join = move |group: &str| {
        edit.change(|stage| {
            if let Some(name) = change::name(stage, id).map(str::to_owned) {
                change::join(stage, group, &name);
            }
        });
    };
    let key = move |(group, is_in): (String, bool)| {
        let of = group.clone();
        view! {
            <button
                type="button"
                class="ws-button"
                aria-pressed=is_in.to_string()
                on:click=move |_| join(&of)
            >
                {group}
            </button>
        }
    };
    let new = move |event: Event| {
        let input: HtmlInputElement = event_target(&event);
        join(input.value().trim());
        input.set_value("");
    };
    view! {
        <h3>"Skupiny"</h3>
        <div class="keys" role="group" aria-label="Skupiny">
            {move || groups.get().into_iter().map(key).collect_view()}
            <input
                class="ws-field new-group"
                placeholder="Nová skupina"
                aria-label="Nová skupina"
                on:change=new
            />
        </div>
    }
}

#[component]
fn OneSpot(spot: usize) -> impl IntoView {
    let edit = expect_context::<Edit>();
    let id = Id::Spot(spot);
    let place = edit.place(id);
    let in_map = edit.of(move |stage| stage.spots.get(spot).is_some_and(|spot| spot.map.is_some()));
    view! {
        <Show when=move || place.get().is_some()>
            <section class="part" aria-label="Miesto">
                <h2>"Miesto"</h2>
                <p class="hint">
                    {move || match in_map.get() {
                        true => "Miesto pre obsah v mape filmov.",
                        false => "Miesto pre obsah na pódiu. Nie je to panel, samo nikam nesvieti.",
                    }}
                </p>
                <Name id />
                <Where id />
                <Groups id />
                <div class="ws-foot">
                    <Careful
                        label="Odstrániť"
                        sure="Naozaj odstrániť"
                        press=move || {
                            edit.change(|stage| change::remove(stage, id));
                            edit.chosen.set(None);
                        }
                    />
                </div>
            </section>
        </Show>
    }
}

/// The four numbers of something.
#[component]
fn Where(id: Id) -> impl IntoView {
    let edit = expect_context::<Edit>();
    let place = edit.place(id);
    let value = Signal::derive(move || place.get().map(as_four).unwrap_or_default());
    let set = move |to: [f32; 4]| edit.change(|stage| change::put(stage, id, Place::from(to)));
    view! { <Four names=STAGE value set /> }
}

#[component]
fn OnePanel(panel: usize) -> impl IntoView {
    let edit = expect_context::<Edit>();
    let id = Id::Panel(panel);
    let is_there = edit.of(move |stage| stage.panels.get(panel).is_some());
    let change = move |how: &dyn Fn(&mut Panel)| {
        edit.touch(|stage| {
            if let Some(panel) = stage.panels.get_mut(panel) {
                how(panel);
            }
        });
    };
    let brightness = edit.of(move |stage| {
        let panel = stage.panels.get(panel);
        panel.map_or(100.0, |panel| (panel.brightness * 100.0).round())
    });
    let map = edit.of(move |stage| stage.panels.get(panel).and_then(|panel| panel.map));
    let has_map = Memo::new(move |_| map.get().is_some());
    let set_map = move |map: Option<Place>| {
        change(&|panel| panel.map = map);
        edit.end();
    };
    let many = edit.of(move |stage| stage.panels.get(panel).map_or(0, |panel| panel.to.len()));
    // An overview shows every panel by itself.
    let outputs = edit.of(|stage| {
        let outputs = stage.outputs.iter().filter(|output| !output.overview);
        outputs
            .map(|output| output.name.clone())
            .collect::<Vec<_>>()
    });
    let feed = move |output: String| {
        edit.change(|stage| {
            let place = change::place(stage, id);
            let size = place.map_or([1.0; 2], |place| [place.width, place.height]);
            change::feed(stage, panel, &output, size);
        });
    };
    let feed = move |output: String| {
        let of = output.clone();
        view! {
            <button type="button" class="ws-button" on:click=move |_| feed(of.clone())>
                {output}
            </button>
        }
    };
    view! {
        <Show when=move || is_there.get()>
            <section class="part" aria-label="Panel">
                <h2>"Panel"</h2>
                <Name id />
                <h3>"Kde visí na pódiu"</h3>
                <Where id />
                <label class="slide">
                    <span>"Jas"</span>
                    <input
                        type="range"
                        min="0"
                        max="100"
                        prop:value=move || brightness.get().to_string()
                        on:input=move |event| {
                            if let Ok(to) = event_target_value(&event).parse::<f32>() {
                                change(&|panel| panel.brightness = to / 100.0);
                            }
                        }
                        on:change=move |_| edit.end()
                    />
                    <output>{move || format!("{} %", brightness.get())}</output>
                </label>
                <h3>"Kde sú jeho body vo výstupoch"</h3>
                <For
                    each=move || 0..many.get()
                    key=|to| *to
                    children=move |to| view! { <Points panel to /> }
                />
                <div class="keys" role="group" aria-label="Pridať do výstupu">
                    <span class="hint">"Pridať do:"</span>
                    {move || outputs.get().into_iter().map(feed).collect_view()}
                </div>
                <h3>"Filmy robené na mapu"</h3>
                <label class="ws-tick">
                    <input
                        type="checkbox"
                        prop:checked=move || has_map.get()
                        on:change=move |event| {
                            let on = event_target_checked(&event);
                            let place = change::place(&edit.now(), id);
                            set_map(place.filter(|_| on));
                        }
                    />
                    <span>"Vo filme má iné miesto ako na pódiu"</span>
                </label>
                <Show when=move || has_map.get()>
                    <Four
                        names=STAGE
                        value=Signal::derive(move || map.get().map(as_four).unwrap_or_default())
                        set=move |to| set_map(Some(Place::from(to)))
                    />
                </Show>
                <Groups id />
                <div class="ws-foot">
                    <Careful
                        label="Odstrániť"
                        sure="Naozaj odstrániť"
                        press=move || {
                            edit.change(|stage| change::remove(stage, id));
                            edit.chosen.set(None);
                        }
                    />
                    <button
                        type="button"
                        class="ws-button"
                        on:click=move |_| {
                            edit.change(|stage| {
                                let new = change::beside(stage, panel);
                                edit.chosen.set(new);
                            });
                        }
                    >
                        "Pridať rovnaký vedľa"
                    </button>
                </div>
            </section>
        </Show>
    }
}

/// The points of a panel in one output.
#[component]
fn Points(panel: usize, to: usize) -> impl IntoView {
    let edit = expect_context::<Edit>();
    let id = Id::To(panel, to);
    let output = edit.of(move |stage| {
        let to = stage.panels.get(panel).and_then(|panel| panel.to.get(to));
        to.map(|to| to.output.clone()).unwrap_or_default()
    });
    let turn = edit.of(move |stage| change::turn(stage, panel, to).degrees());
    let set_turn = move |degrees: f32| edit.change(|stage| change::hang(stage, panel, to, degrees));
    let is_cut = edit.of(move |stage| {
        let panel = stage.panels.get(panel);
        let part = panel.and_then(|panel| Some((panel.name.as_str(), &*panel.to.get(to)?.output)));
        part.is_some_and(|part| stage.cut().contains(&part))
    });
    view! {
        <div class="points" role="group" aria-label=move || format!("Výstup {}", output.get())>
            <p>
                <b>{move || output.get()}</b>
                <button
                    type="button"
                    class="ws-button ws-quiet"
                    on:click=move |_| edit.change(|stage| change::remove(stage, id))
                >
                    "Odobrať"
                </button>
            </p>
            <Where id />
            <Show when=move || is_cut.get()>
                <p class="hint">"Časť panela je mimo výstupu a nikto ju neuvidí."</p>
            </Show>
            <div class="numbers turn">
                <Number name="Visí otočený (stupne)" value=turn set=set_turn />
                <button
                    type="button"
                    class="ws-button"
                    on:click=move |_| set_turn(turn.get_untracked() + 90.0)
                >
                    "Otočiť o 90°"
                </button>
            </div>
        </div>
    }
}

/// How large it is, and everything on it by name: small things are hard to find in the picture.
#[component]
fn All() -> impl IntoView {
    let edit = expect_context::<Edit>();
    let side = move |side: usize| {
        let value = edit.of(move |stage| stage.size[side]);
        let set = move |to: f32| edit.change(|stage| stage.size[side] = to.max(1.0));
        view! { <Number name=["Šírka pódia", "Výška pódia"][side] value set /> }
    };
    let rows = edit.of(|stage| {
        let panels = stage.panels.iter().enumerate().map(|(number, panel)| {
            let to: Vec<_> = panel.to.iter().map(|to| to.output.as_str()).collect();
            let to = if to.is_empty() {
                "nejde nikam".to_owned()
            } else {
                to.join(", ")
            };
            (Id::Panel(number), panel.name.clone(), to)
        });
        let spots = stage.spots.iter().enumerate();
        let spots =
            spots.map(|(number, spot)| (Id::Spot(number), spot.name.clone(), "miesto".to_owned()));
        panels.chain(spots).collect::<Vec<_>>()
    });
    let row = move |(id, name, to): (Id, String, String)| {
        let is_chosen = move || match (edit.chosen.get(), id) {
            (Some(chosen), Id::Panel(panel)) => chosen.panel() == Some(panel),
            (chosen, id) => chosen == Some(id),
        };
        view! {
            <button
                type="button"
                class="ws-row"
                aria-current=move || is_chosen().to_string()
                on:click=move |_| edit.chosen.set(Some(id))
            >
                <span>{name}</span>
                <i>{to}</i>
            </button>
        }
    };
    let add = move |words: &'static str, how: fn(&mut Layout) -> Id| {
        view! {
            <button
                type="button"
                class="ws-button"
                on:click=move |_| edit.change(|stage| edit.chosen.set(Some(how(stage))))
            >
                {words}
            </button>
        }
    };
    view! {
        <section class="part" aria-label="Čo je na pódiu">
            <h2>"Čo je na pódiu"</h2>
            <div class="numbers">{side(0)} {side(1)}</div>
            <div class="rows">{move || rows.get().into_iter().map(row).collect_view()}</div>
            <div class="keys">
                {add("+ Panel", change::add_panel)}
                {add("+ Miesto pre obsah", change::add_spot)}
            </div>
        </section>
    }
}

/// The pictures that leave the computer.
#[component]
fn Outputs() -> impl IntoView {
    let edit = expect_context::<Edit>();
    let many = edit.of(|stage| stage.outputs.len());
    view! {
        <section class="part wide" aria-label="Výstupy">
            <h2>"Výstupy "<small>"každý ide von ako vlastný zdroj NDI"</small></h2>
            <div class="outputs">
                <For
                    each=move || 0..many.get()
                    key=|output| *output
                    children=|output| view! { <OneOutput output /> }
                />
            </div>
            <div class="keys">
                <button
                    type="button"
                    class="ws-button"
                    on:click=move |_| edit.change(change::add_output)
                >
                    "+ Výstup"
                </button>
            </div>
        </section>
    }
}

#[component]
fn OneOutput(output: usize) -> impl IntoView {
    let edit = expect_context::<Edit>();
    let of = edit.of(move |stage| stage.outputs.get(output).cloned());
    let name = Memo::new(move |_| of.get().map(|output| output.name).unwrap_or_default());
    let size = Memo::new(move |_| of.get().map_or([1, 1], |output| output.size));
    let is_overview = Memo::new(move |_| of.get().is_some_and(|output| output.overview));
    let change = move |how: &dyn Fn(&mut Output)| {
        edit.change(|stage| stage.outputs.get_mut(output).into_iter().for_each(how));
    };
    let rename = move |to: String| {
        edit.change(|stage| {
            change::rename_output(stage, output, &to);
        });
    };
    let parts = edit.of(move |stage| {
        let name = stage.outputs.get(output).map(|output| &output.name);
        let panels = stage.panels.iter().enumerate();
        let parts = panels.flat_map(|(number, panel)| {
            let places = panel.to.iter().enumerate();
            let places = places.filter(move |(_, to)| Some(&to.output) == name);
            places.map(move |(to, one)| Part {
                id: Id::To(number, to),
                name: panel.name.clone(),
                place: one.at,
                turn: one.turn,
                colour: Some(shade(number)),
                shape: panel.shape.clone(),
            })
        });
        parts.collect::<Vec<_>>()
    });
    let side = move |side: usize| {
        let value = Memo::new(move |_| size.get()[side] as f32);
        let set = move |to: f32| change(&|output| output.size[side] = to.round().max(1.0) as u32);
        view! { <Number name=["Šírka", "Výška"][side] value set /> }
    };
    view! {
        <div role="group" aria-label=move || format!("Výstup {}", name.get())>
            <Show
                when=move || !is_overview.get()
                fallback=|| view! { <p class="hint">"Ukazuje celé pódium tak, ako visí, pre ľudí."</p> }
            >
                <Board
                    name=Signal::derive(move || format!("Body vo výstupe {}", name.get()))
                    size=Signal::derive(move || size.get().map(|side| side as f32))
                    parts
                />
            </Show>
            <label class="ws-named">
                <span>"Meno výstupu"</span>
                {text(name, rename)}
            </label>
            <div class="numbers">{side(0)} {side(1)}</div>
            <label class="ws-tick">
                <input
                    type="checkbox"
                    prop:checked=move || is_overview.get()
                    on:change=move |event| {
                        let on = event_target_checked(&event);
                        change(&|output| output.overview = on);
                    }
                />
                <span>"Celé pódium na pohľad"</span>
            </label>
            <div class="ws-foot">
                <Careful
                    label="Odstrániť výstup"
                    sure="Naozaj odstrániť"
                    press=move || edit.change(|stage| change::remove_output(stage, output))
                />
            </div>
        </div>
    }
}

/// A stage that somebody has already laid out in Resolume.
#[component]
fn FromArena() -> impl IntoView {
    let edit = expect_context::<Edit>();
    let trouble = RwSignal::new(None::<String>);
    let choose = move |event: Event| {
        let input: HtmlInputElement = event_target(&event);
        let file = input.files().and_then(|files| files.get(0));
        // So that the same file can be chosen again.
        input.set_value("");
        let Some(file) = file else {
            return;
        };
        spawn_local(async move {
            match read(file).await {
                Ok(preset) => {
                    trouble.set(None);
                    edit.chosen.set(None);
                    edit.change(|stage| *stage = preset.stage);
                    edit.notes.set(preset.notes);
                }
                Err(why) => trouble.set(Some(why)),
            }
        });
    };
    view! {
        <section class="part" aria-label="Načítať z Areny">
            <h2>"Načítať z Areny"</h2>
            <label class="bring">
                <input
                    type="file"
                    accept=".xml"
                    aria-label="Preset výstupov z Areny"
                    on:change=choose
                />
                "Presuň sem preset z Advanced Output, alebo klikni a vyber ho"
            </label>
            <p class="arriving">{move || trouble.get().map(|why| view! { <span class="bad">{why}</span> })}</p>
            <p class="hint">
                "V Arene je v priečinku Documents, Resolume Arena, Presets, Advanced Output. Nahradí to, čo je tu, ale na stenu to ide, až keď to uložíš."
            </p>
        </section>
    }
}

async fn read(file: File) -> Result<Preset, String> {
    let away = "Program steny neodpovedá, skús to znova";
    let request = Request::post("/api/v1/preset").body(file);
    let request = request.map_err(|_| "Súbor sa nedá prečítať")?;
    let answer = request.send().await.map_err(|_| away)?;
    if answer.ok() {
        return answer.json().await.map_err(|_| away.into());
    }
    let refused = answer.json::<Failed<Code>>().await.map_err(|_| away)?;
    Err(refused.error.message)
}
