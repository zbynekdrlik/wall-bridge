//! How an element is painted: its shape, its colours and what is done to its picture.

use super::change::cropped;
use super::effect::{BlendOf, FlipOf, MaskOf};
use super::element::{One, PART};
use super::letters::ShadowOf;
use super::moves::usual;
use crate::field::{Choose, Four, Number, Pick, Slide, Tick, within};
use leptos::prelude::*;
use wall_core::{
    Bloom, COLOURS, Clear, Coarse, Colour, Element, Fit, Grain, Of, Paint as Painted, Source,
    Sweep, Vignette,
};

/// A number of something that an element can have or not.
type Inner = fn(&mut Painted) -> Option<&mut f32>;

#[component]
pub fn Paint(one: One) -> impl IntoView {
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
    let soft = one.of(|one| one.paint.soft);
    let shadow = one.of(|one| one.paint.shadow);
    let second = one.of(|one| one.paint.second_shadow);
    let has_shadow = Memo::new(move |_| shadow.get().or(second.get()).is_some());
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
        <Colours one />
        <h3>"Mäkké okraje (v bodoch)"</h3>
        <Four
            names=["Vľavo", "Hore", "Vpravo", "Dole"]
            value=soft
            least=0.0
            set=move |to| one.change(|one| one.paint.soft = to.map(|side| within(side, 0.0)))
        />
        <h3>"Efekty"</h3>
        <Effects one />
        <ShadowOf
            value=shadow
            set=move |to| one.touch(|one| one.paint.shadow = to)
            end=move || one.end()
        />
        <Show when=move || has_shadow.get()>
            <ShadowOf
                names=["Druhý tieň, pod oboma", "Ako padá druhý tieň"]
                value=second
                set=move |to| one.touch(|one| one.paint.second_shadow = to)
                end=move || one.end()
            />
        </Show>
    }
}

#[component]
fn Colours(one: One) -> impl IntoView {
    let hue = one.of(|one| one.paint.hue.rem_euclid(360.0).round());
    // A file can turn each of the three by its own.
    let invert = one.of(|one| (one.paint.invert.into_iter().fold(0.0, f32::max) * PART).round());
    let tint = one.of(|one| one.paint.tint);
    let has_tint = Memo::new(move |_| tint.get().is_some());
    view! {
        {one.part("Jas", 200.0, |one| &mut one.paint.brightness)}
        {one.part("Kontrast", 200.0, |one| &mut one.paint.contrast)}
        {one.part("Farebnosť", 200.0, |one| &mut one.paint.saturation)}
        {one.part("Živosť (jas ostáva)", 200.0, |one| &mut one.paint.vivid)}
        {one.part("Oživiť bledé farby", 100.0, |one| &mut one.paint.vibrance)}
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
        <Palette one />
    }
}

/// Other colours for what is dark and what is bright in it.
#[component]
fn Palette(one: One) -> impl IntoView {
    const NAMES: [&str; COLOURS] = [
        "1. farba", "2. farba", "3. farba", "4. farba", "5. farba", "6. farba", "7. farba",
        "8. farba", "9. farba",
    ];
    const USUAL: [Colour; 2] = [Colour([20, 10, 60]), Colour([255, 210, 120])];
    let all = one.of(|one| one.paint.palette.clone());
    let count = Memo::new(move |_| all.with(Vec::len));
    let change =
        move |how: &dyn Fn(&mut Vec<Colour>)| one.change(|one| how(&mut one.paint.palette));
    let pick = move |at: usize| {
        let value = move || all.with(|all| all.get(at).copied().unwrap_or(Colour([0; 3])));
        let set = move |to| {
            one.touch(|one| {
                one.paint
                    .palette
                    .get_mut(at)
                    .into_iter()
                    .for_each(|one| *one = to)
            });
        };
        view! { <Pick name=NAMES[at] value=Signal::derive(value) set end=move || one.end() /> }
    };
    view! {
        <Tick
            name="Prefarbiť podľa svetla (od najtmavšej po najsvetlejšiu)"
            value=Signal::derive(move || count.get() > 0)
            set=move |on| change(&|all| *all = if on { USUAL.into() } else { Vec::new() })
        />
        <Show when=move || { count.get() > 0 }>
            <div class="numbers" role="group" aria-label="Paleta">
                {move || (0..count.get().min(COLOURS)).map(pick).collect_view()}
            </div>
            <div class="keys">
                <button
                    type="button"
                    class="ws-button"
                    disabled=move || { count.get() >= COLOURS }
                    on:click=move |_| change(&|all| all.extend(all.last().copied()))
                >
                    "Pridať farbu"
                </button>
                <button
                    type="button"
                    class="ws-button"
                    disabled=move || { count.get() <= 2 }
                    on:click=move |_| change(&|all| all.truncate(all.len() - 1))
                >
                    "Ubrať farbu"
                </button>
            </div>
        </Show>
    }
}

#[component]
fn Effects(one: One) -> impl IntoView {
    let blur = one.of(|one| one.paint.blur);
    let goes_along = one.of(|one| one.paint.vignette.is_some_and(|it| it.corners > 0.0));
    let spills = one.of(|one| one.paint.spills);
    let sweeps = one.of(|one| one.paint.sweep.is_some());
    let is_spread = one.of(|one| {
        let paint = &one.paint;
        let is_spread = paint.blur > 0.0 || paint.bloom.is_some() || paint.coarse.is_some();
        // Letters always do it.
        is_spread && !matches!(one.source, Source::Text(_) | Source::Words(_))
    });
    view! {
        <div class="numbers">
            <Number
                name="Rozmazanie"
                value=blur
                set=move |to| one.change(|one| one.paint.blur = within(to, 0.0))
            />
        </div>
        {effect(
            one,
            "Tmavé je priehľadné",
            |paint| paint.clear.is_some(),
            |paint, on| paint.clear = on.then_some(Clear { from: 0.05, to: 0.5 }),
            move || view! {
                <p class="hint">"Keď je prvé číslo väčšie, je priehľadné to, čo je svetlé."</p>
                {percent(one, "Nevidno pri svetle", 100.0, |it| it.clear.as_mut().map(|it| &mut it.from))}
                {percent(one, "Celé vidno od svetla", 100.0, |it| it.clear.as_mut().map(|it| &mut it.to))}
            },
        )}
        {effect(
            one,
            "Svetlé žiari",
            |paint| paint.bloom.is_some(),
            |paint, on| {
                paint.bloom = on.then_some(Bloom { from: 0.7, blur: 30.0, share: 1.0 });
            },
            move || view! {
                {percent(one, "Žiari od svetla", 100.0, |it| it.bloom.as_mut().map(|it| &mut it.from))}
                <div class="numbers">
                    {number(one, "Dosah žiary", |it| it.bloom.as_mut().map(|it| &mut it.blur))}
                    {number(one, "Sila žiary", |it| it.bloom.as_mut().map(|it| &mut it.share))}
                </div>
            },
        )}
        {effect(
            one,
            "Rozmazať do hrubých bodov",
            |paint| paint.coarse.is_some(),
            |paint, on| {
                let usual = Coarse { across: 40.0, down: 40.0, step: 6.0, width: 0.5 };
                paint.coarse = on.then_some(usual);
            },
            move || view! {
                <div class="numbers">
                    {number(one, "Body do strán", |it| it.coarse.as_mut().map(|it| &mut it.across))}
                    {number(one, "Body hore a dolu", |it| it.coarse.as_mut().map(|it| &mut it.down))}
                    {number(one, "Vzdialenosť bodov", |it| it.coarse.as_mut().map(|it| &mut it.step))}
                </div>
                {percent(one, "Vplyv vzdialených bodov", 100.0, |it| it.coarse.as_mut().map(|it| &mut it.width))}
            },
        )}
        {effect(
            one,
            "Zrno",
            |paint| paint.grain.is_some(),
            |paint, on| {
                let usual = Grain { across: 6.0, down: 6.0, grey: 0.2, light: 0.0 };
                paint.grain = on.then_some(usual);
            },
            move || view! {
                <div class="numbers">
                    {number(one, "Zrno do strán", |it| it.grain.as_mut().map(|it| &mut it.across))}
                    {number(one, "Zrno hore a dolu", |it| it.grain.as_mut().map(|it| &mut it.down))}
                </div>
                {percent(one, "Zrno berie farbu", 100.0, |it| it.grain.as_mut().map(|it| &mut it.grey))}
                {percent(one, "Zrno zosvetľuje", 100.0, |it| it.grain.as_mut().map(|it| &mut it.light))}
            },
        )}
        <Show when=move || is_spread.get()>
            <Tick
                name="Čo je rozmazané, ide aj za okraj"
                value=spills
                set=move |on| one.change(|one| one.paint.spills = on)
            />
        </Show>
        {effect(
            one,
            "Stmaviť okraje",
            |paint| paint.vignette.is_some(),
            |paint, on| {
                let usual = Vignette {
                    from: 0.6,
                    to: 1.4,
                    share: 0.7,
                    clears: false,
                    corners: 0.0,
                    at: Vignette::SIDES,
                };
                paint.vignette = on.then_some(usual);
            },
            move || view! {
                {percent(one, "Začína", 200.0, |it| it.vignette.as_mut().map(|it| &mut it.from))}
                {percent(one, "Končí", 300.0, |it| it.vignette.as_mut().map(|it| &mut it.to))}
                {percent(one, "Ako veľmi", 100.0, |it| it.vignette.as_mut().map(|it| &mut it.share))}
                <Tick
                    name="Ide popri stranách, nie v ovále"
                    value=goes_along
                    set=move |on| {
                        one.change(|one| {
                            one.paint.vignette.iter_mut().for_each(|it| along(it, on));
                        })
                    }
                />
                <Show when=move || goes_along.get()>
                    {percent(one, "Zaoblenie rohov", 200.0, |it| {
                        it.vignette.as_mut().map(|it| &mut it.corners)
                    })}
                </Show>
                <Tick
                    name="Okraje sú priehľadné, nie čierne"
                    value=one.of(|one| one.paint.vignette.is_some_and(|it| it.clears))
                    set=move |on| {
                        one.change(|one| {
                            one.paint.vignette.iter_mut().for_each(|it| it.clears = on)
                        })
                    }
                />
            },
        )}
        <Tick
            name="Svetlo obieha dookola"
            value=sweeps
            set=move |on| one.change(|one| sweep(one, on))
        />
        <Show when=move || sweeps.get()>
            {percent(one, "Stopa za hranou", 100.0, |it| it.sweep.as_mut().map(|it| &mut it.trail))}
            {percent(one, "Svetla aj mimo stopy", 100.0, |it| it.sweep.as_mut().map(|it| &mut it.least))}
            <p class="hint">"Ako rýchlo a kadiaľ obieha, je v pohyboch."</p>
        </Show>
    }
}

/// Lets a light go round on it, or takes it away with its movement. One that stands nobody means.
fn sweep(one: &mut Element, is: bool) {
    one.paint.sweep = is.then_some(Sweep {
        at: 0.0,
        trail: 0.75,
        least: 0.1,
        around: Sweep::MIDDLE,
    });
    one.moves.retain(|way| way.of != Of::SweepTurn);
    one.moves.extend(is.then(|| usual(Of::SweepTurn)));
}

/// Lets the dark go along the sides or in an oval. Each of them has its usual numbers.
fn along(one: &mut Vignette, is: bool) {
    (one.from, one.to, one.corners) = if is { (0.4, 1.0, 0.6) } else { (0.6, 1.4, 0.0) };
}

/// Something that is done to its picture, and its numbers when it is.
fn effect<V: IntoView + 'static>(
    one: One,
    name: &'static str,
    is: fn(&Painted) -> bool,
    set: fn(&mut Painted, bool),
    numbers: impl Fn() -> V + Copy + Send + Sync + 'static,
) -> impl IntoView {
    let is = one.of(move |one| is(&one.paint));
    view! {
        <Tick name value=is set=move |on| one.change(|one| set(&mut one.paint, on)) />
        <Show when=move || is.get()>{numbers()}</Show>
    }
}

/// In percent.
fn percent(one: One, name: &'static str, most: f32, of: Inner) -> impl IntoView {
    let value = now(one, of);
    let value = Memo::new(move |_| (value.get() * PART).round());
    let set = move |to: f32| one.touch(|one| put(one, of, to / PART));
    view! { <Slide name value most unit="%" set end=move || one.end() /> }
}

fn number(one: One, name: &'static str, of: Inner) -> impl IntoView {
    let set = move |to| one.change(|one| put(one, of, within(to, 0.0)));
    view! { <Number name value=now(one, of) set /> }
}

fn now(one: One, of: Inner) -> Memo<f32> {
    one.of(move |one| {
        of(&mut one.paint.clone())
            .map(|now| *now)
            .unwrap_or_default()
    })
}

fn put(one: &mut wall_core::Element, of: Inner, to: f32) {
    of(&mut one.paint).into_iter().for_each(|now| *now = to);
}
