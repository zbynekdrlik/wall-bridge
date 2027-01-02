//! The styles of letters. Every scene with a style changes together with it.

use super::Here;
use crate::field::{Choose, Number, Pick, Select, Slide, Tick, within};
use crate::prepare::fonts;
use leptos::prelude::*;
use wall_core::{Across, Colour, Down, Outline, Shadow, Style};
use web_sys::{Event, HtmlInputElement};
use wstack_look::page::Careful;

/// A style by its name. It may be gone already.
#[derive(Clone, Copy)]
struct One {
    here: Here,
    name: StoredValue<String>,
}

impl One {
    fn of<V>(self, what: impl Fn(&Style) -> V + Send + Sync + 'static) -> Memo<V>
    where
        V: Default + PartialEq + Send + Sync + 'static,
    {
        Memo::new(move |_| {
            let of = |name: &String| {
                let now = |now: &super::Making| now.show.look.styles.get(name).map(&what);
                self.here.edit.with(now)
            };
            self.name.try_with_value(of).flatten().unwrap_or_default()
        })
    }

    fn touch(self, how: impl FnOnce(&mut Style)) {
        let Some(name) = self.name.try_get_value() else {
            return;
        };
        self.here.edit.touch(|now| {
            if let Some(style) = now.show.look.styles.get_mut(&name) {
                how(style);
            }
        });
    }

    fn end(self) {
        self.here.edit.end();
    }

    fn change(self, how: impl FnOnce(&mut Style)) {
        self.touch(how);
        self.end();
    }
}

#[component]
pub fn Styles() -> impl IntoView {
    let here = expect_context::<Here>();
    let edit = here.edit;
    let names = edit.of(|now| now.show.look.styles.keys().cloned().collect::<Vec<_>>());
    // That of the element somebody works on, until they take another one.
    let taken = RwSignal::new(None::<String>);
    let of_element = Memo::new(move |_| {
        let (scene, at) = (here.scene.get()?, here.at.get()?);
        edit.with(|now| now.element(&scene, at)?.style.clone())
    });
    Effect::new(move || {
        if let Some(style) = of_element.get() {
            taken.set(Some(style));
        }
    });
    let current = Memo::new(move |_| {
        let names = names.get();
        let taken = taken.get().filter(|taken| names.contains(taken));
        taken.or_else(|| names.into_iter().next())
    });
    let key = move |name: String| {
        let (of, is) = (name.clone(), name.clone());
        view! {
            <button
                type="button"
                class="ws-button"
                aria-pressed=move || current.with(|now| now.as_ref() == Some(&is)).to_string()
                on:click=move |_| taken.set(Some(of.clone()))
            >
                {name}
            </button>
        }
    };
    let new = move |event: Event| {
        let input: HtmlInputElement = event_target(&event);
        let name = input.value().trim().to_owned();
        input.set_value("");
        let like = current.get_untracked().unwrap_or_default();
        let fonts = here.told(|state| state.fonts.clone()).unwrap_or_default();
        let mut is_new = false;
        edit.change(|now| is_new = now.add_style(&name, &like, &fonts));
        if is_new {
            taken.set(Some(name));
        }
    };
    view! {
        <section class="part" aria-label="Štýly písma">
            <h2>"Štýly písma "<small>"platia naraz pre všetky scény"</small></h2>
            <div class="keys" role="group" aria-label="Štýly">
                {move || names.get().into_iter().map(key).collect_view()}
                <input
                    class="ws-field new-group"
                    placeholder="Nový štýl"
                    aria-label="Nový štýl"
                    on:change=new
                />
            </div>
            {move || current.get().map(|name| view! { <OneStyle name /> })}
        </section>
    }
}

#[component]
fn OneStyle(name: String) -> impl IntoView {
    const ACROSS: &[(Across, &str)] = &[
        (Across::Left, "Vľavo"),
        (Across::Middle, "Na stred"),
        (Across::Right, "Vpravo"),
    ];
    const DOWN: &[(Down, &str)] = &[
        (Down::Top, "Hore"),
        (Down::Middle, "Na stred"),
        (Down::Bottom, "Dole"),
    ];
    let here = expect_context::<Here>();
    let of = StoredValue::new(name.clone());
    let one = One { here, name: of };
    let users = here.edit.of(move |now| {
        of.try_with_value(|name| now.users(name))
            .unwrap_or_default()
    });
    let has_users = Memo::new(move |_| users.with(|users| !users.is_empty()));
    let font = one.of(|style| style.font.clone());
    let size = one.of(|style| style.size);
    let line = one.of(|style| style.line);
    let spacing = one.of(|style| (style.spacing * 1000.0).round() / 10.0);
    let colour = one.of(|style| style.colour.0);
    let outline = one.of(|style| style.outline);
    let has_outline = Memo::new(move |_| outline.get().is_some());
    let plain = Outline {
        width: 6.0,
        colour: Colour([0; 3]),
    };
    let border = Signal::derive(move || outline.get().unwrap_or(plain));
    let remove = move || {
        if let Some(name) = of.try_get_value() {
            here.edit
                .change(|now| drop(now.show.look.styles.remove(&name)));
        }
    };
    view! {
        <div role="group" aria-label=format!("Štýl {name}")>
            <div class="field">
                <Select
                    name="Písmo"
                    all=fonts(here.page)
                    value=font
                    set=move |font| one.change(|style| style.font = font)
                />
            </div>
            <div class="numbers">
                <Number
                    name="Najväčšia veľkosť"
                    value=size
                    set=move |to| one.change(|style| style.size = within(to, 1.0))
                />
                <Number
                    name="Riadkovanie"
                    value=line
                    set=move |to| one.change(|style| style.line = within(to, 0.1))
                />
                <Number
                    name="Medzi písmenami (%)"
                    value=spacing
                    set=move |to| one.change(|style| style.spacing = (to / 100.0).clamp(-1.0, 10.0))
                />
            </div>
            <Pick
                name="Farba písma"
                value=Signal::derive(move || Colour(colour.get()))
                set=move |to| one.touch(|style| style.colour = to)
                end=move || one.end()
            />
            <Tick
                name="Veľké písmená"
                value=one.of(|style| style.capitals)
                set=move |on| one.change(|style| style.capitals = on)
            />
            <Tick
                name="Presne: veľkosť sa nemení a písmo ostane, aj keď vyjde z panelu"
                value=one.of(|style| style.firm)
                set=move |on| one.change(|style| style.firm = on)
            />
            <Choose
                name="Zarovnanie do strán"
                all=ACROSS
                value=one.of(|style| style.across)
                set=move |to| one.change(|style| style.across = to)
            />
            <Choose
                name="Zarovnanie na výšku"
                all=DOWN
                value=one.of(|style| style.down)
                set=move |to| one.change(|style| style.down = to)
            />
            <Tick
                name="Obrys"
                value=has_outline
                set=move |on| one.change(|style| style.outline = on.then_some(plain))
            />
            <Show when=move || has_outline.get()>
                <div class="numbers">
                    <Number
                        name="Hrúbka obrysu"
                        value=Signal::derive(move || border.get().width)
                        set=move |to| {
                            let border = Outline { width: within(to, 0.0), ..border.get_untracked() };
                            one.change(|style| style.outline = Some(border));
                        }
                    />
                </div>
                <Pick
                    name="Farba obrysu"
                    value=Signal::derive(move || border.get().colour)
                    set=move |colour| {
                        let border = Outline { colour, ..border.get_untracked() };
                        one.touch(|style| style.outline = Some(border));
                    }
                    end=move || one.end()
                />
            </Show>
            <ShadowOf
                value=one.of(|style| style.shadow)
                set=move |to| one.touch(|style| style.shadow = to)
                end=move || one.end()
            />
            <Show
                when=move || has_users.get()
                fallback=move || {
                    view! {
                        <div class="ws-foot">
                            <Careful label="Odstrániť štýl" sure="Naozaj odstrániť" press=remove />
                        </div>
                    }
                }
            >
                <p class="hint">{move || format!("Používa ho: {}", users.get().join(", "))}</p>
            </Show>
        </div>
    }
}

/// The shadow of letters or of an element, or none.
#[component]
pub fn ShadowOf(
    /// What it is called, and what the numbers of it are.
    #[prop(default = ["Tieň", "Ako padá tieň"])]
    names: [&'static str; 2],
    #[prop(into)] value: Signal<Option<Shadow>>,
    set: impl Fn(Option<Shadow>) + Copy + Send + Sync + 'static,
    end: impl Fn() + Copy + Send + Sync + 'static,
) -> impl IntoView {
    const USUAL: Shadow = Shadow {
        right: 4.0,
        down: 6.0,
        blur: 12.0,
        colour: Colour([0; 3]),
        share: 0.6,
    };
    let has_some = Memo::new(move |_| value.get().is_some());
    let now = Signal::derive(move || value.get().unwrap_or(USUAL));
    let change = move |how: &dyn Fn(&mut Shadow)| {
        let mut shadow = now.get_untracked();
        how(&mut shadow);
        set(Some(shadow));
    };
    let number = move |name: &'static str, least: f32, of: fn(&mut Shadow) -> &mut f32| {
        let value = Signal::derive(move || *of(&mut now.get()));
        let set = move |to: f32| {
            change(&|shadow| *of(shadow) = within(to, least));
            end();
        };
        view! { <Number name value set /> }
    };
    view! {
        <Tick
            name=names[0]
            value=has_some
            set=move |on| {
                set(on.then_some(USUAL));
                end();
            }
        />
        <Show when=move || has_some.get()>
            <div class="field" role="group" aria-label=names[1]>
                <div class="numbers">
                    {number("Tieň doprava", f32::MIN, |one| &mut one.right)}
                    {number("Tieň nadol", f32::MIN, |one| &mut one.down)}
                    {number("Mäkkosť tieňa", 0.0, |one| &mut one.blur)}
                </div>
                <Slide
                    name="Ako veľmi"
                    value=Signal::derive(move || (now.get().share * 100.0).round())
                    most=100.0
                    unit="%"
                    set=move |to| change(&|shadow| shadow.share = to / 100.0)
                    end
                />
                <Pick
                    name="Farba tieňa"
                    value=Signal::derive(move || now.get().colour)
                    set=move |to| change(&|shadow| shadow.colour = to)
                    end
                />
            </div>
        </Show>
    }
}
