//! The shows: each has scenes, a stage and days of its own, and one of them has the wall.

use crate::arena::OfArena;
use crate::field::text;
use crate::{Mode, Page};
use leptos::prelude::*;
use leptos::task::spawn_local;
use wall_api::{Command, Show as One, State};
use wall_core::key_for;
use wstack_look::page::Careful;
use wstack_state::Outcome;

/// The address of the show that the page at this path is for. Without one it is that on the wall.
fn base(path: &str) -> &str {
    const SHOWS: &str = "/show/";
    let key = path.strip_prefix(SHOWS).unwrap_or_default();
    let key = key.split('/').next().unwrap_or_default();
    match key {
        "" => "",
        key => &path[..SHOWS.len() + key.len()],
    }
}

/// The address of something that the program answers for the show of this page.
pub fn at(path: &str) -> String {
    let here = window().location().pathname().unwrap_or_default();
    format!("{}{path}", base(&here))
}

/// The name of the show with this key.
fn name<'a>(state: &'a State, key: &'a str) -> &'a str {
    let show = state.shows.iter().find(|one| one.key == key);
    show.map_or(key, |show| &show.name)
}

/// Another show that is called like this. People have to know one from the other.
fn other<'a>(shows: &'a [One], key: Option<&str>, name: &str) -> Option<&'a str> {
    let name = name.trim().to_lowercase();
    let mut others = shows.iter().filter(|one| Some(&*one.key) != key);
    let other = others.find(|one| one.name.to_lowercase() == name)?;
    Some(&other.name)
}

/// Which show this is, and the way to the others.
#[component]
pub fn Which() -> impl IntoView {
    let page = expect_context::<Page>();
    let own = page.of(|state| Some(name(state, &state.show).to_owned()));
    view! {
        <Show when=move || own.with(Option::is_some)>
            <button
                type="button"
                class="ws-button which"
                aria-pressed=move || (page.mode.get() == Mode::Shows).to_string()
                on:click=move |_| page.mode.set(Mode::Shows)
            >
                {move || format!("Predstavenie: {}", own.get().unwrap_or_default())}
            </button>
        </Show>
    }
}

/// Says that what is done here is not on the wall.
#[component]
pub fn Elsewhere() -> impl IntoView {
    let page = expect_context::<Page>();
    let wall = page.of(|state| (!state.has_wall()).then(|| name(state, &state.wall).to_owned()));
    move || {
        wall.get().map(|wall| {
            view! {
                <p class="elsewhere" role="status">
                    {format!("Na stene je predstavenie „{wall}“. Čo sa robí tu, na stene nevidno.")}
                </p>
            }
        })
    }
}

/// Gives the wall to the show of this page.
#[component]
pub fn Take() -> impl IntoView {
    let page = expect_context::<Page>();
    let press = move || page.remote.send(Command::Take {});
    view! {
        <div class="keys">
            <Careful label="Dať predstavenie na stenu" sure="Naozaj dať na stenu" press />
        </div>
        <p class="hint after">
            "Ukáže sa to, čo z neho bolo na stene naposledy. Keď má rovnaké pódium ako to, čo je na stene teraz, obraz prejde plynulo. Inak stena na chvíľu zhasne."
        </p>
    }
}

#[component]
fn Row(key: String) -> impl IntoView {
    let page = expect_context::<Page>();
    let of = StoredValue::new(key);
    let show = move |what: fn(&State, &One) -> bool| {
        let is = page.of(move |state| {
            let show = of.with_value(|key| state.shows.iter().find(|one| one.key == *key));
            Some(what(state, show?))
        });
        Memo::new(move |_| is.get() == Some(true))
    };
    let called = page.of(move |state| Some(of.with_value(|key| name(state, key).to_owned())));
    let called = Memo::new(move |_| called.get().unwrap_or_default());
    let set_name = move |to: String| {
        let taken = page.remote.state.with_untracked(|state| {
            let shows = &state.as_deref()?.shows;
            of.with_value(|key| other(shows, Some(key), &to).map(ToOwned::to_owned))
        });
        match taken {
            Some(taken) => page.remote.tell(format!("Predstavenie „{taken}“ už je")),
            None if to.is_empty() => {}
            None => page.remote.send(Command::NameShow {
                key: of.get_value(),
                name: to,
            }),
        }
    };
    let is_own = show(|state, one| one.key == state.show);
    let has_wall = show(|state, one| one.key == state.wall);
    // That of the hall is the first one.
    let is_hall = show(|state, one| state.shows.first() == Some(one));
    let is_away = show(|_, one| one.away);
    let put_away = move |_| {
        page.remote.send(Command::PutAway {
            key: of.get_value(),
            away: !is_away.get_untracked(),
        });
    };
    view! {
        <div class="layer">
            <label class="ws-named">
                <span>"Meno predstavenia"</span>
                {text(called, set_name)}
            </label>
            <div class="keys" role="group" aria-label=move || called.get()>
                {move || match is_own.get() {
                    true => view! { <span class="badge">"Otvorené"</span> }.into_any(),
                    false => {
                        let to = of.with_value(|key| format!("/show/{key}/"));
                        view! { <a class="ws-button" href=to>"Otvoriť"</a> }.into_any()
                    }
                }}
                <Show when=move || has_wall.get()>
                    <span class="badge live">"Na stene"</span>
                </Show>
                <Show when=move || !has_wall.get() && !is_hall.get()>
                    <button type="button" class="ws-button" on:click=put_away>
                        {move || if is_away.get() { "Vrátiť" } else { "Odložiť" }}
                    </button>
                </Show>
            </div>
            <Show when=move || is_own.get() && !has_wall.get()>
                <Take />
            </Show>
        </div>
    }
}

#[component]
fn New() -> impl IntoView {
    let page = expect_context::<Page>();
    let called = RwSignal::new(String::new());
    let own = page.of(|state| Some(name(state, &state.show).to_owned()));
    let taken = page.of(move |state| {
        called.with(|called| other(&state.shows, None, called).map(ToOwned::to_owned))
    });
    let is_busy = RwSignal::new(false);
    // Its key and its name, when it can be called so.
    let new = move || {
        let name = called.with(|name| name.trim().to_owned());
        if name.is_empty() || taken.get().is_some() {
            return None;
        }
        let key = page.remote.state.with(|state| {
            let shows = state.as_deref().map(|state| &state.shows);
            key_for(&name, |key| {
                shows.is_some_and(|all| all.iter().any(|one| one.key == key))
            })
        });
        Some((key, name))
    };
    let can = move || !is_busy.get() && new().is_some();
    let make = move |copy: bool| {
        let Some((key, name)) = untrack(new) else {
            return;
        };
        is_busy.set(true);
        spawn_local(async move {
            let answer = page.remote.ask(Command::NewShow { key, name, copy }).await;
            if matches!(answer, Outcome::Done(_)) {
                called.try_set(String::new());
            }
            page.remote.answered(&answer);
            is_busy.try_set(false);
        });
    };
    let hint = move || match taken.get() {
        Some(taken) => format!("Predstavenie „{taken}“ už je."),
        None => format!(
            "Kópia dostane scény, vrstvy, pódium a štýly predstavenia „{}“, ale nič z príprav na jednotlivé dni. Prázdne dostane len štýly.",
            own.get().unwrap_or_default()
        ),
    };
    view! {
        <section class="part" aria-label="Nové predstavenie">
            <h2>"Nové predstavenie"</h2>
            <label class="ws-named">
                <span>"Ako sa bude volať"</span>
                <input
                    class="ws-field"
                    prop:value=move || called.get()
                    on:input=move |event| called.set(event_target_value(&event))
                />
            </label>
            <div class="keys">
                <button type="button" class="ws-button" disabled=move || !can() on:click=move |_| make(true)>
                    "Kópia tohto"
                </button>
                <button type="button" class="ws-button" disabled=move || !can() on:click=move |_| make(false)>
                    "Prázdne"
                </button>
            </div>
            <p class="hint after">{hint}</p>
            <OfArena new is_busy done=move || drop(called.try_set(String::new())) />
        </section>
    }
}

/// All of them: those that somebody needs, and those that are put away.
#[component]
pub fn Shows() -> impl IntoView {
    let page = expect_context::<Page>();
    let keys = move |away: bool| {
        let keys = page.of(move |state| {
            let shows = state.shows.iter().filter(|one| one.away == away);
            Some(shows.map(|one| one.key.clone()).collect::<Vec<_>>())
        });
        Memo::new(move |_| keys.get().unwrap_or_default())
    };
    let (used, away) = (keys(false), keys(true));
    let rows = |keys: Memo<Vec<String>>| {
        view! { <For each=move || keys.get() key=String::clone children=|key| view! { <Row key /> } /> }
    };
    view! {
        <div class="parts">
            <section class="part" aria-label="Predstavenia">
                <h2>"Predstavenia"</h2>
                <p class="hint">
                    "Každé má svoje scény, pódium, štýly a prípravu na dni. Filmy, obrázky a písma majú všetky spoločné. Na stene je vždy jedno."
                </p>
                {rows(used)}
            </section>
            <New />
            <Show when=move || away.with(|away| !away.is_empty())>
                <section class="part" aria-label="Odložené">
                    <h2>"Odložené"</h2>
                    {rows(away)}
                </section>
            </Show>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_asks_the_show_that_it_is_for() {
        for (path, its) in [
            ("/show/goodfest/", "/show/goodfest"),
            ("/show/goodfest", "/show/goodfest"),
            ("/show/goodfest/dalej/", "/show/goodfest"),
            ("/show/", ""),
            ("/", ""),
            ("/iné", ""),
        ] {
            assert_eq!(base(path), its, "{path}");
        }
    }

    #[test]
    fn two_shows_are_not_called_the_same() {
        let show = |key: &str, name: &str| One {
            key: key.into(),
            name: name.into(),
            away: false,
        };
        let shows = [show("sala", "Sála"), show("goodfest", "Goodfest")];
        assert_eq!(other(&shows, None, " sÁLA "), Some("Sála"));
        assert_eq!(other(&shows, Some("sala"), "sála"), None);
        assert_eq!(other(&shows, Some("sala"), "GOODFEST"), Some("Goodfest"));
        assert_eq!(other(&shows, None, "Iné"), None);
    }
}
