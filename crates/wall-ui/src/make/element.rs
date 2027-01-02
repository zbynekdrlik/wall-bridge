//! One element of a scene: what it is, where it lies, how it looks and when it is there.

use super::change::{self, Lies, arrange, centre, cropped, fill, grow, lie, lies, seen, show_on};
use super::effect::{BlendOf, ColourOf, FlipOf, MaskOf};
use super::letters::ShadowOf;
use super::live::Live;
use super::moves::Moves;
use super::{Here, kind};
use crate::draft::Spot;
use crate::field::{Choose, Four, Number, Pick, Select, Slide, TextField, Tick, text, within};
use crate::named;
use crate::prepare::{AllFilms, FilmFor};
use crate::words::{self, prepared};
use leptos::prelude::*;
use wall_core::{Colour, Element, Fit, Layout, OfLayer, Place, Source, Vignette, Words};
use web_sys::HtmlTextAreaElement;

const SIDES: [&str; 4] = ["Zľava", "Zhora", "Šírka", "Výška"];
/// "Menšie" and "Väčšie" change it by so much.
const GROW: f32 = 1.1;
/// A percent of something.
const PART: f32 = 100.0;

/// An element at its place in its scene. It may be gone already.
#[derive(Clone, Copy)]
pub struct One {
    here: Here,
    scene: StoredValue<String>,
    at: usize,
}

impl One {
    pub fn of<V>(self, what: impl Fn(&Element) -> V + Send + Sync + 'static) -> Memo<V>
    where
        V: Default + PartialEq + Send + Sync + 'static,
    {
        Memo::new(move |_| {
            let of = |key: &String| {
                let now = |now: &super::Making| now.element(key, self.at).map(&what);
                self.here.edit.with(now)
            };
            self.scene.try_with_value(of).flatten().unwrap_or_default()
        })
    }

    /// One step until `end`.
    pub fn touch(self, how: impl FnOnce(&mut Element)) {
        let Some(key) = self.scene.try_get_value() else {
            return;
        };
        self.here.edit.touch(|now| {
            if let Some(element) = now.element_mut(&key, self.at) {
                how(element);
            }
        });
    }

    pub fn end(self) {
        self.here.edit.end();
    }

    pub fn change(self, how: impl FnOnce(&mut Element)) {
        self.touch(how);
        self.end();
    }

    /// The films and stills that are there.
    pub fn media(self) -> Memo<Option<Vec<String>>> {
        self.here.page.of(|state| Some(state.media.clone()))
    }

    /// The pictures of other programs that there are names for.
    pub fn pictures(self) -> Memo<Option<Vec<String>>> {
        self.here.page.of(|state| Some(state.pictures.clone()))
    }

    /// Something that is so or not.
    fn tick(
        self,
        name: &'static str,
        of: fn(&Element) -> bool,
        set: fn(&mut Element, bool),
    ) -> impl IntoView {
        view! { <Tick name value=self.of(of) set=move |on| self.change(|one| set(one, on)) /> }
    }

    /// A part of something, in percent.
    fn part(
        self,
        name: &'static str,
        most: f32,
        of: fn(&mut Element) -> &mut f32,
    ) -> impl IntoView {
        let value = self.of(move |one| (*of(&mut one.clone()) * PART).round());
        view! {
            <Slide
                name
                value
                most
                unit="%"
                set=move |to| self.touch(|one| *of(one) = to / PART)
                end=move || self.end()
            />
        }
    }
}

#[component]
pub fn OneElement(scene: String, at: usize) -> impl IntoView {
    let one = One {
        here: expect_context(),
        scene: StoredValue::new(scene),
        at,
    };
    let edit = one.here.edit;
    let name = one.of(|one| one.name.clone());
    let rename = move |to: String| {
        if let Some(key) = one.scene.try_get_value() {
            edit.change(|now| now.rename(&key, at, &to));
        }
    };
    let title = one.of(|one| kind(&one.source));
    view! {
        <section class="part" aria-label="Prvok">
            <h2>"Prvok "<small>{title}</small></h2>
            <label class="ws-named">
                <span>"Meno prvku"</span>
                {text(name, rename)}
            </label>
            <What one />
            <h3>"Kde je"</h3>
            <Where one />
            <h3>"Pohyb"</h3>
            <Moves one />
        </section>
        <section class="part" aria-label="Vzhľad prvku">
            <h2>"Vzhľad prvku"</h2>
            <Paint one />
            <h3>"Kedy tam je"</h3>
            <When one />
        </section>
    }
}

/// Which film, text, colour or words it is.
#[component]
fn What(one: One) -> impl IntoView {
    let source = one.of(|one| Some(one.source.clone()));
    // Another film is no other kind, so what somebody writes in stays there.
    let kind = Memo::new(move |_| source.get().as_ref().map(kind));
    let has_letters = one.of(|one| one.style.is_some());
    let what = move || {
        kind.get()?;
        match source.get_untracked()? {
            Source::File(_) | Source::FilmOf(_) => Some(view! { <Film one /> }.into_any()),
            Source::Text(_) => Some(view! { <Text one /> }.into_any()),
            Source::Colour(_) | Source::Gradient(_) => Some(view! { <ColourOf one /> }.into_any()),
            Source::Live(_) | Source::Ndi(_) => Some(view! { <Live one /> }.into_any()),
            Source::Layer(_) => Some(view! { <LayerOf one /> }.into_any()),
            Source::Words(_) => Some(view! { <Spoken one /> }.into_any()),
        }
    };
    view! {
        {what}
        <Show when=move || has_letters.get()>
            <StyleOf one />
        </Show>
    }
}

/// Where people choose its film or its text for a day. None as long as the server does not know it so.
fn spot(one: One) -> Memo<Option<(Spot, String)>> {
    let element = one.of(|one| Some((one.name.clone(), one.prepared)));
    Memo::new(move |_| {
        let (name, is_prepared) = element.get()?;
        let scene = one.scene.try_get_value()?;
        let name = (one.here.edit).with(|now| now.saved_name(&scene, &name))?;
        let day = one.here.page.day.get();
        one.here.page.remote.state.with(|state| {
            let named = named(state.as_deref()?, &scene).filter(|_| is_prepared)?;
            let element = prepared(named).find(|one| one.name == name)?;
            let (Source::File(usual) | Source::Text(usual)) = &element.source else {
                return None;
            };
            let spot = Spot {
                day,
                scene: scene.clone(),
                element: name.clone(),
            };
            Some((spot, usual.clone()))
        })
    })
}

/// Says that what is chosen here is for a day.
#[component]
fn ForDay(one: One) -> impl IntoView {
    let day = one.here.page.day;
    view! {
        <p class="hint">
            {move || {
                format!("Mení sa na každý deň. Toto je na deň {} a uloží sa hneď.", words::day(day.get()))
            }}
        </p>
    }
}

#[component]
fn Film(one: One) -> impl IntoView {
    let spot = spot(one);
    let file = one.of(|one| match &one.source {
        Source::File(file) => file.clone(),
        _ => String::new(),
    });
    // Empty is a film of its own.
    let of = one.of(|one| match &one.source {
        Source::FilmOf(of) => of.clone(),
        _ => String::new(),
    });
    let others = one.here.of(move |scene| {
        let others = scene.elements.iter().enumerate();
        let others =
            others.filter(|(at, other)| *at != one.at && matches!(other.source, Source::File(_)));
        let others =
            others.map(|(_, other)| (other.name.clone(), format!("ten istý ako „{}“", other.name)));
        [(String::new(), "vlastný".to_owned())]
            .into_iter()
            .chain(others)
            .collect::<Vec<_>>()
    });
    let has_others = Memo::new(move |_| others.with(|others| others.len() > 1));
    let media = one.media();
    let set_of = move |of: String| {
        let first = media.get_untracked().and_then(|all| all.first().cloned());
        one.change(|one| {
            if !of.is_empty() {
                (one.source, one.prepared) = (Source::FilmOf(of), false);
            } else if !matches!(one.source, Source::File(_)) {
                one.source = Source::File(first.unwrap_or_default());
            }
        });
    };
    let films = move || {
        match spot.get() {
        Some((spot, usual)) => view! {
            <ForDay one />
            <FilmFor spot usual />
        }
        .into_any(),
        None => view! {
            <AllFilms now=file.into() set=move |file| one.change(|one| one.source = Source::File(file)) />
        }
        .into_any(),
    }
    };
    view! {
        <Show when=move || has_others.get() || !of.with(String::is_empty)>
            <div class="field"><Select name="Ktorý film" all=others value=of set=set_of /></div>
        </Show>
        <Show when=move || of.with(String::is_empty)>
            <div class="field">{films}</div>
        </Show>
    }
}

#[component]
fn Text(one: One) -> impl IntoView {
    let spot = spot(one);
    let now = one.of(|one| match &one.source {
        Source::Text(text) => text.clone(),
        _ => String::new(),
    });
    let write = move |event| {
        let area: HtmlTextAreaElement = event_target(&event);
        one.touch(|one| one.source = Source::Text(area.value()));
    };
    move || match spot.get() {
        Some((spot, usual)) => view! {
            <div class="field">
                <ForDay one />
                <TextField spot usual />
            </div>
        }
        .into_any(),
        None => view! {
            <label class="ws-named">
                <span>"Text"</span>
                <textarea
                    class="ws-field"
                    rows="3"
                    prop:value=move || now.get()
                    on:input=write
                    on:change=move |_| one.end()
                ></textarea>
            </label>
        }
        .into_any(),
    }
}

/// Which layer it shows, and how much of the stage.
#[component]
fn LayerOf(one: One) -> impl IntoView {
    const HOW: &[(bool, &str)] = &[(false, "Celé pódium"), (true, "Výrez")];
    let of = one.of(|one| match &one.source {
        Source::Layer(of) => Some(of.clone()),
        _ => None,
    });
    let set = move |how: &dyn Fn(&mut OfLayer)| {
        one.change(|one| {
            if let Source::Layer(of) = &mut one.source {
                how(of);
            }
        });
    };
    let all = Memo::new(move |_| {
        let behind = |key: &String| one.here.edit.with(|now| now.layers_behind(key));
        let behind = one.scene.try_with_value(behind).unwrap_or_default();
        let behind = behind.into_iter().map(|one| (one.key, one.name));
        behind.collect::<Vec<_>>()
    });
    let key = Signal::derive(move || of.get().map(|of| of.key).unwrap_or_default());
    let part = Signal::derive(move || of.get().and_then(|of| of.part));
    let stage = one.here.stage;
    let whole = move || {
        let [width, height] = stage.with_untracked(|stage| stage.size);
        [0.0, 0.0, width, height]
    };
    view! {
        <div class="field">
            <Select
                name="Ktorú vrstvu ukazuje"
                all
                value=key
                set=move |key: String| set(&|of| of.key.clone_from(&key))
            />
        </div>
        <Choose
            name="Koľko z nej"
            all=HOW
            value=Signal::derive(move || part.get().is_some())
            set=move |is_part: bool| set(&|of| of.part = is_part.then(whole))
        />
        <Show when=move || part.get().is_some()>
            <div role="group" aria-label="Výrez z pódia">
                <Four
                    names=SIDES
                    value=Signal::derive(move || part.get().unwrap_or([0.0, 0.0, 1.0, 1.0]))
                    set=move |part| set(&|of| of.part = Some(part))
                />
            </div>
        </Show>
        <p class="hint">"Na stene ukazuje, čo je v tej vrstve práve teraz. Tu je v nej jej prvá scéna."</p>
    }
}

fn spoken(words: Words) -> &'static str {
    match words {
        Words::Title => "názov piesne",
        Words::Line => "riadok piesne",
        Words::NextLine => "ďalší riadok piesne",
        Words::LineSk => "riadok piesne po slovensky",
        Words::NextLineSk => "ďalší riadok po slovensky",
        Words::Verse => "verš z Presentera",
        Words::VersePlace => "kde je verš v Biblii",
        Words::VerseEn => "verš po anglicky",
        Words::VersePlaceEn => "kde je verš, po anglicky",
        Words::Countdown => "odpočet z Presentera",
    }
}

#[component]
fn Spoken(one: One) -> impl IntoView {
    let all = Signal::stored(
        Words::ALL
            .map(|one| (spoken(one).into(), spoken(one).into()))
            .to_vec(),
    );
    let now = one.of(|one| match one.source {
        Source::Words(words) => spoken(words).to_owned(),
        _ => String::new(),
    });
    let set = move |to: String| {
        let words = Words::ALL.into_iter().find(|one| spoken(*one) == to);
        words
            .into_iter()
            .for_each(|words| one.change(|one| one.source = Source::Words(words)));
    };
    view! {
        <div class="field"><Select name="Ktoré slová" all value=now set /></div>
        <p class="hint">"Na stene sú, len keď ich ten program práve posiela. V náhľade je ukážka."</p>
    }
}

/// Of its letters. Every scene with this style changes when the style does.
#[component]
fn StyleOf(one: One) -> impl IntoView {
    let edit = one.here.edit;
    let all = edit.of(|now| {
        let names = now.show.look.styles.keys();
        names
            .map(|name| (name.clone(), name.clone()))
            .collect::<Vec<_>>()
    });
    let now = one.of(|one| one.style.clone().unwrap_or_default());
    view! {
        <label class="ws-named">
            <span>"Štýl písma"</span>
            <Select
                name="Štýl písma"
                all
                value=now
                set=move |style| one.change(|one| one.style = Some(style))
            />
        </label>
    }
}

#[component]
fn Where(one: One) -> impl IntoView {
    const HOW: &[(Lies, &str)] = &[
        (Lies::Free, "Voľne"),
        (Lies::Over, "Cez všetko"),
        (Lies::Each, "V každom zvlášť"),
        (Lies::Arranged, "Rozloženie"),
    ];
    let stage = one.here.stage;
    let how = one.of(|one| Some(lies(one)));
    let how = Signal::derive(move || how.get().unwrap_or(Lies::Free));
    let place = one.of(|one| one.place);
    let value = Signal::derive(move || {
        let place = place.get();
        place.map_or([0.0, 0.0, 1.0, 1.0], |is| {
            [is.left, is.top, is.width, is.height]
        })
    });
    let turn = one.of(|one| one.place.map_or(0.0, |place| place.turn));
    let set = move |to: [f32; 4]| {
        one.change(|one| {
            let turn = one.place.map_or(0.0, |place| place.turn);
            one.place = Some(Place {
                turn,
                ..Place::from(to)
            });
        });
    };
    let set_turn = move |to: f32| {
        one.change(|one| {
            if let Some(place) = &mut one.place {
                place.turn = to % 360.0;
            }
        });
    };
    let key = move |words: &'static str, how: fn(&mut Element, &Layout)| {
        let press = move |_| stage.with_untracked(|stage| one.change(|one| how(one, stage)));
        view! { <button type="button" class="ws-button" on:click=press>{words}</button> }
    };
    let arranged = one.of(|one| one.arranged.clone());
    let arranged = Signal::derive(move || arranged.get().unwrap_or_default());
    let arrangements = Memo::new(move |_| {
        let all = stage.read();
        let all = all.arrangements.iter();
        all.map(|one| (one.name.clone(), one.name.clone()))
            .collect::<Vec<_>>()
    });
    // Without one on the stage nothing can lie so, but something may be said to.
    let is_arranged = move || how.get() == Lies::Arranged;
    let ways = move || match is_arranged() || !arrangements.with(Vec::is_empty) {
        true => HOW,
        false => &HOW[..3],
    };
    view! {
        {move || {
            let set = move |how| stage.with_untracked(|stage| one.change(|one| lie(one, how, stage)));
            view! { <Choose name="Ako leží" all=ways() value=how set /> }
        }}
        <Show
            when=move || how.get() == Lies::Free
            fallback=move || {
                view! {
                    <p class="hint">
                        {move || match how.get() {
                            Lies::Each => "Na každom vybranom paneli je celý.",
                            Lies::Arranged => "Leží podľa rozloženia, ktoré je urobené v „Pódiu“.",
                            _ => "Jeden obraz cez všetko, čo je vybrané.",
                        }}
                    </p>
                }
            }
        >
            <Four names=SIDES value set />
            <div class="numbers turn">
                <Number name="Otočený (stupne)" value=turn set=set_turn />
            </div>
            <div class="keys" role="group" aria-label="Veľkosť a miesto">
                {key("Menšie", |one, _| grow(one, 1.0 / GROW))}
                {key("Väčšie", |one, _| grow(one, GROW))}
                {key("Na stred", centre)}
                {key("Cez celé", fill)}
            </div>
        </Show>
        <Show when=is_arranged>
            <Select
                name="Rozloženie"
                all=arrangements
                value=arranged
                set=move |name| one.change(|one| arrange(one, &name))
            />
        </Show>
        <Show when=move || !is_arranged()>
            <On one />
        </Show>
    }
}

/// What it is seen on.
#[component]
fn On(one: One) -> impl IntoView {
    let stage = one.here.stage;
    let on = one.of(|one| one.on.clone());
    let names = Memo::new(move |_| stage.with(Layout::names));
    let name = move |name: String| {
        let of = name.clone();
        let is_on = name.clone();
        view! {
            <button
                type="button"
                class="ws-button"
                aria-pressed=move || on.with(|on| on.contains(&is_on)).to_string()
                on:click=move |_| {
                    stage.with_untracked(|stage| one.change(|one| show_on(one, &of, stage)));
                }
            >
                {name}
            </button>
        }
    };
    let has_map = Memo::new(move |_| {
        stage.with(|stage| stage.panels.iter().any(|panel| panel.map.is_some()))
    });
    let element = one.of(|one| Some(one.clone()));
    let is_in_map = move || {
        element.with(|one| {
            one.as_ref()
                .is_some_and(|one| stage.with(|stage| seen(one, stage).is_none()))
        })
    };
    view! {
        <h3>"Na čom ho vidno"</h3>
        <div class="keys" role="group" aria-label="Na čom ho vidno">
            <button
                type="button"
                class="ws-button"
                aria-pressed=move || on.with(Vec::is_empty).to_string()
                on:click=move |_| stage.with_untracked(|stage| one.change(|one| change::show_everywhere(one, stage)))
            >
                "všade"
            </button>
            {move || names.get().into_iter().map(name).collect_view()}
        </div>
        <Show when=move || has_map.get()>
            {one.tick("Miesto je v mape filmov", |one| one.mapped, |one, on| one.mapped = on)}
        </Show>
        <Show when=is_in_map>
            <p class="hint">"Leží v mape filmov, preto ho v obraze hore nevidno ako rámik."</p>
        </Show>
    }
}

#[component]
fn Paint(one: One) -> impl IntoView {
    const FITS: &[(Fit, &str)] = &[
        (Fit::Cover, "Vyplniť a orezať"),
        (Fit::Whole, "Celý obraz"),
        (Fit::Stretch, "Roztiahnuť"),
    ];
    let is_picture = one.of(|one| {
        matches!(
            one.source,
            Source::File(_)
                | Source::FilmOf(_)
                | Source::Live(_)
                | Source::Ndi(_)
                | Source::Layer(_)
        )
    });
    let fit = one.of(|one| one.fit);
    let crop = one.of(|one| one.crop.map(|side| (side * PART * 100.0).round() / 100.0));
    let flip = one.of(|one| one.flip);
    let hue = one.of(|one| one.paint.hue.rem_euclid(360.0).round());
    // A file can turn each of the three by its own.
    let invert = one.of(|one| (one.paint.invert.into_iter().fold(0.0, f32::max) * PART).round());
    let blur = one.of(|one| one.paint.blur);
    let soft = one.of(|one| one.paint.soft);
    let tint = one.of(|one| one.paint.tint);
    let has_tint = Memo::new(move |_| tint.get().is_some());
    let has_vignette = one.of(|one| one.paint.vignette.is_some());
    let set_vignette = move |on: bool| {
        let usual = Vignette {
            from: 0.6,
            to: 1.4,
            share: 0.7,
        };
        one.change(|one| one.paint.vignette = on.then_some(usual));
    };
    let shadow = one.of(|one| one.paint.shadow);
    view! {
        <Show when=move || is_picture.get()>
            <Choose name="Tvar obrazu" all=FITS value=fit set=move |fit| one.change(|one| one.fit = fit) />
            <h3>"Odrezať zo strany obrazu (v percentách)"</h3>
            <Four
                names=["Z ľavej", "Z hornej", "Z pravej", "Z dolnej"]
                value=crop
                least=0.0
                set=move |to| one.change(|one| one.crop = cropped(one.crop, to.map(|side| side / PART)))
            />
        </Show>
        {one.part("Vidno", 100.0, |one| &mut one.paint.share)}
        <BlendOf one />
        <FlipOf value=flip set=move |flip| one.change(|one| one.flip = flip) />
        <MaskOf one />
        <h3>"Farby"</h3>
        {one.part("Jas", 200.0, |one| &mut one.paint.brightness)}
        {one.part("Kontrast", 200.0, |one| &mut one.paint.contrast)}
        {one.part("Farebnosť", 200.0, |one| &mut one.paint.saturation)}
        <Slide
            name="Odtieň"
            value=hue
            most=360.0
            unit="°"
            set=move |to| one.touch(|one| one.paint.hue = to)
            end=move || one.end()
        />
        <Slide
            name="Opačné farby"
            value=invert
            most=100.0
            unit="%"
            set=move |to| one.touch(|one| one.paint.invert = [to / PART; 3])
            end=move || one.end()
        />
        <div class="numbers">
            <Number
                name="Rozmazanie"
                value=blur
                set=move |to| one.change(|one| one.paint.blur = within(to, 0.0))
            />
        </div>
        <h3>"Mäkké okraje (v bodoch)"</h3>
        <Four
            names=["Vľavo", "Hore", "Vpravo", "Dole"]
            value=soft
            least=0.0
            set=move |to| one.change(|one| one.paint.soft = to.map(|side| within(side, 0.0)))
        />
        <Tick
            name="Zafarbiť"
            value=has_tint
            set=move |on| one.change(|one| one.paint.tint = on.then_some(Colour([255, 200, 120])))
        />
        <Show when=move || has_tint.get()>
            <Pick
                name="Farba"
                value=Signal::derive(move || tint.get().unwrap_or(Colour([255; 3])))
                set=move |to| one.touch(|one| one.paint.tint = Some(to))
                end=move || one.end()
            />
        </Show>
        <Tick name="Stmaviť okraje" value=has_vignette set=set_vignette />
        <Show when=move || has_vignette.get()>
            {vignette(one, "Začína", 200.0, |one| &mut one.from)}
            {vignette(one, "Končí", 300.0, |one| &mut one.to)}
            {vignette(one, "Ako veľmi", 100.0, |one| &mut one.share)}
        </Show>
        <ShadowOf
            value=shadow
            set=move |to| one.touch(|one| one.paint.shadow = to)
            end=move || one.end()
        />
    }
}

fn vignette(
    one: One,
    name: &'static str,
    most: f32,
    of: fn(&mut Vignette) -> &mut f32,
) -> impl IntoView {
    let value = one.of(move |one| {
        let value = one.paint.vignette.map(|mut vignette| *of(&mut vignette));
        (value.unwrap_or_default() * PART).round()
    });
    let set = move |to: f32| {
        one.touch(|one| {
            one.paint
                .vignette
                .iter_mut()
                .for_each(|one| *of(one) = to / PART)
        });
    };
    view! { <Slide name value most unit="%" set end=move || one.end() /> }
}

#[component]
fn When(one: One) -> impl IntoView {
    let can_be_prepared = one.of(|one| matches!(one.source, Source::File(_) | Source::Text(_)));
    let fade = one.of(|one| one.fade);
    let has_fade = Memo::new(move |_| fade.get().is_some());
    let usual = one.here.of(|scene| scene.fade);
    view! {
        <Show when=move || can_be_prepared.get()>
            {one.tick("Pripravuje sa na každý deň", |one| one.prepared, |one, on| one.prepared = on)}
        </Show>
        {one.tick("Kým je na stene verš, zmizne", |one| one.gives_way, |one, on| one.gives_way = on)}
        {one.tick(
            "Čaká zhasnutý, kým ho niekto nerozsvieti stmievačom v režime Naživo",
            |one| one.waits,
            |one, on| one.waits = on,
        )}
        {one.tick(
            "Mení sa tak, že sa pri miznutí zväčší",
            |one| one.swells,
            |one, on| one.swells = on,
        )}
        <Tick
            name="Má vlastný čas prechodu"
            value=has_fade
            set=move |on| {
                let usual = usual.get_untracked();
                one.change(|one| one.fade = on.then_some(usual));
            }
        />
        <Show when=move || has_fade.get()>
            <div class="numbers">
                <Number
                    name="Prechod (sekundy)"
                    value=Signal::derive(move || fade.get().unwrap_or_default())
                    set=move |to| one.change(|one| one.fade = Some(to))
                />
            </div>
        </Show>
        <p class="hint">
            "Keď má ďalšia scéna prvok s tým istým menom, zmení sa jeden na druhý bez zmiznutia."
        </p>
    }
}
