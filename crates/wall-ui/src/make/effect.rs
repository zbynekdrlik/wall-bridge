//! How an element lies on what is under it, and what is done with its picture.

use super::element::One;
use crate::field::{Choose, Number, Pick, Select, Tick};
use crate::prepare::AllFilms;
use leptos::prelude::*;
use wall_core::{Blend, Colour, Fit, Flip, Gradient, Mask, MaskBy, Source};

/// Who knows Resolume looks for its words.
fn blend(blend: Blend) -> &'static str {
    match blend {
        Blend::Over => "zakrýva",
        Blend::Add => "pridáva svetlo (Add)",
        Blend::Screen => "zosvetľuje (Screen)",
        Blend::Lighten => "vidno to svetlejšie (Lighten)",
        Blend::Multiply => "stmavuje (Multiply)",
        Blend::Overlay => "zvýrazňuje (Overlay)",
        Blend::SoftLight => "zvýrazňuje jemne (Soft Light)",
        Blend::Dodge => "rozjasňuje (Dodge)",
        Blend::Burn => "vypaľuje (Burn)",
        Blend::Difference => "rozdiel (Difference)",
    }
}

/// What it does with what is under it.
#[component]
pub fn BlendOf(one: One) -> impl IntoView {
    let all = Blend::ALL.map(|one| (blend(one).to_owned(), blend(one).to_owned()));
    let now = one.of(|one| blend(one.blend).to_owned());
    let set = move |to: String| {
        let to = Blend::ALL.into_iter().find(|one| blend(*one) == to);
        to.into_iter()
            .for_each(|to| one.change(|one| one.blend = to));
    };
    view! {
        <label class="ws-named">
            <span>"Čo robí s tým, čo je pod ním"</span>
            <Select name="Čo robí s tým, čo je pod ním" all=Signal::stored(all.to_vec()) value=now set />
        </label>
    }
}

/// Seen as in a mirror, for an element and for a part of an arrangement.
#[component]
pub fn FlipOf(
    #[prop(into)] value: Signal<Flip>,
    set: impl Fn(Flip) + Copy + 'static,
) -> impl IntoView {
    let now = move || value.get_untracked();
    view! {
        <Tick
            name="Zrkadlovo po šírke"
            value=Signal::derive(move || value.get().across())
            set=move |on| set(Flip::new(on, now().down()))
        />
        <Tick
            name="Zrkadlovo po výške"
            value=Signal::derive(move || value.get().down())
            set=move |on| set(Flip::new(now().across(), on))
        />
    }
}

/// Another picture that says where it is seen.
#[component]
pub fn MaskOf(one: One) -> impl IntoView {
    const FITS: &[(Fit, &str)] = &[
        (Fit::Cover, "Vyplniť a orezať"),
        (Fit::Whole, "Celá maska"),
        (Fit::Stretch, "Roztiahnuť"),
    ];
    const BY: &[(MaskBy, &str)] = &[
        (MaskBy::Light, "Vidno ho, kde je maska svetlá"),
        (MaskBy::Cover, "Vidno ho, kde maska nie je priehľadná"),
    ];
    let mask = one.of(|one| one.mask.clone());
    let has_mask = Memo::new(move |_| mask.with(Option::is_some));
    let file = Memo::new(move |_| mask.get().map(|mask| mask.file).unwrap_or_default());
    let fit = Memo::new(move |_| mask.get().map(|mask| mask.fit).unwrap_or_default());
    let by = Memo::new(move |_| mask.get().map(|mask| mask.by).unwrap_or_default());
    let is_inverted = Memo::new(move |_| mask.get().is_some_and(|mask| mask.inverted));
    let media = one.media();
    let set = move |on: bool| {
        // A still is a mask more often than a film.
        let first = media.with_untracked(|all| {
            let all = all.iter().flatten();
            let still = all
                .clone()
                .find(|file| !file.to_lowercase().ends_with(".mov"));
            still.or(all.clone().next()).cloned()
        });
        one.change(|one| {
            one.mask = on.then(|| Mask {
                file: first.unwrap_or_default(),
                fit: Fit::default(),
                by: MaskBy::default(),
                inverted: false,
            });
        });
    };
    let change = move |how: &dyn Fn(&mut Mask)| one.change(|one| one.mask.iter_mut().for_each(how));
    view! {
        <Tick name="Vidno len tvar iného obrázka (maska)" value=has_mask set />
        <Show when=move || has_mask.get()>
            <div class="field" role="group" aria-label="Maska">
                <Choose
                    name="Čo z masky platí"
                    all=BY
                    value=by
                    set=move |by| change(&|mask| mask.by = by)
                />
                <AllFilms
                    now=file.into()
                    set=move |file: String| change(&|mask| mask.file.clone_from(&file))
                />
                <Choose
                    name="Tvar masky"
                    all=FITS
                    value=fit
                    set=move |fit| change(&|mask| mask.fit = fit)
                />
                <Tick
                    name="Naopak: vidno ho tam, kde by ho inak nebolo"
                    value=is_inverted
                    set=move |on| change(&|mask| mask.inverted = on)
                />
            </div>
        </Show>
    }
}

/// One colour, or one that becomes another.
#[component]
pub fn ColourOf(one: One) -> impl IntoView {
    const HOW: &[(bool, &str)] = &[(false, "Jedna farba"), (true, "Prechod")];
    const WAYS: &[(bool, &str)] = &[(false, "Rovno"), (true, "Od stredu")];
    let now = one.of(|one| match one.source {
        Source::Colour(colour) => Some((colour, None)),
        Source::Gradient(gradient) => Some((gradient.from, Some(gradient))),
        _ => None,
    });
    let first = Signal::derive(move || now.get().map_or(Colour([0; 3]), |(first, _)| first));
    let gradient = Signal::derive(move || now.get().and_then(|(_, gradient)| gradient));
    let is_gradient = Memo::new(move |_| gradient.get().is_some());
    let second = Signal::derive(move || gradient.get().map_or(Colour([0; 3]), |one| one.to));
    let turn = Signal::derive(move || gradient.get().map_or(0.0, |one| one.turn));
    let is_round = Signal::derive(move || gradient.get().is_some_and(|one| one.round));
    let set_how = move |is_gradient: bool| {
        let from = first.get_untracked();
        one.change(|one| {
            one.source = match is_gradient {
                true => Source::Gradient(Gradient {
                    from,
                    to: Colour([0; 3]),
                    turn: 0.0,
                    round: false,
                }),
                false => Source::Colour(from),
            };
        });
    };
    let set_first = move |to: Colour| {
        one.touch(|one| match &mut one.source {
            Source::Gradient(gradient) => gradient.from = to,
            source => *source = Source::Colour(to),
        });
    };
    let set = move |how: &dyn Fn(&mut Gradient)| {
        one.touch(|one| {
            if let Source::Gradient(gradient) = &mut one.source {
                how(gradient);
            }
        });
    };
    view! {
        <Choose name="Jedna farba alebo prechod" all=HOW value=is_gradient set=set_how />
        <Pick name="Farba" value=first set=set_first end=move || one.end() />
        <Show when=move || is_gradient.get()>
            <Pick
                name="Druhá farba"
                value=second
                set=move |to| set(&|one| one.to = to)
                end=move || one.end()
            />
            <Choose
                name="Kadiaľ ide prechod"
                all=WAYS
                value=is_round
                set=move |round| {
                    set(&|one| one.round = round);
                    one.end();
                }
            />
            <Show when=move || !is_round.get()>
                <div class="numbers turn">
                    <Number
                        name="Smer (stupne)"
                        value=turn
                        set=move |to| {
                            set(&|one| one.turn = to % 360.0);
                            one.end();
                        }
                    />
                </div>
            </Show>
        </Show>
    }
}
